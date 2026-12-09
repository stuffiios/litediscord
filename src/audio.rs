#![cfg_attr(not(windows), allow(dead_code))]
//! Audio plumbing for voice: sample-rate conversion, mixing of remote speakers,
//! a simple voice-activity detector, and (on Windows) the real microphone /
//! speaker streams via cpal.
//!
//! Everything except the cpal device code is plain Rust and unit tested.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// Discord voice runs at 48 kHz, 20 ms frames.
pub const RATE: u32 = 48_000;
pub const FRAME: usize = 960;

/// Linear resampler working on mono f32 samples.
pub struct Resampler {
    step: f64,
    pos: f64,
    prev: f32,
    buf: VecDeque<f32>,
}

impl Resampler {
    /// `from` and `to` are sample rates in Hz.
    pub fn new(from: u32, to: u32) -> Self {
        Self { step: from as f64 / to as f64, pos: 0.0, prev: 0.0, buf: VecDeque::new() }
    }

    pub fn push(&mut self, input: &[f32]) {
        self.buf.extend(input.iter().copied());
    }

    /// Produces as many output samples as the buffered input allows.
    pub fn drain(&mut self, out: &mut Vec<f32>) {
        // Virtual sequence: seq[0] = prev, seq[k + 1] = buf[k]; pos indexes into it.
        let at = |prev: f32, buf: &VecDeque<f32>, i: usize| if i == 0 { prev } else { buf[i - 1] };
        loop {
            let i = self.pos.floor() as usize;
            if i + 1 > self.buf.len() {
                break;
            }
            let frac = (self.pos - i as f64) as f32;
            let a = at(self.prev, &self.buf, i);
            let b = at(self.prev, &self.buf, i + 1);
            out.push(a + (b - a) * frac);
            self.pos += self.step;
        }
        let c = (self.pos.floor() as usize).min(self.buf.len());
        if c > 0 {
            self.prev = self.buf[c - 1];
            self.buf.drain(..c);
            self.pos -= c as f64;
        }
    }
}

/// Remote speakers: one queue of mono 48 kHz samples per SSRC, mixed on demand.
#[derive(Default)]
pub struct Mixer {
    queues: HashMap<u32, VecDeque<i16>>,
}

const MAX_QUEUE: usize = RATE as usize / 5; // 200 ms

impl Mixer {
    pub fn push(&mut self, ssrc: u32, pcm: &[i16]) {
        let q = self.queues.entry(ssrc).or_default();
        q.extend(pcm.iter().copied());
        while q.len() > MAX_QUEUE {
            q.pop_front();
        }
    }

    /// Mixes `n` samples (missing samples are silence).
    pub fn pull(&mut self, n: usize, volume: f32) -> Vec<f32> {
        let mut out = vec![0.0f32; n];
        for q in self.queues.values_mut() {
            for o in out.iter_mut() {
                match q.pop_front() {
                    Some(s) => *o += s as f32 / 32768.0,
                    None => break,
                }
            }
        }
        self.queues.retain(|_, q| !q.is_empty());
        for o in out.iter_mut() {
            *o = (*o * volume).clamp(-1.0, 1.0);
        }
        out
    }
}

pub type SharedMixer = Arc<Mutex<Mixer>>;

/// Root-mean-square level of a frame, 0..32768.
pub fn rms(frame: &[i16]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    let sum: f64 = frame.iter().map(|&s| (s as f64) * (s as f64)).sum();
    (sum / frame.len() as f64).sqrt() as f32
}

/// Voice-activity gate with a short hangover so word endings aren't clipped.
pub struct Vad {
    threshold: f32,
    hang: u32,
    left: u32,
}

impl Vad {
    pub fn new(threshold: f32) -> Self {
        Self { threshold, hang: 12, left: 0 }
    }

    pub fn set_threshold(&mut self, threshold: f32) {
        self.threshold = threshold;
    }

    /// Returns true while the frame should be transmitted.
    pub fn update(&mut self, frame: &[i16]) -> bool {
        if rms(frame) >= self.threshold {
            self.left = self.hang;
            true
        } else if self.left > 0 {
            self.left -= 1;
            true
        } else {
            false
        }
    }
}

pub fn f32_to_i16(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * 32767.0) as i16
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Device {
    #[default]
    System,
    Named(String),
}

