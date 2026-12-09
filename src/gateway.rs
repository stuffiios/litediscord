use crate::model::{Message, MessageUpdate, Platforms, PresenceInfo, User};
use anyhow::{Result, anyhow, bail};
use futures_util::{SinkExt, Stream, StreamExt};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message as Ws};

const GATEWAY_URL: &str = "wss://gateway.discord.gg/?v=10&encoding=json";

#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    pub name: String,
    /// Discord application id; lets other people see the game's icon.
    pub application_id: Option<String>,
    /// Public artwork URL published by the application catalog.
    pub large_image: Option<String>,
}

#[derive(Debug, Clone)]
pub enum GatewayCommand {
    /// Set (or clear) the "Playing ..." activity.
    SetActivity(Option<Activity>),
    /// "online", "idle", "dnd" or "invisible".
    SetStatus(String),
    StartStream { guild_id: Option<String>, channel_id: String, key: String },
    StopStream(String),
    /// Ask for the member list of a server, as seen from one channel.
    SubscribeMembers { guild_id: String, channel_id: String },
    /// Join (Some) or leave (None) a voice channel, with self mute/deafen flags.
    VoiceState {
        guild_id: Option<String>,
        channel_id: Option<String>,
        mute: bool,
        deaf: bool,
    },
}

/// Someone's voice state; `channel_id: None` means they left voice.
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceUserState {
    pub user_id: String,
    pub guild_id: Option<String>,
    pub channel_id: Option<String>,
    pub name: String,
    pub user: Option<User>,
    pub avatar: Option<String>,
    pub session_id: Option<String>,
    pub muted: bool,
    pub deafened: bool,
    pub streaming: bool,
}

pub fn parse_voice_state(d: &Value, guild: Option<&str>) -> Option<VoiceUserState> {
    parse_voice_member(d, guild, &d["member"])
}

fn parse_voice_member(d: &Value, guild: Option<&str>, m: &Value) -> Option<VoiceUserState> {
    let user_id = d["user_id"].as_str()?.to_string();
    let name = m["nick"]
        .as_str()
        .or_else(|| m["user"]["global_name"].as_str())
        .or_else(|| m["user"]["username"].as_str())
        .unwrap_or("")
        .to_string();
    let flag = |a: &str, b: &str| d[a].as_bool().unwrap_or(false) || d[b].as_bool().unwrap_or(false);
    Some(VoiceUserState {
        user_id,
        guild_id: d["guild_id"].as_str().or(guild).map(String::from),
        channel_id: d["channel_id"].as_str().map(String::from),
        name,
        user: serde_json::from_value(m["user"].clone()).ok(),
        avatar: m["avatar"].as_str().map(String::from),
        session_id: d["session_id"].as_str().map(String::from),
        muted: flag("self_mute", "mute"),
        deafened: flag("self_deaf", "deaf"),
        streaming: d["self_stream"].as_bool().unwrap_or(false),
    })
}

#[derive(Debug, Clone)]
pub struct ListMember {
    pub user: User,
    pub nick: Option<String>,
    pub avatar: Option<String>,
    pub roles: Vec<String>,
    pub info: PresenceInfo,
}

#[derive(Debug, Clone)]
pub enum ListItem {
    Group { id: String, count: u32 },
    Member(ListMember),
}

#[derive(Debug, Clone)]
pub enum ListOp {
    Sync { start: usize, items: Vec<ListItem> },
    Insert(usize, ListItem),
    Update(usize, ListItem),
    Delete(usize),
}

#[derive(Debug, Clone)]
pub enum GatewayEvent {
    Connected(mpsc::Sender<GatewayCommand>),
    Ready(User, Option<String>),
    StreamCreated { key: String, server_id: String, channel_id: Option<String> },
    StreamServer { key: String, endpoint: Option<String>, token: String },
    StreamDeleted { key: String, reason: Option<String> },
    MessageCreate(Message),
    MessageUpdate(MessageUpdate),
    MessageDelete { channel_id: String, id: String },
    ChannelPinsUpdated(String),
    Reaction {
        channel_id: String,
        message_id: String,
        user_id: String,
        emoji: crate::model::Emoji,
        add: bool,
    },
    MemberList { guild_id: String, ops: Vec<ListOp> },
    Voice(VoiceUserState),
    /// VOICE_SERVER_UPDATE: where to connect for audio. `id` is the guild (or DM channel) id.
    VoiceServer { id: String, token: String, endpoint: Option<String> },
    Presence {
        user_id: String,
        info: PresenceInfo,
    },
    Typing {
        channel_id: String,
        user_id: String,
        name: Option<String>,
    },
    Disconnected(String),
}

