use chrono::{DateTime, Local, TimeZone};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct User {
    pub id: String,
    pub username: String,
    #[serde(default)]
    pub global_name: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
}

impl User {
    pub fn display(&self) -> &str {
        self.global_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.username)
    }

    pub fn guild_avatar_url(guild: &str, user: &str, hash: &str) -> String {
        format!("https://cdn.discordapp.com/guilds/{guild}/users/{user}/avatars/{hash}.png?size=64")
    }

    pub fn avatar_url(&self) -> String {
        match &self.avatar {
            Some(hash) => format!(
                "https://cdn.discordapp.com/avatars/{}/{hash}.png?size=64",
                self.id
            ),
            None => {
                let idx = self.id.parse::<u64>().map(|n| (n >> 22) % 6).unwrap_or(0);
                format!("https://cdn.discordapp.com/embed/avatars/{idx}.png")
            }
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Guild {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
}

impl Guild {
    pub fn icon_url(&self) -> Option<String> {
        self.icon
            .as_ref()
            .map(|h| format!("https://cdn.discordapp.com/icons/{}/{h}.png?size=96", self.id))
    }
}

pub const CH_TEXT: u8 = 0;
pub const CH_DM: u8 = 1;
pub const CH_GROUP_DM: u8 = 3;
pub const CH_VOICE: u8 = 2;
pub const CH_CATEGORY: u8 = 4;
pub const CH_STAGE: u8 = 13;
pub const CH_ANNOUNCEMENT: u8 = 5;

#[derive(Debug, Clone, Deserialize)]
pub struct Channel {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: u8,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub position: Option<i32>,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub recipients: Vec<User>,
    #[serde(default)]
    pub last_message_id: Option<String>,
    #[serde(default)]
    pub topic: Option<String>,
}

impl Channel {
    pub fn is_voice(&self) -> bool {
        matches!(self.kind, CH_VOICE | CH_STAGE)
    }

    pub fn is_text(&self) -> bool {
        matches!(self.kind, CH_TEXT | CH_ANNOUNCEMENT)
    }

    /// Name shown in the sidebar and chat header.
    pub fn label(&self) -> String {
        match self.kind {
            CH_DM | CH_GROUP_DM => {
                if let Some(n) = self.name.as_deref().filter(|n| !n.is_empty()) {
                    n.to_string()
                } else {
                    self.recipients
                        .iter()
                        .map(|u| u.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            }
            _ => self.name.clone().unwrap_or_else(|| "unknown".into()),
        }
    }

    /// Name shown in the sidebar and chat header.

    pub fn is_dm(&self) -> bool {
        matches!(self.kind, CH_DM | CH_GROUP_DM)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Attachment {
    pub filename: String,
    pub url: String,
    #[serde(default)]
    pub proxy_url: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

impl Attachment {
    pub fn is_image(&self) -> bool {
        self.content_type
            .as_deref()
            .is_some_and(|t| t.starts_with("image/") && !t.contains("svg"))
            && self.width.is_some()
    }

    /// Display size, scaled down to fit a 400x300 box.
    pub fn display_size(&self) -> (f32, f32) {
        let (w, h) = (
            self.width.unwrap_or(400) as f32,
            self.height.unwrap_or(300) as f32,
        );
        let scale = (400.0 / w).min(300.0 / h).min(1.0);
        ((w * scale).max(1.0), (h * scale).max(1.0))
    }

    /// URL of a resized PNG rendition, served by Discord's media proxy.
    pub fn thumb_url(&self) -> String {
        let (w, h) = self.display_size();
        let base = self.proxy_url.as_deref().unwrap_or(&self.url);
        let sep = if base.contains('?') { '&' } else { '?' };
        format!("{base}{sep}format=png&width={}&height={}", w as u32, h as u32)
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Emoji {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Reaction {
    pub count: u32,
    pub emoji: Emoji,
    #[serde(default)]
    pub me: bool,
}

/// A custom emoji owned by a server.
#[derive(Debug, Clone, Deserialize)]
pub struct GuildEmoji {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub animated: bool,
}

/// Which kinds of client a user is currently online on.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Platforms {
    pub desktop: bool,
    pub mobile: bool,
    pub web: bool,
}

impl Platforms {
    pub fn any(&self) -> bool {
        self.desktop || self.mobile || self.web
    }

}

/// What a user is doing right now, from a presence update.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PresenceInfo {
    pub status: String,
    pub platforms: Platforms,
    pub activity: Option<String>,
    /// True when the activity is a game ("Playing ...").
    pub playing: bool,
    pub custom_status: Option<String>,
    pub game: Option<GamePresence>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GamePresence {
    pub name: String,
    pub details: Option<String>,
    pub artwork: Option<String>,
    pub started_at: Option<i64>,
}

impl PresenceInfo {
    pub fn online(&self) -> bool {
        !matches!(self.status.as_str(), "" | "offline" | "invisible")
    }

    pub fn status_text(&self) -> &'static str {
        match self.status.as_str() {
            "online" => "Online",
            "idle" => "Idle",
            "dnd" => "Do Not Disturb",
            _ => "Offline",
        }
    }
}

/// The message a reply points at (often partial or missing).
#[derive(Debug, Clone, Deserialize)]
pub struct RefMessage {
    #[serde(default)]
    pub author: Option<User>,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Message {
    pub id: String,
    /// Message type: 0 normal, 7 member joined, 19 reply, ...
    #[serde(rename = "type", default)]
    pub kind: u8,
    pub channel_id: String,
    #[serde(default)]
    pub guild_id: Option<String>,
    pub author: User,
    #[serde(default)]
    pub content: String,
    pub timestamp: String,
    #[serde(default)]
    pub edited_timestamp: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub embeds: Vec<Embed>,
    #[serde(default)]
    pub flags: u64,
    #[serde(default)]
    pub mentions: Vec<User>,
    #[serde(default)]
    pub mention_everyone: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    #[serde(default)]
    pub referenced_message: Option<Box<RefMessage>>,
    /// Set locally by the MessageLogger plugin when the message was deleted.
    #[serde(skip)]
    pub deleted: bool,
}

impl Message {
    pub fn previews_suppressed(&self) -> bool {
        self.flags & (1 << 2) != 0
    }

    pub fn local_time(&self) -> Option<DateTime<Local>> {
        DateTime::parse_from_rfc3339(&self.timestamp)
            .ok()
            .map(|d| d.with_timezone(&Local))
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct MessageUpdate {
    pub id: String,
    pub channel_id: String,
    #[serde(default)]
    pub embeds: Option<Vec<Embed>>,
    #[serde(default)]
    pub attachments: Option<Vec<Attachment>>,
    #[serde(default)]
    pub flags: Option<u64>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub edited_timestamp: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub reactions: Option<Vec<Reaction>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Embed {
    #[serde(rename = "type")]
    pub kind: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub url: Option<String>,
    pub color: Option<u32>,
    pub timestamp: Option<String>,
    pub author: Option<EmbedAuthor>,
    pub footer: Option<EmbedFooter>,
    pub fields: Vec<EmbedField>,
    pub image: Option<EmbedImage>,
    pub thumbnail: Option<EmbedImage>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EmbedAuthor {
    pub name: String,
    pub url: Option<String>,
    pub icon_url: Option<String>,
    pub proxy_icon_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EmbedFooter {
    pub text: String,
    pub icon_url: Option<String>,
    pub proxy_icon_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EmbedField {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub inline: bool,
}

impl Embed {
    pub fn field_rows(&self) -> impl Iterator<Item = &[EmbedField]> {
        let mut remaining = &self.fields[..self.fields.len().min(25)];
        std::iter::from_fn(move || {
            let first = remaining.first()?;
            let len = if first.inline {
                remaining.iter().take(3).take_while(|field| field.inline).count()
            } else {
                1
            };
            let (row, rest) = remaining.split_at(len);
            remaining = rest;
            Some(row)
        })
    }

    pub fn icons(&self) -> [Option<&str>; 2] {
        [
            self.author.as_ref().and_then(|author| trusted_media(author.proxy_icon_url.as_deref(), author.icon_url.as_deref())),
            self.footer.as_ref().and_then(|footer| trusted_media(footer.proxy_icon_url.as_deref(), footer.icon_url.as_deref())),
        ]
    }

    pub fn timestamp_label(&self, now: &DateTime<Local>, use_24h: bool) -> Option<String> {
        let time = DateTime::parse_from_rfc3339(self.timestamp.as_deref()?).ok()?.with_timezone(&Local);
        let when = clock(&time, use_24h);
        Some(match (now.date_naive() - time.date_naive()).num_days() {
            0 => format!("Today at {when}"),
            1 => format!("Yesterday at {when}"),
            _ => format!("{} {when}", time.format("%m/%d/%Y")),
        })
    }
}

pub fn web_link(value: &str) -> Option<&str> {
    let url = reqwest::Url::parse(value).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && !value.chars().any(char::is_control))
        .then_some(value)
}

fn trusted_media<'a>(proxy: Option<&'a str>, original: Option<&'a str>) -> Option<&'a str> {
    proxy.into_iter().chain(original).find(|url| discord_media_url(url).is_some())
}

#[derive(Debug, Clone, Deserialize)]
pub struct EmbedImage {
    pub url: String,
    pub proxy_url: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl EmbedImage {
    pub fn trusted_url(&self) -> Option<&str> {
        trusted_media(self.proxy_url.as_deref(), Some(&self.url))
    }

    pub fn display_size(&self, max_width: f32, max_height: f32) -> (f32, f32) {
        let width = self.width.unwrap_or(max_width as u32).max(1) as f32;
        let height = self.height.unwrap_or(max_height as u32).max(1) as f32;
        let scale = (max_width / width).min(max_height / height).min(1.0);
        ((width * scale).max(1.0), (height * scale).max(1.0))
    }
}

fn discord_media_url(value: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(value).ok()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && matches!(url.host_str(), Some("cdn.discordapp.com" | "media.discordapp.net")))
        .then_some(url)
}

pub fn discord_image_link(value: &str) -> bool {
    let Some(url) = discord_media_url(value) else { return false };
    let Some((_, extension)) = url.path().rsplit_once('.') else { return false };
    matches!(extension.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif")
}

/// Parses a snowflake id for ordering; unknown ids sort last.
pub fn snowflake(id: &Option<String>) -> u64 {
    id.as_deref().and_then(|s| s.parse().ok()).unwrap_or(0)
}

/// "5:25 AM" or "05:25" depending on the 24h setting.
pub fn clock(t: &DateTime<Local>, use_24h: bool) -> String {
    if use_24h {
        t.format("%H:%M").to_string()
    } else {
        t.format("%-I:%M %p").to_string()
    }
}

/// Discord-style label used on the first message of a group.
pub fn group_stamp(t: &DateTime<Local>, now: &DateTime<Local>, use_24h: bool) -> String {
    let days = (now.date_naive() - t.date_naive()).num_days();
    let when = clock(t, use_24h);
    match days {
        0 => format!("Today at {when}"),
        1 => format!("Yesterday at {when}"),
        _ => format!("{}, {when}", t.format("%m/%d/%y")),
    }
}

pub fn day_label(t: &DateTime<Local>) -> String {
    t.format("%B %-d, %Y").to_string()
}

#[allow(dead_code)]
pub fn local_from_millis(ms: i64) -> Option<DateTime<Local>> {
    Local.timestamp_millis_opt(ms).single()
}

impl Emoji {
    /// The form Discord's reaction URLs want: percent-encoded unicode, or `name:id`.
    pub fn url_part(&self) -> String {
        match (&self.id, &self.name) {
            (Some(id), Some(n)) => format!("{n}:{id}"),
            (_, Some(n)) => n.bytes().map(|b| format!("%{b:02X}")).collect(),
            _ => String::new(),
        }
    }

    pub fn unicode(name: &str) -> Emoji {
        Emoji { id: None, name: Some(name.to_string()) }
    }
}

/// Extra details from `/users/{id}/profile`.
#[derive(Debug, Clone, Default)]
pub struct Profile {
    pub user: Option<User>,
    pub bio: String,
    pub pronouns: String,
    pub banner_url: Option<String>,
    pub accent: Option<u32>,
    pub mutual_servers: Vec<String>,
    pub mutual_friends: usize,
    pub connections: Vec<(String, String)>,
}

impl Profile {
    pub fn from_json(v: &serde_json::Value) -> Profile {
        let uid = v["user"]["id"].as_str().unwrap_or_default();
        let prof = &v["user_profile"];
        Profile {
            user: serde_json::from_value(v["user"].clone()).ok(),
            bio: prof["bio"].as_str().unwrap_or_default().to_string(),
            pronouns: prof["pronouns"].as_str().unwrap_or_default().to_string(),
            banner_url: v["user"]["banner"].as_str().map(|h| {
                format!("https://cdn.discordapp.com/banners/{uid}/{h}.png?size=480")
            }),
            accent: v["user"]["accent_color"].as_u64().map(|n| n as u32),
            mutual_servers: v["mutual_guilds"]
                .as_array()
                .map(|a| a.iter().filter_map(|g| g["id"].as_str().map(String::from)).collect())
                .unwrap_or_default(),
            mutual_friends: v["mutual_friends_count"].as_u64().unwrap_or(0) as usize,
            connections: v["connected_accounts"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|c| {
                            Some((c["type"].as_str()?.to_string(), c["name"].as_str()?.to_string()))
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

/// When an account was created, from its snowflake id.
pub fn created_at(id: &str) -> Option<DateTime<Local>> {
    let n: u64 = id.parse().ok()?;
    Local.timestamp_millis_opt(((n >> 22) + 1_420_070_400_000) as i64).single()
}

/// A server role (only what the member list needs).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Role {
    pub id: String,
    pub name: String,
    pub color: u32,
    pub position: i64,
}

#[derive(Debug, Clone, Default)]
pub struct GuildInfo {
    pub owner: Option<String>,
    pub roles: Vec<Role>,
}

impl GuildInfo {
    pub fn from_json(v: &serde_json::Value) -> GuildInfo {
        GuildInfo {
            owner: v["owner_id"].as_str().map(String::from),
            roles: v["roles"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|r| {
                            Some(Role {
                                id: r["id"].as_str()?.to_string(),
                                name: r["name"].as_str().unwrap_or_default().to_string(),
                                color: r["color"].as_u64().unwrap_or(0) as u32,
                                position: r["position"].as_i64().unwrap_or(0),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// Color of the highest role that has one.
    pub fn name_color(&self, roles: &[String]) -> Option<u32> {
        self.roles
            .iter()
            .filter(|r| r.color != 0 && roles.contains(&r.id))
            .max_by_key(|r| r.position)
            .map(|r| r.color)
    }

    pub fn role_name(&self, id: &str) -> Option<&str> {
        self.roles.iter().find(|r| r.id == id).map(|r| r.name.as_str())
    }
}

#[cfg(test)]
mod embed_tests {
    use super::*;

    #[test]
    fn inline_embed_fields_group_in_order() {
        let mut embed = Embed::default();
        for (index, inline) in [true, true, true, true, true, false, true, false].into_iter().enumerate() {
            embed.fields.push(EmbedField { name: index.to_string(), value: "\u{200b}".into(), inline });
        }
        let rows: Vec<_> = embed.field_rows().map(|row| row.len()).collect();
        assert_eq!(rows, [3, 2, 1, 1, 1]);
        let fields: Vec<_> = embed.field_rows().flatten().map(|field| field.name.as_str()).collect();
        assert_eq!(fields, ["0", "1", "2", "3", "4", "5", "6", "7"]);
    }

    #[test]
    fn embed_links_and_media_use_distinct_checks() {
        assert!(web_link("https://example.com/").is_some());
        assert!(web_link("javascript:alert(1)").is_none());
        assert!(web_link("https://example.com@other.example/").is_none());
        assert!(trusted_media(None, Some("https://example.com/a.png")).is_none());
        assert!(trusted_media(Some("https://media.discordapp.net/a.png"), None).is_some());
    }
}
