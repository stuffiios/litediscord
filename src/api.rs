use crate::model::{Channel, Guild, Message, User};
use anyhow::{Context, Result, anyhow};
use serde::de::DeserializeOwned;
use std::time::Duration;

const BASE: &str = "https://discord.com/api/v9";
const PINS_BASE: &str = "https://discord.com/api/v10";
pub const PAGE_SIZE: usize = 50;

#[derive(serde::Deserialize)]
struct RateLimit {
    retry_after: f64,
}

fn retry_delay(seconds: f64) -> Option<Duration> {
    Duration::try_from_secs_f64(seconds).ok()
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct Pin {
    pub message: Message,
    pub pinned_at: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct PinsPage {
    pub items: Vec<Pin>,
    pub has_more: bool,
}

#[derive(Clone)]
pub struct Api {
    client: reqwest::Client,
    token: String,
    bot: bool,
}

impl Api {
    pub fn new(token: String, bot: bool) -> Self {
        let client = reqwest::Client::builder()
            .user_agent("discord-lite/0.1 (unofficial client)")
            .build()
            .expect("http client");
        let token = if bot { format!("Bot {token}") } else { token };
        Self { client, token, bot }
    }

    pub fn is_bot(&self) -> bool {
        self.bot
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.get_url(format!("{BASE}{path}")).await
    }

    async fn get_url<T: DeserializeOwned>(&self, url: impl reqwest::IntoUrl + Clone) -> Result<T> {
        let request = || {
            self.client
                .get(url.clone())
                .header("Authorization", &self.token)
                .timeout(Duration::from_secs(15))
        };
        let response = request().send().await.context("network error")?;
        if response.status() != reqwest::StatusCode::TOO_MANY_REQUESTS {
            return Self::decode(response).await;
        }

        let header_delay = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<f64>().ok())
            .and_then(retry_delay);
        let delay = match header_delay {
            Some(delay) => Some(delay),
            None => response
                .json::<RateLimit>()
                .await
                .ok()
                .and_then(|limit| retry_delay(limit.retry_after)),
        };
        match delay {
            Some(delay) if delay <= Duration::from_secs(5) => {
                tokio::time::sleep(delay).await;
                let response = request().send().await.context("network error")?;
                Self::decode(response).await
            }
            Some(delay) => Err(anyhow!(
                "Rate limited (429). Try again in {:.1} seconds.",
                delay.as_secs_f64()
            )),
            None => Err(anyhow!("Rate limited, slow down (429)")),
        }
    }

    async fn decode<T: DeserializeOwned>(resp: reqwest::Response) -> Result<T> {
        let status = resp.status();
        if status.is_success() {
            return resp.json::<T>().await.context("unexpected response");
        }
        let body = resp.text().await.unwrap_or_default();
        Err(match status.as_u16() {
            401 => anyhow!("Invalid token (401)"),
            403 => anyhow!("No access (403)"),
            429 => anyhow!("Rate limited, slow down (429)"),
            code => anyhow!("Discord returned {code}: {}", body.chars().take(200).collect::<String>()),
        })
    }

    pub async fn me(&self) -> Result<User> {
        self.get("/users/@me").await
    }

    pub async fn guilds(&self) -> Result<Vec<Guild>> {
        self.get("/users/@me/guilds").await
    }

    pub async fn channel(&self, id: &str) -> Result<Channel> {
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(anyhow!("Invalid channel ID"));
        }
        self.get(&format!("/channels/{id}")).await
    }

    pub async fn guild_channels(&self, guild_id: &str) -> Result<Vec<Channel>> {
        self.get(&format!("/guilds/{guild_id}/channels")).await
    }

    /// Owner and roles (only the full guild object carries them).
    pub async fn guild_info(&self, guild_id: &str) -> Result<crate::model::GuildInfo> {
        let v: serde_json::Value = self.get(&format!("/guilds/{guild_id}")).await?;
        Ok(crate::model::GuildInfo::from_json(&v))
    }

    pub async fn guild_emojis(&self, guild_id: &str) -> Result<Vec<crate::model::GuildEmoji>> {
        self.get(&format!("/guilds/{guild_id}/emojis")).await
    }

    /// Relationships: 1 friend, 2 blocked, 3 incoming request, 4 outgoing request.
    pub async fn friends(&self) -> Result<Vec<(u8, User)>> {
        #[derive(serde::Deserialize)]
        struct Rel {
            #[serde(rename = "type")]
            kind: u8,
            user: User,
        }
        let rels: Vec<Rel> = self.get("/users/@me/relationships").await?;
        Ok(rels
            .into_iter()
            .filter(|r| (1..=4).contains(&r.kind))
            .map(|r| (r.kind, r.user))
            .collect())
    }

    /// Opens (or fetches the existing) DM channel with a user.
    pub async fn open_dm(&self, user_id: &str) -> Result<Channel> {
        let resp = self
            .client
            .post(format!("{BASE}/users/@me/channels"))
            .header("Authorization", &self.token)
            .json(&serde_json::json!({ "recipient_id": user_id }))
            .send()
            .await
            .context("network error")?;
        Self::decode(resp).await
    }

    pub async fn dms(&self) -> Result<Vec<Channel>> {
        self.get("/users/@me/channels").await
    }

    /// One page of messages, oldest first. Pass `before` to page backwards.
    pub async fn messages(
        &self,
        channel_id: &str,
        before: Option<&str>,
    ) -> Result<Vec<Message>> {
        let mut path = format!("/channels/{channel_id}/messages?limit={PAGE_SIZE}");
        if let Some(b) = before {
            path.push_str(&format!("&before={b}"));
        }
        let mut msgs: Vec<Message> = self.get(&path).await?;
        msgs.reverse();
        Ok(msgs)
    }

    /// Send a request that returns no useful body.
    async fn call(&self, method: reqwest::Method, path: &str, body: Option<serde_json::Value>) -> Result<()> {
        self.call_url(method, format!("{BASE}{path}"), body).await
    }

    async fn call_url(
        &self,
        method: reqwest::Method,
        url: String,
        body: Option<serde_json::Value>,
    ) -> Result<()> {
        let mut req = self
            .client
            .request(method, url)
            .header("Authorization", &self.token);
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req.send().await.context("network error")?;
        let status = resp.status();
        if status.is_success() {
            return Ok(());
        }
        let body = resp.text().await.unwrap_or_default();
        Err(match status.as_u16() {
            403 => anyhow!("No permission (403)"),
            404 => anyhow!("Not found (404)"),
            429 => anyhow!("Rate limited, slow down (429)"),
            code => anyhow!("Discord returned {code}: {}", body.chars().take(160).collect::<String>()),
        })
    }

    pub async fn react(&self, channel: &str, msg: &str, emoji: &str, add: bool) -> Result<()> {
        let m = if add { reqwest::Method::PUT } else { reqwest::Method::DELETE };
        self.call(m, &format!("/channels/{channel}/messages/{msg}/reactions/{emoji}/@me?location=Message&type=0"), None).await
    }

    pub async fn delete_message(&self, channel: &str, msg: &str) -> Result<()> {
        self.call(reqwest::Method::DELETE, &format!("/channels/{channel}/messages/{msg}"), None).await
    }

    pub async fn edit_message(&self, channel: &str, msg: &str, content: &str) -> Result<()> {
        self.call(reqwest::Method::PATCH, &format!("/channels/{channel}/messages/{msg}"), Some(serde_json::json!({ "content": content }))).await
    }

    pub async fn pins(&self, channel: &str, before: Option<&str>) -> Result<PinsPage> {
        let mut url = reqwest::Url::parse(&format!("{PINS_BASE}/channels/{channel}/messages/pins"))?;
        if let Some(before) = before {
            url.query_pairs_mut().append_pair("before", before);
        }
        self.get_url(url).await
    }

    pub async fn set_pin(&self, channel: &str, message: &str, pinned: bool) -> Result<()> {
        let method = if pinned { reqwest::Method::PUT } else { reqwest::Method::DELETE };
        let url = format!("{PINS_BASE}/channels/{channel}/messages/pins/{message}");
        self.call_url(method, url, None).await
    }

    pub async fn close_dm(&self, channel: &str) -> Result<()> {
        self.call(reqwest::Method::DELETE, &format!("/channels/{channel}"), None).await
    }

    pub async fn remove_friend(&self, user: &str) -> Result<()> {
        self.call(reqwest::Method::DELETE, &format!("/users/@me/relationships/{user}"), None).await
    }

    pub async fn block(&self, user: &str) -> Result<()> {
        self.call(reqwest::Method::PUT, &format!("/users/@me/relationships/{user}"), Some(serde_json::json!({ "type": 2 }))).await
    }

    pub async fn profile(&self, user: &str) -> Result<crate::model::Profile> {
        if self.bot {
            let user: serde_json::Value = self.get(&format!("/users/{user}")).await?;
            return Ok(crate::model::Profile::from_json(&serde_json::json!({"user": user})));
        }
        let v: serde_json::Value = self
            .get(&format!("/users/{user}/profile?with_mutual_guilds=true&with_mutual_friends_count=true"))
            .await?;
        Ok(crate::model::Profile::from_json(&v))
    }

    pub async fn send_reply(&self, channel_id: &str, content: &str, reply_to: Option<(&str, Option<&str>)>) -> Result<Message> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis().to_string())
            .unwrap_or_default();
        let resp = self
            .client
            .post(format!("{BASE}/channels/{channel_id}/messages"))
            .header("Authorization", &self.token)
            .timeout(Duration::from_secs(30))
            .json(&{
                let mut body = serde_json::json!({ "content": content, "nonce": nonce });
                if let Some((id, guild)) = reply_to {
                    body["message_reference"] = serde_json::json!({
                        "message_id": id, "channel_id": channel_id, "guild_id": guild
                    });
                }
                body
            })
            .send()
            .await
            .context("network error")?;
        Self::decode(resp).await
    }

    /// Sends a message with file attachments (multipart: payload_json + files[N]).
    pub async fn send_files(
        &self,
        channel_id: &str,
        content: &str,
        reply_to: Option<(&str, Option<&str>)>,
        files: Vec<(String, Vec<u8>)>,
    ) -> Result<Message> {
        let mut payload = serde_json::json!({ "content": content });
        if let Some((id, guild)) = reply_to {
            payload["message_reference"] = serde_json::json!({
                "message_id": id, "channel_id": channel_id, "guild_id": guild
            });
        }
        let mut atts = Vec::new();
        let mut form = reqwest::multipart::Form::new();
        for (i, (name, bytes)) in files.into_iter().enumerate() {
            atts.push(serde_json::json!({ "id": i, "filename": name }));
            form = form.part(
                format!("files[{i}]"),
                reqwest::multipart::Part::bytes(bytes)
                    .mime_str(attachment_content_type(&name))?
                    .file_name(name),
            );
        }
        payload["attachments"] = serde_json::Value::Array(atts);
        form = form.text("payload_json", payload.to_string());
        let resp = self
            .client
            .post(format!("{BASE}/channels/{channel_id}/messages"))
            .header("Authorization", &self.token)
            .timeout(Duration::from_secs(120))
            .multipart(form)
            .send()
            .await
            .context("network error")?;
        Self::decode(resp).await
    }
}