/// A self-reconnecting gateway connection exposed as a stream of events.
pub fn connect(token: String, bot: bool) -> impl Stream<Item = GatewayEvent> {
    iced::stream::channel(256, async move |mut out| {
        loop {
            let reason = match session(GATEWAY_URL, &token, bot, &mut out).await {
                Ok(()) => "connection closed".to_string(),
                Err(e) => e.to_string(),
            };
            if out.send(GatewayEvent::Disconnected(reason)).await.is_err() {
                return;
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    })
}

fn presence(activity: &Option<Activity>, status: &str) -> Value {
    let activities: Vec<Value> = activity
        .iter()
        .map(|a| {
            let mut v = json!({ "name": a.name, "type": 0 });
            if let Some(id) = &a.application_id {
                v["application_id"] = json!(id);
                if let Some(image) = &a.large_image {
                    v["assets"] = json!({ "large_image": image, "large_text": a.name });
                }
            }
            v
        })
        .collect();
    json!({ "since": null, "activities": activities, "status": status, "afk": false })
}

fn identify_payload(token: &str, bot: bool) -> Value {
    let mut identify = json!({
        "op": 2,
        "d": {
            "token": token,
            "properties": { "os": "windows", "browser": "discord-lite", "device": "discord-lite" },
            "presence": presence(&None, "online"),
        }
    });
    if bot {
        // Guilds, guild voice states, guild messages, reactions, and typing.
        identify["d"]["intents"] = json!((1 << 0) | (1 << 7) | (1 << 9) | (1 << 10) | (1 << 11));
    }
    identify
}

async fn session(
    url: &str,
    token: &str,
    bot: bool,
    out: &mut futures::channel::mpsc::Sender<GatewayEvent>,
) -> Result<()> {
    let (ws, _) = connect_async(url).await?;
    let (mut write, mut read) = ws.split();

    // 1. Hello -> heartbeat interval
    let hello = next_payload(&mut read).await?;
    if hello["op"] != 10 {
        bail!("expected Hello from gateway");
    }
    let interval = Duration::from_millis(
        hello["d"]["heartbeat_interval"]
            .as_u64()
            .ok_or_else(|| anyhow!("missing heartbeat interval"))?,
    );

    write.send(Ws::text(identify_payload(token, bot).to_string())).await?;

    let (tx, mut rx) = mpsc::channel::<GatewayCommand>(16);
    let _ = out.send(GatewayEvent::Connected(tx)).await;

    let mut heartbeat = tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
    let mut seq: Option<u64> = None;
    let mut cur_activity: Option<Activity> = None;
    let mut cur_status = String::from("online");

    loop {
        tokio::select! {
            _ = heartbeat.tick() => {
                write.send(Ws::text(json!({ "op": 1, "d": seq }).to_string())).await?;
            }
            cmd = rx.recv() => {
                match cmd {
                    Some(GatewayCommand::SetActivity(a)) => cur_activity = a,
                    Some(GatewayCommand::SetStatus(st)) => cur_status = st,
                    Some(GatewayCommand::VoiceState { guild_id, channel_id, mute, deaf }) => {
                        let payload = json!({ "op": 4, "d": {
                            "guild_id": guild_id, "channel_id": channel_id,
                            "self_mute": mute, "self_deaf": deaf, "self_video": false,
                        }});
                        write.send(Ws::text(payload.to_string())).await?;
                        continue;
                    }
                    Some(GatewayCommand::StartStream { guild_id, channel_id, key }) => {
                        let kind = if guild_id.is_some() { "guild" } else { "call" };
                        let payload = json!({"op": 18, "d": {
                            "type": kind, "guild_id": guild_id, "channel_id": channel_id,
                        }});
                        write.send(Ws::text(payload.to_string())).await?;
                        write.send(Ws::text(json!({"op":22,"d":{"stream_key":key,"paused":false}}).to_string())).await?;
                        continue;
                    }
                    Some(GatewayCommand::StopStream(key)) => {
                        write.send(Ws::text(json!({"op": 19, "d": {"stream_key": key}}).to_string())).await?;
                        continue;
                    }
                    Some(GatewayCommand::SubscribeMembers { guild_id, channel_id }) => {
                        let payload = json!({ "op": 14, "d": {
                            "guild_id": guild_id,
                            "typing": true, "threads": true, "activities": true,
                            "members": [], "thread_member_lists": [],
                            "channels": { channel_id: [[0, 99]] },
                        }});
                        write.send(Ws::text(payload.to_string())).await?;
                        continue;
                    }
                    None => continue,
                }
                let payload = json!({ "op": 3, "d": presence(&cur_activity, &cur_status) });
                write.send(Ws::text(payload.to_string())).await?;
            }
            frame = read.next() => {
                let frame = frame.ok_or_else(|| anyhow!("gateway closed"))??;
                let text = match frame {
                    Ws::Text(t) => t,
                    Ws::Close(c) => bail!("gateway closed: {:?}", c.map(|c| c.reason.to_string())),
                    _ => continue,
                };
                let payload: Value = serde_json::from_str(text.as_str())?;
                if let Some(s) = payload["s"].as_u64() {
                    seq = Some(s);
                }
                match payload["op"].as_u64() {
                    Some(0) => dispatch(&payload, out).await,
                    Some(1) => write.send(Ws::text(json!({ "op": 1, "d": seq }).to_string())).await?,
                    Some(7) => bail!("gateway asked us to reconnect"),
                    Some(9) => bail!("session invalidated (check your token)"),
                    _ => {}
                }
            }
        }
    }
}

async fn next_payload<S>(read: &mut S) -> Result<Value>
where
    S: Stream<Item = Result<Ws, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        match read.next().await.ok_or_else(|| anyhow!("gateway closed"))?? {
            Ws::Text(t) => return Ok(serde_json::from_str(t.as_str())?),
            Ws::Close(_) => bail!("gateway closed"),
            _ => {}
        }
    }
}

