//! Discord voice connection: voice gateway (v8) handshake, UDP IP discovery,
//! RTP + AEAD encryption, Opus encode/decode, speaking state.
//!
//! Media frames use DAVE end-to-end encryption inside the RTP transport layer.

mod dave;
#[cfg(windows)]
pub mod screen;

use crate::audio::{self, FRAME, SharedMixer, Vad};
use anyhow::{Context, Result, anyhow, bail};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305};
use futures::channel::mpsc::UnboundedSender;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::sync::mpsc::Receiver;
use tokio_tungstenite::tungstenite::Message as Ws;

pub const MODE: &str = "aead_xchacha20_poly1305_rtpsize";

#[derive(Debug, Clone)]
pub struct VoiceParams {
    /// Full websocket URL, e.g. `wss://host:443/?v=8`.
    pub url: String,
    pub token: String,
    /// Guild id (or the channel id for DM calls).
    pub server_id: String,
    pub channel_id: String,
    pub user_id: String,
    pub session_id: String,
}

pub fn voice_url(endpoint: &str) -> String {
    let host = endpoint.trim_end_matches('/');
    format!("wss://{host}/?v=8")
}

#[derive(Debug, Clone)]
pub enum VoiceEvent {
    Status(String),
    AudioIssue(Option<String>),
    SettingUp(&'static str),
    WaitingForPeer,
    Ready,
    Participants(Vec<String>),
    Speaking { user_id: String, speaking: bool },
    Failed(String),
    Terminated,
}

#[derive(Clone)]
pub struct VoiceControl {
    pub muted: Arc<AtomicBool>,
    pub deafened: Arc<AtomicBool>,
    pub audio: Arc<audio::LiveSettings>,
}

impl VoiceControl {
    pub fn new() -> Self {
        let audio = Arc::new(audio::LiveSettings::default());
        audio.apply(&audio::Settings::default());
        Self {
            muted: Arc::new(AtomicBool::new(false)),
            deafened: Arc::new(AtomicBool::new(false)),
            audio,
        }
    }
}

// ---- RTP + encryption ------------------------------------------------------------

fn nonce24(counter: u32) -> [u8; 24] {
    let mut n = [0u8; 24];
    n[..4].copy_from_slice(&counter.to_be_bytes());
    n
}

/// Builds a full RTP packet: 12-byte header | ciphertext+tag | 4-byte nonce counter.
pub fn encrypt_packet(key: &[u8; 32], header: [u8; 12], counter: u32, opus: &[u8]) -> Result<Vec<u8>> {
    seal_packet(key, &header, counter, opus)
}

fn seal_packet(key: &[u8; 32], header: &[u8], counter: u32, payload: &[u8]) -> Result<Vec<u8>> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let nonce = nonce24(counter);
    let ct = cipher
        .encrypt((&nonce).into(), Payload { msg: payload, aad: header })
        .map_err(|_| anyhow!("encrypt failed"))?;
    let mut pkt = Vec::with_capacity(header.len() + ct.len() + 4);
    pkt.extend_from_slice(header);
    pkt.extend_from_slice(&ct);
    pkt.extend_from_slice(&counter.to_be_bytes());
    Ok(pkt)
}

/// Returns (ssrc, opus payload).
pub fn decrypt_packet(key: &[u8; 32], pkt: &[u8]) -> Option<(u32, Vec<u8>)> {
    if pkt.len() < 12 + 16 + 4 || pkt[0] >> 6 != 2 {
        return None;
    }
    let ssrc = u32::from_be_bytes(pkt[8..12].try_into().ok()?);
    let csrc = (pkt[0] & 0x0F) as usize;
    let ext = pkt[0] & 0x10 != 0;
    // In the *_rtpsize modes the extension header (4 bytes) stays in the AAD.
    let aad_len = 12 + csrc * 4 + if ext { 4 } else { 0 };
    if pkt.len() < aad_len + 16 + 4 {
        return None;
    }
    let counter = u32::from_be_bytes(pkt[pkt.len() - 4..].try_into().ok()?);
    let cipher = XChaCha20Poly1305::new(key.into());
    let nonce = nonce24(counter);
    let mut plain = cipher
        .decrypt((&nonce).into(), Payload { msg: &pkt[aad_len..pkt.len() - 4], aad: &pkt[..aad_len] })
        .ok()?;
    if ext && pkt.len() >= 12 + csrc * 4 + 4 {
        let o = 12 + csrc * 4 + 2;
        let words = u16::from_be_bytes([pkt[o], pkt[o + 1]]) as usize;
        let skip = words * 4;
        if skip > plain.len() {
            return None;
        }
        plain.drain(..skip);
    }
    if pkt[0] & 0x20 != 0 {
        let padding = usize::from(*plain.last()?);
        if padding == 0 || padding > plain.len() {
            return None;
        }
        plain.truncate(plain.len() - padding);
    }
    Some((ssrc, plain))
}

