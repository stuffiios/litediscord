use super::*;
use cpal::{
    FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{sync::mpsc, time::{Duration, Instant}};
use tokio::sync::mpsc::Sender;

type Report = Arc<dyn Fn(Option<String>) + Send + Sync>;

pub fn list_devices() -> DeviceList {
    let host = cpal::default_host();
    DeviceList {
        input: device_names(host.input_devices()),
        output: device_names(host.output_devices()),
    }
}

fn device_names(devices: Result<impl Iterator<Item = cpal::Device>, cpal::DevicesError>) -> Vec<Device> {
    let mut names: Vec<_> = devices.into_iter().flatten().filter_map(|device| device.name().ok()).collect();
    names.sort();
    names.dedup();
    std::iter::once(Device::System).chain(names.into_iter().map(Device::Named)).collect()
}

fn selected_device(choice: &Device, input: bool) -> Result<cpal::Device, String> {
    let host = cpal::default_host();
    let kind = if input { "microphone" } else { "speaker" };
    let selected = match choice {
        Device::System if input => host.default_input_device(),
        Device::System => host.default_output_device(),
        Device::Named(name) => {
            if input {
                host.input_devices().map_err(|error| error.to_string())?
                    .find(|device| device.name().ok().as_deref() == Some(name.as_str()))
            } else {
                host.output_devices().map_err(|error| error.to_string())?
                    .find(|device| device.name().ok().as_deref() == Some(name.as_str()))
            }
        }
    };
    selected.ok_or_else(|| format!("Selected {kind} is unavailable: {choice}"))
}

fn input_stream(
    choice: &Device, sender: Sender<Vec<i16>>, live: Arc<LiveSettings>, report: Report,
) -> Result<Stream, String> {
    let device = selected_device(choice, true)?;
    let cfg = device.default_input_config().map_err(|error| format!("Microphone: {error}"))?;
    let format = cfg.sample_format();
    let config: StreamConfig = cfg.into();
    let stream = match format {
        SampleFormat::F32 => build_input::<f32>(&device, &config, sender, live, report),
        SampleFormat::F64 => build_input::<f64>(&device, &config, sender, live, report),
        SampleFormat::I16 => build_input::<i16>(&device, &config, sender, live, report),
        SampleFormat::I32 => build_input::<i32>(&device, &config, sender, live, report),
        SampleFormat::U16 => build_input::<u16>(&device, &config, sender, live, report),
        SampleFormat::U32 => build_input::<u32>(&device, &config, sender, live, report),
        other => return Err(format!("Unsupported microphone format: {other:?}")),
    }.map_err(|error| format!("Microphone: {error}"))?;
    stream.play().map_err(|error| format!("Microphone: {error}"))?;
    Ok(stream)
}

fn build_input<T>(
    device: &cpal::Device, config: &StreamConfig, sender: Sender<Vec<i16>>,
    live: Arc<LiveSettings>, report: Report,
) -> Result<Stream, cpal::BuildStreamError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    let mut resampler = Resampler::new(config.sample_rate.0, RATE);
    let mut pending = VecDeque::new();
    let mut mono = Vec::new();
    let mut converted = Vec::new();
    device.build_input_stream(
        config,
        move |data: &[T], _| {
            mono.clear();
            mono.extend(data.chunks_exact(channels).map(|frame| {
                frame.iter().map(|&sample| f32::from_sample(sample)).sum::<f32>() / channels as f32
            }));
            resampler.push(&mono);
            converted.clear();
            resampler.drain(&mut converted);
            let gain = live.input_gain();
            if !converted.is_empty() {
                let total = converted.iter().map(|sample| (sample * gain).clamp(-1.0, 1.0).powi(2)).sum::<f32>();
                let level = (total / converted.len() as f32).sqrt();
                live.mic_level.store((level * 100.0).round() as u32, Ordering::Relaxed);
            }
            let allowed = live.capture_allowed();
            pending.extend(converted.iter().map(|sample| {
                if allowed { f32_to_i16(*sample * gain) } else { 0 }
            }));
            while pending.len() >= FRAME {
                let frame: Vec<_> = pending.drain(..FRAME).collect();
                let _ = sender.try_send(frame);
            }
        },
        move |error| report(Some(format!("Microphone stream: {error}"))),
        None,
    )
}

fn output_stream(
    choice: &Device, mixer: SharedMixer, deafened: Arc<AtomicBool>, live: Arc<LiveSettings>,
    report: Report,
) -> Result<Stream, String> {
    let device = selected_device(choice, false)?;
    let cfg = device.default_output_config().map_err(|error| format!("Speakers: {error}"))?;
    let format = cfg.sample_format();
    let config: StreamConfig = cfg.into();
    let stream = match format {
        SampleFormat::F32 => build_output::<f32>(&device, &config, mixer, deafened, live, report),
        SampleFormat::F64 => build_output::<f64>(&device, &config, mixer, deafened, live, report),
        SampleFormat::I16 => build_output::<i16>(&device, &config, mixer, deafened, live, report),
        SampleFormat::I32 => build_output::<i32>(&device, &config, mixer, deafened, live, report),
        SampleFormat::U16 => build_output::<u16>(&device, &config, mixer, deafened, live, report),
        SampleFormat::U32 => build_output::<u32>(&device, &config, mixer, deafened, live, report),
        other => return Err(format!("Unsupported speaker format: {other:?}")),
    }.map_err(|error| format!("Speakers: {error}"))?;
    stream.play().map_err(|error| format!("Speakers: {error}"))?;
    Ok(stream)
}

