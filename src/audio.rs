#![cfg_attr(not(windows), allow(dead_code))]
//! Audio plumbing for voice: sample-rate conversion, mixing of remote speakers,
//! a simple voice-activity detector, and (on Windows) the real microphone /
//! speaker streams via cpal.
//!
//! Everything except the cpal device code is plain Rust and unit tested.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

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

// ---------------------------------------------------------------------------
// Devices
// ---------------------------------------------------------------------------

/// Running audio streams; dropping this stops them.
pub struct Devices {
    #[allow(dead_code)]
    keep: Vec<Box<dyn std::any::Any>>,
}

/// Microphone frames arrive on the returned channel as 960 mono i16 samples.
#[cfg(windows)]
pub fn start(
    mixer: SharedMixer,
    deafened: Arc<std::sync::atomic::AtomicBool>,
) -> Result<(Devices, tokio::sync::mpsc::UnboundedReceiver<Vec<i16>>), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::atomic::Ordering;

    let host = cpal::default_host();
    let mut keep: Vec<Box<dyn std::any::Any>> = Vec::new();

    // ---- microphone ----
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Vec<i16>>();
    let input = host.default_input_device().ok_or("no microphone found")?;
    let cfg = input.default_input_config().map_err(|e| format!("microphone: {e}"))?;
    let in_rate = cfg.sample_rate().0;
    let in_ch = cfg.channels() as usize;
    let mut rs = Resampler::new(in_rate, RATE);
    let mut pending: Vec<i16> = Vec::new();
    let mut handle = move |mono: Vec<f32>| {
        rs.push(&mono);
        let mut out = Vec::new();
        rs.drain(&mut out);
        pending.extend(out.into_iter().map(f32_to_i16));
        while pending.len() >= FRAME {
            let frame: Vec<i16> = pending.drain(..FRAME).collect();
            let _ = tx.send(frame);
        }
    };
    let err_fn = |e| eprintln!("mic stream error: {e}");
    let stream = match cfg.sample_format() {
        cpal::SampleFormat::F32 => input.build_input_stream(
            &cfg.clone().into(),
            move |data: &[f32], _| {
                handle(data.chunks(in_ch).map(|c| c.iter().sum::<f32>() / in_ch as f32).collect())
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => input.build_input_stream(
            &cfg.clone().into(),
            move |data: &[i16], _| {
                handle(
                    data.chunks(in_ch)
                        .map(|c| c.iter().map(|&s| s as f32 / 32768.0).sum::<f32>() / in_ch as f32)
                        .collect(),
                )
            },
            err_fn,
            None,
        ),
        other => return Err(format!("unsupported microphone format {other:?}")),
    }
    .map_err(|e| format!("microphone: {e}"))?;
    stream.play().map_err(|e| format!("microphone: {e}"))?;
    keep.push(Box::new(stream));

    // ---- speakers ----
    let output = host.default_output_device().ok_or("no speakers found")?;
    let ocfg = output.default_output_config().map_err(|e| format!("speakers: {e}"))?;
    let out_rate = ocfg.sample_rate().0;
    let out_ch = ocfg.channels() as usize;
    let mut ors = Resampler::new(RATE, out_rate);
    let mut ready: VecDeque<f32> = VecDeque::new();
    let mut fill = move |frames: usize| -> Vec<f32> {
        while ready.len() < frames {
            let chunk = if deafened.load(Ordering::Relaxed) {
                let _ = mixer.lock().map(|mut m| m.pull(480, 0.0));
                vec![0.0; 480]
            } else {
                mixer.lock().map(|mut m| m.pull(480, 1.0)).unwrap_or_else(|_| vec![0.0; 480])
            };
            ors.push(&chunk);
            let mut out = Vec::new();
            ors.drain(&mut out);
            ready.extend(out);
        }
        ready.drain(..frames).collect()
    };
    let stream = match ocfg.sample_format() {
        cpal::SampleFormat::F32 => output.build_output_stream(
            &ocfg.clone().into(),
            move |data: &mut [f32], _| {
                let mono = fill(data.len() / out_ch);
                for (i, f) in data.chunks_mut(out_ch).enumerate() {
                    f.iter_mut().for_each(|s| *s = mono[i]);
                }
            },
            |e| eprintln!("speaker stream error: {e}"),
            None,
        ),
        cpal::SampleFormat::I16 => output.build_output_stream(
            &ocfg.clone().into(),
            move |data: &mut [i16], _| {
                let mono = fill(data.len() / out_ch);
                for (i, f) in data.chunks_mut(out_ch).enumerate() {
                    f.iter_mut().for_each(|s| *s = f32_to_i16(mono[i]));
                }
            },
            |e| eprintln!("speaker stream error: {e}"),
            None,
        ),
        other => return Err(format!("unsupported speaker format {other:?}")),
    }
    .map_err(|e| format!("speakers: {e}"))?;
    stream.play().map_err(|e| format!("speakers: {e}"))?;
    keep.push(Box::new(stream));

    Ok((Devices { keep }, rx))
}

/// Non-Windows builds have no audio devices (used for tests and the Linux dev build).
#[cfg(not(windows))]
pub fn start(
    _mixer: SharedMixer,
    _deafened: Arc<std::sync::atomic::AtomicBool>,
) -> Result<(Devices, tokio::sync::mpsc::UnboundedReceiver<Vec<i16>>), String> {
    let (_tx, rx) = tokio::sync::mpsc::unbounded_channel();
    Ok((Devices { keep: Vec::new() }, rx))
}

#[cfg(test)]
mod tests {
    use super::*;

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
