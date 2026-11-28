#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod api;
mod appicon;
mod config;
mod games;
mod gateway;
mod icons;
mod markdown;
mod model;
mod nitro;
mod plugins;
mod theme;

use api::{Api, PAGE_SIZE};
use chrono::Local;
use gateway::{GatewayCommand, GatewayEvent};
use iced::widget::image::Handle;
use iced::widget::scrollable::Viewport;
use iced::widget::{
    Column, Space, mouse_area, slider, stack, button, checkbox, column, container, image, rich_text, row, scrollable, span,
    text, text_input,
};
use iced::{
    Alignment, Background, Border, Color, Element, Font, Length, Subscription, Task, Theme, border,
    font::{self, Weight},
};
use markdown::Block;
use model::{CH_CATEGORY, Channel, Guild, GuildEmoji, Message, PresenceInfo, User, snowflake};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use theme::{NamedTheme, Palette};
use tokio::sync::mpsc;

/// Text size multiplier, applied to every text through `ts()`.
static TEXT_SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0

fn ts(v: f32) -> f32 {
    f32::from_bits(TEXT_SCALE.load(Ordering::Relaxed)) * v
}

const MAX_CACHED_MESSAGES: usize = 2000;
const MAX_MEDIA_CACHED: usize = 40;
const TYPING_TTL: Duration = Duration::from_secs(8);
const GROUP_GAP_MINUTES: i64 = 7;

fn main() -> iced::Result {
    let app = iced::application(App::new, App::update, App::view)
        .subscription(App::subscription)
        .theme(|_: &App| Theme::Dark)
        .title(|_: &App| "Discord Lite".to_string())
        .scale_factor(|app: &App| app.ui_scale)
        .window_size((1150.0, 720.0));
    #[cfg(windows)]
    let app = app.default_font(Font::with_name("Segoe UI"));
    app.run()
}

#[derive(Debug, Clone, PartialEq)]
enum Phase {
    Login,
    Loading,
    Ready,
}