/// Reads `client_status` ({"desktop": "online", "mobile": "idle", ...}).
pub fn parse_platforms(client_status: &Value) -> Platforms {
    let on = |k: &str| {
        client_status[k]
            .as_str()
            .is_some_and(|s| s != "offline" && s != "invisible")
    };
    Platforms {
        desktop: on("desktop"),
        mobile: on("mobile"),
        web: on("web"),
    }
}

fn parse_list_item(v: &Value) -> Option<ListItem> {
    if let Some(g) = v.get("group") {
        return Some(ListItem::Group {
            id: g["id"].as_str()?.to_string(),
            count: g["count"].as_u64().unwrap_or(0) as u32,
        });
    }
    let m = v.get("member")?;
    let user: User = serde_json::from_value(m["user"].clone()).ok()?;
    Some(ListItem::Member(ListMember {
        user,
        nick: m["nick"].as_str().map(String::from),
        avatar: m["avatar"].as_str().map(String::from),
        roles: m["roles"]
            .as_array()
            .map(|a| a.iter().filter_map(|r| r.as_str().map(String::from)).collect())
            .unwrap_or_default(),
        info: parse_presence(&m["presence"]),
    }))
}

/// Operations of a GUILD_MEMBER_LIST_UPDATE.
pub fn parse_list_ops(v: &Value) -> Vec<ListOp> {
    let mut out = Vec::new();
    for op in v.as_array().into_iter().flatten() {
        let index = op["index"].as_u64().unwrap_or(0) as usize;
        match op["op"].as_str() {
            Some("SYNC") => out.push(ListOp::Sync {
                start: op["range"][0].as_u64().unwrap_or(0) as usize,
                items: op["items"]
                    .as_array()
                    .map(|a| a.iter().filter_map(parse_list_item).collect())
                    .unwrap_or_default(),
            }),
            Some("INSERT") => {
                if let Some(i) = parse_list_item(&op["item"]) {
                    out.push(ListOp::Insert(index, i));
                }
            }
            Some("UPDATE") => {
                if let Some(i) = parse_list_item(&op["item"]) {
                    out.push(ListOp::Update(index, i));
                }
            }
            Some("DELETE") => out.push(ListOp::Delete(index)),
            _ => {}
        }
    }
    out
}