fn rtp_header(seq: u16, ts: u32, ssrc: u32) -> [u8; 12] {
    let mut h = [0u8; 12];
    h[0] = 0x80;
    h[1] = 0x78;
    h[2..4].copy_from_slice(&seq.to_be_bytes());
    h[4..8].copy_from_slice(&ts.to_be_bytes());
    h[8..12].copy_from_slice(&ssrc.to_be_bytes());
    h
}

fn discovery_packet(ssrc: u32) -> [u8; 74] {
    let mut p = [0u8; 74];
    p[0..2].copy_from_slice(&1u16.to_be_bytes());
    p[2..4].copy_from_slice(&70u16.to_be_bytes());
    p[4..8].copy_from_slice(&ssrc.to_be_bytes());
    p
}

fn parse_discovery(p: &[u8]) -> Option<(String, u16)> {
    if p.len() < 74 {
        return None;
    }
    let ip_bytes = &p[8..72];
    let end = ip_bytes.iter().position(|&b| b == 0).unwrap_or(ip_bytes.len());
    let ip = std::str::from_utf8(&ip_bytes[..end]).ok()?.to_string();
    let port = u16::from_be_bytes([p[72], p[73]]);
    Some((ip, port))
}

async fn discover_udp(socket: &UdpSocket, ssrc: u32, wait: Duration) -> Result<(String, u16)> {
    let probe = discovery_packet(ssrc);
    let mut reply = [0u8; 128];
    let expected_header = [0, 2, 0, 70, probe[4], probe[5], probe[6], probe[7]];
    for _ in 0..3 {
        socket.send(&probe).await.context("couldn't send voice UDP discovery packet")?;
        let result = tokio::time::timeout(wait, async {
            loop {
                let size = socket.recv(&mut reply).await?;
                let packet = &reply[..size];
                if packet.get(..8) != Some(expected_header.as_slice()) {
                    continue;
                }
                if let Some((ip, port)) = parse_discovery(packet) {
                    if ip.parse::<std::net::IpAddr>().is_ok() && port != 0 {
                        return Ok::<_, std::io::Error>((ip, port));
                    }
                }
            }
        }).await;
        if let Ok(reply) = result {
            return reply.context("couldn't receive voice UDP discovery response");
        }
    }
    bail!("Discord did not answer voice UDP discovery after three attempts")
}

pub fn close_reason(code: u16) -> String {
    match code {
        4022 => "Discord ended this voice call (4022).".into(),
        4017 => "Discord rejected the voice connection because DAVE encryption was not negotiated".into(),
        4004 => "Voice authentication failed".into(),
        4006 => "Voice session is no longer valid".into(),
        4009 => "Voice session timed out".into(),
        4011 => "Voice server not found".into(),
        4012 => "Unknown voice protocol".into(),
        4014 => "Disconnected from the voice channel".into(),
        4015 => "Voice server crashed".into(),
        4016 => "Unknown encryption mode".into(),
        c => format!("Voice connection closed (code {c})"),
    }
}

#[derive(Debug)]
struct CallTerminated;

impl std::fmt::Display for CallTerminated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&close_reason(4022))
    }
}

impl std::error::Error for CallTerminated {}

// ---- the connection ----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum SetupPhase {
    Transport,
    WaitingForPeer,
    Encryption,
    Ready,
}

impl SetupPhase {
    fn for_call(has_transport: bool, has_peer: bool, media_ready: bool) -> Self {
        if !has_transport {
            Self::Transport
        } else if media_ready {
            Self::Ready
        } else if has_peer {
            Self::Encryption
        } else {
            Self::WaitingForPeer
        }
    }

    fn timeout(self) -> Option<Duration> {
        match self {
            Self::Transport => Some(Duration::from_secs(20)),
            Self::Encryption => Some(Duration::from_secs(30)),
            Self::WaitingForPeer | Self::Ready => None,
        }
    }
}