#[derive(Debug, Clone, PartialEq)]
enum Section {
    Home,
    Guild(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Panel {
    Sidebar,
    Right,
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    panel: Panel,
    anchor: Option<f32>,
    start: f32,
}

/// New width of a panel while its edge is dragged.
fn drag_width(panel: Panel, start: f32, anchor: f32, x: f32) -> f32 {
    let delta = x - anchor;
    match panel {
        Panel::Sidebar => (start + delta).clamp(180.0, 420.0),
        Panel::Right => (start - delta).clamp(220.0, 520.0),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum HomeTab {
    Online,
    All,
    Pending,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum SettingsTab {
    Appearance,
    Plugins,
    Account,
}

#[derive(Debug, Clone)]
struct Bootstrap {
    me: User,
    guilds: Vec<Guild>,
    dms: Vec<Channel>,
}

#[derive(Debug, Clone)]
enum Msg {
    TokenChanged(String),
    RememberToggled(bool),
    Login,
    Loaded(Result<Bootstrap, String>),
    Logout,

    SelectHome,
    SelectGuild(String),
    ChannelsLoaded(String, Result<Vec<Channel>, String>),
    SelectChannel(Channel),
    MessagesLoaded(String, Result<Vec<Message>, String>),
    Scrolled(Viewport),
    OlderLoaded(String, Result<Vec<Message>, String>),

    InputChanged(String),
    Send,
    Sent(Result<Message, String>),

    Gateway(GatewayEvent),
    GameTick(Option<games::Detected>),
    DetectableLoaded(Option<Vec<u8>>),
    AppIcon(String, Option<PathBuf>),
    DragStart(Panel),
    DragMove(f32),
    DragEnd,
    UiScalePreview(f32),
    UiScaleApply,
    TextScale(f32),
    SaveLayout,
    ResetLayout,
    FriendsLoaded(Result<Vec<(u8, User)>, String>),
    SetHomeTab(HomeTab),
    ShowFriends,
    OpenDm(String),
    DmOpened(Result<Channel, String>),
    DmFilter(String),
    ToggleCategory(String),
    ToggleGames(bool),
    Tick,

    ImageLoaded(String, Option<Handle>),
    MediaLoaded(String, Option<Handle>),
    OpenLink(String),

    OpenSettings,
    CloseSettings,
    SetTab(SettingsTab),
    SetTheme(String),
    ReloadThemes,
    OpenThemesFolder,
    TogglePlugin(String, bool),
    PluginSetting(String, String),
    PluginFilter(String),
    ApplyRpc,
    OwnerLoaded(String, Option<String>),
    EmojisLoaded(String, Result<Vec<GuildEmoji>, String>),
}

struct App {
    phase: Phase,
    token_input: String,
    remember: bool,
    error: Option<String>,

    token: Option<String>,
    api: Option<Api>,
    me: Option<User>,

    guilds: Vec<Guild>,
    channels: HashMap<String, Vec<Channel>>,
    dms: Vec<Channel>,
    section: Section,
    current: Option<Channel>,
    messages: HashMap<String, Vec<Message>>,
    loading_older: HashSet<String>,
    exhausted: HashSet<String>,

    input: String,
    chat_error: Option<String>,

    gw: Option<mpsc::Sender<GatewayCommand>>,
    gw_status: String,

    game: Option<games::Detected>,
    report_games: bool,

    unread_channels: HashSet<String>,
    unread_guilds: HashSet<String>,
    typing: HashMap<String, Vec<(String, String, Instant)>>,

    images: HashMap<String, Handle>,
    images_pending: HashSet<String>,
    media: HashMap<String, Handle>,
    media_pending: HashSet<String>,

    themes: Vec<NamedTheme>,
    theme_name: String,
    palette: Palette,

    settings_open: bool,
    settings_tab: SettingsTab,
    enabled: HashSet<String>,
    plugin_settings: HashMap<String, String>,
    plugin_filter: String,
    owners: HashMap<String, String>,
    presence: HashMap<String, PresenceInfo>,
    ui_scale: f32,
    ui_scale_pending: f32,
    text_scale: f32,
    sidebar_w: f32,
    right_w: f32,
    drag: Option<Drag>,
    app_icons: HashMap<String, Handle>,
    app_icons_pending: HashSet<String>,
    friends: Vec<User>,
    pending: Vec<(u8, User)>,
    blocked: Vec<User>,
    show_friends: bool,
    home_tab: HomeTab,
    dm_filter: String,
    collapsed: HashSet<String>,
    emojis: HashMap<String, GuildEmoji>,
    emoji_guilds: HashSet<String>,
}

enum Row {
    Category { id: String, name: String },
    Channel(Channel),
}

/// Text channels grouped under their categories, in Discord's order.
fn channel_rows(chs: &[Channel]) -> Vec<Row> {
    let pos = |c: &&Channel| c.position.unwrap_or(0);
    let mut rows = Vec::new();

    let mut top: Vec<&Channel> = chs
        .iter()
        .filter(|c| c.is_text() && c.parent_id.is_none())
        .collect();
    top.sort_by_key(pos);
    rows.extend(top.into_iter().map(|c| Row::Channel(c.clone())));

    let mut cats: Vec<&Channel> = chs.iter().filter(|c| c.kind == CH_CATEGORY).collect();
    cats.sort_by_key(pos);
    for cat in cats {
        let mut kids: Vec<&Channel> = chs
            .iter()
            .filter(|c| c.is_text() && c.parent_id.as_deref() == Some(cat.id.as_str()))
            .collect();
        if kids.is_empty() {
            continue;
        }
        kids.sort_by_key(pos);
        rows.push(Row::Category {
            id: cat.id.clone(),
            name: cat.label(),
        });
        rows.extend(kids.into_iter().map(|c| Row::Channel(c.clone())));
    }
    rows
}

fn all_themes() -> Vec<NamedTheme> {
    let mut v = theme::presets();
    v.extend(theme::load_custom(&config::themes_dir()));
    v
}

impl App {
    fn new() -> (Self, Task<Msg>) {
        let cfg = config::load();
        let saved = std::env::var("DISCORD_TOKEN").ok().or(cfg.token.clone());
        let themes = all_themes();
        let palette = themes
            .iter()
            .find(|t| t.name == cfg.theme)
            .map(|t| t.palette)
            .unwrap_or(Palette::DISCORD);

        TEXT_SCALE.store(cfg.text_scale.clamp(0.7, 1.8).to_bits(), Ordering::Relaxed);
        let mut app = App {
            phase: Phase::Login,
            token_input: String::new(),
            remember: cfg.token.is_some(),
            error: None,
            token: None,
            api: None,
            me: None,
            guilds: Vec::new(),
            channels: HashMap::new(),
            dms: Vec::new(),
            section: Section::Home,
            current: None,
            messages: HashMap::new(),
            loading_older: HashSet::new(),
            exhausted: HashSet::new(),
            input: String::new(),
            chat_error: None,
            gw: None,
            gw_status: "Connecting...".into(),
            game: None,
            report_games: cfg.report_games,
            unread_channels: HashSet::new(),
            unread_guilds: HashSet::new(),
            typing: HashMap::new(),
            images: HashMap::new(),
            images_pending: HashSet::new(),
            media: HashMap::new(),
            media_pending: HashSet::new(),
            themes,
            theme_name: cfg.theme.clone(),
            palette,
            settings_open: false,
            settings_tab: SettingsTab::Appearance,
            enabled: cfg.plugins.iter().cloned().collect(),
            plugin_settings: cfg.plugin_settings.clone(),
            plugin_filter: String::new(),
            owners: HashMap::new(),
            presence: HashMap::new(),
            ui_scale: cfg.ui_scale.clamp(0.6, 2.0),
            ui_scale_pending: cfg.ui_scale.clamp(0.6, 2.0),
            text_scale: cfg.text_scale.clamp(0.7, 1.8),
            sidebar_w: cfg.sidebar_w.clamp(180.0, 420.0),
            right_w: cfg.right_w.clamp(220.0, 520.0),
            drag: None,
            app_icons: HashMap::new(),
            app_icons_pending: HashSet::new(),
            friends: Vec::new(),
            pending: Vec::new(),
            blocked: Vec::new(),
            show_friends: true,
            home_tab: HomeTab::Online,
            dm_filter: String::new(),
            collapsed: HashSet::new(),
            emojis: HashMap::new(),
            emoji_guilds: HashSet::new(),
        };

        #[cfg(debug_assertions)]
        if let Ok(mode) = std::env::var("DISCORD_LITE_DEMO") {
            app.load_demo(&mode);
            return (app, Task::none());
        }

        let task = match saved.filter(|t| !t.trim().is_empty()) {
            Some(token) => app.start_login(token),
            None => Task::none(),
        };
        let detect = Task::perform(games::load_detectable(), Msg::DetectableLoaded);
        (app, Task::batch([task, detect]))
    }

    /// Debug-only fake data so the UI can be rendered and checked without a login.
    #[cfg(debug_assertions)]
    fn load_demo(&mut self, mode: &str) {
        use serde_json::json;
        let user = |id: &str, name: &str, global: &str| {
            json!({"id": id, "username": name, "global_name": global})
        };
        let me: User = serde_json::from_value(user("1", "dyingsoon", ")")).unwrap();
        self.me = Some(me);
        self.phase = Phase::Ready;
        self.gw_status = "Connected".into();
        self.guilds = serde_json::from_value(json!([
            {"id": "g1", "name": "/dies"}, {"id": "g2", "name": "Gaming Hub"},
            {"id": "g3", "name": "ls"}
        ]))
        .unwrap();
        let chans = |v: serde_json::Value| -> Vec<Channel> { serde_json::from_value(v).unwrap() };
        self.channels.insert(
            "g1".into(),
            chans(json!([
                {"id": "c1", "type": 4, "name": "001", "position": 0},
                {"id": "c1a", "type": 0, "name": "annc", "position": 1, "parent_id": "c1"},
                {"id": "c3", "type": 4, "name": "003", "position": 1},
                {"id": "chat", "type": 0, "name": "chat", "position": 0, "parent_id": "c3"},
                {"id": "c5", "type": 4, "name": "005", "position": 2},
                {"id": "us", "type": 0, "name": "us", "position": 0, "parent_id": "c5"},
                {"id": "them", "type": 0, "name": "them", "position": 1, "parent_id": "c5"},
                {"id": "prt", "type": 0, "name": "prt", "position": 2, "parent_id": "c5"},
                {"id": "ar", "type": 4, "name": "archive", "position": 3},
                {"id": "intl", "type": 0, "name": "international-chat", "position": 0, "parent_id": "ar"}
            ])),
        );
        let people = [
            ("2", "luna", "luna the goat"),
            ("3", "tav", "Tav"),
            ("4", "youssef1920", "youssef"),
            ("5", "moody", "moody"),
            ("6", "toyaa", "toyaa"),
            ("7", "waffle", "Le Waffle 2"),
        ];
        self.dms = people
            .iter()
            .take(5)
            .enumerate()
            .map(|(i, (id, n, g))| {
                chans(json!([{"id": format!("dm{i}"), "type": 1,
                    "recipients": [user(id, n, g)]}]))
                .remove(0)
            })
            .collect();
        self.friends = people
            .iter()
            .map(|(id, n, g)| serde_json::from_value(user(id, n, g)).unwrap())
            .collect();
        self.pending = vec![
            (3, serde_json::from_value(user("20", "newperson", "New Person")).unwrap()),
            (4, serde_json::from_value(user("21", "waiting", "Waiting")).unwrap()),
        ];
        self.blocked = vec![serde_json::from_value(user("22", "spammer", "Spammer")).unwrap()];
        let pres = |status: &str, activity: Option<&str>, desktop: bool| PresenceInfo {
            status: status.into(),
            platforms: model::Platforms {
                desktop,
                mobile: !desktop,
                web: false,
            },
            activity: activity.map(String::from),
            playing: activity.is_some(),
        };
        self.presence.insert("2".into(), pres("dnd", Some("Never leave home. Life is evil."), true));
        self.presence.insert("3".into(), pres("dnd", None, true));
        self.presence.insert("4".into(), pres("idle", None, false));
        self.presence.insert("5".into(), pres("dnd", Some("Void Stranger"), true));
        self.presence.insert("6".into(), pres("online", None, true));
        self.game = Some(games::Detected {
            name: "Void Stranger".into(),
            app_id: None,
            icon_url: None,
            exe_path: None,
        });

        let msg = |v: serde_json::Value| -> Message { serde_json::from_value(v).unwrap() };
        let au = |id: &str| match id {
            "7" => user("7", "waffle", "Le Waffle 2"),
            "6" => user("6", "toyaa", "toyaa"),
            "2" => user("2", "luna", "luna the goat"),
            _ => user("9", "micki", "micki"),
        };
        let list = vec![
            msg(json!({"id": "101", "channel_id": "chat", "content": "evil burger",
                "timestamp": "2026-11-25T21:11:00+00:00", "author": au("7")})),
            msg(json!({"id": "102", "type": 7, "channel_id": "chat", "content": "",
                "timestamp": "2026-11-26T08:51:00+00:00", "author": au("9")})),
            msg(json!({"id": "103", "type": 19, "channel_id": "chat", "content": "hamburger",
                "timestamp": "2026-11-26T09:59:00+00:00", "author": au("6"),
                "referenced_message": {"author": au("7"), "content": "evil burger"}})),
            msg(json!({"id": "104", "channel_id": "chat",
                "content": "CHICKEN SANDWHICH\nhttps://klipy.com/gifs/scarseven",
                "timestamp": "2026-11-26T10:00:00+00:00", "author": au("7")})),
            msg(json!({"id": "105", "channel_id": "chat", "content": "woo",
                "timestamp": "2026-11-26T10:01:00+00:00", "author": au("6")})),
            msg(json!({"id": "106", "channel_id": "chat", "content": "woo again",
                "timestamp": "2026-11-26T10:02:00+00:00", "author": au("6")})),
            msg(json!({"id": "107", "channel_id": "chat",
                "content": "hey <@1> try `cargo run` and **bold** *italic* ~~gone~~",
                "timestamp": "2026-11-27T01:30:00+00:00", "author": au("2"),
                "edited_timestamp": "2026-11-27T01:31:00+00:00",
                "mentions": [user("1", "dyingsoon", ")")],
                "reactions": [{"count": 3, "emoji": {"name": "fire"}, "me": true},
                              {"count": 1, "emoji": {"name": "eyes"}}]})),
            msg(json!({"id": "108", "channel_id": "chat",
                "content": "```\nfn main() {\n    println!(\"hi\");\n}\n```",
                "timestamp": "2026-11-27T01:32:00+00:00", "author": au("2")})),
        ];
        self.messages.insert("chat".into(), list.clone());
        self.exhausted.insert("chat".into());
        self.messages.insert(
            "dm0".into(),
            list.iter().take(5).cloned().map(|mut m| {
                m.channel_id = "dm0".into();
                m
            }).collect(),
        );
        self.section = Section::Guild("g1".into());
        self.current = Some(self.channels["g1"][3].clone());
        self.unread_channels.insert("us".into());
        self.unread_guilds.insert("g2".into());
        match mode {
            "home" => {
                self.enabled.insert("platform_indicators".into());
                self.section = Section::Home;
                self.show_friends = true;
            }
            "appearance" => {
                self.settings_open = true;
                self.settings_tab = SettingsTab::Appearance;
                self.sidebar_w = 300.0;
                self.text_scale = 1.15;
                TEXT_SCALE.store(1.15f32.to_bits(), Ordering::Relaxed);
            }
            "pending" => {
                self.enabled.insert("platform_indicators".into());
                self.section = Section::Home;
                self.show_friends = true;
                self.home_tab = HomeTab::Pending;
            }
            "dm" => {
                self.enabled.insert("platform_indicators".into());
                self.section = Section::Home;
                self.show_friends = false;
                self.current = Some(self.dms[0].clone());
            }
            "settings" => {
                self.settings_open = true;
                self.settings_tab = SettingsTab::Plugins;
                self.enabled.insert("force_owner_crown".into());
            }
            "owner" => {
                self.enabled.insert("force_owner_crown".into());
                self.enabled.insert("platform_indicators".into());
                self.owners.insert("g1".into(), "7".into());
                self.enabled.insert("show_me_your_name".into());
            }
            _ => {}
        }
        if let Ok(t) = std::env::var("DISCORD_LITE_THEME") {
            if let Some(th) = self.themes.iter().find(|x| x.name == t) {
                self.palette = th.palette;
            }
        }
    }

    fn start_login(&mut self, token: String) -> Task<Msg> {
        let token = token.trim().trim_matches('"').to_string();
        let api = Api::new(token.clone());
        self.token = Some(token);
        self.api = Some(api.clone());
        self.phase = Phase::Loading;
        self.error = None;
        Task::perform(bootstrap(api), Msg::Loaded)
    }

    fn save_config(&self) {
        config::save(&config::Config {
            token: if self.remember { self.token.clone() } else { None },
            report_games: self.report_games,
            theme: self.theme_name.clone(),
            plugins: {
                let mut v: Vec<String> = self.enabled.iter().cloned().collect();
                v.sort();
                v
            },
            plugin_settings: self.plugin_settings.clone(),
            ui_scale: self.ui_scale,
            text_scale: self.text_scale,
            sidebar_w: self.sidebar_w,
            right_w: self.right_w,
        });
    }

    // ---- loading -------------------------------------------------------------------

    fn load_messages(&self, channel_id: &str) -> Task<Msg> {
        let Some(api) = self.api.clone() else {
            return Task::none();
        };
        let id = channel_id.to_string();
        Task::perform(
            async move {
                let result = api.messages(&id, None).await.map_err(|e| e.to_string());
                (id, result)
            },
            |(id, result)| Msg::MessagesLoaded(id, result),
        )
    }

    fn load_older(&mut self, channel_id: &str) -> Task<Msg> {
        let Some(api) = self.api.clone() else {
            return Task::none();
        };
        let Some(oldest) = self
            .messages
            .get(channel_id)
            .and_then(|l| l.first())
            .map(|m| m.id.clone())
        else {
            return Task::none();
        };
        self.loading_older.insert(channel_id.to_string());
        let id = channel_id.to_string();
        Task::perform(
            async move {
                let result = api
                    .messages(&id, Some(&oldest))
                    .await
                    .map_err(|e| e.to_string());
                (id, result)
            },
            |(id, result)| Msg::OlderLoaded(id, result),
        )
    }

    fn load_channels(&self, guild_id: &str) -> Task<Msg> {
        let Some(api) = self.api.clone() else {
            return Task::none();
        };
        let id = guild_id.to_string();
        Task::perform(
            async move {
                let result = api.guild_channels(&id).await.map_err(|e| e.to_string());
                (id, result)
            },
            |(id, result)| Msg::ChannelsLoaded(id, result),
        )
    }

    /// Downloads avatars and icons we don't have yet.
    fn want_images(&mut self, urls: Vec<String>) -> Task<Msg> {
        let tasks: Vec<Task<Msg>> = urls
            .into_iter()
            .filter(|u| !self.images.contains_key(u) && self.images_pending.insert(u.clone()))
            .map(|u| {
                Task::perform(
                    async move {
                        let bytes = api::fetch_bytes(&u).await;
                        (u, bytes)
                    },
                    |(u, bytes)| Msg::ImageLoaded(u, bytes.map(Handle::from_bytes)),
                )
            })
            .collect();
        Task::batch(tasks)
    }

    /// Downloads inline attachment images (capped so memory stays small).
    fn want_media(&mut self, urls: Vec<String>) -> Task<Msg> {
        let tasks: Vec<Task<Msg>> = urls
            .into_iter()
            .filter(|u| !self.media.contains_key(u) && self.media_pending.insert(u.clone()))
            .map(|u| {
                Task::perform(
                    async move {
                        let bytes = api::fetch_bytes(&u).await;
                        (u, bytes)
                    },
                    |(u, bytes)| Msg::MediaLoaded(u, bytes.map(Handle::from_bytes)),
                )
            })
            .collect();
        Task::batch(tasks)
    }

    fn images_for(&mut self, list: &[Message]) -> Task<Msg> {
        let mut avatars = Vec::new();
        let mut media = Vec::new();
        for m in list {
            avatars.push(m.author.avatar_url());
            if let Some(r) = m.referenced_message.as_ref().and_then(|r| r.author.as_ref()) {
                avatars.push(r.avatar_url());
            }
        }
        // Only fetch thumbnails for the newest messages.
        for m in list.iter().rev().take(25) {
            for a in m.attachments.iter().filter(|a| a.is_image()) {
                media.push(a.thumb_url());
            }
        }
        Task::batch([self.want_images(avatars), self.want_media(media)])
    }

    fn on(&self, id: &str) -> bool {
        self.enabled.contains(id)
    }

    fn setting(&self, id: &str) -> &str {
        self.plugin_settings.get(id).map(String::as_str).unwrap_or("")
    }

    fn send_activity(&self) {
        if let Some(gw) = &self.gw {
            let custom = self.setting("custom_rpc").trim();
            let activity = if self.on("custom_rpc") && !custom.is_empty() {
                Some(gateway::Activity {
                    name: custom.to_string(),
                    application_id: None,
                })
            } else if self.report_games {
                self.game.as_ref().map(|g| gateway::Activity {
                    name: g.name.clone(),
                    application_id: g.app_id.clone(),
                })
            } else {
                None
            };
            let _ = gw.try_send(GatewayCommand::SetActivity(activity));
        }
    }

    fn refresh_guild_unread(&mut self, guild_id: &str) {
        if let Some(chs) = self.channels.get(guild_id) {
            if !chs.iter().any(|c| self.unread_channels.contains(&c.id)) {
                self.unread_guilds.remove(guild_id);
            }
        }
    }

    fn push_message(&mut self, m: Message) -> Task<Msg> {
        let is_current = self.current.as_ref().is_some_and(|c| c.id == m.channel_id);
        let own = self.me.as_ref().is_some_and(|u| u.id == m.author.id);

        if let Some(users) = self.typing.get_mut(&m.channel_id) {
            users.retain(|(id, _, _)| *id != m.author.id);
        }

        let mut task = Task::none();
        let known = self
            .messages
            .get(&m.channel_id)
            .is_some_and(|l| l.iter().any(|x| x.id == m.id));
        if self.messages.contains_key(&m.channel_id) && !known {
            let one = [m.clone()];
            task = self.images_for(&one);
            if let Some(list) = self.messages.get_mut(&m.channel_id) {
                list.push(m.clone());
                if list.len() > MAX_CACHED_MESSAGES {
                    list.remove(0);
                }
            }
        }

        // Keep the DM list ordered by recent activity.
        if let Some(dm) = self.dms.iter_mut().find(|c| c.id == m.channel_id) {
            dm.last_message_id = Some(m.id.clone());
            self.dms
                .sort_by_key(|c| std::cmp::Reverse(snowflake(&c.last_message_id)));
        }

        if !is_current && !own {
            self.unread_channels.insert(m.channel_id.clone());
            if let Some(g) = &m.guild_id {
                self.unread_guilds.insert(g.clone());
            }
        }
        task
    }

    // ---- update --------------------------------------------------------------------

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::TokenChanged(t) => self.token_input = t,
            Msg::RememberToggled(v) => self.remember = v,
            Msg::Login => {
                if self.token_input.trim().is_empty() {
                    self.error = Some("Paste your account token first.".into());
                } else {
                    let token = std::mem::take(&mut self.token_input);
                    return self.start_login(token);
                }
            }
            Msg::Loaded(Ok(b)) => {
                let mut urls: Vec<String> = vec![b.me.avatar_url()];
                urls.extend(b.guilds.iter().filter_map(|g| g.icon_url()));
                urls.extend(
                    b.dms
                        .iter()
                        .flat_map(|c| c.recipients.iter().map(|u| u.avatar_url())),
                );
                self.me = Some(b.me);
                self.guilds = b.guilds;
                self.dms = b.dms;
                self.dms
                    .sort_by_key(|c| std::cmp::Reverse(snowflake(&c.last_message_id)));
                self.phase = Phase::Ready;
                self.section = Section::Home;
                self.save_config();
                let friends = match self.api.clone() {
                    Some(api) => Task::perform(
                        async move { api.friends().await.map_err(|e| e.to_string()) },
                        Msg::FriendsLoaded,
                    ),
                    None => Task::none(),
                };
                return Task::batch([self.want_images(urls), friends]);
            }
            Msg::Loaded(Err(e)) => {
                self.phase = Phase::Login;
                self.token = None;
                self.api = None;
                self.error = Some(e);
            }
            Msg::Logout => {
                self.phase = Phase::Login;
                self.settings_open = false;
                self.remember = false;
                self.save_config();
                self.token = None;
                self.api = None;
                self.me = None;
                self.guilds.clear();
                self.channels.clear();
                self.dms.clear();
                self.messages.clear();
                self.exhausted.clear();
                self.loading_older.clear();
                self.current = None;
                self.gw = None;
                self.unread_channels.clear();
                self.unread_guilds.clear();
            }

            Msg::SelectHome | Msg::ShowFriends => {
                self.settings_open = false;
                self.section = Section::Home;
                self.show_friends = true;
            }
            Msg::SelectGuild(id) => {
                self.settings_open = false;
                self.section = Section::Guild(id.clone());
                let mut tasks = Vec::new();
                if !self.channels.contains_key(&id) {
                    tasks.push(self.load_channels(&id));
                }
                if self.emoji_guilds.insert(id.clone()) {
                    if let Some(api) = self.api.clone() {
                        let gid = id.clone();
                        tasks.push(Task::perform(
                            async move {
                                let r = api.guild_emojis(&gid).await.map_err(|e| e.to_string());
                                (gid, r)
                            },
                            |(gid, r)| Msg::EmojisLoaded(gid, r),
                        ));
                    }
                }
                if self.on("force_owner_crown") && !self.owners.contains_key(&id) {
                    if let Some(api) = self.api.clone() {
                        let gid = id.clone();
                        tasks.push(Task::perform(
                            async move {
                                let owner = api.guild_owner(&gid).await.ok().flatten();
                                (gid, owner)
                            },
                            |(gid, owner)| Msg::OwnerLoaded(gid, owner),
                        ));
                    }
                }
                return Task::batch(tasks);
            }
            Msg::ChannelsLoaded(id, result) => match result {
                Ok(chs) => {
                    let first = channel_rows(&chs).into_iter().find_map(|r| match r {
                        Row::Channel(c) => Some(c),
                        Row::Category { .. } => None,
                    });
                    self.channels.insert(id.clone(), chs);
                    self.refresh_guild_unread(&id);
                    let viewing = self.section == Section::Guild(id.clone());
                    let in_guild = self
                        .current
                        .as_ref()
                        .is_some_and(|c| self.channels[&id].iter().any(|g| g.id == c.id));
                    if viewing && !in_guild {
                        if let Some(c) = first {
                            return self.update(Msg::SelectChannel(c));
                        }
                    }
                }
                Err(e) => self.chat_error = Some(e),
            },
            Msg::SelectChannel(ch) => {
                self.settings_open = false;
                self.show_friends = false;
                self.unread_channels.remove(&ch.id);
                let cached = self.messages.contains_key(&ch.id);
                let id = ch.id.clone();
                self.current = Some(ch);
                self.chat_error = None;
                let guild_ids: Vec<String> = self.unread_guilds.iter().cloned().collect();
                for g in guild_ids {
                    self.refresh_guild_unread(&g);
                }
                if !cached {
                    return self.load_messages(&id);
                }
            }
            Msg::MessagesLoaded(id, result) => match result {
                Ok(list) => {
                    if list.len() < PAGE_SIZE {
                        self.exhausted.insert(id.clone());
                    }
                    let task = self.images_for(&list);
                    // Keep locally-flagged deleted messages the server no longer returns.
                    let mut merged = list;
                    if let Some(existing) = self.messages.get(&id) {
                        for m in existing {
                            if m.deleted && !merged.iter().any(|x| x.id == m.id) {
                                merged.push(m.clone());
                            }
                        }
                        merged.sort_by_key(|m| m.id.parse::<u64>().unwrap_or(0));
                    }
                    self.messages.insert(id, merged);
                    return task;
                }
                Err(e) => {
                    if self.current.as_ref().is_some_and(|c| c.id == id) {
                        self.chat_error = Some(e);
                    }
                }
            },
            Msg::Scrolled(vp) => {
                let Some(ch) = self.current.clone() else {
                    return Task::none();
                };
                // Distance from the top of the history (the list is bottom-anchored).
                let from_top = vp.absolute_offset_reversed().y;
                let loaded = self.messages.contains_key(&ch.id);
                if from_top < 250.0
                    && loaded
                    && !self.loading_older.contains(&ch.id)
                    && !self.exhausted.contains(&ch.id)
                {
                    return self.load_older(&ch.id);
                }
            }
            Msg::OlderLoaded(id, result) => {
                self.loading_older.remove(&id);
                match result {
                    Ok(older) => {
                        if older.len() < PAGE_SIZE {
                            self.exhausted.insert(id.clone());
                        }
                        let task = self.images_for(&older);
                        if let Some(list) = self.messages.get_mut(&id) {
                            let known: HashSet<String> =
                                list.iter().map(|m| m.id.clone()).collect();
                            let fresh: Vec<Message> = older
                                .into_iter()
                                .filter(|m| !known.contains(&m.id))
                                .collect();
                            list.splice(0..0, fresh);
                        }
                        return task;
                    }
                    Err(e) => {
                        if self.current.as_ref().is_some_and(|c| c.id == id) {
                            self.chat_error = Some(format!("Couldn't load older messages: {e}"));
                        }
                    }
                }
            }

            Msg::InputChanged(v) => self.input = v,
            Msg::Send => {
                let content = self.input.trim().to_string();
                if content.is_empty() {
                    return Task::none();
                }
                let (Some(api), Some(ch)) = (self.api.clone(), self.current.clone()) else {
                    return Task::none();
                };
                self.input.clear();
                let mut content = content;
                if self.on("text_replace") {
                    content = plugins::text_replace(&content, self.setting("text_replace"));
                }
                if self.on("clear_urls") {
                    content = plugins::clear_urls(&content);
                }
                if self.on("fake_nitro") {
                    content = nitro::rewrite(&content, &self.emojis);
                }
                return Task::perform(
                    async move { api.send(&ch.id, &content).await.map_err(|e| e.to_string()) },
                    Msg::Sent,
                );
            }
            Msg::Sent(Ok(m)) => {
                self.chat_error = None;
                return self.push_message(m);
            }
            Msg::Sent(Err(e)) => self.chat_error = Some(format!("Message not sent: {e}")),

            Msg::Gateway(event) => match event {
                GatewayEvent::Connected(tx) => {
                    self.gw = Some(tx);
                    self.gw_status = "Connected".into();
                    self.send_activity();
                    // Catch up on anything missed while disconnected.
                    if let Some(c) = self.current.clone() {
                        return self.load_messages(&c.id);
                    }
                }
                GatewayEvent::Ready(u) => {
                    if self.me.is_none() {
                        self.me = Some(u);
                    }
                }
                GatewayEvent::MessageCreate(m) => return self.push_message(m),
                GatewayEvent::MessageUpdate(u) => {
                    if let Some(list) = self.messages.get_mut(&u.channel_id) {
                        if let Some(m) = list.iter_mut().find(|m| m.id == u.id) {
                            if let Some(content) = u.content {
                                m.content = content;
                                m.edited_timestamp = u.edited_timestamp;
                            }
                            if let Some(r) = u.reactions {
                                m.reactions = r;
                            }
                        }
                    }
                }
                GatewayEvent::MessageDelete { channel_id, id } => {
                    if let Some(list) = self.messages.get_mut(&channel_id) {
                        if self.enabled.contains("message_logger") {
                            if let Some(m) = list.iter_mut().find(|m| m.id == id) {
                                m.deleted = true;
                            }
                        } else {
                            list.retain(|m| m.id != id);
                        }
                    }
                }
                GatewayEvent::Presence { user_id, info } => {
                    if info.online() {
                        self.presence.insert(user_id, info);
                    } else {
                        self.presence.remove(&user_id);
                    }
                }
                GatewayEvent::Typing {
                    channel_id,
                    user_id,
                    name,
                } => {
                    if self.me.as_ref().is_some_and(|u| u.id == user_id) {
                        return Task::none();
                    }
                    let name = name.or_else(|| {
                        self.dms
                            .iter()
                            .find(|c| c.id == channel_id)
                            .and_then(|c| c.recipients.iter().find(|u| u.id == user_id))
                            .map(|u| u.display().to_string())
                    });
                    let entry = self.typing.entry(channel_id).or_default();
                    entry.retain(|(id, _, _)| *id != user_id);
                    entry.push((
                        user_id,
                        name.unwrap_or_else(|| "Someone".into()),
                        Instant::now(),
                    ));
                }
                GatewayEvent::Disconnected(reason) => {
                    self.gw = None;
                    self.gw_status = format!("Reconnecting... ({reason})");
                }
            },

            Msg::GameTick(game) => {
                if game != self.game {
                    self.game = game;
                    self.send_activity();
                    if let Some(url) = self.game.as_ref().and_then(|g| g.icon_url.clone()) {
                        return self.want_images(vec![url]);
                    }
                    // No Discord icon: pull it from the program itself.
                    if let Some(path) = self.game.as_ref().and_then(|g| g.exe_path.clone()) {
                        if !self.app_icons.contains_key(&path)
                            && self.app_icons_pending.insert(path.clone())
                        {
                            return Task::perform(
                                async move {
                                    let r = appicon::extract(path.clone()).await;
                                    (path, r)
                                },
                                |(p, r)| Msg::AppIcon(p, r),
                            );
                        }
                    }
                }
            }
            Msg::AppIcon(path, file) => {
                if let Some(f) = file {
                    self.app_icons.insert(path, Handle::from_path(f));
                }
            }
            Msg::DragStart(panel) => {
                let start = match panel {
                    Panel::Sidebar => self.sidebar_w,
                    Panel::Right => self.right_w,
                };
                self.drag = Some(Drag {
                    panel,
                    anchor: None,
                    start,
                });
            }
            Msg::DragMove(x) => {
                if let Some(d) = self.drag {
                    match d.anchor {
                        None => self.drag = Some(Drag { anchor: Some(x), ..d }),
                        Some(a) => {
                            let w = drag_width(d.panel, d.start, a, x);
                            match d.panel {
                                Panel::Sidebar => self.sidebar_w = w,
                                Panel::Right => self.right_w = w,
                            }
                        }
                    }
                }
            }
            Msg::DragEnd => {
                if self.drag.take().is_some() {
                    self.save_config();
                }
            }
            Msg::UiScalePreview(v) => self.ui_scale_pending = v,
            Msg::UiScaleApply => {
                self.ui_scale = self.ui_scale_pending;
                self.save_config();
            }
            Msg::TextScale(v) => {
                self.text_scale = v;
                TEXT_SCALE.store(v.to_bits(), Ordering::Relaxed);
            }
            Msg::SaveLayout => self.save_config(),
            Msg::ResetLayout => {
                self.ui_scale = 1.0;
                self.ui_scale_pending = 1.0;
                self.text_scale = 1.0;
                TEXT_SCALE.store(1.0f32.to_bits(), Ordering::Relaxed);
                self.sidebar_w = 240.0;
                self.right_w = 300.0;
                self.save_config();
            }
            Msg::DetectableLoaded(bytes) => {
                if let Some(b) = bytes {
                    games::install_detectable(&b);
                }
            }
            Msg::FriendsLoaded(result) => match result {
                Ok(list) => {
                    let urls = list.iter().map(|(_, u)| u.avatar_url()).collect();
                    let mut friends: Vec<User> = Vec::new();
                    self.pending.clear();
                    self.blocked.clear();
                    for (kind, u) in list {
                        match kind {
                            1 => friends.push(u),
                            2 => self.blocked.push(u),
                            _ => self.pending.push((kind, u)),
                        }
                    }
                    friends.sort_by_key(|u| u.display().to_lowercase());
                    self.friends = friends;
                    return self.want_images(urls);
                }
                Err(e) => self.chat_error = Some(format!("Couldn't load friends: {e}")),
            },
            Msg::SetHomeTab(t) => self.home_tab = t,
            Msg::DmFilter(v) => self.dm_filter = v,
            Msg::ToggleCategory(id) => {
                if !self.collapsed.remove(&id) {
                    self.collapsed.insert(id);
                }
            }
            Msg::OpenDm(uid) => {
                let existing = self
                    .dms
                    .iter()
                    .find(|c| {
                        c.kind == model::CH_DM && c.recipients.first().is_some_and(|u| u.id == uid)
                    })
                    .cloned();
                if let Some(c) = existing {
                    return self.update(Msg::SelectChannel(c));
                }
                if let Some(api) = self.api.clone() {
                    return Task::perform(
                        async move { api.open_dm(&uid).await.map_err(|e| e.to_string()) },
                        Msg::DmOpened,
                    );
                }
            }
            Msg::DmOpened(Ok(ch)) => {
                if !self.dms.iter().any(|c| c.id == ch.id) {
                    self.dms.insert(0, ch.clone());
                }
                let urls = ch.recipients.iter().map(|u| u.avatar_url()).collect();
                let task = self.want_images(urls);
                return Task::batch([task, self.update(Msg::SelectChannel(ch))]);
            }
            Msg::DmOpened(Err(e)) => self.chat_error = Some(format!("Couldn't open DM: {e}")),
            Msg::ToggleGames(v) => {
                self.report_games = v;
                self.save_config();
                self.send_activity();
            }
            Msg::Tick => {
                let now = Instant::now();
                for users in self.typing.values_mut() {
                    users.retain(|(_, _, at)| now.duration_since(*at) < TYPING_TTL);
                }
                self.typing.retain(|_, v| !v.is_empty());
            }

            Msg::ImageLoaded(url, handle) => {
                if let Some(h) = handle {
                    self.images.insert(url, h);
                }
            }
            Msg::MediaLoaded(url, handle) => {
                if let Some(h) = handle {
                    if self.media.len() >= MAX_MEDIA_CACHED {
                        self.media.clear();
                        self.media_pending.clear();
                        self.media_pending.insert(url.clone());
                    }
                    self.media.insert(url, h);
                }
            }
            Msg::OpenLink(url) => {
                if url.starts_with("http://") || url.starts_with("https://") {
                    config::open_external(&url);
                }
            }

            Msg::OpenSettings => self.settings_open = true,
            Msg::CloseSettings => self.settings_open = false,
            Msg::SetTab(t) => self.settings_tab = t,
            Msg::SetTheme(name) => {
                if let Some(t) = self.themes.iter().find(|t| t.name == name) {
                    self.palette = t.palette;
                    self.theme_name = name;
                    self.save_config();
                }
            }
            Msg::ReloadThemes => {
                self.themes = all_themes();
                if let Some(t) = self.themes.iter().find(|t| t.name == self.theme_name) {
                    self.palette = t.palette;
                }
            }
            Msg::OpenThemesFolder => {
                let dir = config::themes_dir();
                let _ = std::fs::create_dir_all(&dir);
                config::open_external(&dir.to_string_lossy());
            }
            Msg::TogglePlugin(id, v) => {
                if v {
                    self.enabled.insert(id.clone());
                } else {
                    self.enabled.remove(&id);
                }
                self.save_config();
                if id == "custom_rpc" {
                    self.send_activity();
                }
                if id == "force_owner_crown" && v {
                    if let (Section::Guild(g), Some(api)) = (self.section.clone(), self.api.clone()) {
                        if !self.owners.contains_key(&g) {
                            return Task::perform(
                                async move {
                                    let owner = api.guild_owner(&g).await.ok().flatten();
                                    (g, owner)
                                },
                                |(g, owner)| Msg::OwnerLoaded(g, owner),
                            );
                        }
                    }
                }
            }
            Msg::PluginSetting(id, v) => {
                self.plugin_settings.insert(id, v);
                self.save_config();
            }
            Msg::PluginFilter(v) => self.plugin_filter = v,
            Msg::ApplyRpc => self.send_activity(),
            Msg::OwnerLoaded(gid, owner) => {
                if let Some(o) = owner {
                    self.owners.insert(gid, o);
                }
            }
            Msg::EmojisLoaded(gid, result) => match result {
                Ok(list) => {
                    for e in list {
                        self.emojis.entry(e.name.clone()).or_insert(e);
                    }
                }
                Err(_) => {
                    // allow a retry the next time this server is opened
                    self.emoji_guilds.remove(&gid);
                }
            },
        }
        Task::none()
    }

    fn subscription(&self) -> Subscription<Msg> {
        let mut subs = vec![Subscription::run(games::watch).map(Msg::GameTick)];
        if self.phase == Phase::Ready {
            if let Some(token) = &self.token {
                subs.push(
                    Subscription::run_with(token.clone(), |t| gateway::connect(t.clone()))
                        .map(Msg::Gateway),
                );
            }
        }
        if self.drag.is_some() {
            subs.push(iced::event::listen_with(|event, _status, _window| match event {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Msg::DragMove(position.x))
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Msg::DragEnd),
                _ => None,
            }));
        }
        if !self.typing.is_empty() {
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Msg::Tick));
        }
        Subscription::batch(subs)
    }

    // ---- views ---------------------------------------------------------------------

    fn view(&self) -> Element<'_, Msg> {
        let p = self.palette;
        match self.phase {
            Phase::Login => self.login_view(),
            Phase::Loading => container(text("Connecting to Discord...").size(ts(20.0)).color(p.text))
                .center(Length::Fill)
                .style(bg(p.chat))
                .into(),
            Phase::Ready => row![
                self.rail(),
                self.sidebar(),
                self.divider(Panel::Sidebar),
                self.main_pane()
            ]
            .into(),
        }
    }

    fn login_view(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let mut card = Column::new()
            .spacing(14)
            .width(Length::Fixed(440.0))
            .push(text("Discord Lite").size(ts(28.0)).font(bold()).color(p.header))
            .push(
                text("Paste your account token to sign in.")
                    .size(ts(14.0))
                    .color(p.muted),
            )
            .push(
                text_input("Account token", &self.token_input)
                    .secure(true)
                    .on_input(Msg::TokenChanged)
                    .on_submit(Msg::Login)
                    .padding(10)
                    .style(input_style(p)),
            )
            .push(
                checkbox(self.remember)
                    .label("Remember me on this PC")
                    .on_toggle(Msg::RememberToggled)
                    .text_size(14),
            )
            .push(
                button(text("Log in").color(Color::WHITE).center())
                    .width(Length::Fill)
                    .padding(10)
                    .on_press(Msg::Login)
                    .style(move |_, status| solid_button(p.accent, status)),
            );

        if let Some(e) = &self.error {
            card = card.push(text(e.clone()).size(ts(14.0)).color(p.red));
        }

        card = card.push(
            text(
                "Unofficial client. Using a third-party client with a user account is against \
                 Discord's Terms of Service and can get the account disabled. Never share your \
                 token with anyone.",
            )
            .size(ts(12.0))
            .color(p.muted),
        );

        container(container(card).padding(32).style(move |_| container::Style {
            background: Some(Background::Color(p.sidebar)),
            border: border::rounded(8),
            ..Default::default()
        }))
        .center(Length::Fill)
        .style(bg(p.chat))
        .into()
    }

    /// A thin strip you can drag to resize the panel next to it.
    fn divider(&self, panel: Panel) -> Element<'_, Msg> {
        let p = self.palette;
        mouse_area(
            container(Space::new())
                .width(Length::Fixed(5.0))
                .height(Length::Fill)
                .style(bg(p.rail)),
        )
        .on_press(Msg::DragStart(panel))
        .interaction(iced::mouse::Interaction::ResizingHorizontally)
        .into()
    }

    fn main_pane(&self) -> Element<'_, Msg> {
        if self.settings_open {
            self.settings_view()
        } else if self.section == Section::Home && self.show_friends {
            self.friends_view()
        } else {
            self.chat()
        }
    }

    fn rail(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let home_unread = self
            .dms
            .iter()
            .any(|c| self.unread_channels.contains(&c.id));

        let mut list = Column::new().spacing(8).padding([8, 0]);
        list = list.push(rail_button(
            p,
            RailIcon::Text("DM".into()),
            self.section == Section::Home,
            home_unread,
            Msg::SelectHome,
        ));
        list = list.push(
            container(Space::new())
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(2.0))
                .style(bg(p.selected)),
        );
        for g in &self.guilds {
            let icon = match g.icon_url().and_then(|u| self.images.get(&u)) {
                Some(h) => RailIcon::Image(h.clone()),
                None => RailIcon::Text(initials(&g.name)),
            };
            list = list.push(rail_button(
                p,
                icon,
                self.section == Section::Guild(g.id.clone()),
                self.unread_guilds.contains(&g.id),
                Msg::SelectGuild(g.id.clone()),
            ));
        }

        container(scrollable(list.align_x(Alignment::Center)).width(Length::Fixed(72.0)))
            .width(Length::Fixed(72.0))
            .height(Length::Fill)
            .style(bg(p.rail))
            .into()
    }

    fn sidebar(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let body: Element<'_, Msg> = match &self.section {
            Section::Home => self.home_sidebar(),
            Section::Guild(id) => self.guild_sidebar(id),
        };
        container(column![body, self.user_panel()])
            .width(Length::Fixed(self.sidebar_w))
            .height(Length::Fill)
            .style(bg(p.sidebar))
            .into()
    }

    fn home_sidebar(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let search = container(
            text_input("Find or start a conversation", &self.dm_filter)
                .on_input(Msg::DmFilter)
                .padding(8)
                .size(ts(14.0))
                .style(input_style(p)),
        )
        .padding([10, 10]);

        let sel = self.show_friends;
        let color = if sel { p.header } else { p.muted };
        let friends_btn = container(
            button(text("Friends").size(ts(16.0)).color(color))
                .width(Length::Fill)
                .padding([10, 12])
                .on_press(Msg::ShowFriends)
                .style(self.sidebar_button_style(sel, color)),
        )
        .padding([0, 8]);

        let label = container(text("Direct Messages").size(ts(13.0)).color(p.muted)).padding([14, 16]);

        let f = self.dm_filter.to_lowercase();
        let items: Vec<Element<'_, Msg>> = self
            .dms
            .iter()
            .filter(|c| f.is_empty() || c.label().to_lowercase().contains(&f))
            .map(|c| self.dm_item(c))
            .collect();
        let list =
            scrollable(Column::with_children(items).spacing(2).padding([0, 8])).height(Length::Fill);

        column![search, friends_btn, label, list].into()
    }

    fn guild_sidebar(&self, id: &str) -> Element<'_, Msg> {
        let p = self.palette;
        let name = self
            .guilds
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.name.clone())
            .unwrap_or_default();

        let mut items: Vec<Element<'_, Msg>> = Vec::new();
        match self.channels.get(id) {
            Some(chs) => {
                let mut hidden = false;
                for r in channel_rows(chs) {
                    match r {
                        Row::Category { id: cid, name } => {
                            hidden = self.collapsed.contains(&cid);
                            let arrow = if hidden { ">" } else { "v" };
                            items.push(
                                button(
                                    row![
                                        text(arrow).size(ts(11.0)).color(p.muted),
                                        text(name).size(ts(13.0)).font(bold()).color(p.muted),
                                    ]
                                    .spacing(6)
                                    .align_y(Alignment::Center),
                                )
                                .padding([14, 8])
                                .on_press(Msg::ToggleCategory(cid))
                                .style(move |_, _| button::Style {
                                    background: None,
                                    text_color: p.muted,
                                    ..Default::default()
                                })
                                .into(),
                            );
                        }
                        Row::Channel(c) => {
                            let current = self.current.as_ref().is_some_and(|cur| cur.id == c.id);
                            if !hidden || current {
                                items.push(self.channel_item(&c));
                            }
                        }
                    }
                }
            }
            None => items.push(text("Loading channels...").size(ts(13.0)).color(p.muted).into()),
        }

        let header = container(text(name).size(ts(16.0)).font(bold()).color(p.header))
            .padding([14, 16])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(p.sidebar)),
                border: Border {
                    color: p.rail,
                    width: 1.0,
                    ..Border::default()
                },
                ..Default::default()
            });
        let list =
            scrollable(Column::with_children(items).spacing(2).padding(8)).height(Length::Fill);
        column![header, list].into()
    }

    fn sidebar_button_style(
        &self,
        selected: bool,
        color: Color,
    ) -> impl Fn(&Theme, button::Status) -> button::Style + 'static {
        let p = self.palette;
        move |_, status| {
            let background = if selected {
                Some(p.selected)
            } else if matches!(status, button::Status::Hovered) {
                Some(p.hover)
            } else {
                None
            };
            button::Style {
                background: background.map(Background::Color),
                text_color: color,
                border: border::rounded(4),
                ..Default::default()
            }
        }
    }

    fn channel_item(&self, c: &Channel) -> Element<'_, Msg> {
        let p = self.palette;
        let selected = self.current.as_ref().is_some_and(|cur| cur.id == c.id);
        let unread = self.unread_channels.contains(&c.id);
        let color = if selected || unread { p.header } else { p.muted };
        let mut t = text(format!("# {}", c.label())).size(ts(16.0)).color(color);
        if unread && !selected {
            t = t.font(bold());
        }
        button(t)
            .width(Length::Fill)
            .padding([6, 10])
            .on_press(Msg::SelectChannel(c.clone()))
            .style(self.sidebar_button_style(selected, color))
            .into()
    }

    fn dm_item(&self, c: &Channel) -> Element<'_, Msg> {
        let p = self.palette;
        let selected = self.current.as_ref().is_some_and(|cur| cur.id == c.id);
        let unread = self.unread_channels.contains(&c.id);
        let color = if selected || unread { p.header } else { p.muted };
        let mut t = text(c.label()).size(ts(16.0)).color(color);
        if unread && !selected {
            t = t.font(bold());
        }

        let (face, subtitle): (Element<'_, Msg>, Option<String>) =
            match (c.kind == model::CH_DM, c.recipients.first()) {
                (true, Some(u)) => {
                    let info = self.presence.get(&u.id);
                    let status = info.map(|i| i.status.as_str()).unwrap_or("offline");
                    (
                        self.status_avatar(u, 32.0, status, p.sidebar),
                        info.and_then(|i| i.activity.clone()),
                    )
                }
                _ => (
                    letter_avatar("0", "#", 32.0),
                    Some(format!("{} Members", c.recipients.len() + 1)),
                ),
            };

        let name_row: Element<'_, Msg> = match (
            self.on("platform_indicators"),
            c.kind == model::CH_DM,
            c.recipients.first(),
        ) {
            (true, true, Some(u)) => match self.platform_icons(&u.id) {
                Some(ic) => row![t, ic].spacing(6).align_y(Alignment::Center).into(),
                None => t.into(),
            },
            _ => t.into(),
        };
        let mut names = Column::new().push(name_row);
        if let Some(s) = subtitle {
            names = names.push(text(s).size(ts(12.0)).color(p.muted));
        }
        button(row![face, names].spacing(10).align_y(Alignment::Center))
            .width(Length::Fill)
            .padding([5, 8])
            .on_press(Msg::SelectChannel(c.clone()))
            .style(self.sidebar_button_style(selected, color))
            .into()
    }

    /// Avatar with Discord's status dot in the corner.
    fn status_avatar(&self, u: &User, size: f32, status: &str, edge: Color) -> Element<'_, Msg> {
        let face = self.avatar(u, size);
        let dot_color = status_color(status);
        let d = size * 0.38;
        let dot = container(Space::new())
            .width(Length::Fixed(d))
            .height(Length::Fixed(d))
            .style(move |_| container::Style {
                background: Some(Background::Color(dot_color)),
                border: Border {
                    color: edge,
                    width: 2.0,
                    radius: (d / 2.0).into(),
                },
                ..Default::default()
            });
        stack![
            face,
            container(dot)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(iced::alignment::Horizontal::Right)
                .align_y(iced::alignment::Vertical::Bottom)
        ]
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .into()
    }

    fn avatar(&self, u: &User, size: f32) -> Element<'_, Msg> {
        match self.images.get(&u.avatar_url()) {
            Some(h) => image(h.clone())
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .border_radius(size / 2.0)
                .into(),
            None => letter_avatar(
                &u.id,
                &u.display().chars().take(1).collect::<String>().to_uppercase(),
                size,
            ),
        }
    }

    fn user_panel(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let name = self
            .me
            .as_ref()
            .map(|u| u.display().to_string())
            .unwrap_or_default();
        let connected = self.gw.is_some();

        let custom = self.setting("custom_rpc").trim().to_string();
        let playing: Option<(String, Option<Handle>)> = if self.on("custom_rpc") && !custom.is_empty()
        {
            Some((format!("Playing {custom}"), None))
        } else if self.report_games {
            self.game.as_ref().map(|g| {
                let icon = g
                    .icon_url
                    .as_ref()
                    .and_then(|u| self.images.get(u))
                    .or_else(|| g.exe_path.as_ref().and_then(|p| self.app_icons.get(p)))
                    .cloned();
                (format!("Playing {}", g.name), icon)
            })
        } else {
            None
        };

        let subtitle: Element<'_, Msg> = match playing {
            Some((label, icon)) => {
                let mut r = row![].spacing(5).align_y(Alignment::Center);
                // Always show something: the real icon, or a lettered tile.
                match icon {
                    Some(h) => {
                        r = r.push(
                            image(h)
                                .width(Length::Fixed(16.0))
                                .height(Length::Fixed(16.0))
                                .border_radius(4.0),
                        );
                    }
                    None => {
                        r = r.push(app_tile(label.trim_start_matches("Playing "), 16.0));
                    }
                }
                r.push(text(label).size(ts(12.0)).color(p.green)).into()
            }
            None => text(if connected {
                "Online".to_string()
            } else {
                self.gw_status.clone()
            })
            .size(ts(12.0))
            .color(p.muted)
            .into(),
        };

        let info = column![text(name).size(ts(14.0)).font(bold()).color(p.header), subtitle]
            .spacing(2)
            .width(Length::Fill);

        let status = if connected { "online" } else { "offline" };
        let face: Element<'_, Msg> = match &self.me {
            Some(u) => self.status_avatar(u, 36.0, status, p.panel),
            None => letter_avatar("0", "?", 36.0),
        };

        let top = row![
            face,
            info,
            button(text("Settings").size(ts(12.0)).color(p.text))
                .padding([5, 9])
                .on_press(Msg::OpenSettings)
                .style(move |_, status| {
                    let base = if matches!(status, button::Status::Hovered) {
                        p.hover
                    } else {
                        p.selected
                    };
                    button::Style {
                        background: Some(Background::Color(base)),
                        text_color: p.text,
                        border: border::rounded(6),
                        ..Default::default()
                    }
                }),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        container(
            container(top)
                .padding(10)
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.panel)),
                    border: border::rounded(8),
                    ..Default::default()
                }),
        )
        .padding(8)
        .width(Length::Fill)
        .into()
    }

    fn friends_view(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let tab = |label: &'static str, t: HomeTab| {
            let sel = self.home_tab == t;
            button(text(label).size(ts(15.0)).color(if sel { p.header } else { p.muted }))
                .padding([4, 12])
                .on_press(Msg::SetHomeTab(t))
                .style(move |_, st| {
                    let bgc = if sel {
                        Some(p.selected)
                    } else if matches!(st, button::Status::Hovered) {
                        Some(p.hover)
                    } else {
                        None
                    };
                    button::Style {
                        background: bgc.map(Background::Color),
                        text_color: p.text,
                        border: border::rounded(6),
                        ..Default::default()
                    }
                })
        };

        let header = container(
            row![
                text("Friends").size(ts(16.0)).font(bold()).color(p.header),
                tab("Online", HomeTab::Online),
                tab("All", HomeTab::All),
                tab("Pending", HomeTab::Pending),
                tab("Blocked", HomeTab::Blocked),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding([12, 16])
        .width(Length::Fill)
        .style(move |_| container::Style {
            border: Border {
                color: p.rail,
                width: 1.0,
                ..Border::default()
            },
            ..Default::default()
        });

        // A row without status or actions (pending requests and blocked users).
        let plain_row = |u: &User, sub: &str| -> Element<'_, Msg> {
            container(
                row![
                    self.avatar(u, 36.0),
                    column![
                        text(u.display().to_string()).size(ts(16.0)).font(bold()).color(p.header),
                        text(sub.to_string()).size(ts(13.0)).color(p.muted),
                    ]
                    .spacing(1),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding([10, 12])
            .into()
        };

        let mut list = Column::new().spacing(2).padding([8, 16]);
        match self.home_tab {
            HomeTab::Pending => {
                list = list.push(
                    container(
                        text(format!("Pending - {}", self.pending.len())).size(ts(13.0)).color(p.muted),
                    )
                    .padding([8, 0]),
                );
                if self.pending.is_empty() {
                    list = list.push(
                        text("There are no pending friend requests.").size(ts(14.0)).color(p.muted),
                    );
                }
                for (kind, u) in &self.pending {
                    let sub = if *kind == 3 {
                        "Incoming Friend Request"
                    } else {
                        "Outgoing Friend Request"
                    };
                    list = list.push(plain_row(u, sub));
                }
            }
            HomeTab::Blocked => {
                list = list.push(
                    container(
                        text(format!("Blocked - {}", self.blocked.len())).size(ts(13.0)).color(p.muted),
                    )
                    .padding([8, 0]),
                );
                if self.blocked.is_empty() {
                    list = list.push(text("You haven't blocked anyone.").size(ts(14.0)).color(p.muted));
                }
                for u in &self.blocked {
                    list = list.push(plain_row(u, "Blocked"));
                }
            }
            HomeTab::Online | HomeTab::All => {
                let shown: Vec<&User> = self
                    .friends
                    .iter()
                    .filter(|u| {
                        self.home_tab == HomeTab::All
                            || self.presence.get(&u.id).is_some_and(|i| i.online())
                    })
                    .collect();
                let title = if self.home_tab == HomeTab::Online {
                    format!("Online - {}", shown.len())
                } else {
                    format!("All friends - {}", shown.len())
                };
                list = list.push(container(text(title).size(ts(13.0)).color(p.muted)).padding([8, 0]));
                if shown.is_empty() {
                    list = list.push(
                        text(if self.friends.is_empty() {
                            "No friends to show yet."
                        } else {
                            "Nobody is online right now."
                        })
                        .size(ts(14.0))
                        .color(p.muted),
                    );
                }
                for u in shown {
                    let info = self.presence.get(&u.id);
                    let status = info.map(|i| i.status.as_str()).unwrap_or("offline");
                    let sub = info
                        .and_then(|i| i.activity.clone())
                        .unwrap_or_else(|| {
                            info.map(|i| i.status_text()).unwrap_or("Offline").to_string()
                        });
                    let mut name_row = row![
                        text(u.display().to_string()).size(ts(16.0)).font(bold()).color(p.header),
                        text(u.username.clone()).size(ts(13.0)).color(p.muted),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center);
                    if self.on("platform_indicators") {
                        if let Some(ic) = self.platform_icons(&u.id) {
                            name_row = name_row.push(ic);
                        }
                    }
                    let content = row![
                        self.status_avatar(u, 36.0, status, p.chat),
                        column![name_row, text(sub).size(ts(13.0)).color(p.muted)]
                            .spacing(1)
                            .width(Length::Fill),
                        text("Message").size(ts(13.0)).color(p.muted),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center);
                    list = list.push(
                        button(content)
                            .width(Length::Fill)
                            .padding([10, 12])
                            .on_press(Msg::OpenDm(u.id.clone()))
                            .style(move |_, st| button::Style {
                                background: matches!(st, button::Status::Hovered)
                                    .then(|| Background::Color(p.hover)),
                                text_color: p.text,
                                border: border::rounded(8),
                                ..Default::default()
                            }),
                    );
                }
            }
        }

        let divider = self.divider(Panel::Right);
        let body = row![
            scrollable(list).width(Length::Fill).height(Length::Fill),
            divider,
            self.active_now()
        ];

        container(column![header, body])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(bg(p.chat))
            .into()
    }

    /// "Active Now": friends who are doing something right now.
    fn active_now(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let mut col = Column::new()
            .spacing(12)
            .push(text("Active Now").size(ts(20.0)).font(bold()).color(p.header));

        let active: Vec<(&User, &PresenceInfo)> = self
            .friends
            .iter()
            .filter_map(|u| {
                self.presence
                    .get(&u.id)
                    .filter(|i| i.online() && i.activity.is_some())
                    .map(|i| (u, i))
            })
            .collect();

        if active.is_empty() {
            col = col.push(
                column![
                    text("It's quiet for now...").size(ts(16.0)).font(bold()).color(p.header),
                    text("When a friend starts an activity, like playing a game, we'll show it here!")
                        .size(ts(13.0))
                        .color(p.muted),
                ]
                .spacing(6),
            );
        }
        for (u, info) in active {
            col = col.push(
                container(
                    row![
                        self.status_avatar(u, 40.0, &info.status, p.sidebar),
                        column![
                            text(u.display().to_string()).size(ts(15.0)).font(bold()).color(p.header),
                            text(info.activity.clone().unwrap_or_default())
                                .size(ts(13.0))
                                .color(p.muted),
                        ]
                        .spacing(2),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .padding(12)
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.sidebar)),
                    border: border::rounded(8),
                    ..Default::default()
                }),
            );
        }

        container(col)
            .width(Length::Fixed(self.right_w))
            .height(Length::Fill)
            .padding(20)
            .into()
    }

    /// Status-colored Desktop / Mobile / Web / game icons, like Vencord's PlatformIndicators.
    fn platform_icons<'a>(&self, user_id: &str) -> Option<Element<'a, Msg>> {
        let info = self.presence.get(user_id).filter(|i| i.online())?;
        let c = status_color(&info.status);
        let mut r = row![].spacing(4).align_y(Alignment::Center);
        let mut any = false;
        for (on, icon) in [
            (info.platforms.desktop, icons::Icon::Desktop),
            (info.platforms.mobile, icons::Icon::Mobile),
            (info.platforms.web, icons::Icon::Web),
            (info.playing, icons::Icon::Game),
        ] {
            if on {
                r = r.push(icons::icon(icon, 17.0, c));
                any = true;
            }
        }
        any.then(|| r.into())
    }

    fn join_row<'a>(&'a self, m: &'a Message, now: &chrono::DateTime<Local>) -> Element<'a, Msg> {
        let p = self.palette;
        let stamp = m
            .local_time()
            .map(|t| model::group_stamp(&t, now, self.on("clock24")))
            .unwrap_or_default();
        container(
            row![
                container(text("->").size(ts(16.0)).font(bold()).color(p.green))
                    .width(Length::Fixed(40.0))
                    .center_x(Length::Fixed(40.0)),
                row![
                    text(m.author.display().to_string())
                        .size(ts(16.0))
                        .font(bold())
                        .color(p.header),
                    text(" joined the server.").size(ts(16.0)).color(p.muted),
                    text(format!("   {stamp}")).size(ts(12.0)).color(p.muted),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(14)
            .align_y(Alignment::Center),
        )
        .padding([6, 0])
        .into()
    }

    fn chat(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let Some(ch) = &self.current else {
            return container(
                text("Select a channel to start chatting")
                    .size(ts(18.0))
                    .color(p.muted),
            )
            .center(Length::Fill)
            .style(bg(p.chat))
            .into();
        };

        let title = if ch.is_dm() {
            format!("@ {}", ch.label())
        } else {
            format!("# {}", ch.label())
        };
        let header = container(text(title.clone()).size(ts(16.0)).font(bold()).color(p.header))
            .padding([14, 16])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(p.chat)),
                border: Border {
                    color: p.rail,
                    width: 1.0,
                    ..Border::default()
                },
                ..Default::default()
            });

        let body: Element<'_, Msg> = match self.messages.get(&ch.id) {
            Some(list) => {
                let mut col = Column::new().spacing(2).padding([8, 16]);

                if self.exhausted.contains(&ch.id) {
                    col = col.push(
                        column![
                            text(format!("Welcome to {title}!"))
                                .size(ts(26.0))
                                .font(bold())
                                .color(p.header),
                            text("This is the beginning of the conversation.")
                                .size(ts(14.0))
                                .color(p.muted),
                        ]
                        .spacing(6)
                        .padding([24, 0]),
                    );
                } else if self.loading_older.contains(&ch.id) {
                    col = col.push(
                        container(text("Loading older messages...").size(ts(13.0)).color(p.muted))
                            .center_x(Length::Fill)
                            .padding(8),
                    );
                }

                let now = Local::now();
                let mut prev: Option<&Message> = None;
                for m in list {
                    let time = m.local_time();
                    let day_changed = match (prev.and_then(|p| p.local_time()), time) {
                        (Some(a), Some(b)) => a.date_naive() != b.date_naive(),
                        (None, Some(_)) => true,
                        _ => false,
                    };
                    if day_changed {
                        if let Some(t) = &time {
                            col = col.push(day_divider(p, &model::day_label(t)));
                        }
                    }
                    let group_start = day_changed
                        || m.referenced_message.is_some()
                        || match prev {
                            None => true,
                            Some(pm) => {
                                pm.author.id != m.author.id
                                    || match (pm.local_time(), time) {
                                        (Some(a), Some(b)) => {
                                            (b - a).num_minutes() >= GROUP_GAP_MINUTES
                                        }
                                        _ => true,
                                    }
                            }
                        };
                    col = col.push(self.message_view(m, group_start, &now));
                    prev = Some(m);
                }
                scrollable(col)
                    .anchor_bottom()
                    .on_scroll(Msg::Scrolled)
                    .height(Length::Fill)
                    .width(Length::Fill)
                    .into()
            }
            None => container(text("Loading messages...").color(p.muted))
                .center(Length::Fill)
                .into(),
        };

        let placeholder = format!("Message {title}");
        let input = container(
            text_input(&placeholder, &self.input)
                .on_input(Msg::InputChanged)
                .on_submit(Msg::Send)
                .padding(14)
                .size(ts(16.0))
                .style(input_style(p)),
        )
        .padding([0, 16]);

        let typing_line = self.typing_text(&ch.id);

        let mut col = Column::new().push(header).push(body);
        if let Some(e) = &self.chat_error {
            col = col.push(container(text(e.clone()).size(ts(13.0)).color(p.red)).padding([4, 16]));
        }
        col = col.push(input).push(
            container(text(typing_line).size(ts(12.0)).color(p.muted))
                .padding([2, 16])
                .height(Length::Fixed(22.0)),
        );

        container(col)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(bg(p.chat))
            .into()
    }

    fn typing_text(&self, channel_id: &str) -> String {
        let names: Vec<&str> = self
            .typing
            .get(channel_id)
            .map(|v| v.iter().map(|(_, n, _)| n.as_str()).collect())
            .unwrap_or_default();
        match names.as_slice() {
            [] => String::new(),
            [a] => format!("{a} is typing..."),
            [a, b] => format!("{a} and {b} are typing..."),
            _ => "Several people are typing...".into(),
        }
    }

    fn rich(&self, spans: &[markdown::Span], size: f32) -> Element<'static, Msg> {
        let p = self.palette;
        let items: Vec<iced::widget::text::Span<'static, String, Font>> = spans
            .iter()
            .map(|s| {
                let mut f = Font::DEFAULT;
                if s.style.bold {
                    f.weight = Weight::Bold;
                }
                if s.style.italic {
                    f.style = font::Style::Italic;
                }
                let mut sp = span::<String, Font>(s.text.clone())
                    .font(f)
                    .color(p.text)
                    .underline(s.style.underline)
                    .strikethrough(s.style.strike);
                if s.code {
                    sp = sp
                        .font(Font::MONOSPACE)
                        .background(Background::Color(p.panel))
                        .padding([0, 4]);
                }
                if s.link {
                    sp = sp.color(p.link).link(s.text.clone());
                }
                if s.mention {
                    sp = sp
                        .color(lighten(p.accent))
                        .background(Background::Color(Color { a: 0.25, ..p.accent }))
                        .padding([0, 2]);
                }
                sp
            })
            .collect();
        rich_text(items)
            .on_link_click(Msg::OpenLink)
            .size(size)
            .into()
    }

    fn message_view<'a>(
        &'a self,
        m: &'a Message,
        group_start: bool,
        now: &chrono::DateTime<Local>,
    ) -> Element<'a, Msg> {
        let p = self.palette;
        if m.kind == 7 {
            return self.join_row(m, now);
        }
        let mentioned = &m.mentions;
        let content = markdown::resolve_tokens(
            &m.content,
            |id| {
                mentioned
                    .iter()
                    .find(|u| u.id == id)
                    .map(|u| u.display().to_string())
                    .or_else(|| {
                        self.me
                            .as_ref()
                            .filter(|u| u.id == id)
                            .map(|u| u.display().to_string())
                    })
            },
            |id| {
                self.channels
                    .values()
                    .flatten()
                    .find(|c| c.id == id)
                    .and_then(|c| c.name.clone())
            },
        );

        let mut body = Column::new().spacing(2).width(Length::Fill);

        if group_start {
            let stamp = m
                .local_time()
                .map(|t| model::group_stamp(&t, now, self.on("clock24")))
                .unwrap_or_default();
            let mut head = row![
                text(m.author.display().to_string())
                    .size(ts(15.0))
                    .font(bold())
                    .color(p.header),
                text(stamp).size(ts(11.0)).color(p.muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if self.on("show_me_your_name") && m.author.display() != m.author.username {
                head = head.push(
                    text(format!("({})", m.author.username))
                        .size(ts(11.0))
                        .color(p.muted),
                );
            }
            if self.on("force_owner_crown") {
                let is_owner = match &self.section {
                    Section::Guild(g) => self.owners.get(g).is_some_and(|o| *o == m.author.id),
                    Section::Home => false,
                };
                if is_owner {
                    head = head.push(icons::icon(
                        icons::Icon::Crown,
                        19.0,
                        Color::from_rgb8(250, 166, 26),
                    ));
                }
            }
            if self.on("platform_indicators") {
                if let Some(ic) = self.platform_icons(&m.author.id) {
                    head = head.push(ic);
                }
            }
            if m.deleted {
                head = head.push(text("(deleted)").size(ts(11.0)).color(p.red));
            }
            body = body.push(head);
        }

        for block in markdown::parse(&content) {
            match block {
                Block::Text(spans) => {
                    if !spans.is_empty() {
                        body = body.push(self.rich(&spans, ts(16.0)));
                    }
                }
                Block::Quote(spans) => {
                    body = body.push(
                        row![
                            container(Space::new())
                                .width(Length::Fixed(4.0))
                                .height(Length::Fill)
                                .style(bg(p.selected)),
                            self.rich(&spans, ts(16.0)),
                        ]
                        .spacing(10),
                    );
                }
                Block::Code(code) => {
                    body = body.push(
                        container(text(code).font(Font::MONOSPACE).size(ts(13.0)).color(p.text))
                            .padding(8)
                            .width(Length::Fill)
                            .style(move |_| container::Style {
                                background: Some(Background::Color(p.panel)),
                                border: Border {
                                    color: p.rail,
                                    width: 1.0,
                                    radius: 4.0.into(),
                                },
                                ..Default::default()
                            }),
                    );
                }
            }
        }
        if m.edited_timestamp.is_some() && !m.content.is_empty() {
            body = body.push(text("(edited)").size(ts(10.0)).color(p.muted));
        }

        for a in &m.attachments {
            if a.is_image() {
                let (w, h) = a.display_size();
                match self.media.get(&a.thumb_url()) {
                    Some(handle) => {
                        body = body.push(
                            image(handle.clone())
                                .width(Length::Fixed(w))
                                .height(Length::Fixed(h))
                                .border_radius(6.0),
                        );
                    }
                    None => {
                        let ph = h.min(120.0);
                        body = body.push(
                            container(
                                text(format!("Loading {}...", a.filename))
                                    .size(ts(12.0))
                                    .color(p.muted),
                            )
                            .width(Length::Fixed(w))
                            .height(Length::Fixed(ph))
                            .center_y(Length::Fixed(ph))
                            .padding(8)
                            .style(bg(p.panel)),
                        );
                    }
                }
            } else {
                body = body.push(
                    button(text(a.filename.clone()).size(ts(14.0)).color(p.link))
                        .padding([8, 12])
                        .on_press(Msg::OpenLink(a.url.clone()))
                        .style(move |_, _| button::Style {
                            background: Some(Background::Color(p.sidebar)),
                            text_color: p.link,
                            border: Border {
                                color: p.rail,
                                width: 1.0,
                                radius: 6.0.into(),
                            },
                            ..Default::default()
                        }),
                );
            }
        }

        if !m.reactions.is_empty() {
            let mut chips = row![].spacing(6);
            for r in &m.reactions {
                let label = match (&r.emoji.id, &r.emoji.name) {
                    (Some(_), Some(n)) => format!(":{n}:"),
                    (_, Some(n)) => n.clone(),
                    _ => "?".into(),
                };
                let mine = r.me;
                chips = chips.push(
                    container(
                        row![
                            text(label).size(ts(14.0)).color(p.text),
                            text(r.count.to_string()).size(ts(13.0)).color(if mine {
                                lighten(p.accent)
                            } else {
                                p.muted
                            }),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(Background::Color(if mine {
                            Color { a: 0.25, ..p.accent }
                        } else {
                            p.input
                        })),
                        border: Border {
                            color: if mine { p.accent } else { Color::TRANSPARENT },
                            width: 1.0,
                            radius: 8.0.into(),
                        },
                        ..Default::default()
                    }),
                );
            }
            body = body.push(container(chips).padding([4, 0]));
        }

        let gutter: Element<'a, Msg> = if group_start {
            self.avatar(&m.author, 40.0)
        } else {
            Space::new().width(Length::Fixed(40.0)).into()
        };

        let mut outer = Column::new();
        if group_start {
            if let Some(r) = &m.referenced_message {
                let who = r
                    .author
                    .as_ref()
                    .map(|u| u.display().to_string())
                    .unwrap_or_else(|| "Unknown".into());
                let mut preview: String = r.content.replace('\n', " ").chars().take(90).collect();
                if preview.is_empty() && !r.attachments.is_empty() {
                    preview = "Click to see attachment".into();
                }
                let face: Element<'a, Msg> = match r.author.as_ref() {
                    Some(u) => self.avatar(u, 16.0),
                    None => Space::new().width(Length::Fixed(16.0)).into(),
                };
                outer = outer.push(
                    row![
                        Space::new().width(Length::Fixed(54.0)),
                        face,
                        text(format!("@{who}")).size(ts(13.0)).font(bold()).color(p.muted),
                        text(preview).size(ts(13.0)).color(p.muted),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                );
            }
        }
        let top_pad = if group_start { 10.0 } else { 0.0 };
        outer = outer.push(row![gutter, body].spacing(14));
        let tint = m.deleted;
        container(outer)
            .padding(iced::Padding::ZERO.top(top_pad))
            .style(move |_| container::Style {
                background: tint.then(|| Background::Color(Color { a: 0.12, ..p.red })),
                ..Default::default()
            })
            .into()
    }

    // ---- settings ------------------------------------------------------------------

    fn settings_view(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let tab_btn = |label: &'static str, tab: SettingsTab| {
            let selected = self.settings_tab == tab;
            button(text(label).size(ts(14.0)).color(if selected { p.header } else { p.muted }))
                .padding([8, 14])
                .on_press(Msg::SetTab(tab))
                .style(move |_, status| {
                    let bgc = if selected {
                        Some(p.selected)
                    } else if matches!(status, button::Status::Hovered) {
                        Some(p.hover)
                    } else {
                        None
                    };
                    button::Style {
                        background: bgc.map(Background::Color),
                        text_color: p.text,
                        border: border::rounded(4),
                        ..Default::default()
                    }
                })
        };

        let header = container(
            row![
                text("Settings").size(ts(18.0)).font(bold()).color(p.header),
                Space::new().width(Length::Fill),
                button(text("Close").size(ts(13.0)).color(Color::WHITE))
                    .padding([6, 14])
                    .on_press(Msg::CloseSettings)
                    .style(move |_, s| solid_button(p.accent, s)),
            ]
            .align_y(Alignment::Center),
        )
        .padding([12, 16])
        .width(Length::Fill)
        .style(move |_| container::Style {
            border: Border {
                color: p.rail,
                width: 1.0,
                ..Border::default()
            },
            ..Default::default()
        });

        let tabs = row![
            tab_btn("Appearance", SettingsTab::Appearance),
            tab_btn("Plugins", SettingsTab::Plugins),
            tab_btn("Account", SettingsTab::Account),
        ]
        .spacing(6)
        .padding([10, 16]);

        let content: Element<'_, Msg> = match self.settings_tab {
            SettingsTab::Appearance => self.appearance_tab(),
            SettingsTab::Plugins => self.plugins_tab(),
            SettingsTab::Account => self.account_tab(),
        };

        container(column![
            header,
            tabs,
            scrollable(container(content).padding([6, 16])).height(Length::Fill)
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(bg(p.chat))
        .into()
    }

    fn appearance_tab(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let pct = |v: f32| format!("{}%", (v * 100.0).round() as i32);
        let mut col = Column::new()
            .spacing(6)
            .push(text("Size and layout").size(ts(14.0)).font(bold()).color(p.header))
            .push(
                row![
                    text("Text size").size(ts(14.0)).color(p.text).width(Length::Fixed(110.0)),
                    slider(0.7..=1.6, self.text_scale, Msg::TextScale)
                        .step(0.05_f32)
                        .on_release(Msg::SaveLayout)
                        .width(Length::Fixed(260.0)),
                    text(pct(self.text_scale)).size(ts(13.0)).color(p.muted),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .push(
                row![
                    text("Interface size").size(ts(14.0)).color(p.text).width(Length::Fixed(110.0)),
                    slider(0.7..=1.6, self.ui_scale_pending, Msg::UiScalePreview)
                        .step(0.05_f32)
                        .on_release(Msg::UiScaleApply)
                        .width(Length::Fixed(260.0)),
                    text(pct(self.ui_scale_pending)).size(ts(13.0)).color(p.muted),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .push(
                text("Drag the thin edge between panels to make the side panels wider or narrower. \
                      Interface size applies when you let go of the slider.")
                    .size(ts(12.0))
                    .color(p.muted),
            )
            .push(
                button(text("Reset size and layout").size(ts(13.0)).color(Color::WHITE))
                    .padding([6, 12])
                    .on_press(Msg::ResetLayout)
                    .style(move |_, st| solid_button(p.accent, st)),
            )
            .push(Space::new().height(Length::Fixed(14.0)))
            .push(text("Color theme").size(ts(14.0)).font(bold()).color(p.header));
        for t in &self.themes {
            let selected = t.name == self.theme_name;
            let pal = t.palette;
            let swatch = |c: Color| {
                container(Space::new())
                    .width(Length::Fixed(22.0))
                    .height(Length::Fixed(22.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(c)),
                        border: Border {
                            color: Color {
                                a: 0.3,
                                ..Color::WHITE
                            },
                            width: 1.0,
                            radius: 11.0.into(),
                        },
                        ..Default::default()
                    })
            };
            col = col.push(
                button(
                    row![
                        swatch(pal.rail),
                        swatch(pal.sidebar),
                        swatch(pal.chat),
                        swatch(pal.accent),
                        text(t.name.clone()).size(ts(14.0)).color(p.text),
                        Space::new().width(Length::Fill),
                        text(if selected { "Selected" } else { "" })
                            .size(ts(12.0))
                            .color(p.green),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([8, 12])
                .on_press(Msg::SetTheme(t.name.clone()))
                .style(move |_, status| {
                    let bgc = if selected {
                        p.selected
                    } else if matches!(status, button::Status::Hovered) {
                        p.hover
                    } else {
                        p.sidebar
                    };
                    button::Style {
                        background: Some(Background::Color(bgc)),
                        text_color: p.text,
                        border: Border {
                            color: if selected {
                                p.accent
                            } else {
                                Color::TRANSPARENT
                            },
                            width: 1.0,
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    }
                }),
            );
        }
        col = col
            .push(Space::new().height(Length::Fixed(10.0)))
            .push(
                row![
                    button(text("Open themes folder").size(ts(13.0)).color(Color::WHITE))
                        .padding([6, 12])
                        .on_press(Msg::OpenThemesFolder)
                        .style(move |_, s| solid_button(p.accent, s)),
                    button(text("Reload themes").size(ts(13.0)).color(Color::WHITE))
                        .padding([6, 12])
                        .on_press(Msg::ReloadThemes)
                        .style(move |_, s| solid_button(p.accent, s)),
                ]
                .spacing(8),
            )
            .push(
                text(
                    "Drop BetterDiscord / Vencord theme files (.theme.css) or JSON themes into the \
                     themes folder, then press Reload. CSS themes are imported by reading their \
                     color variables, so layout-changing CSS is ignored.",
                )
                .size(ts(12.0))
                .color(p.muted),
            );
        col.into()
    }

    fn plugins_tab(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let filter = self.plugin_filter.to_lowercase();
        let enabled_count = self.enabled.len();

        let mut col = Column::new().spacing(8).push(
            row![
                text("Plugins").size(ts(14.0)).font(bold()).color(p.header),
                text(format!("{enabled_count} enabled, all off by default"))
                    .size(ts(12.0))
                    .color(p.muted),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
        col = col.push(
            text_input("Search plugins", &self.plugin_filter)
                .on_input(Msg::PluginFilter)
                .padding(8)
                .style(input_style(p)),
        );

        for info in plugins::PLUGINS.iter().filter(|i| {
            filter.is_empty()
                || i.name.to_lowercase().contains(&filter)
                || i.desc.to_lowercase().contains(&filter)
        }) {
            let on = self.on(info.id);
            let id = info.id.to_string();
            let mut card = Column::new().spacing(6).push(
                checkbox(on)
                    .label(info.name)
                    .on_toggle(move |v| Msg::TogglePlugin(id.clone(), v))
                    .text_size(15),
            );
            card = card.push(text(info.desc).size(ts(12.0)).color(p.muted));
            if let (true, Some(hint)) = (on, info.setting) {
                let sid = info.id.to_string();
                let mut input = text_input(hint, self.setting(info.id))
                    .on_input(move |v| Msg::PluginSetting(sid.clone(), v))
                    .padding(8)
                    .style(input_style(p));
                if info.id == "custom_rpc" {
                    input = input.on_submit(Msg::ApplyRpc);
                }
                card = card.push(input);
            }
            col = col.push(
                container(card)
                    .padding(10)
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(p.sidebar)),
                        border: Border {
                            color: if on { p.accent } else { Color::TRANSPARENT },
                            width: 1.0,
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    }),
            );
        }
        col = col.push(
            text(
                "Vencord and BetterDiscord plugins are JavaScript that patch Discord's web app, \
                 so they can't run here. Useful ones are reimplemented in Rust instead. A disabled \
                 plugin is skipped entirely.",
            )
            .size(ts(12.0))
            .color(p.muted),
        );
        col.into()
    }

    fn account_tab(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let name = self
            .me
            .as_ref()
            .map(|u| format!("Signed in as {} ({})", u.display(), u.username))
            .unwrap_or_default();
        column![
            text(name).size(ts(14.0)).color(p.text),
            checkbox(self.report_games)
                .label("Share game activity (Playing ...)")
                .on_toggle(Msg::ToggleGames)
                .text_size(14),
            button(text("Log out").size(ts(13.0)).color(Color::WHITE))
                .padding([6, 14])
                .on_press(Msg::Logout)
                .style(move |_, s| solid_button(p.red, s)),
        ]
        .spacing(12)
        .into()
    }
}

async fn bootstrap(api: Api) -> Result<Bootstrap, String> {
    let me = api.me().await.map_err(|e| e.to_string())?;
    let guilds = api.guilds().await.map_err(|e| e.to_string())?;
    let dms = api.dms().await.unwrap_or_default();
    Ok(Bootstrap { me, guilds, dms })
}

// ---- view helpers ------------------------------------------------------------------

fn bold() -> Font {
    Font {
        weight: Weight::Bold,
        ..Font::DEFAULT
    }
}

/// Colored lettered square used when an app has no icon we could find.
fn app_tile<'a>(name: &str, size: f32) -> Element<'a, Msg> {
    let color = avatar_color(name);
    let letter: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
    container(text(letter).size(size * 0.62).color(Color::WHITE))
        .center(Length::Fixed(size))
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            border: border::rounded(4),
            ..Default::default()
        })
        .into()
}

fn status_color(status: &str) -> Color {
    match status {
        "online" => Color::from_rgb8(35, 165, 90),
        "idle" => Color::from_rgb8(240, 178, 50),
        "dnd" => Color::from_rgb8(237, 66, 69),
        _ => Color::from_rgb8(128, 132, 142),
    }
}

fn lighten(c: Color) -> Color {
    Color::from_rgb(
        c.r + (1.0 - c.r) * 0.45,
        c.g + (1.0 - c.g) * 0.45,
        c.b + (1.0 - c.b) * 0.45,
    )
}

fn bg(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(color)),
        ..Default::default()
    }
}

fn input_style(p: Palette) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, _| text_input::Style {
        background: Background::Color(p.input),
        border: border::rounded(8),
        icon: p.muted,
        placeholder: p.muted,
        value: p.text,
        selection: Color { a: 0.4, ..p.accent },
    }
}

fn solid_button(color: Color, status: button::Status) -> button::Style {
    let shade = match status {
        button::Status::Hovered | button::Status::Pressed => 0.85,
        _ => 1.0,
    };
    button::Style {
        background: Some(Background::Color(Color::from_rgb(
            color.r * shade,
            color.g * shade,
            color.b * shade,
        ))),
        text_color: Color::WHITE,
        border: border::rounded(4),
        ..Default::default()
    }
}

fn initials(name: &str) -> String {
    let s: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(3)
        .collect();
    if s.is_empty() {
        name.chars().take(1).collect()
    } else {
        s
    }
}

fn avatar_color(id: &str) -> Color {
    const COLORS: [Color; 6] = [
        Color::from_rgb8(88, 101, 242),
        Color::from_rgb8(35, 165, 90),
        Color::from_rgb8(240, 178, 50),
        Color::from_rgb8(235, 69, 158),
        Color::from_rgb8(237, 66, 69),
        Color::from_rgb8(26, 188, 156),
    ];
    let n: u64 = id
        .bytes()
        .fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64));
    COLORS[(n % COLORS.len() as u64) as usize]
}