/// Status, platforms and the main activity from a presence object.
pub fn parse_presence(d: &Value) -> PresenceInfo {
    let platforms = parse_platforms(&d["client_status"]);
    let status = d["status"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| if platforms.any() { "online" } else { "offline" }.to_string());
    let activities = d["activities"].as_array().map(Vec::as_slice).unwrap_or_default();
    let custom_status = activities.iter().find(|entry| entry["type"].as_u64() == Some(4))
        .and_then(|entry| entry["state"].as_str()).map(str::to_owned);
    let activity = activities.iter().find(|entry| entry["type"].as_u64() != Some(4))
        .and_then(|entry| entry["name"].as_str()).map(str::to_owned)
        .or_else(|| custom_status.clone());
    let game = activities.iter().find(|entry| entry["type"].as_u64() == Some(0))
        .and_then(|entry| {
            let name = entry["name"].as_str()?.to_owned();
            let artwork = match (entry["application_id"].as_str(), entry["assets"]["large_image"].as_str()) {
                (Some(app), Some(asset)) if !app.is_empty() && !asset.is_empty()
                    && app.bytes().all(|byte| byte.is_ascii_digit())
                    && asset.bytes().all(|byte| byte.is_ascii_digit()) =>
                {
                    Some(format!("https://cdn.discordapp.com/app-assets/{app}/{asset}.png?size=128"))
                }
                _ => None,
            };
            Some(crate::model::GamePresence {
                name, artwork,
                details: entry["details"].as_str().map(str::to_owned),
                started_at: entry["timestamps"]["start"].as_i64(),
            })
        });
    PresenceInfo {
        status, platforms, activity,
        playing: game.is_some(),
        custom_status,
        game,
    }
}

/// Presences included in READY (friends / merged presences), best effort since
/// the layout differs between account types.
pub fn parse_ready_presences(d: &Value) -> Vec<(String, PresenceInfo)> {
    let mut out = Vec::new();
    let mut take = |list: &Value| {
        for p in list.as_array().into_iter().flatten() {
            let id = p["user_id"].as_str().or_else(|| p["user"]["id"].as_str());
            if let Some(id) = id {
                out.push((id.to_string(), parse_presence(p)));
            }
        }
    };
    take(&d["presences"]);
    take(&d["merged_presences"]["friends"]);
    out
}

fn snapshot_voice_states(guild: &Value) -> impl Iterator<Item = VoiceUserState> + '_ {
    let members: std::collections::HashMap<&str, &Value> = guild["members"]
        .as_array().into_iter().flatten()
        .filter_map(|member| Some((member["user"]["id"].as_str()?, member)))
        .collect();
    guild["voice_states"].as_array().into_iter().flatten().filter_map(move |state| {
        let member = state.get("member").filter(|member| member.is_object())
            .or_else(|| members.get(state["user_id"].as_str()?).copied())
            .unwrap_or(&Value::Null);
        parse_voice_member(state, guild["id"].as_str(), member)
    })
}