impl std::fmt::Display for Device {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::System => f.write_str("System default"),
            Self::Named(name) => f.write_str(name),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum NoiseFilter {
    None,
    #[default]
    NoiseGate,
}

impl std::fmt::Display for NoiseFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::None => "None",
            Self::NoiseGate => "Noise gate",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum InputMode {
    #[default]
    VoiceActivation,
    PushToTalk,
}

impl std::fmt::Display for InputMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::VoiceActivation => "Voice activation",
            Self::PushToTalk => "Push-to-talk",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum TalkKey {
    F7,
    #[default]
    F8,
    F9,
}

impl std::fmt::Display for TalkKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
        })
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub input: Device,
    pub output: Device,
    pub input_volume: u32,
    pub output_volume: u32,
    pub participant_volumes: HashMap<String, u32>,
    pub noise_filter: NoiseFilter,
    pub sensitivity: u32,
    pub input_mode: InputMode,
    pub talk_key: TalkKey,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            input: Device::System,
            output: Device::System,
            input_volume: 100,
            output_volume: 100,
            participant_volumes: HashMap::new(),
            noise_filter: NoiseFilter::NoiseGate,
            sensitivity: 1,
            input_mode: InputMode::default(),
            talk_key: TalkKey::default(),
        }
    }
}

impl Settings {
    pub fn normalize(&mut self) {
        self.input_volume = self.input_volume.min(200);
        self.output_volume = self.output_volume.min(200);
        self.participant_volumes.retain(|_, volume| {
            *volume = (*volume).min(200);
            *volume != 100
        });
        self.sensitivity = self.sensitivity.clamp(1, 25);
    }
}

#[derive(Default)]
pub struct LiveSettings {
    input_gain: AtomicU32,
    output_gain: AtomicU32,
    participant_volumes: Mutex<HashMap<String, u32>>,
    gate: AtomicU32,
    push_to_talk: AtomicBool,
    talk_key_down: AtomicBool,
    pub mic_level: AtomicU32,
    pub speaker_level: AtomicU32,
    pub udp_packets: AtomicU64,
    pub decoded_frames: AtomicU64,
}

impl LiveSettings {
    pub fn apply(&self, settings: &Settings) {
        self.input_gain.store(settings.input_volume.min(200), Ordering::Relaxed);
        self.output_gain.store(settings.output_volume.min(200), Ordering::Relaxed);
        if let Ok(mut volumes) = self.participant_volumes.lock() {
            volumes.clone_from(&settings.participant_volumes);
        }
        let gate = match settings.noise_filter {
            NoiseFilter::None => 0,
            NoiseFilter::NoiseGate => settings.sensitivity.clamp(1, 25),
        };
        self.gate.store(gate, Ordering::Relaxed);
        self.push_to_talk.store(settings.input_mode == InputMode::PushToTalk, Ordering::Relaxed);
    }

    pub fn set_talk_key(&self, held: bool) {
        self.talk_key_down.store(held, Ordering::Relaxed);
    }

    pub fn push_to_talk(&self) -> bool {
        self.push_to_talk.load(Ordering::Relaxed)
    }

    pub fn capture_allowed(&self) -> bool {
        !self.push_to_talk() || self.talk_key_down.load(Ordering::Relaxed)
    }

    pub fn participant_gain(&self, user_id: &str) -> f32 {
        self.participant_volumes.lock().ok()
            .and_then(|volumes| volumes.get(user_id).copied())
            .unwrap_or(100).min(200) as f32 / 100.0
    }

    pub fn gate_threshold(&self) -> Option<f32> {
        let gate = self.gate.load(Ordering::Relaxed);
        (gate > 0).then_some(32768.0 * gate as f32 / 100.0)
    }

    fn input_gain(&self) -> f32 {
        self.input_gain.load(Ordering::Relaxed) as f32 / 100.0
    }

    fn output_gain(&self) -> f32 {
        self.output_gain.load(Ordering::Relaxed) as f32 / 100.0
    }
}

#[derive(Debug, Clone)]
pub struct DeviceList {
    pub input: Vec<Device>,
    pub output: Vec<Device>,
}

#[derive(Debug, Clone, Copy)]
pub enum Test {
    Microphone,
    Speaker,
}

#[cfg(windows)]
mod windows_devices;
#[cfg(windows)]
pub use windows_devices::{list_devices, run_devices, test_device};