fn letter_avatar<'a>(id: &str, letter: &str, size: f32) -> Element<'a, Msg> {
    let color = avatar_color(id);
    container(
        text(letter.to_string())
            .size(size * 0.45)
            .color(Color::WHITE),
    )
    .center(Length::Fixed(size))
    .style(move |_| container::Style {
        background: Some(Background::Color(color)),
        border: border::rounded(size / 2.0),
        ..Default::default()
    })
    .into()
}

enum RailIcon {
    Text(String),
    Image(Handle),
}

fn rail_button<'a>(
    p: Palette,
    icon: RailIcon,
    selected: bool,
    unread: bool,
    msg: Msg,
) -> Element<'a, Msg> {
    let pill_h = if selected {
        36.0
    } else if unread {
        8.0
    } else {
        0.0
    };
    let pill = container(Space::new())
        .width(Length::Fixed(4.0))
        .height(Length::Fixed(pill_h))
        .style(move |_| container::Style {
            background: Some(Background::Color(p.header)),
            border: border::rounded(2),
            ..Default::default()
        });

    let face: Element<'a, Msg> = match icon {
        RailIcon::Text(label) => container(text(label).size(ts(15.0)).color(if selected {
            Color::WHITE
        } else {
            p.text
        }))
        .center(Length::Fixed(48.0))
        .into(),
        RailIcon::Image(h) => image(h)
            .width(Length::Fixed(48.0))
            .height(Length::Fixed(48.0))
            .border_radius(if selected { 16.0 } else { 24.0 })
            .into(),
    };

    let btn = button(face).padding(0).on_press(msg).style(move |_, status| {
        let hovered = matches!(status, button::Status::Hovered);
        let radius = if selected || hovered { 16.0 } else { 24.0 };
        let color = if selected || hovered { p.accent } else { p.chat };
        button::Style {
            background: Some(Background::Color(color)),
            text_color: Color::WHITE,
            border: border::rounded(radius),
            ..Default::default()
        }
    });

    row![pill, Space::new().width(Length::Fixed(8.0)), btn]
        .align_y(Alignment::Center)
        .into()
}

