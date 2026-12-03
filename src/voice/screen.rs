use super::*;

const PAYLOAD_LIMIT: usize = 1120;
pub const FPS: u32 = 10;
pub const BITRATE: u32 = 900_000;
pub const H264_PT: u8 = 103;
pub const H264_RTX_PT: u8 = 104;

pub struct ScreenFrame {
    pub timestamp: u32,
    pub annex_b: Vec<u8>,
    pub keyframe: bool,
}

pub(super) struct ScreenVideo {
    pub dave_group: u64,
    pub frames: Receiver<Result<ScreenFrame, String>>,
}

pub fn start(
    params: VoiceParams, dave_group: u64,
) -> (tokio::task::AbortHandle, futures::channel::mpsc::UnboundedReceiver<VoiceEvent>) {
    let (ev, events) = futures::channel::mpsc::unbounded();
    let (tx, frames) = tokio::sync::mpsc::channel(1);
    let task = tokio::spawn(async move {
        let capture = tokio::task::spawn_blocking(move || {
            if let Err(error) = encode_screen(&tx) {
                let _ = tx.blocking_send(Err(error));
            }
        });
        let (_mic, microphone) = tokio::sync::mpsc::channel(1);
        let result = run_transport(params, ev.clone(), Default::default(), microphone,
            VoiceControl::new(), Some(ScreenVideo { dave_group, frames })).await;
        capture.abort();
        let _ = ev.unbounded_send(match result {
            Ok(()) => VoiceEvent::Terminated,
            Err(error) => VoiceEvent::Failed(error.to_string()),
        });
    });
    (task.abort_handle(), events)
}

fn encode_screen(tx: &tokio::sync::mpsc::Sender<Result<ScreenFrame, String>>) -> Result<(), String> {
    use openh264::encoder::{BitRate, Encoder, EncoderConfig, FrameRate, FrameType, Profile, RateControlMode, UsageType};
    use openh264::formats::{RgbaSliceU8, YUVBuffer};
    use openh264::{OpenH264API, Timestamp};

    let config = EncoderConfig::new()
        .profile(Profile::Baseline)
        .usage_type(UsageType::ScreenContentRealTime)
        .rate_control_mode(RateControlMode::Bitrate)
        .bitrate(BitRate::from_bps(BITRATE))
        .max_frame_rate(FrameRate::from_hz(FPS as f32));
    let mut encoder = Encoder::with_api_config(OpenH264API::from_source(), config)
        .map_err(|error| format!("Couldn't start screen encoder: {error}"))?;
    let started = std::time::Instant::now();
    let interval = Duration::from_millis(u64::from(1000 / FPS));
    let mut last_keyframe = None;
    while !tx.is_closed() {
        let tick = std::time::Instant::now();
        let frame = crate::screen_capture::capture()?;
        if last_keyframe.is_none_or(|last| tick.duration_since(last) >= Duration::from_secs(1)) {
            encoder.force_intra_frame();
        }
        let yuv = YUVBuffer::from_rgb_source(RgbaSliceU8::new(
            &frame.rgba, (frame.width as usize, frame.height as usize),
        ));
        let ms = started.elapsed().as_millis() as u64;
        let encoded = encoder.encode_at(&yuv, Timestamp::from_millis(ms))
            .map_err(|error| format!("Couldn't encode the screen: {error}"))?;
        let keyframe = encoded.frame_type() == FrameType::IDR;
        if keyframe {
            last_keyframe = Some(tick);
        }
        let annex_b = encoded.to_vec();
        if !annex_b.is_empty() && tx.blocking_send(Ok(ScreenFrame {
            timestamp: (ms as u32).wrapping_mul(90), annex_b, keyframe,
        })).is_err() {
            break;
        }
        std::thread::sleep(interval.saturating_sub(tick.elapsed()));
    }
    Ok(())
}

