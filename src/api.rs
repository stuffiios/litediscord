use crate::model::{Channel, Guild, Message, User};
use anyhow::{Context, Result, anyhow};
use serde::de::DeserializeOwned;

const BASE: &str = "https://discord.com/api/v9";
pub const PAGE_SIZE: usize = 50;

#[derive(Clone)]
pub struct Api {
    client: reqwest::Client,
    token: String,
}

impl Api {
    pub fn new(token: String) -> Self {
        let client = reqwest::Client::builder()
            .user_agent("discord-lite/0.1 (unofficial client)")
            .build()
            .expect("http client");
        Self { client, token }
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let resp = self
            .client
            .get(format!("{BASE}{path}"))
            .header("Authorization", &self.token)
            .send()
            .await
            .context("network error")?;
        Self::decode(resp).await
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

    pub async fn guild_channels(&self, guild_id: &str) -> Result<Vec<Channel>> {
        self.get(&format!("/guilds/{guild_id}/channels")).await
    }

    /// The owner's user id (only the full guild object carries it).
    pub async fn guild_owner(&self, guild_id: &str) -> Result<Option<String>> {
        let v: serde_json::Value = self.get(&format!("/guilds/{guild_id}")).await?;
        Ok(v["owner_id"].as_str().map(String::from))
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

    pub async fn send(&self, channel_id: &str, content: &str) -> Result<Message> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis().to_string())
            .unwrap_or_default();
        let resp = self
            .client
            .post(format!("{BASE}/channels/{channel_id}/messages"))
            .header("Authorization", &self.token)
            .json(&serde_json::json!({ "content": content, "nonce": nonce }))
            .send()
            .await
            .context("network error")?;
        Self::decode(resp).await
    }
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