#[cfg(not(windows))]
pub fn list_devices() -> DeviceList {
    DeviceList { input: vec![Device::System], output: vec![Device::System] }
}

#[cfg(not(windows))]
pub fn run_devices(
    _settings: Settings,
    _mixer: SharedMixer,
    _deafened: Arc<AtomicBool>,
    _live: Arc<LiveSettings>,
    _mic: tokio::sync::mpsc::Sender<Vec<i16>>,
    _updates: std::sync::mpsc::Receiver<Settings>,
    report: impl Fn(Option<String>) + Send + Sync + 'static,
) {
    report(Some("Voice devices are available on Windows builds.".into()));
}

#[cfg(not(windows))]
pub fn test_device(_settings: Settings, _test: Test) -> Result<String, String> {
    Err("Voice device tests are available on Windows builds.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_settings_apply_volume_and_gate() {
        let live = LiveSettings::default();
        let mut settings = Settings { input_volume: 250, output_volume: 40, ..Settings::default() };
        settings.normalize();
        live.apply(&settings);
        assert_eq!(live.input_gain(), 2.0);
        assert_eq!(live.output_gain(), 0.4);
        assert!(live.gate_threshold().is_some());
        settings.noise_filter = NoiseFilter::None;
        live.apply(&settings);
        assert!(live.gate_threshold().is_none());
    }

    #[test]
    fn participant_gain_changes_are_independent_of_master_volume() {
        let live = LiveSettings::default();
        let mut settings = Settings { output_volume: 40, ..Settings::default() };
        settings.participant_volumes.insert("1".into(), 0);
        settings.participant_volumes.insert("2".into(), 160);
        settings.normalize();
        live.apply(&settings);
        assert_eq!(live.participant_gain("1"), 0.0);
        assert_eq!(live.participant_gain("2"), 1.6);
        assert_eq!(live.participant_gain("3"), 1.0);
        assert_eq!(live.output_gain(), 0.4);
    }

    #[test]
    fn push_to_talk_starts_closed_and_only_opens_while_held() {
        let live = LiveSettings::default();
        let settings = Settings { input_mode: InputMode::PushToTalk, ..Settings::default() };
        live.apply(&settings);
        assert!(!live.capture_allowed());
        live.set_talk_key(true);
        assert!(live.capture_allowed());
        live.set_talk_key(false);
        assert!(!live.capture_allowed());
        live.apply(&Settings::default());
        assert!(live.capture_allowed());
    }

    #[test]
    fn resampler_keeps_duration_and_dc() {
        let mut r = Resampler::new(44_100, 48_000);
        let input = vec![0.5f32; 4410];
        r.push(&input);
        let mut out = Vec::new();
        r.drain(&mut out);
        assert!((out.len() as i32 - 4800).abs() <= 2, "got {}", out.len());
        assert!(out.iter().skip(2).all(|s| (s - 0.5).abs() < 1e-3));
    }

    #[test]
    fn resampler_downsamples() {
        let mut r = Resampler::new(48_000, 16_000);
        r.push(&vec![0.25f32; 4800]);
        let mut out = Vec::new();
        r.drain(&mut out);
        assert!((out.len() as i32 - 1600).abs() <= 2);
    }

    #[test]
    fn resampler_works_in_chunks() {
        let mut r = Resampler::new(48_000, 44_100);
        let mut total = 0;
        for _ in 0..100 {
            r.push(&vec![0.1f32; 480]);
            let mut out = Vec::new();
            r.drain(&mut out);
            total += out.len();
        }
        assert!((total as i32 - 44_100).abs() <= 3, "got {total}");
    }

    #[test]
    fn mixer_sums_and_drops_old() {
        let mut m = Mixer::default();
        m.push(1, &[16384; 10]);
        m.push(2, &[16384; 10]);
        let out = m.pull(10, 1.0);
        assert!(out.iter().all(|&s| s == 1.0));
        m.push(3, &vec![1; RATE as usize]);
        assert!(m.queues[&3].len() <= MAX_QUEUE);
    }

    #[test]
    fn vad_has_hangover() {
        let mut v = Vad::new(500.0);
        let loud = vec![3000i16; FRAME];
        let quiet = vec![10i16; FRAME];
        assert!(!v.update(&quiet));
        assert!(v.update(&loud));
        for _ in 0..12 {
            assert!(v.update(&quiet));
        }
        assert!(!v.update(&quiet));
    }
}