async fn dispatch(payload: &Value, out: &mut futures::channel::mpsc::Sender<GatewayEvent>) {
    let d = payload["d"].clone();
    if payload["t"].as_str() == Some("READY") {
        for guild in d["guilds"].as_array().into_iter().flatten() {
            for state in snapshot_voice_states(guild) {
                let _ = out.send(GatewayEvent::Voice(state)).await;
            }
        }
        for (user_id, info) in parse_ready_presences(&d) {
            let _ = out.send(GatewayEvent::Presence { user_id, info }).await;
        }
    }
    let event = match payload["t"].as_str() {
        Some("READY") => serde_json::from_value(d["user"].clone())
            .ok()
            .map(|user| GatewayEvent::Ready(user, d["session_id"].as_str().map(String::from))),
        Some("STREAM_CREATE") => d["stream_key"].as_str().zip(d["rtc_server_id"].as_str())
            .map(|(key, server)| GatewayEvent::StreamCreated {
                key: key.into(), server_id: server.into(),
                channel_id: d["rtc_channel_id"].as_str().map(String::from),
            }),
        Some("STREAM_SERVER_UPDATE") => d["stream_key"].as_str().map(|key| GatewayEvent::StreamServer {
            key: key.into(), endpoint: d["endpoint"].as_str().map(String::from),
            token: d["token"].as_str().unwrap_or_default().into(),
        }),
        Some("STREAM_DELETE") => d["stream_key"].as_str().map(|key| GatewayEvent::StreamDeleted {
            key: key.into(), reason: d["reason"].as_str().map(String::from),
        }),
        Some("MESSAGE_CREATE") => serde_json::from_value(d).ok().map(GatewayEvent::MessageCreate),
        Some("MESSAGE_UPDATE") => serde_json::from_value(d).ok().map(GatewayEvent::MessageUpdate),
        Some("CHANNEL_PINS_UPDATE") => d["channel_id"]
            .as_str()
            .map(|id| GatewayEvent::ChannelPinsUpdated(id.to_owned())),
        Some("MESSAGE_DELETE") => Some(GatewayEvent::MessageDelete {
            channel_id: d["channel_id"].as_str().unwrap_or_default().to_string(),
            id: d["id"].as_str().unwrap_or_default().to_string(),
        }),
        Some(t @ ("MESSAGE_REACTION_ADD" | "MESSAGE_REACTION_REMOVE")) => {
            serde_json::from_value(d["emoji"].clone()).ok().map(|emoji| GatewayEvent::Reaction {
                channel_id: d["channel_id"].as_str().unwrap_or_default().to_string(),
                message_id: d["message_id"].as_str().unwrap_or_default().to_string(),
                user_id: d["user_id"].as_str().unwrap_or_default().to_string(),
                emoji,
                add: t == "MESSAGE_REACTION_ADD",
            })
        }
        Some("GUILD_CREATE") => {
            for state in snapshot_voice_states(&d) {
                let _ = out.send(GatewayEvent::Voice(state)).await;
            }
            None
        }
        Some("VOICE_SERVER_UPDATE") => Some(GatewayEvent::VoiceServer {
            id: d["guild_id"].as_str().or_else(|| d["channel_id"].as_str()).unwrap_or_default().to_string(),
            token: d["token"].as_str().unwrap_or_default().to_string(),
            endpoint: d["endpoint"].as_str().map(String::from),
        }),
        Some("VOICE_STATE_UPDATE") => parse_voice_state(&d, None).map(GatewayEvent::Voice),
        Some("GUILD_MEMBER_LIST_UPDATE") => d["guild_id"].as_str().map(|g| GatewayEvent::MemberList {
            guild_id: g.to_string(),
            ops: parse_list_ops(&d["ops"]),
        }),
        Some("PRESENCE_UPDATE") => d["user"]["id"].as_str().map(|id| GatewayEvent::Presence {
            user_id: id.to_string(),
            info: parse_presence(&d),
        }),
        Some("TYPING_START") => {
            let member = &d["member"];
            let name = member["nick"]
                .as_str()
                .or_else(|| member["user"]["global_name"].as_str())
                .or_else(|| member["user"]["username"].as_str())
                .map(String::from);
            Some(GatewayEvent::Typing {
                channel_id: d["channel_id"].as_str().unwrap_or_default().to_string(),
                user_id: d["user_id"].as_str().unwrap_or_default().to_string(),
                name,
            })
        }
        _ => None,
    };
    if let Some(event) = event {
        let _ = out.send(event).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot_identify_requests_voice_events_with_raw_token() {
        let bot = identify_payload("example-token", true);
        assert_eq!(bot["d"]["token"], "example-token");
        assert_ne!(bot["d"]["intents"].as_u64().unwrap() & (1 << 7), 0);
        assert_eq!(bot["d"]["intents"].as_u64().unwrap() & (1 << 15), 0);
        assert!(identify_payload("example-token", false)["d"].get("intents").is_none());
    }

    #[test]
    fn parses_voice_states() {
        let d = json!({"user_id":"5","guild_id":"9","channel_id":"7","self_mute":true,"self_stream":true,
            "member":{"nick":"Zed","avatar":"server_hash","user":{"id":"5","username":"z","avatar":"user_hash"}}});
        let v = parse_voice_state(&d, None).unwrap();
        assert_eq!((v.user_id.as_str(), v.channel_id.as_deref(), v.muted, v.deafened), ("5", Some("7"), true, false));
        assert_eq!(v.name, "Zed");
        assert!(v.streaming);
        assert_eq!(v.avatar.as_deref(), Some("server_hash"));
        assert_eq!(v.user.unwrap().avatar.as_deref(), Some("user_hash"));
        let left = parse_voice_state(&json!({"user_id":"5","channel_id":null}), Some("9")).unwrap();
        assert!(left.channel_id.is_none());
        assert!(!left.streaming);
        assert_eq!(left.guild_id.as_deref(), Some("9"));
    }

    #[test]
    fn snapshot_voice_states_use_guild_member_profiles() {
        let guild = json!({
            "id": "9",
            "members": [{"user": {"id": "5", "username": "zed"}, "avatar": "server_hash"}],
            "voice_states": [{"user_id": "5", "channel_id": "7"}]
        });
        let voice = snapshot_voice_states(&guild).next().unwrap();
        assert_eq!(voice.guild_id.as_deref(), Some("9"));
        assert_eq!(voice.user.unwrap().username, "zed");
        assert_eq!(voice.avatar.as_deref(), Some("server_hash"));
    }

    #[test]
    fn parses_platforms_and_ready_presences() {
        let p = parse_platforms(&json!({"desktop":"online","mobile":"idle","web":"offline"}));
        assert_eq!(p, Platforms { desktop: true, mobile: true, web: false });
        assert!(!parse_platforms(&json!({})).any());
        let ready = json!({
            "presences": [{"user": {"id": "5"}, "client_status": {"web": "online"}}],
            "merged_presences": {"friends": [{"user_id": "6", "client_status": {"mobile": "dnd"}}]}
        });
        let got = parse_ready_presences(&ready);
        assert_eq!(got.len(), 2);
        assert!(got[0].1.platforms.web && got[1].1.platforms.mobile);
        assert_eq!(got[0].1.status, "online"); // missing status but a platform is online
    }

    #[test]
    fn parses_status_and_activity() {
        let info = parse_presence(&json!({
            "status": "dnd",
            "client_status": {"desktop": "dnd"},
            "activities": [
                {"type": 4, "name": "Custom Status", "state": "busy"},
                {"type": 0, "name": "Void Stranger", "application_id": "100"}
            ]
        }));
        assert_eq!(info.status, "dnd");
        assert_eq!(info.activity.as_deref(), Some("Void Stranger"));
        assert!(info.playing);
        assert!(info.online());
        let only_custom = parse_presence(&json!({
            "status": "idle", "activities": [{"type": 4, "name": "Custom Status", "state": "afk"}]
        }));
        assert_eq!(only_custom.activity.as_deref(), Some("afk"));
        assert!(!only_custom.playing);
        assert!(!parse_presence(&json!({"status": "offline"})).online());
    }
    use tokio::net::TcpListener;

    /// Spins up a fake gateway and checks Hello -> Identify -> dispatch handling,
    /// heartbeats, and presence updates sent through the command channel.
    #[tokio::test]
    async fn talks_to_a_fake_gateway() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());

        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            ws.send(Ws::text(json!({"op":10,"d":{"heartbeat_interval":100}}).to_string()))
                .await
                .unwrap();

            let mut seen_identify = false;
            let mut seen_heartbeat = false;
            let mut seen_presence = false;
            while let Some(Ok(Ws::Text(t))) = ws.next().await {
                let v: Value = serde_json::from_str(t.as_str()).unwrap();
                match v["op"].as_u64() {
                    Some(2) => {
                        assert_eq!(v["d"]["token"], "secret-token");
                        seen_identify = true;
                        ws.send(Ws::text(json!({"op":0,"s":1,"t":"MESSAGE_CREATE","d":{
                            "id":"10","channel_id":"20","guild_id":"30","content":"hello",
                            "timestamp":"2026-11-27T03:00:00.000000+00:00",
                            "author":{"id":"1","username":"alice","global_name":"Alice"}
                        }}).to_string())).await.unwrap();
                    }
                    Some(1) => {
                        seen_heartbeat = true;
                        assert_eq!(v["d"], 1); // last sequence number
                    }
                    Some(3) => {
                        assert_eq!(v["d"]["activities"][0]["name"], "VALORANT");
                        assert_eq!(v["d"]["activities"][0]["application_id"], "42");
                        assert_eq!(v["d"]["activities"][0]["assets"]["large_image"],
                            "https://cdn.discordapp.com/app-icons/42/game.png");
                        seen_presence = true;
                    }
                    _ => {}
                }
                if seen_identify && seen_heartbeat && seen_presence {
                    return true;
                }
            }
            false
        });

        let (tx, mut rx) = futures::channel::mpsc::channel(16);
        let client = tokio::spawn(async move {
            let mut tx = tx;
            let _ = session(&url, "secret-token", false, &mut tx).await;
        });

        let mut got_message = false;
        while let Some(event) = rx.next().await {
            match event {
                GatewayEvent::Connected(cmd) => {
                    cmd.send(GatewayCommand::SetActivity(Some(Activity {
                        name: "VALORANT".into(),
                        application_id: Some("42".into()),
                        large_image: Some("https://cdn.discordapp.com/app-icons/42/game.png".into()),
                    })))
                        .await
                        .unwrap();
                }
                GatewayEvent::MessageCreate(m) => {
                    assert_eq!(m.content, "hello");
                    assert_eq!(m.author.display(), "Alice");
                    got_message = true;
                }
                _ => {}
            }
            if got_message {
                break;
            }
        }
        assert!(got_message, "client never surfaced the dispatched message");
        let ok = tokio::time::timeout(Duration::from_secs(3), server)
            .await
            .expect("server timed out")
            .unwrap();
        assert!(ok, "server did not see identify + heartbeat + presence");
        client.abort();
    }

    #[test]
    fn member_list_ops_parse() {
        let ops = parse_list_ops(&json!([
            {"op": "SYNC", "range": [0, 99], "items": [
                {"group": {"id": "online", "count": 2}},
                {"member": {"user": {"id": "1", "username": "a"}, "roles": ["9"], "nick": "Al", "avatar": "server_hash",
                            "presence": {"status": "dnd", "client_status": {"desktop": "dnd"}}}},
                {"member": {"user": {"id": "2", "username": "b"}, "roles": [],
                            "presence": {"status": "online", "activities": [{"type": 0, "name": "Game"}]}}}
            ]},
            {"op": "DELETE", "index": 1},
            {"op": "INSERT", "index": 0, "item": {"group": {"id": "offline", "count": 1}}}
        ]));
        assert_eq!(ops.len(), 3);
        let ListOp::Sync { start, items } = &ops[0] else { panic!() };
        assert_eq!((*start, items.len()), (0, 3));
        let ListItem::Member(m) = &items[1] else { panic!() };
        assert_eq!((m.user.id.as_str(), m.nick.as_deref(), m.info.status.as_str()), ("1", Some("Al"), "dnd"));
        assert_eq!(m.roles, vec!["9".to_string()]);
        assert_eq!(m.avatar.as_deref(), Some("server_hash"));
        let ListItem::Member(m2) = &items[2] else { panic!() };
        assert_eq!(m2.info.activity.as_deref(), Some("Game"));
        assert!(matches!(ops[1], ListOp::Delete(1)));
    }
}