fn build_output<T>(
    device: &cpal::Device, config: &StreamConfig, mixer: SharedMixer,
    deafened: Arc<AtomicBool>, live: Arc<LiveSettings>, report: Report,
) -> Result<Stream, cpal::BuildStreamError>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = usize::from(config.channels).max(1);
    let mut resampler = Resampler::new(RATE, config.sample_rate.0);
    let mut ready = VecDeque::new();
    let mut converted = Vec::new();
    device.build_output_stream(
        config,
        move |data: &mut [T], _| {
            let is_deafened = deafened.load(Ordering::Relaxed);
            let frames = data.len().div_ceil(channels);
            while ready.len() < frames {
                let chunk = mixer.lock().map(|mut mixer| mixer.pull(RATE as usize / 100, 1.0))
                    .unwrap_or_else(|_| vec![0.0; RATE as usize / 100]);
                resampler.push(&chunk);
                converted.clear();
                resampler.drain(&mut converted);
                ready.extend(converted.iter().copied());
            }
            let gain = if is_deafened { 0.0 } else { live.output_gain() };
            let mut peak: f32 = 0.0;
            for frame in data.chunks_mut(channels) {
                let sample = (ready.pop_front().unwrap_or(0.0) * gain).clamp(-1.0, 1.0);
                peak = peak.max(sample.abs());
                frame.fill(T::from_sample(sample));
            }
            live.speaker_level.store((peak * 100.0).round() as u32, Ordering::Relaxed);
        },
        move |error| report(Some(format!("Speaker stream: {error}"))),
        None,
    )
}

pub fn run_devices(
    mut settings: Settings, mixer: SharedMixer, deafened: Arc<AtomicBool>, live: Arc<LiveSettings>,
    mic: Sender<Vec<i16>>, updates: mpsc::Receiver<Settings>,
    report: impl Fn(Option<String>) + Send + Sync + 'static,
) {
    let report: Report = Arc::new(report);
    loop {
        live.mic_level.store(0, Ordering::Relaxed);
        live.speaker_level.store(0, Ordering::Relaxed);
        // Each stream starts independently so a missing microphone cannot disable playback.
        let output = output_stream(&settings.output, mixer.clone(), deafened.clone(), live.clone(), report.clone());
        let input = input_stream(&settings.input, mic.clone(), live.clone(), report.clone());
        let errors: Vec<_> = [output.as_ref().err(), input.as_ref().err()]
            .into_iter().flatten().map(String::as_str).collect();
        report((!errors.is_empty()).then(|| errors.join(" · ")));

        let next = updates.recv();
        drop((input, output));
        match next {
            Ok(next) => settings = next,
            Err(_) => break,
        }
    }
}

pub fn test_device(mut settings: Settings, test: Test) -> Result<String, String> {
    let live = Arc::new(LiveSettings::default());
    settings.input_mode = InputMode::VoiceActivation;
    live.apply(&settings);
    let report: Report = Arc::new(|_| {});
    match test {
        Test::Microphone => {
            let (sender, mut receiver) = tokio::sync::mpsc::channel(12);
            let _stream = input_stream(&settings.input, sender, live, report)?;
            let until = Instant::now() + Duration::from_millis(1250);
            let mut peak: f32 = 0.0;
            let mut received = false;
            while Instant::now() < until {
                while let Ok(samples) = receiver.try_recv() {
                    received = true;
                    peak = peak.max(rms(&samples));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            if !received {
                return Err("No audio samples arrived from the microphone.".into());
            }
            Ok(format!("Microphone test peak: {:.0}%", peak * (100.0 / 32768.0)))
        }
        Test::Speaker => {
            let mixer: SharedMixer = Default::default();
            let _stream = output_stream(&settings.output, mixer.clone(), Arc::new(AtomicBool::new(false)), live.clone(), report)?;
            let samples: Vec<_> = (0..RATE / 6).map(|i| {
                let angle = i as f32 * std::f32::consts::TAU * 440.0 / RATE as f32;
                let envelope = (i.min(RATE / 6 - i) as f32 / 480.0).min(1.0);
                f32_to_i16(angle.sin() * envelope * 0.12)
            }).collect();
            mixer.lock().map_err(|_| "Speaker test mixer unavailable")?.push(0, &samples);
            std::thread::sleep(Duration::from_millis(320));
            Ok("Speaker test finished.".into())
        }
    }
}