fn attachment_content_type(filename: &str) -> &'static str {
    let Some((_, extension)) = filename.rsplit_once('.') else { return "application/octet-stream" };
    match extension.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "gif" => "image/gif",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StagedAttachment {
    File(std::path::PathBuf),
    #[cfg(windows)]
    ClipboardImage { name: &'static str, bytes: std::sync::Arc<[u8]> },
}

impl StagedAttachment {
    pub fn name(&self) -> std::borrow::Cow<'_, str> {
        match self {
            Self::File(path) => path.file_name().map(|name| name.to_string_lossy())
                .unwrap_or_else(|| "file".into()),
            #[cfg(windows)]
            Self::ClipboardImage { name, .. } => (*name).into(),
        }
    }

    pub fn can_stage(&self) -> bool {
        match self {
            Self::File(path) => path.is_file(),
            #[cfg(windows)]
            Self::ClipboardImage { .. } => true,
        }
    }
}

/// Reads attached files off disk and takes a snapshot of clipboard image bytes.
pub async fn read_files(files: Vec<StagedAttachment>) -> Result<Vec<(String, Vec<u8>)>> {
    let mut out = Vec::with_capacity(files.len());
    for file in files {
        let name = file.name().into_owned();
        let bytes = match file {
            StagedAttachment::File(path) => tokio::fs::read(path).await
                .with_context(|| format!("can't read {name}"))?,
            #[cfg(windows)]
            StagedAttachment::ClipboardImage { bytes, .. } => bytes.to_vec(),
        };
        out.push((name, bytes));
    }
    Ok(out)
}

/// Downloads an image from Discord's CDN (no authentication needed).
pub async fn fetch_bytes(url: &str) -> Option<Vec<u8>> {
    use std::sync::OnceLock;
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent("discord-lite/0.1 (unofficial client)")
            .build()
            .expect("http client")
    });
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.bytes().await.ok().map(|b| b.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uploads_preserve_common_media_types() {
        assert_eq!(attachment_content_type("shot.PNG"), "image/png");
        assert_eq!(attachment_content_type("clip.mp4"), "video/mp4");
        assert_eq!(attachment_content_type("loop.gif"), "image/gif");
        assert_eq!(attachment_content_type("file.abc"), "application/octet-stream");
    }

    #[test]
    fn validates_discord_retry_delay() {
        assert_eq!(retry_delay(0.25), Some(Duration::from_millis(250)));
        assert_eq!(retry_delay(0.0), Some(Duration::ZERO));
        assert_eq!(retry_delay(-1.0), None);
        assert_eq!(retry_delay(f64::NAN), None);
        assert_eq!(retry_delay(f64::INFINITY), None);
    }
}