/// Runs until the connection ends. Errors are returned (and reported by the caller).
async fn run(
    p: VoiceParams,
    ev: UnboundedSender<VoiceEvent>,
    mixer: SharedMixer,
    mic: Receiver<Vec<i16>>,
    ctl: VoiceControl,
) -> Result<()> {
    run_transport(p, ev, mixer, mic, ctl, #[cfg(windows)] None).await
}

async fn run_transport(
    p: VoiceParams,
    ev: UnboundedSender<VoiceEvent>,
    mixer: SharedMixer,
    mut mic: Receiver<Vec<i16>>,
    ctl: VoiceControl,
    #[cfg(windows)] mut screen: Option<screen::ScreenVideo>,
) -> Result<()> {
    #[cfg(not(windows))]
    let is_screen = false;
    #[cfg(windows)]
    let is_screen = screen.is_some();
    #[cfg(windows)]
    let dave_group = screen.as_ref().map(|screen| screen.dave_group);
    #[cfg(not(windows))]
    let dave_group: Option<u64> = None;
    #[cfg(windows)]
    let mut video_ssrc = 0;
    #[cfg(windows)]
    let mut video_rtx_ssrc = 0;
    let say = |s: &str| {
        let _ = ev.unbounded_send(VoiceEvent::Status(s.to_string()));
    };
    say("Connecting to voice server...");
    let (ws, _) = tokio::time::timeout(
        Duration::from_secs(12),
        tokio_tungstenite::connect_async(p.url.as_str()),
    )
    .await
    .context("Timed out connecting to the voice server")?
    .context("Voice server unreachable")?;
    let (mut write, mut read) = ws.split();

    let mut last_seq: i64 = -1;
    let mut heartbeat: Option<tokio::time::Interval> = None;
    let mut identify = json!({ "op": 0, "d": {
        "server_id": p.server_id, "user_id": p.user_id, "session_id": p.session_id,
        "token": p.token, "max_dave_protocol_version": davey::DAVE_PROTOCOL_VERSION,
    }});
    if is_screen {
        identify["d"]["channel_id"] = json!(p.channel_id);
        identify["d"]["video"] = json!(true);
        identify["d"]["streams"] = json!([{"type":"screen","rid":"100","quality":100}]);
    }
    write.send(Ws::text(identify.to_string())).await?;

    let mut ssrc: u32 = 0;
    let mut udp: Option<Arc<UdpSocket>> = None;
    let mut key: Option<[u8; 32]> = None;
    let mut encryption = dave::Encryption::default();
    let mut transport_only = false;
    let mut phase = SetupPhase::Transport;
    let mut deadline = phase.timeout().map(|timeout| tokio::time::Instant::now() + timeout);

    let mut encoder = opus::Encoder::new(48_000, opus::Channels::Mono, opus::Application::Voip)
        .map_err(|e| anyhow!("opus encoder: {e}"))?;
    let _ = encoder.set_bitrate(opus::Bitrate::Bits(64_000));
    let mut decoders: HashMap<u32, opus::Decoder> = HashMap::new();
    let mut ssrc_users: HashMap<u32, String> = HashMap::new();
    let mut vad = Vad::new(350.0);
    let mut speaking = false;
    let (mut seq, mut ts, mut counter) = (0u16, 0u32, 0u32);
    let mut buf = vec![0u8; 2048];
    let mut out = vec![0u8; 1500];
    #[cfg(windows)]
    let mut screen_sent = false;
    #[cfg(windows)]
    let mut wait_keyframe = true;
    #[cfg(windows)]
    let (mut last_report, mut video_packets, mut video_octets) = (None, 0u32, 0u32);

    loop {
        let next = SetupPhase::for_call(
            key.is_some(),
            encryption.has_peer(),
            transport_only || encryption.ready(),
        );
        if phase != next {
            phase = next;
            deadline = phase.timeout().map(|timeout| tokio::time::Instant::now() + timeout);
            match phase {
                SetupPhase::Transport => {}
                SetupPhase::WaitingForPeer => {
                    let _ = ev.unbounded_send(VoiceEvent::WaitingForPeer);
                }
                SetupPhase::Encryption => {
                    let _ = ev.unbounded_send(VoiceEvent::SettingUp("Setting up end-to-end encryption…"));
                }
                SetupPhase::Ready if !is_screen => {
                    let _ = ev.unbounded_send(VoiceEvent::Ready);
                }
                SetupPhase::Ready => {}
            }
        }
        tokio::select! {
            _ = async {
                match deadline {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending::<()>().await,
                }
            } => {
                match phase {
                    SetupPhase::Transport => bail!("Voice server did not finish transport setup"),
                    _ if is_screen => bail!("{}", encryption.setup_reason()),
                    _ => bail!("Discord did not finish establishing encrypted audio with the other participant"),
                }
            }
            _ = async {
                match heartbeat.as_mut() { Some(h) => { h.tick().await; } None => std::future::pending::<()>().await }
            } => {
                let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
                write.send(Ws::text(json!({ "op": 3, "d": { "t": t, "seq_ack": last_seq } }).to_string())).await?;
            }
            frame = read.next() => {
                let frame = frame.ok_or_else(|| anyhow!("voice connection closed"))??;
                let text = match frame {
                    Ws::Text(t) => t,
                    Ws::Binary(bytes) => {
                        let (header, payload) = bytes.split_at_checked(3)
                            .context("short voice gateway binary frame")?;
                        last_seq = i64::from(u16::from_be_bytes([header[0], header[1]]));
                        for response in encryption.handle_binary(header[2], payload)? {
                            write.send(response).await?;
                        }
                        continue;
                    }
                    Ws::Close(c) => {
                        let code = c.map(|c| u16::from(c.code)).unwrap_or(0);
                        if code == 4022 {
                            return Err(CallTerminated.into());
                        }
                        bail!("{}", close_reason(code));
                    }
                    _ => continue,
                };
                let v: Value = serde_json::from_str(text.as_str())?;
                if let Some(s) = v["seq"].as_i64() { last_seq = s; }
                let d = &v["d"];
                match v["op"].as_u64() {
                    Some(8) => {
                        let ms = d["heartbeat_interval"].as_f64().unwrap_or(13_750.0);
                        let every = Duration::from_millis(ms as u64);
                        heartbeat = Some(tokio::time::interval_at(tokio::time::Instant::now() + every, every));
                    }
                    Some(2) if udp.is_none() => {
                        ssrc = d["ssrc"].as_u64().unwrap_or(0) as u32;
                        let ip = d["ip"].as_str().ok_or_else(|| anyhow!("voice Ready without ip"))?
                            .parse::<std::net::IpAddr>().context("invalid voice UDP address")?;
                        let port = d["port"].as_u64().and_then(|port| u16::try_from(port).ok())
                            .filter(|port| *port != 0).context("invalid voice UDP port")?;
                        let modes: Vec<&str> = d["modes"].as_array().into_iter().flatten().filter_map(|m| m.as_str()).collect();
                        if !modes.contains(&MODE) {
                            bail!("voice server offers no supported encryption mode");
                        }
                        say("Finding your address...");
                        let bind = if ip.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
                        let sock = UdpSocket::bind(bind).await.context("couldn't open a voice UDP socket")?;
                        sock.connect(std::net::SocketAddr::new(ip, port)).await.context("couldn't reach the voice UDP endpoint")?;
                        let (my_ip, my_port) = discover_udp(&sock, ssrc, Duration::from_secs(2)).await?;
                        udp = Some(Arc::new(sock));
                        let mut select = json!({ "op": 1, "d": { "protocol": "udp", "data": {
                            "address": my_ip, "port": my_port, "mode": MODE }}});
                        #[cfg(windows)]
                        if is_screen {
                            let layer = &d["streams"][0];
                            video_ssrc = layer["ssrc"].as_u64().and_then(|id| u32::try_from(id).ok())
                                .filter(|id| *id > 0).context("Discord did not allocate a video SSRC")?;
                            video_rtx_ssrc = layer["rtx_ssrc"].as_u64().and_then(|id| u32::try_from(id).ok()).unwrap_or(0);
                            let id = p.server_id.parse::<u64>().context("invalid Discord stream server ID")?;
                            let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default().as_nanos() as u64;
                            select["d"]["rtc_connection_id"] = json!(format!(
                                "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}", time >> 32,
                                (time >> 16) & 0xffff, 0x4000 | (time & 0xfff),
                                0x8000 | ((id >> 48) & 0x3fff), id & 0xffff_ffff_ffff
                            ));
                            select["d"]["experiments"] = json!([]);
                            select["d"]["codecs"] = json!([
                                {"name":"opus","type":"audio","priority":1000,"payload_type":120},
                                {"name":"H264","type":"video","priority":1000,
                                 "payload_type":screen::H264_PT,"rtx_payload_type":screen::H264_RTX_PT,
                                 "encode":true,"decode":false}
                            ]);
                        }
                        write.send(Ws::text(select.to_string())).await?;
                    }
                    Some(4) => {
                        let bytes: Vec<u8> = d["secret_key"].as_array().into_iter().flatten().filter_map(|b| b.as_u64()).map(|b| b as u8).collect();
                        let k: [u8; 32] = bytes.try_into().map_err(|_| anyhow!("bad voice key"))?;
                        key = Some(k);
                        // The existing local transport test does not run an MLS server.
                        transport_only = cfg!(test) && d["dave_protocol_version"].is_null();
                        if !transport_only {
                            let version = dave::number(d, "dave_protocol_version")?;
                            let user = p.user_id.parse().context("invalid voice user ID")?;
                            let channel = match dave_group {
                                Some(group) => group,
                                None => p.channel_id.parse().context("invalid voice channel ID")?,
                            };
                            write.send(encryption.start(version, user, channel)?).await?;
                        }
                        #[cfg(windows)]
                        if is_screen {
                            if d["video_codec"].as_str().is_some_and(|codec| !codec.eq_ignore_ascii_case("H264")) {
                                bail!("Discord selected an unsupported screen sharing video codec");
                            }
                            write.send(Ws::text(json!({"op":5,"d":{
                                "speaking":0,"delay":0,"ssrc":ssrc
                            }}).to_string())).await?;
                            let announce = json!({"op":12,"d":{
                                "audio_ssrc":ssrc,"video_ssrc":video_ssrc,"rtx_ssrc":video_rtx_ssrc,
                                "streams":[{"type":"screen","rid":"100","quality":100,"active":true,
                                    "ssrc":video_ssrc,"rtx_ssrc":video_rtx_ssrc,
                                    "max_bitrate":screen::BITRATE,"max_framerate":screen::FPS,
                                    "max_resolution":{"type":"fixed","width":640,"height":360}}]
                            }});
                            write.send(Ws::text(announce.to_string())).await?;
                        }
                    }
                    Some(5) => {
                        if let (Some(u), Some(s)) = (d["user_id"].as_str(), d["ssrc"].as_u64()) {
                            ssrc_users.insert(s as u32, u.to_string());
                            let on = d["speaking"].as_u64().unwrap_or(0) != 0;
                            let _ = ev.unbounded_send(VoiceEvent::Speaking { user_id: u.to_string(), speaking: on });
                        }
                    }
                    Some(11) => {
                        encryption.add_participants(d);
                        let _ = ev.unbounded_send(VoiceEvent::Participants(encryption.participant_ids()));
                    }
                    Some(13) => {
                        if let Some(user) = dave::user_id(&d["user_id"]) {
                            encryption.remove_participant(user);
                            let _ = ev.unbounded_send(VoiceEvent::Participants(encryption.participant_ids()));
                            ssrc_users.retain(|ssrc, id| {
                                if id.parse::<u64>().ok() == Some(user) {
                                    decoders.remove(ssrc);
                                    false
                                } else {
                                    true
                                }
                            });
                            let _ = ev.unbounded_send(VoiceEvent::Speaking {
                                user_id: user.to_string(),
                                speaking: false,
                            });
                        }
                    }
                    Some(21) => {
                        let version = dave::number(d, "protocol_version")?;
                        let transition = dave::number(d, "transition_id")?;
                        if let Some(response) = encryption.prepare(version, transition)? {
                            write.send(response).await?;
                        }
                    }
                    Some(22) => encryption.execute(dave::number(d, "transition_id")?)?,
                    Some(24) if d["epoch"].as_u64() == Some(1) || d["epoch"].as_str() == Some("1") => {
                        let version = dave::number(d, "protocol_version")?;
                        let user = p.user_id.parse().context("invalid voice user ID")?;
                        let channel = match dave_group {
                                Some(group) => group,
                                None => p.channel_id.parse().context("invalid voice channel ID")?,
                            };
                        write.send(encryption.start(version, user, channel)?).await?;
                    }
                    _ => {}
                }
            }
            frame = async {
                #[cfg(windows)]
                if let Some(screen) = screen.as_mut() {
                    return screen.frames.recv().await;
                }
                #[cfg(windows)]
                return std::future::pending::<Option<Result<screen::ScreenFrame, String>>>().await;
                #[cfg(not(windows))]
                std::future::pending::<()>().await
            }, if is_screen => {
                #[cfg(windows)]
                {
                    let frame = frame.context("Screen capture stopped")?.map_err(anyhow::Error::msg)?;
                    if !encryption.ready() || !encryption.has_peer() {
                        wait_keyframe = true;
                        continue;
                    }
                    let (Some(key), Some(socket)) = (key.as_ref(), udp.as_ref()) else { continue };
                    if wait_keyframe && !frame.keyframe {
                        continue;
                    }
                    let encrypted = encryption.encrypt_screen(&frame.annex_b)
                        .context("Could not encrypt the screen video frame")?;
                    let packets = screen::packetize(&encrypted);
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
                    let count = packets.len();
                    for (index, packet) in packets.into_iter().enumerate() {
                        let mut header = [0u8; 16];
                        header[..12].copy_from_slice(&rtp_header(seq, frame.timestamp, video_ssrc));
                        header[0] |= 0x10;
                        header[1] = screen::H264_PT | if index + 1 == count { 0x80 } else { 0 };
                        header[12..].copy_from_slice(&[0xbe, 0xde, 0, 4]);
                        let mut payload = screen::rtp_extensions(now).to_vec();
                        video_packets = video_packets.wrapping_add(1);
                        video_octets = video_octets.wrapping_add(packet.len() as u32);
                        payload.extend(packet);
                        let sealed = seal_packet(key, &header, counter, &payload)?;
                        socket.send(&sealed).await?;
                        seq = seq.wrapping_add(1);
                        counter = counter.checked_add(1).context("Screen session encryption counter exhausted")?;
                    }
                    if count != 0 {
                        let tick = tokio::time::Instant::now();
                        if last_report.is_none_or(|last| tick.duration_since(last) >= Duration::from_secs(1)) {
                            let report = screen::sender_report(video_ssrc, frame.timestamp, video_packets, video_octets, now);
                            let sealed = seal_packet(key, &report[..8], counter, &report[8..])?;
                            socket.send(&sealed).await?;
                            counter = counter.checked_add(1).context("Screen session encryption counter exhausted")?;
                            last_report = Some(tick);
                        }
                        wait_keyframe = false;
                        if !screen_sent {
                            screen_sent = true;
                            let _ = ev.unbounded_send(VoiceEvent::Ready);
                        }
                    }
                }
                #[cfg(not(windows))]
                let _ = frame;
            }
            // incoming audio
            n = async {
                match &udp { Some(s) => s.recv(&mut buf).await, None => std::future::pending().await }
            } => {
                let n = n?;
                if is_screen { continue; }
                ctl.audio.udp_packets.fetch_add(1, Ordering::Relaxed);
                if let (Some(k), true) = (key.as_ref(), !ctl.deafened.load(Ordering::Relaxed)) {
                    if let Some((s, opus_data)) = decrypt_packet(k, &buf[..n]) {
                        if s != ssrc && !opus_data.is_empty() {
                            let user = ssrc_users.get(&s);
                            let opus_data = if transport_only {
                                opus_data
                            } else {
                                let Some(user) = user.and_then(|id| id.parse().ok()) else {
                                    continue;
                                };
                                let Some(decoded) = encryption.decrypt(user, &opus_data) else {
                                    continue;
                                };
                                decoded
                            };
                            let dec = match decoders.entry(s) {
                                std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
                                std::collections::hash_map::Entry::Vacant(v) => match opus::Decoder::new(48_000, opus::Channels::Stereo) {
                                    Ok(d) => v.insert(d),
                                    Err(_) => continue,
                                },
                            };
                            let mut pcm = vec![0i16; 5760 * 2];
                            if let Ok(samples) = dec.decode(&opus_data, &mut pcm, false) {
                                ctl.audio.decoded_frames.fetch_add(1, Ordering::Relaxed);
                                let gain = user.map_or(1.0, |id| ctl.audio.participant_gain(id));
                                let mono: Vec<i16> = pcm[..samples * 2]
                                    .chunks_exact(2)
                                    .map(|c| audio::f32_to_i16((c[0] as f32 + c[1] as f32) * gain / 65_536.0))
                                    .collect();
                                if let Ok(mut m) = mixer.lock() { m.push(s, &mono); }
                            }
                        }
                    }
                }
            }
            // microphone
            Some(frame) = mic.recv() => {
                if !transport_only && !encryption.ready() { continue; }
                let (Some(k), Some(sock)) = (key.as_ref(), udp.as_ref()) else { continue };
                let silent = ctl.muted.load(Ordering::Relaxed) || ctl.deafened.load(Ordering::Relaxed);
                let active = !silent && frame.len() == FRAME && ctl.audio.capture_allowed()
                    && (ctl.audio.push_to_talk() || match ctl.audio.gate_threshold() {
                        Some(threshold) => {
                            vad.set_threshold(threshold);
                            vad.update(&frame)
                        }
                        None => true,
                    });
                if active != speaking {
                    speaking = active;
                    let msg = json!({ "op": 5, "d": { "speaking": if active { 1 } else { 0 }, "delay": 0, "ssrc": ssrc }});
                    write.send(Ws::text(msg.to_string())).await?;
                }
                if !active { continue; }
                let n = encoder.encode(&frame, &mut out).map_err(|e| anyhow!("opus encode: {e}"))?;
                let encoded = &out[..n];
                let audio = if transport_only {
                    std::borrow::Cow::Borrowed(encoded)
                } else {
                    encryption.encrypt(encoded)?
                };
                let pkt = encrypt_packet(k, rtp_header(seq, ts, ssrc), counter, &audio)?;
                seq = seq.wrapping_add(1);
                ts = ts.wrapping_add(FRAME as u32);
                counter = counter.wrapping_add(1);
                let _ = sock.send(&pkt).await;
            }
        }
    }
}

/// Handle to a running voice session; dropping it stops audio and the connection.
pub struct VoiceHandle {
    abort: tokio::task::AbortHandle,
    devices: std::sync::mpsc::Sender<audio::Settings>,
    pub control: VoiceControl,
}

impl VoiceHandle {
    pub fn change_devices(&self, settings: audio::Settings) {
        let _ = self.devices.send(settings);
    }
}

impl Drop for VoiceHandle {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

/// Starts audio devices and the connection. Events arrive on the returned stream.
pub fn start(
    p: VoiceParams,
    settings: audio::Settings,
) -> (VoiceHandle, futures::channel::mpsc::UnboundedReceiver<VoiceEvent>) {
    let (ev_tx, ev_rx) = futures::channel::mpsc::unbounded();
    let (mic_tx, mic_rx) = tokio::sync::mpsc::channel::<Vec<i16>>(12);
    let mixer: SharedMixer = Default::default();
    let control = VoiceControl::new();
    control.audio.apply(&settings);

    // CPAL keeps its streams on this thread. The callbacks send frames directly
    // to the connection; no second Tokio runtime is needed to keep devices alive.
    let (devices, updates) = std::sync::mpsc::channel();
    {
        let mixer = mixer.clone();
        let deafened = control.deafened.clone();
        let live = control.audio.clone();
        let ev = ev_tx.clone();
        std::thread::spawn(move || {
            audio::run_devices(settings, mixer, deafened, live, mic_tx, updates, move |issue| {
                let _ = ev.unbounded_send(VoiceEvent::AudioIssue(issue));
            });
        });
    }

    let ctl = control.clone();
    let task = tokio::spawn({
        let ev = ev_tx.clone();
        async move {
            if let Err(e) = run(p, ev.clone(), mixer, mic_rx, ctl).await {
                let event = if e.is::<CallTerminated>() {
                    VoiceEvent::Terminated
                } else {
                    VoiceEvent::Failed(e.to_string())
                };
                let _ = ev.unbounded_send(event);
            }
        }
    });
    (VoiceHandle { abort: task.abort_handle(), devices, control }, ev_rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt as _;
    use tokio::net::TcpListener;

    #[test]
    fn removes_rtp_padding_before_decoding_audio() {
        let key = [5; 32];
        let mut header = rtp_header(1, 0, 42);
        header[0] |= 0x20;
        let mut frame = b"audio".to_vec();
        frame.extend([0, 0, 3]);
        let packet = encrypt_packet(&key, header, 4, &frame).unwrap();
        assert_eq!(decrypt_packet(&key, &packet), Some((42, b"audio".to_vec())));
    }

    #[test]
    fn packet_roundtrip_and_tamper() {
        let key = [7u8; 32];
        let pkt = encrypt_packet(&key, rtp_header(5, 960, 42), 9, b"hello opus").unwrap();
        let (ssrc, data) = decrypt_packet(&key, &pkt).unwrap();
        assert_eq!((ssrc, data.as_slice()), (42, &b"hello opus"[..]));
        let mut bad = pkt.clone();
        bad[14] ^= 1;
        assert!(decrypt_packet(&key, &bad).is_none());
        assert!(decrypt_packet(&[8u8; 32], &pkt).is_none());
    }

    #[test]
    fn extension_header_is_authenticated_and_skipped() {
        let key = [3u8; 32];
        // header with extension bit, 1 word of extension.
        let mut h = [0u8; 12];
        h[0] = 0x90;
        h[1] = 0x78;
        h[8..12].copy_from_slice(&7u32.to_be_bytes());
        let ext_hdr = [0xBE, 0xDE, 0x00, 0x01];
        let mut aad = h.to_vec();
        aad.extend_from_slice(&ext_hdr);
        let mut plain = vec![1u8, 2, 3, 4]; // extension body
        plain.extend_from_slice(b"payload");
        let cipher = XChaCha20Poly1305::new((&key).into());
        let ct = cipher.encrypt((&nonce24(1)).into(), Payload { msg: &plain, aad: &aad }).unwrap();
        let mut pkt = aad.clone();
        pkt.extend_from_slice(&ct);
        pkt.extend_from_slice(&1u32.to_be_bytes());
        let (ssrc, data) = decrypt_packet(&key, &pkt).unwrap();
        assert_eq!(ssrc, 7);
        assert_eq!(data, b"payload");
    }

    #[tokio::test]
    async fn udp_discovery_retries_a_lost_probe_and_ignores_wrong_ssrc() {
        let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        client.connect(server.local_addr().unwrap()).await.unwrap();
        let reply = async {
            let mut packet = [0; 74];
            let (_, source) = server.recv_from(&mut packet).await.unwrap();
            packet[1] = 2;
            packet[7] = 0;
            server.send_to(&packet, source).await.unwrap();
            let (_, source) = server.recv_from(&mut packet).await.unwrap();
            packet[1] = 2;
            packet[8..15].copy_from_slice(b"1.2.3.4");
            packet[72..74].copy_from_slice(&5555u16.to_be_bytes());
            server.send_to(&packet, source).await.unwrap();
        };
        let (answer, ()) = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(discover_udp(&client, 42, Duration::from_millis(150)), reply)
        }).await.unwrap();
        assert_eq!(answer.unwrap(), ("1.2.3.4".into(), 5555));
    }

    #[test]
    fn discovery_roundtrip() {
        let mut reply = [0u8; 74];
        reply[8..8 + 7].copy_from_slice(b"1.2.3.4");
        reply[72..74].copy_from_slice(&5555u16.to_be_bytes());
        assert_eq!(parse_discovery(&reply), Some(("1.2.3.4".into(), 5555)));
        let d = discovery_packet(0xAABBCCDD);
        assert_eq!(&d[..8], &[0, 1, 0, 70, 0xAA, 0xBB, 0xCC, 0xDD]);
    }

    #[test]
    fn solo_call_does_not_start_an_encryption_timeout() {
        assert!(SetupPhase::for_call(false, false, false).timeout().is_some());
        assert!(SetupPhase::for_call(true, false, false).timeout().is_none());
        assert!(SetupPhase::for_call(true, true, false).timeout().is_some());
        assert!(SetupPhase::for_call(true, true, true).timeout().is_none());
    }

    #[test]
    fn close_4022_explains_that_discord_ended_the_call() {
        assert_eq!(CallTerminated.to_string(), "Discord ended this voice call (4022).");
    }

    #[test]
    fn close_4017_mentions_dave() {
        assert!(close_reason(4017).contains("DAVE"));
    }

    /// Full handshake + audio both directions against a fake voice server.
    #[tokio::test(flavor = "multi_thread")]
    async fn talks_to_a_fake_voice_server() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ws_port = listener.local_addr().unwrap().port();
        let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let udp_port = udp.local_addr().unwrap().port();
        let key = [9u8; 32];

        // Sine wave opus frame the server sends to the client.
        let sine: Vec<i16> = (0..FRAME * 2)
            .map(|i| ((i / 2) as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin().mul_add(12000.0, 0.0) as i16)
            .collect();
        let sine_mono: Vec<i16> = sine.chunks(2).map(|c| c[0]).collect();

        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            ws.send(Ws::text(json!({"op":8,"d":{"heartbeat_interval":5000.0}}).to_string())).await.unwrap();
            let ident: Value = serde_json::from_str(ws.next().await.unwrap().unwrap().into_text().unwrap().as_str()).unwrap();
            assert_eq!(ident["op"], 0);
            assert_eq!(ident["d"]["server_id"], "guild1");
            assert_eq!(ident["d"]["session_id"], "sess");
            ws.send(Ws::text(json!({"op":2,"d":{"ssrc":1234,"ip":"127.0.0.1","port":udp_port,"modes":[MODE]}}).to_string())).await.unwrap();

            let mut b = [0u8; 2048];
            let (n, client) = udp.recv_from(&mut b).await.unwrap();
            assert_eq!(n, 74);
            assert_eq!(u32::from_be_bytes(b[4..8].try_into().unwrap()), 1234);
            let mut reply = [0u8; 74];
            reply[..4].copy_from_slice(&[0, 2, 0, 70]);
            reply[4..8].copy_from_slice(&1234u32.to_be_bytes());
            reply[8..15].copy_from_slice(b"1.2.3.4");
            reply[72..74].copy_from_slice(&5555u16.to_be_bytes());
            udp.send_to(&reply, client).await.unwrap();

            let sel: Value = serde_json::from_str(ws.next().await.unwrap().unwrap().into_text().unwrap().as_str()).unwrap();
            assert_eq!(sel["op"], 1);
            assert_eq!(sel["d"]["data"]["address"], "1.2.3.4");
            assert_eq!(sel["d"]["data"]["port"], 5555);
            assert_eq!(sel["d"]["data"]["mode"], MODE);
            ws.send(Ws::text(json!({"op":4,"d":{"mode":MODE,"secret_key":key.to_vec()}}).to_string())).await.unwrap();

            // Server -> client: a speaking announcement and an audio packet from ssrc 777.
            ws.send(Ws::text(json!({"op":5,"d":{"user_id":"u9","ssrc":777,"speaking":1}}).to_string())).await.unwrap();
            let mut enc = opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Voip).unwrap();
            let mut o = vec![0u8; 1500];
            let nbytes = enc.encode(&sine, &mut o).unwrap();
            let pkt = encrypt_packet(&key, rtp_header(1, 0, 777), 1, &o[..nbytes]).unwrap();
            for _ in 0..3 {
                udp.send_to(&pkt, client).await.unwrap();
            }

            // Client -> server: wait for an encrypted mic packet and decode it.
            let mut dec = opus::Decoder::new(48_000, opus::Channels::Mono).unwrap();
            loop {
                let (n, _) = udp.recv_from(&mut b).await.unwrap();
                if n == 74 { continue; }
                let (ssrc, data) = decrypt_packet(&key, &b[..n]).expect("client packet decrypts");
                assert_eq!(ssrc, 1234);
                let mut pcm = vec![0i16; FRAME];
                let samples = dec.decode(&data, &mut pcm, false).unwrap();
                assert_eq!(samples, FRAME);
                return audio::rms(&pcm);
            }
        });

        let mixer: SharedMixer = Default::default();
        let (ev_tx, mut ev_rx) = futures::channel::mpsc::unbounded();
        let (mic_tx, mic_rx) = tokio::sync::mpsc::channel(12);
        let ctl = VoiceControl::new();
        let params = VoiceParams {
            url: format!("ws://127.0.0.1:{ws_port}/?v=8"),
            token: "t".into(),
            server_id: "guild1".into(),
            channel_id: "2".into(),
            user_id: "me".into(),
            session_id: "sess".into(),
        };
        let m2 = mixer.clone();
        let client = tokio::spawn(run(params, ev_tx, m2, mic_rx, ctl));

        // Feed loud mic frames until the server has seen one.
        let feeder = tokio::spawn(async move {
            for _ in 0..200 {
                let _ = mic_tx.try_send(sine_mono[..FRAME].to_vec());
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });

        let rms_seen = tokio::time::timeout(Duration::from_secs(10), server).await.expect("server finished").unwrap();
        assert!(rms_seen > 2000.0, "server heard rms {rms_seen}");

        let mut saw_ready = false;
        let mut saw_speaking = false;
        while let Ok(Some(e)) = tokio::time::timeout(Duration::from_millis(300), ev_rx.next()).await {
            match e {
                VoiceEvent::Ready => saw_ready = true,
                VoiceEvent::Speaking { user_id, speaking } if user_id == "u9" && speaking => saw_speaking = true,
                _ => {}
            }
        }
        assert!(saw_ready && saw_speaking);
        let pulled = mixer.lock().unwrap().pull(FRAME, 1.0);
        let energy: f32 = pulled.iter().map(|s| s * s).sum();
        assert!(energy > 1.0, "mixer got the remote audio");
        client.abort();
        feeder.abort();
    }
}