fn day_divider<'a>(p: Palette, label: &str) -> Element<'a, Msg> {
    let line = || {
        container(Space::new())
            .width(Length::Fill)
            .height(Length::Fixed(1.0))
            .style(bg(p.selected))
    };
    container(
        row![
            line(),
            text(label.to_string()).size(ts(12.0)).font(bold()).color(p.muted),
            line()
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([14, 0])
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(id: &str, kind: u8, name: &str, parent: Option<&str>, pos: i32) -> Channel {
        Channel {
            id: id.into(),
            kind,
            name: Some(name.into()),
            position: Some(pos),
            parent_id: parent.map(String::from),
            recipients: vec![],
            last_message_id: None,
        }
    }

    #[test]
    fn channels_group_under_categories_and_hide_voice() {
        let chs = vec![
            ch("1", 4, "Text", None, 0),
            ch("2", 0, "general", Some("1"), 1),
            ch("3", 0, "memes", Some("1"), 0),
            ch("4", 2, "voice-lobby", Some("1"), 2),
            ch("5", 0, "welcome", None, 0),
            ch("6", 4, "Empty voice-only", None, 1),
            ch("7", 2, "talk", Some("6"), 0),
        ];
        let names: Vec<String> = channel_rows(&chs)
            .into_iter()
            .map(|r| match r {
                Row::Category { name, .. } => format!("[{name}]"),
                Row::Channel(c) => c.label(),
            })
            .collect();
        assert_eq!(names, ["welcome", "[Text]", "memes", "general"]);
    }

    #[test]
    fn dragging_resizes_and_clamps() {
        assert_eq!(drag_width(Panel::Sidebar, 240.0, 100.0, 140.0), 280.0);
        assert_eq!(drag_width(Panel::Sidebar, 240.0, 100.0, 900.0), 420.0);
        assert_eq!(drag_width(Panel::Right, 300.0, 800.0, 750.0), 350.0);
        assert_eq!(drag_width(Panel::Right, 300.0, 800.0, 1200.0), 220.0);
    }

    #[test]
    fn drag_messages_update_width_and_scale_applies() {
        let mut app = app_with_messages(1..=1);
        let _ = app.update(Msg::DragStart(Panel::Sidebar));
        let _ = app.update(Msg::DragMove(100.0)); // first move sets the anchor
        assert_eq!(app.sidebar_w, 240.0);
        let _ = app.update(Msg::DragMove(130.0));
        assert_eq!(app.sidebar_w, 270.0);
        let _ = app.update(Msg::DragEnd);
        assert!(app.drag.is_none());
        let _ = app.update(Msg::TextScale(1.5));
        assert_eq!(ts(10.0), 15.0);
        let _ = app.update(Msg::ResetLayout);
        assert_eq!((app.sidebar_w, ts(10.0)), (240.0, 10.0));
    }

    #[test]
    fn initials_work() {
        assert_eq!(initials("My Cool Server"), "MCS");
        assert_eq!(initials("Rust"), "R");
    }

    fn msg(id: u64, content: &str) -> Message {
        serde_json::from_value(serde_json::json!({
            "id": id.to_string(), "channel_id": "c1", "content": content,
            "timestamp": "2026-11-27T03:00:00.000000+00:00",
            "author": {"id": "1", "username": "alice"}
        }))
        .unwrap()
    }

    fn app_with_messages(ids: std::ops::RangeInclusive<u64>) -> App {
        let (mut app, _) = App::new();
        app.phase = Phase::Ready;
        app.current = Some(ch("c1", 0, "general", None, 0));
        app.messages
            .insert("c1".into(), ids.map(|i| msg(i, &format!("m{i}"))).collect());
        app
    }

    #[test]
    fn older_pages_are_prepended_in_order_without_duplicates() {
        let mut app = app_with_messages(100..=149);
        app.loading_older.insert("c1".into());
        let older: Vec<Message> = (49..=100).map(|i| msg(i, "old")).collect(); // 100 overlaps
        let _ = app.update(Msg::OlderLoaded("c1".into(), Ok(older)));
        let ids: Vec<u64> = app.messages["c1"]
            .iter()
            .map(|m| m.id.parse().unwrap())
            .collect();
        assert_eq!(ids.len(), 101);
        assert_eq!(ids.first(), Some(&49));
        assert!(ids.windows(2).all(|w| w[0] < w[1]), "ordering broke");
        assert!(!app.loading_older.contains("c1"));
        assert!(!app.exhausted.contains("c1")); // 52 returned >= page size
    }

    #[test]
    fn short_page_marks_channel_exhausted() {
        let mut app = app_with_messages(100..=149);
        let _ = app.update(Msg::OlderLoaded(
            "c1".into(),
            Ok((90..=99).map(|i| msg(i, "x")).collect()),
        ));
        assert!(app.exhausted.contains("c1"));
        assert_eq!(app.messages["c1"].len(), 60);
    }

    #[test]
    fn message_logger_keeps_deleted_messages() {
        let mut app = app_with_messages(1..=3);
        app.enabled.insert("message_logger".into());
        let _ = app.update(Msg::Gateway(GatewayEvent::MessageDelete {
            channel_id: "c1".into(),
            id: "2".into(),
        }));
        assert_eq!(app.messages["c1"].len(), 3);
        assert!(app.messages["c1"][1].deleted);

        app.enabled.remove("message_logger");
        let _ = app.update(Msg::Gateway(GatewayEvent::MessageDelete {
            channel_id: "c1".into(),
            id: "3".into(),
        }));
        assert_eq!(app.messages["c1"].len(), 2);
    }

    #[test]
    fn typing_indicator_text_and_clearing() {
        let mut app = app_with_messages(1..=1);
        let _ = app.update(Msg::Gateway(GatewayEvent::Typing {
            channel_id: "c1".into(),
            user_id: "7".into(),
            name: Some("Bob".into()),
        }));
        assert_eq!(app.typing_text("c1"), "Bob is typing...");
        // a message from the typist clears the indicator
        let mut m = msg(5, "hi");
        m.author.id = "7".into();
        let _ = app.update(Msg::Gateway(GatewayEvent::MessageCreate(m)));
        assert_eq!(app.typing_text("c1"), "");
    }
}