pub(super) fn sender_report(ssrc: u32, timestamp: u32, packets: u32, octets: u32, now: Duration) -> [u8; 28] {
    const NTP_EPOCH_OFFSET: u64 = 2_208_988_800;
    let seconds = now.as_secs().wrapping_add(NTP_EPOCH_OFFSET) as u32;
    let fraction = ((u64::from(now.subsec_nanos()) << 32) / 1_000_000_000) as u32;
    let mut packet = [0; 28];
    packet[..4].copy_from_slice(&[0x80, 200, 0, 6]);
    for (bytes, value) in packet[4..].chunks_exact_mut(4)
        .zip([ssrc, seconds, fraction, timestamp, packets, octets])
    {
        bytes.copy_from_slice(&value.to_be_bytes());
    }
    packet
}

pub(super) fn rtp_extensions(now: Duration) -> [u8; 16] {
    let abs_send_time = ((now.as_secs() & 63) << 18)
        | ((u64::from(now.subsec_nanos()) << 18) / 1_000_000_000);
    let [_, hi, mid, low] = (abs_send_time as u32).to_be_bytes();
    [0x32, hi, mid, low, 0x62, 0, 0, 0, 0x70, 1, 0xb2, b'1', b'0', b'0', 0, 0]
}

/// RFC 6184 single NAL and FU-A payloads. The RTP marker belongs to the last
/// packet of the access unit, including when that packet is a fragment.
pub(super) fn packetize(annex_b: &[u8]) -> Vec<Vec<u8>> {
    let mut starts = Vec::new();
    let mut offset = 0;
    while offset + 3 <= annex_b.len() {
        let rest = &annex_b[offset..];
        let prefix = if rest.starts_with(&[0, 0, 0, 1]) { 4 }
            else if rest.starts_with(&[0, 0, 1]) { 3 } else { 0 };
        if prefix == 0 {
            offset += 1;
        } else {
            starts.push((offset, offset + prefix));
            offset += prefix;
        }
    }
    let mut packets = Vec::new();
    for (idx, &(_, start)) in starts.iter().enumerate() {
        let end = starts.get(idx + 1).map_or(annex_b.len(), |p| p.0);
        let nal = &annex_b[start..end];
        if nal.is_empty() {
            continue;
        }
        if nal.len() <= PAYLOAD_LIMIT {
            packets.push(nal.to_vec());
            continue;
        }
        let chunks = nal[1..].chunks(PAYLOAD_LIMIT - 2);
        let count = chunks.len();
        for (index, chunk) in chunks.enumerate() {
            let mut fragment = Vec::with_capacity(chunk.len() + 2);
            let flags = if index == 0 { 0x80 } else if index + 1 == count { 0x40 } else { 0 };
            fragment.extend([(nal[0] & 0xE0) | 28, flags | (nal[0] & 0x1F)]);
            fragment.extend(chunk);
            packets.push(fragment);
        }
    }
    packets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing_packets_include_video_clock_and_network_time() {
        let now = Duration::from_millis(2500);
        let sr = sender_report(42, 90_000, 4, 500, now);
        assert_eq!(&sr[..8], &[0x80, 200, 0, 6, 0, 0, 0, 42]);
        assert_eq!(u32::from_be_bytes(sr[8..12].try_into().unwrap()), 2_208_988_802);
        assert_eq!(u32::from_be_bytes(sr[12..16].try_into().unwrap()), 0x8000_0000);
        assert_eq!(u32::from_be_bytes(sr[16..20].try_into().unwrap()), 90_000);
        assert_eq!(&rtp_extensions(now)[..4], &[0x32, 10, 0, 0]);
        let packet = seal_packet(&[7; 32], &sr[..8], 19, &sr[8..]).unwrap();
        assert_eq!(&packet[..8], &sr[..8]);
        assert_eq!(packet.len(), 28 + 16 + 4);
    }

    #[test]
    fn splits_annex_b_and_fragments_a_large_idr() {
        let mut frame = vec![0, 0, 0, 1, 0x67, 22, 0, 0, 1, 0x65];
        frame.resize(10 + PAYLOAD_LIMIT, 42);
        let packets = packetize(&frame);
        assert_eq!(packets[0], [0x67, 22]);
        assert_eq!(packets[1].len(), PAYLOAD_LIMIT);
        assert_eq!(packets[1][..2], [0x7c, 0x85]);
        assert_eq!(packets[2], [0x7c, 0x45, 42, 42]);
    }
}
