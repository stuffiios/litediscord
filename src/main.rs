#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod api;
#[path = "auth/account_store.rs"]
mod account_store;
#[path = "ui/account_switcher.rs"]
mod account_switcher;
mod appicon;
#[cfg(windows)]
mod clipboard_media;
#[cfg(windows)]
mod screen_capture;
#[cfg(windows)]
mod screen_share;
#[cfg(windows)]
use screen_share::ScreenShare;
mod config;
mod emoji;
mod games;
mod audio;
mod gateway;
mod voice;
#[path = "ui/icons.rs"]
mod icons;
#[path = "ui/embed.rs"]
mod embed;
#[path = "ui/dm_chat.rs"]
mod dm_chat;
#[path = "ui/profile.rs"]
mod profile;
#[path = "ui/call.rs"]
mod call;
mod markdown;
mod model;
mod navigation;
mod nitro;
mod plugins;
mod theme;
mod typography;
mod toast;
#[cfg(windows)]
mod window_icon;

use api::{Api, PAGE_SIZE, StagedAttachment};
use chrono::Local;
use gateway::{GatewayCommand, GatewayEvent};
use navigation::{History, Route};
use iced::widget::image::Handle;
use iced::widget::scrollable::Viewport;
use iced::widget::{
    Column, Space, mouse_area, slider, stack, button, checkbox, column, container, image, rich_text, row, scrollable, span,
    text, text_editor, text_input,
};
use iced::{
    Alignment, Background, Border, Color, Element, Font, Length, Subscription, Task, Theme, border,
    font::{self, Weight},
};
use markdown::Block;
use gateway::{ListItem, ListMember, ListOp};
use model::{CH_CATEGORY, Channel, Guild, GuildEmoji, Message, PresenceInfo, User, snowflake};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use theme::{NamedTheme, Palette};
use typography::{FONT_BOLD, FONT_MONO, FONT_REGULAR, FONT_SEMIBOLD};
use tokio::sync::mpsc;

/// Text size multiplier, applied to every text through `ts()`.
static TEXT_SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0

fn ts(v: f32) -> f32 {
    f32::from_bits(TEXT_SCALE.load(Ordering::Relaxed)) * v
}

/// Cursor position and window size, tracked without triggering redraws.
static CURSOR_X: AtomicU32 = AtomicU32::new(0);
static CURSOR_Y: AtomicU32 = AtomicU32::new(0);
static WIN_W: AtomicU32 = AtomicU32::new(0x4490_c000); // 1150.0
static WIN_H: AtomicU32 = AtomicU32::new(0x4434_0000); // 720.0
static FOCUSED: AtomicBool = AtomicBool::new(true);
#[cfg(windows)]
static TASKBAR_COUNT: AtomicU32 = AtomicU32::new(0);

const RAIL_WIDTH: f32 = 70.0;
const RAIL_ICON_SIZE: f32 = 46.0;
const TITLE_HEIGHT: f32 = 34.0;
const ACTIVE_NOW_WIDTH: f32 = 346.0;
const DM_POP_DURATION: Duration = Duration::from_millis(190);
const DIVIDER_WIDTH: f32 = 4.0;
const CHAT_TEXT_SIZE: f32 = typography::MESSAGE_SIZE;
const LARGE_EMOJI_SIZE: f32 = 52.0;
const CHAT_LINE_HEIGHT: f32 = typography::MESSAGE_LINE_HEIGHT;
const WORKSPACE_HEADER_HEIGHT: f32 = 48.0;
const MESSAGE_AVATAR_SIZE: f32 = 36.0;
const MESSAGE_GAP: f32 = 12.0;
const MESSAGE_ACTION_WIDTH: f32 = 30.0;
const MESSAGE_ACTION_HEIGHT: f32 = 22.0;
const MESSAGE_ACTION_INSET: f32 = 1.0;
const MIN_CHAT_WIDTH: f32 = 460.0;

fn load_f(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}

fn talk_key(key: &iced::keyboard::Key) -> Option<audio::TalkKey> {
    use iced::keyboard::{Key, key::Named};
    match key {
        Key::Named(Named::F7) => Some(audio::TalkKey::F7),
        Key::Named(Named::F8) => Some(audio::TalkKey::F8),
        Key::Named(Named::F9) => Some(audio::TalkKey::F9),
        _ => None,
    }
}

#[cfg(windows)]
fn resize_edge(x: f32, y: f32, width: f32, height: f32) -> Option<iced::window::Direction> {
    use iced::window::Direction::*;
    let horizontal = if x <= 5.0 { -1 } else if x >= width - 5.0 { 1 } else { 0 };
    let vertical = if y <= 5.0 { -1 } else if y >= height - 5.0 { 1 } else { 0 };
    match (horizontal, vertical) {
        (-1, -1) => Some(NorthWest),
        (0, -1) => Some(North),
        (1, -1) => Some(NorthEast),
        (-1, 0) => Some(West),
        (1, 0) => Some(East),
        (-1, 1) => Some(SouthWest),
        (0, 1) => Some(South),
        (1, 1) => Some(SouthEast),
        _ => None,
    }
}

fn track_events(
    event: iced::Event,
    status: iced::event::Status,
    _window: iced::window::Id,
) -> Option<Msg> {
    use iced::keyboard::{Event as Key, Key as K, key::Named};
    #[cfg(not(windows))]
    let _ = status;
    match event {
        iced::Event::Keyboard(Key::KeyPressed { key, modifiers, repeat, .. }) => {
            if !repeat && modifiers.is_empty() {
                if let Some(key) = talk_key(&key) {
                    return Some(Msg::VoiceTalkKey(key, true));
                }
            }
            if !repeat && modifiers == iced::keyboard::Modifiers::ALT {
                match &key {
                    K::Named(Named::ArrowLeft) => return Some(Msg::NavigateHistory(false)),
                    K::Named(Named::ArrowRight) => return Some(Msg::NavigateHistory(true)),
                    _ => {}
                }
            }
            if !repeat && modifiers.command() {
                if matches!(&key, K::Character(c) if c.as_str().eq_ignore_ascii_case("k")) {
                    return Some(Msg::OpenSwitcher);
                }
                if matches!(&key, K::Character(c) if c.as_str().eq_ignore_ascii_case("f")) {
                    return Some(Msg::OpenMessageSearch);
                }
            }
            if !repeat && matches!(key, K::Named(Named::Escape)) {
                return Some(Msg::Escape);
            }
        }
        iced::Event::Keyboard(Key::KeyReleased { key, .. }) => {
            return talk_key(&key).map(|key| Msg::VoiceTalkKey(key, false));
        }
        #[cfg(windows)]
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left))
            if status == iced::event::Status::Ignored =>
        {
            let x = load_f(&CURSOR_X);
            let y = load_f(&CURSOR_Y);
            return resize_edge(x, y, load_f(&WIN_W), load_f(&WIN_H))
                .map(|direction| Msg::WindowAction(WindowAction::Resize(direction)));
        }
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
            CURSOR_X.store(position.x.to_bits(), Ordering::Relaxed);
            CURSOR_Y.store(position.y.to_bits(), Ordering::Relaxed);
        }
        iced::Event::Window(iced::window::Event::Resized(size)) => {
            WIN_W.store(size.width.to_bits(), Ordering::Relaxed);
            WIN_H.store(size.height.to_bits(), Ordering::Relaxed);
            return Some(Msg::WindowResized);
        }
        iced::Event::Window(iced::window::Event::FileDropped(path)) => {
            return Some(Msg::FileDropped(path));
        }
        iced::Event::Window(iced::window::Event::Focused) => {
            FOCUSED.store(true, Ordering::Relaxed);
            return Some(Msg::WindowFocused);
        }
        iced::Event::Window(iced::window::Event::Unfocused) => {
            FOCUSED.store(false, Ordering::Relaxed);
            return Some(Msg::WindowUnfocused);
        }
        _ => {}
    }
    None
}

const QUICK_EMOJI: [&str; 4] = ["👍", "😂", "💀", "😭"];
const EMOJI_GRID: [&str; 40] = [
    "👍", "👎", "😂", "😭", "💀", "❤️", "🔥", "😍", "😮", "😢", "😡", "🤔", "🙏", "👀", "🎉", "💯",
    "😎", "🥺", "😅", "🤣", "😊", "😘", "🤝", "👏", "💪", "🤡", "😴", "🙄", "😬", "🥳", "😈", "👋",
    "✅", "❌", "⭐", "💔", "🫡", "🗿", "😭", "🤯",
];

const MAX_CACHED_MESSAGES: usize = 2000;
const MAX_MEDIA_CACHED: usize = 96;
const TYPING_TTL: Duration = Duration::from_secs(8);

fn main() -> iced::Result {
    let app = iced::application(App::new, App::update, App::view)
        .subscription(App::subscription)
        .theme(|_: &App| Theme::Dark)
        .title(|app: &App| app.window_title())
        .scale_factor(|app: &App| app.ui_scale)
        .default_font(FONT_REGULAR)
        .window(iced::window::Settings {
            decorations: !cfg!(windows),
            size: iced::Size::new(1150.0, 720.0),
            icon: iced::window::icon::from_file_data(include_bytes!("../assets/icon.png"), None).ok(),
            ..Default::default()
        });
    #[cfg(bundled_noto_sans)]
    let app = app
        .font(include_bytes!("../assets/fonts/NotoSans-Regular.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/NotoSans-Medium.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/NotoSans-SemiBold.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/NotoSans-Bold.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/NotoSans-Italic.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/NotoSans-BoldItalic.ttf").as_slice());
    #[cfg(bundled_jetbrains_mono)]
    let app = app.font(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf").as_slice());
    // Debug only: preload a font file for screenshots.
    #[cfg(debug_assertions)]
    let app = match std::env::var("DEMO_EMOJI_FONT_FILE").ok().and_then(|f| std::fs::read(f).ok()) {
        Some(bytes) => app.font(bytes),
        None => app,
    };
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
    Voice,
}

/// A floating menu opened by a click or right click.
#[derive(Debug, Clone)]
enum Menu {
    Status,
    /// channel id, message id
    Message(String, String),
    Emoji(String, String),
    ComposerEmoji,
    Dm(Channel),
    User(User),
    Guild(String),
    Channel(Channel),
}

#[derive(Debug, Clone)]
enum Target {
    Channel(Option<String>, Channel),
    Guild(String),
}

#[derive(Debug, Clone)]
struct Popup {
    menu: Menu,
    x: f32,
    y: f32,
}

#[derive(Debug, Clone)]
struct ProfileView {
    user: User,
    avatar_url: Option<String>,
    in_sidebar: bool,
    full_tab: Option<ProfileTab>,
    data: Option<model::Profile>,
    error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProfileTab {
    Info,
    Servers,
    Friends,
}

#[derive(Clone, Copy, Debug)]
enum WorkspacePanel {
    Unread,
    Shortcuts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AvatarRow {
    Dock,
    Friend(String),
    Member(String),
}

#[cfg(windows)]
#[derive(Debug, Clone, Copy)]
enum WindowAction {
    Move,
    Minimize,
    ToggleMaximize,
    Close,
    Resize(iced::window::Direction),
}

enum Entry {
    Item(Option<icons::Icon>, String, Msg, bool),
    Sep,
    Quick(String, String),
}

#[derive(Debug, Clone)]
struct Bootstrap {
    me: User,
    guilds: Vec<Guild>,
    dms: Vec<Channel>,
}

#[derive(Debug, Clone)]
enum Msg {
    WindowResized,
    #[cfg(windows)]
    WindowAction(WindowAction),
    #[cfg(windows)]
    WindowOpened(iced::window::Id),
    WindowFocused,
    WindowUnfocused,
    VoiceTalkKey(audio::TalkKey, bool),
    TokenChanged(String),
    BotLoginToggled(bool),
    RememberToggled(bool),
    Login,
    Loaded(Result<Bootstrap, String>),
    SessionEvent(u64, Box<Msg>),
    ManageAccounts,
    CloseAccounts,
    AddAccount,
    SwitchAccount(String),
    ReplaceAccount(String),
    RemoveSavedAccount(String),
    AccountLabel(String),
    ToggleAccountToken,
    ClearAccountNotice(u64),
    Logout,

    SelectHome,
    NavigateHistory(bool),
    SetWorkspacePanel(Option<WorkspacePanel>),
    SelectGuild(String),
    ChannelsLoaded(String, Result<Vec<Channel>, String>),
    SelectChannel(Channel),
    MessagesLoaded(String, Result<Vec<Message>, String>),
    Scrolled(Viewport),
    OlderLoaded(String, Result<Vec<Message>, String>),

    ComposerAction(text_editor::Action),
    MoveComposerMention(i32),
    Send,
    SendFinished(String, u64, Result<Message, String>),
    RestoreFailedSend,
    DismissFailedSend,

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
    CompactLayout,
    FriendsLoaded(Result<Vec<(u8, User)>, String>),
    SetHomeTab(HomeTab),
    ShowFriends,
    OpenDm(String),
    DmOpened(Result<Channel, String>),
    UnreadDmLoaded(String, Option<Channel>),
    DmFilter(String),
    ToggleCategory(String),
    ToggleGames(bool),
    Tick,

    ImageLoaded(String, Option<Handle>),
    MediaLoaded(String, Option<Handle>),
    EmojiFontFound(Result<(String, Vec<u8>), String>),
    EmojiFontLoaded(String, bool),
    DownloadEmojiFont,
    OpenAppFolder,
    OpenLink(String),
    RevealEmbedSpoiler(String),

    OpenSettings,
    CloseSettings,
    SetTab(SettingsTab),
    VoiceDevicesLoaded(audio::DeviceList),
    RefreshVoiceDevices,
    SelectVoiceInput(audio::Device),
    SelectVoiceOutput(audio::Device),
    VoiceInputVolume(u32),
    VoiceOutputVolume(u32),
    VoiceParticipantVolume(String, u32),
    OpenVoiceSettings,
    VoiceSensitivity(u32),
    VoiceNoiseFilter(audio::NoiseFilter),
    ChangeVoiceInputMode(audio::InputMode),
    ChangeTalkKey(audio::TalkKey),
    TestVoiceDevice(audio::Test),
    VoiceTestFinished(Result<String, String>),
    SetTheme(String),
    ReloadThemes,
    OpenThemesFolder,
    TogglePlugin(String, bool),
    PluginSetting(String, String),
    PluginFilter(String),
    ApplyRpc,
    GuildInfoLoaded(String, Option<model::GuildInfo>),
    ToggleMembers,
    ToggleMessageSearch,
    OpenMessageSearch,
    MessageSearchChanged(String),
    InsertComposerEmoji(String),
    InsertUserMention(String),
    LoadMoreSearchHistory,
    OpenSwitcher,
    SwitcherInput(String),
    SwitcherGo(Target),
    Escape,
    MarkGuildRead(String),
    EmojisLoaded(String, Result<Vec<GuildEmoji>, String>),

    Noop,
    VoiceEvent(u64, voice::VoiceEvent),
    VoiceJoinTimeout(u64),
    VoiceServerSettled(u64),
    VoiceFailureSettled(u64, String),
    DismissVoiceError,
    RetryVoiceJoin,
    JoinVoice(Channel),
    ShowActiveCall,
    ToggleCallFocus,
    ToggleCallExpanded,
    ToggleCallPreview,
    ToggleServerCallChat,
    #[cfg(debug_assertions)]
    ShowDemoIncomingCall(bool),
    #[cfg(debug_assertions)]
    AnswerDemoCall(bool),
    LeaveVoice,
    #[cfg(windows)]
    ToggleScreenPreview,
    #[cfg(windows)]
    ToggleScreenShare,
    #[cfg(windows)]
    ScreenShareTimeout(u64),
    #[cfg(windows)]
    ScreenShareEvent(u64, voice::VoiceEvent),
    #[cfg(windows)]
    ScreenPreviewFrame(u64, Result<Handle, String>),
    ToggleMute,
    ToggleDeafen,
    PickFiles,
    #[cfg(windows)]
    PasteMedia,
    #[cfg(windows)]
    ClipboardMediaLoaded(String, Result<Vec<StagedAttachment>, String>),
    #[cfg_attr(not(windows), allow(dead_code))]
    FilesPicked(String, Vec<std::path::PathBuf>),
    FileDropped(std::path::PathBuf),
    RemoveStaged(usize),
    ViewImage(String, String),
    CloseViewer,
    Context(Menu),
    ClosePopup,
    SetStatus(String),
    HoverMsg(String, bool),
    HoverDm(Option<String>),
    HoverRail(String, bool),
    HoverAvatar(AvatarRow, bool),
    React(String, String, model::Emoji, bool),
    ActionDone(Result<(), String>),
    ReplyTo(String, String),
    CancelReply,
    EditStart(String, String),
    CancelEdit,
    DeleteMsg(String, String),
    Deleted(String, String, Result<(), String>),
    SetPin(String, String, bool),
    PinChanged(String, String, bool, Result<(), String>),
    TogglePins,
    LoadPins(bool),
    PinsLoaded(String, u64, bool, Result<api::PinsPage, String>),
    CopyText(String),
    CloseDm(String),
    DmClosed(String, Result<(), String>),
    MarkRead(String),
    OpenProfile(User),
    ToggleDmProfile,
    SetProfileTab(ProfileTab),
    ProfileNoteChanged(String, String),
    OpenMemberProfile(User, Option<String>),
    ProfileLoaded(String, Result<model::Profile, String>),
    CloseProfile,
    RemoveFriend(String),
    BlockUser(String),
    FriendRemoved(String, Result<(), String>),
    ToggleNotify(bool),
    ReduceMotion(bool),
    TestNotify,
}

#[derive(Default)]
struct PinsView {
    items: Vec<api::Pin>,
    before: Option<String>,
    request: Option<u64>,
    error: Option<String>,
}

#[derive(Default)]
enum ComposerMentions {
    #[default]
    Automatic,
    Selected(usize),
    Dismissed,
}

impl ComposerMentions {
    fn selected(&self, count: usize) -> Option<usize> {
        match self {
            Self::Selected(index) if count > 0 => Some((*index).min(count - 1)),
            Self::Automatic if count > 0 => Some(0),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Draft {
    content: text_editor::Content,
    reply_to: Option<(String, String)>,
    staged: Vec<StagedAttachment>,
}

struct PendingSend {
    id: u64,
    draft: Draft,
}

struct FailedSend {
    draft: Draft,
    error: String,
}

struct App {
    phase: Phase,
    #[cfg(windows)]
    window_id: Option<iced::window::Id>,
    token_input: String,
    bot_login: bool,
    remember: bool,
    accounts: account_store::AccountStore,
    account_store_unreadable: bool,
    account_open: bool,
    account_adding: bool,
    account_busy: bool,
    account_target: Option<String>,
    account_label: String,
    account_show_token: bool,
    account_error: Option<String>,
    account_notice: Option<String>,
    session_epoch: u64,
    login_candidate: Option<Api>,
    login_secret: Option<String>,
    error: Option<String>,

    token: Option<String>,
    api: Option<Api>,
    me: Option<User>,

    guilds: Vec<Guild>,
    channels: HashMap<String, Vec<Channel>>,
    dms: Vec<Channel>,
    unread_dm_pops: HashMap<String, (User, Instant)>,
    pending_unread_dms: HashSet<String>,
    section: Section,
    navigation: History,
    workspace_panel: Option<WorkspacePanel>,
    current: Option<Channel>,
    messages: HashMap<String, Vec<Message>>,
    loading_older: HashSet<String>,
    exhausted: HashSet<String>,

    input: text_editor::Content,
    composer_mentions: ComposerMentions,
    drafts: HashMap<String, Draft>,
    chat_error: Option<String>,
    message_search: Option<String>,
    pins: Option<PinsView>,
    pins_request: u64,

    gw: Option<mpsc::Sender<GatewayCommand>>,
    gw_status: String,

    game: Option<games::Detected>,
    game_started: Option<Instant>,
    report_games: bool,

    unread_channels: HashSet<String>,
    unread_guilds: HashSet<String>,
    typing: HashMap<String, Vec<(String, String, Instant)>>,

    images: HashMap<String, Handle>,
    images_pending: HashSet<String>,
    media: HashMap<String, Handle>,
    media_pending: HashSet<String>,
    revealed_embed_spoilers: HashSet<String>,

    themes: Vec<NamedTheme>,
    theme_name: String,
    palette: Palette,

    settings_open: bool,
    settings_tab: SettingsTab,
    enabled: HashSet<String>,
    plugin_settings: HashMap<String, String>,
    plugin_filter: String,
    owners: HashMap<String, String>,
    guild_info: HashMap<String, model::GuildInfo>,
    member_lists: HashMap<String, Vec<Option<ListItem>>>,
    show_members: bool,
    switcher: Option<String>,
    staged: Vec<StagedAttachment>,
    voice_users: HashMap<String, gateway::VoiceUserState>,
    voice: Option<VoiceSession>,
    voice_conn: Option<voice::VoiceHandle>,
    voice_attempt: u64,
    call_roster: Option<HashSet<String>>,
    voice_server: Option<(String, String, String)>,
    voice_server_pending: bool,
    voice_session_id: Option<String>,
    voice_status: String,
    voice_joined: bool,
    server_call_stage: bool,
    call_focus: bool,
    call_expanded: bool,
    #[cfg(windows)]
    screen_preview: Option<String>,
    #[cfg(windows)]
    screen_preview_generation: u64,
    #[cfg(windows)]
    screen_preview_frame: Option<Handle>,
    #[cfg(windows)]
    screen_preview_error: Option<String>,
    #[cfg(windows)]
    screen_share: Option<ScreenShare>,
    #[cfg(windows)]
    screen_share_generation: u64,
    #[cfg(windows)]
    screen_share_error: Option<String>,
    #[cfg(windows)]
    gateway_session_id: Option<String>,
    hide_call_preview: bool,
    server_call_chat: bool,
    #[cfg(debug_assertions)]
    demo_incoming_call: bool,
    profile_notes: HashMap<String, String>,
    voice_ready: bool,
    voice_settings: audio::Settings,
    voice_devices: audio::DeviceList,
    audio_issue: Option<String>,
    voice_test: Option<String>,
    voice_test_running: bool,
    voice_error: Option<String>,
    voice_retry: Option<VoiceSession>,
    speaking: HashSet<String>,
    mic_muted: bool,
    deafened: bool,
    send_id: u64,
    pending_sends: HashMap<String, PendingSend>,
    failed_sends: HashMap<String, FailedSend>,
    viewer: Option<(String, String)>,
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
    guild_emojis: HashMap<String, Vec<GuildEmoji>>,
    emoji_font: Option<Font>,
    emoji_font_busy: bool,
    emoji_font_status: String,
    my_status: String,
    notifications: bool,
    reduce_motion: bool,
    popup: Option<Popup>,
    hover_msg: Option<String>,
    hover_dm: Option<String>,
    hover_rail: Option<String>,
    hover_avatar: Option<AvatarRow>,
    reply_to: Option<(String, String)>,
    editing: Option<String>,
    profile: Option<ProfileView>,
    mentions: HashMap<String, u32>,
    guild_mentions: HashMap<String, u32>,
}

enum Row {
    Category { id: String, name: String },
    Channel(Channel),
}

#[derive(Clone)]
struct VoiceSession {
    guild_id: Option<String>,
    channel: Channel,
}

/// Text channels grouped under their categories, in Discord's order.
fn channel_rows(chs: &[Channel]) -> Vec<Row> {
    channel_rows_with(chs, false)
}

/// Like `channel_rows`, optionally including voice/stage channels (for the sidebar).
fn channel_rows_with(chs: &[Channel], voice: bool) -> Vec<Row> {
    let shown = |c: &Channel| c.is_text() || (voice && c.is_voice());
    let pos = |c: &&Channel| c.position.unwrap_or(0);
    let mut rows = Vec::new();

    let mut top: Vec<&Channel> = chs
        .iter()
        .filter(|c| shown(c) && c.parent_id.is_none())
        .collect();
    top.sort_by_key(pos);
    rows.extend(top.into_iter().map(|c| Row::Channel(c.clone())));

    let mut cats: Vec<&Channel> = chs.iter().filter(|c| c.kind == CH_CATEGORY).collect();
    cats.sort_by_key(pos);
    for cat in cats {
        let mut kids: Vec<&Channel> = chs
            .iter()
            .filter(|c| shown(c) && c.parent_id.as_deref() == Some(cat.id.as_str()))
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
        #[cfg(not(test))]
        let (cfg, saved, migrate_token, themes) = {
            let cfg = config::load();
            let env_token = std::env::var("DISCORD_TOKEN").ok().filter(|token| !token.trim().is_empty());
            let migrate_token = env_token.is_none() && cfg.token.is_some();
            let saved = env_token.or_else(|| cfg.token.clone());
            (cfg, saved, migrate_token, all_themes())
        };
        #[cfg(test)]
        let (cfg, saved, migrate_token, themes) = (config::Config::default(), None::<String>, false, theme::presets());
        let palette = themes
            .iter()
            .find(|t| t.name == cfg.theme)
            .map(|t| t.palette)
            .unwrap_or(Palette::DISCORD);

        TEXT_SCALE.store(cfg.text_scale.clamp(0.7, 1.8).to_bits(), Ordering::Relaxed);
        let mut app = App {
            phase: Phase::Login,
            #[cfg(windows)]
            window_id: None,
            token_input: String::new(),
            bot_login: false,
            remember: cfg!(windows) && migrate_token,
            accounts: account_store::AccountStore::default(),
            account_store_unreadable: false,
            account_open: false,
            account_adding: false,
            account_busy: false,
            account_target: None,
            account_label: String::new(),
            account_show_token: false,
            account_error: None,
            account_notice: None,
            session_epoch: 0,
            login_candidate: None,
            login_secret: None,
            error: None,
            token: None,
            api: None,
            me: None,
            guilds: Vec::new(),
            channels: HashMap::new(),
            dms: Vec::new(),
            unread_dm_pops: HashMap::new(),
            pending_unread_dms: HashSet::new(),
            section: Section::Home,
            navigation: History::default(),
            workspace_panel: None,
            current: None,
            messages: HashMap::new(),
            loading_older: HashSet::new(),
            exhausted: HashSet::new(),
            input: text_editor::Content::new(),
            composer_mentions: ComposerMentions::default(),
            drafts: HashMap::new(),
            chat_error: None,
            message_search: None,
            pins: None,
            pins_request: 0,
            gw: None,
            gw_status: "Connecting...".into(),
            game: None,
            game_started: None,
            report_games: cfg.report_games,
            unread_channels: HashSet::new(),
            unread_guilds: HashSet::new(),
            typing: HashMap::new(),
            images: HashMap::new(),
            images_pending: HashSet::new(),
            media: HashMap::new(),
            media_pending: HashSet::new(),
            revealed_embed_spoilers: HashSet::new(),
            themes,
            theme_name: cfg.theme.clone(),
            palette,
            settings_open: false,
            settings_tab: SettingsTab::Appearance,
            enabled: cfg.plugins.iter().cloned().collect(),
            plugin_settings: cfg.plugin_settings.clone(),
            plugin_filter: String::new(),
            owners: HashMap::new(),
            guild_info: HashMap::new(),
            member_lists: HashMap::new(),
            show_members: true,
            switcher: None,
            staged: Vec::new(),
            voice_users: HashMap::new(),
            voice: None,
            voice_conn: None,
            voice_attempt: 0,
            call_roster: None,
            voice_server: None,
            voice_server_pending: false,
            voice_session_id: None,
            voice_status: String::new(),
            voice_joined: false,
            server_call_stage: false,
            call_focus: false,
            call_expanded: false,
            #[cfg(windows)]
            screen_preview: None,
            #[cfg(windows)]
            screen_preview_generation: 0,
            #[cfg(windows)]
            screen_preview_frame: None,
            #[cfg(windows)]
            screen_preview_error: None,
            #[cfg(windows)]
            screen_share: None,
            #[cfg(windows)]
            screen_share_generation: 0,
            #[cfg(windows)]
            screen_share_error: None,
            #[cfg(windows)]
            gateway_session_id: None,
            hide_call_preview: false,
            server_call_chat: false,
            #[cfg(debug_assertions)]
            demo_incoming_call: false,
            profile_notes: HashMap::new(),
            voice_ready: false,
            voice_settings: {
                let mut settings = cfg.voice.clone();
                settings.normalize();
                settings
            },
            voice_devices: audio::DeviceList {
                input: vec![audio::Device::System],
                output: vec![audio::Device::System],
            },
            audio_issue: None,
            voice_test: None,
            voice_test_running: false,
            voice_error: None,
            voice_retry: None,
            speaking: HashSet::new(),
            mic_muted: false,
            deafened: false,
            send_id: 0,
            pending_sends: HashMap::new(),
            failed_sends: HashMap::new(),
            viewer: None,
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
            guild_emojis: HashMap::new(),
            emoji_font: None,
            emoji_font_busy: false,
            emoji_font_status: String::new(),
            my_status: match cfg.status.as_str() {
                "idle" | "dnd" | "invisible" => cfg.status.clone(),
                _ => "online".into(),
            },
            notifications: cfg.notifications,
            reduce_motion: cfg.reduce_motion,
            popup: None,
            hover_msg: None,
            hover_dm: None,
            hover_rail: None,
            hover_avatar: None,
            reply_to: None,
            editing: None,
            profile: None,
            mentions: HashMap::new(),
            guild_mentions: HashMap::new(),
        };

        #[cfg(debug_assertions)]
        if let Ok(mode) = std::env::var("DISCORD_LITE_DEMO") {
            app.load_demo(&mode);
            if let Some(route) = app.route() {
                app.navigation.record(route);
            }
            return (app, Task::none());
        }

        if !cfg!(test) {
            match account_store::AccountStore::load() {
                Ok(accounts) => app.accounts = accounts,
                Err(_) => {
                    app.account_store_unreadable = true;
                    app.account_error = Some("Couldn't read saved accounts.".into());
                }
            }
        }
        let task = if let Some(token) = saved.filter(|token| !token.trim().is_empty()) {
            app.start_login(token, false)
        } else if let Some(id) = app.accounts.active_user_id.clone().filter(|id| {
            app.accounts.accounts.iter().any(|account| account.user.id == *id && account.token_valid)
        }) {
            app.switch_account(id)
        } else {
            Task::none()
        };
        let detect = Task::perform(games::load_detectable(), Msg::DetectableLoaded);
        (app, Task::batch([task, detect]))
    }

    /// Fixtures for tests and for rendering debug screenshots without a login.
    #[cfg(any(debug_assertions, test))]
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
                {"id": "chat", "type": 0, "name": "chat", "topic": "General chat for everyone. Be nice, keep it on topic, and have fun!", "position": 0, "parent_id": "c3"},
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
            ..PresenceInfo::default()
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
                "reactions": [{"count": 3, "emoji": {"id": "11", "name": "fire"}, "me": true},
                              {"count": 1, "emoji": {"id": "12", "name": "eyes"}}]})),
            msg(json!({"id": "108", "channel_id": "chat",
                "content": "```\nfn main() {\n    println!(\"hi\");\n}\n```",
                "timestamp": "2026-11-27T01:32:00+00:00", "author": au("2")})),
            msg(json!({"id": "109", "channel_id": "chat", "content": "this is my own message",
                "timestamp": "2026-11-27T01:40:00+00:00", "author": user("1", "dyingsoon", ")"),
                "reactions": [{"count": 2, "emoji": {"name": "💀"}, "me": true},
                              {"count": 1, "emoji": {"name": "😂"}}]})),
            msg(json!({"id": "110", "channel_id": "chat", "content": "lol 😂 thats 💀 fr ❤️ **so good** 👍🏽 🇪🇬",
                "timestamp": "2026-11-27T01:41:00+00:00", "author": au("2")})),
            msg(json!({"id": "111", "channel_id": "chat", "content": "😭😭🔥",
                "timestamp": "2026-11-27T01:42:00+00:00", "author": au("2")})),
            msg(json!({"id": "112", "channel_id": "chat",
                "content": "# Upcoming Match\nHello! We have an upcoming match of Team Lemon vs Team Apple. Please coordinate with your team captains.\n\n## Smaller Header\n### Even Smaller Header\n- first item\n  - nested item\n* star item\nRead [the docs](https://example.com) or \\*escape\\* this.\n\n-# All members of the team must be present in their voice channel by 6:55PM PST.\n> single quote",
                "timestamp": "2026-11-27T01:50:00+00:00", "author": au("2")})),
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
            "members" => {
                self.owners.insert("g1".into(), "7".into());
                self.enabled.insert("force_owner_crown".into());
                self.enabled.insert("platform_indicators".into());
                let mk = |id: &str, name: &str, status: &str, roles: &[&str], act: Option<&str>, desk: bool| {
                    ListItem::Member(ListMember {
                        user: serde_json::from_value(json!({"id": id, "username": name})).unwrap(),
                        nick: None,
                        avatar: None,
                        roles: roles.iter().map(|r| r.to_string()).collect(),
                        info: PresenceInfo {
                            status: status.into(),
                            platforms: model::Platforms { desktop: desk, mobile: !desk, web: false },
                            activity: act.map(String::from),
                            playing: act.is_some(),
                            ..PresenceInfo::default()
                        },
                    })
                };
                self.guild_info.insert(
                    "g1".into(),
                    model::GuildInfo {
                        owner: Some("7".into()),
                        roles: vec![
                            model::Role { id: "r1".into(), name: "Admin".into(), color: 0xE91E63, position: 5 },
                            model::Role { id: "r2".into(), name: "Mod".into(), color: 0x3498DB, position: 3 },
                        ],
                    },
                );
                let list = vec![
                    Some(ListItem::Group { id: "r1".into(), count: 2 }),
                    Some(mk("7", "Seven", "online", &["r1"], Some("Spotify"), true)),
                    Some(mk("8", "luna", "dnd", &["r1"], None, false)),
                    Some(ListItem::Group { id: "r2".into(), count: 1 }),
                    Some(mk("9", "moody", "idle", &["r2"], Some("Roblox"), true)),
                    Some(ListItem::Group { id: "online".into(), count: 1 }),
                    Some(mk("10", "Tav", "online", &[], None, true)),
                    Some(ListItem::Group { id: "offline".into(), count: 2 }),
                    Some(mk("11", "david", "offline", &[], None, true)),
                    Some(mk("12", "youssef", "offline", &["r2"], None, true)),
                ];
                self.member_lists.insert("g1".into(), list);
            }
            "md" => {
                if let Some(l) = self.messages.get_mut("chat") {
                    l.retain(|m| m.id == "112");
                }
                self.show_members = false;
            }
            "switcher" => {
                self.switcher = Some("ch".into());
            }
            "voice" | "incoming-call" => {
                let ch = Channel {
                    id: "vc1".into(), kind: 2, name: Some("Lounge".into()), position: Some(9),
                    parent_id: None, recipients: vec![], last_message_id: None, topic: None,
                };
                self.channels.entry("g1".into()).or_default().push(ch.clone());
                self.voice = Some(VoiceSession { guild_id: Some("g1".into()), channel: ch });
                for (i, (n, m, d)) in [("luna", false, false), ("kai", true, false), ("mo", true, true)].iter().enumerate() {
                    self.voice_users.insert(format!("u{i}"), gateway::VoiceUserState {
                        user_id: format!("u{i}"), guild_id: Some("g1".into()), channel_id: Some("vc1".into()),
                        name: n.to_string(), user: None, avatar: None, session_id: None, muted: *m, deafened: *d, streaming: i == 0,
                    });
                }
                self.mic_muted = true;
                self.voice_joined = true;
                self.voice_ready = true;
                self.speaking.insert("u0".into());
                self.server_call_stage = true;
                #[cfg(debug_assertions)]
                if mode == "incoming-call" {
                    self.reset_voice();
                    self.demo_incoming_call = true;
                }
            }
            "upload" => {
                self.staged = vec![
                    StagedAttachment::File("C:/pics/cat.png".into()),
                    StagedAttachment::File("C:/docs/report-final.pdf".into()),
                ];
                self.set_composer_text("check these out");
            }
            "embeds" => {
                let icon = "https://cdn.discordapp.com/demo/lite-embed-icon.png";
                let banner = "https://cdn.discordapp.com/demo/lite-embed-banner.png";
                self.media.insert(icon.into(), Handle::from_bytes(include_bytes!("../assets/icon.png").as_slice()));
                let (width, height) = (480u32, 180u32);
                let mut pixels = Vec::with_capacity((width * height * 4) as usize);
                for y in 0..height {
                    for x in 0..width {
                        let light = ((x + y) * 96 / (width + height)) as u8;
                        let wave = 62.0 + 24.0 * (x as f32 / 54.0).sin();
                        let ridge = if y as f32 > wave { 0 } else { 46 };
                        pixels.extend([20 + light, 39 + light + ridge, 76 + light + ridge, 255]);
                    }
                }
                self.media.insert(banner.into(), Handle::from_rgba(width, height, pixels));
                self.messages.insert("chat".into(), vec![msg(json!({
                    "id": "101", "channel_id": "chat", "author": user("7", "statusbot", "Status Bot"),
                    "timestamp": Local::now().to_rfc3339(), "content": "Embed preview",
                    "embeds": [
                        {
                            "author": {"name": "Status service", "icon_url": icon},
                            "title": "Service overview", "url": "https://example.com/status",
                            "description": "All systems operational.", "color": 4113781,
                            "thumbnail": {"url": icon, "width": 64, "height": 64},
                            "fields": [
                                {"name":"Gateway","value":"Online","inline":true},
                                {"name":"API","value":"42 ms","inline":true},
                                {"name":"Voice","value":"Available","inline":true},
                                {"name":"Region","value":"Frankfurt","inline":true},
                                {"name":"Uptime","value":"99.99%","inline":true},
                                {"name":"Maintenance","value":"No maintenance scheduled."}
                            ],
                            "footer": {"text": "Last checked", "icon_url": icon},
                            "timestamp": Local::now().to_rfc3339()
                        },
                        {
                            "title": "Release notes", "color": 10450687,
                            "description": "**Voice updates** · _Preview_\n> Try the new device selector.\n[Release guide](https://example.com/)\n||Early access opens Friday||\n```text\nconnection: ready\n```"
                        },
                        {
                            "title": "Community banner",
                            "image": {"url": banner, "width": width, "height": height},
                            "footer": {"text": "Artwork preview"}
                        }
                    ]
                }))]);
            }
            "viewer" => {
                let (w, h) = (640u32, 400u32);
                let mut px = Vec::with_capacity((w * h * 4) as usize);
                for y in 0..h {
                    for x in 0..w {
                        px.extend([(x * 255 / w) as u8, (y * 255 / h) as u8, 180, 255]);
                    }
                }
                self.media.insert("demo://img".into(), Handle::from_rgba(w, h, px));
                self.viewer = Some(("demo://img".into(), "sunset.png".into()));
            }
            "hover" => {
                self.hover_msg = Some("109".into());
                self.mentions.insert("dm1".into(), 3);
                self.guild_mentions.insert("g2".into(), 2);
            }
            "menu" => {
                self.hover_msg = Some("107".into());
                self.popup = Some(Popup { menu: Menu::Message("chat".into(), "109".into()), x: 520.0, y: 150.0 });
            }
            "apple" => {
                self.enabled.insert("apple_emoji".into());
                if let Some(name) = std::env::var("DEMO_EMOJI_FONT_FILE")
                    .ok()
                    .and_then(|f| std::fs::read(f).ok())
                    .and_then(|b| emoji::family_name(&b))
                {
                    self.emoji_font = Some(Font::with_name(Box::leak(name.into_boxed_str())));
                }
                self.popup = Some(Popup { menu: Menu::Emoji("chat".into(), "109".into()), x: 760.0, y: 330.0 });
            }
            "emoji" => {
                self.popup = Some(Popup { menu: Menu::Emoji("chat".into(), "109".into()), x: 520.0, y: 300.0 });
            }
            "status" => {
                self.my_status = "dnd".into();
                self.popup = Some(Popup { menu: Menu::Status, x: 8.0, y: 380.0 });
            }
            "dmmenu" => {
                self.section = Section::Home;
                self.show_friends = false;
                self.hover_dm = Some("dm0".into());
                self.mentions.insert("dm1".into(), 3);
                self.popup = Some(Popup { menu: Menu::Dm(self.dms[2].clone()), x: 200.0, y: 200.0 });
                self.current = Some(self.dms[0].clone());
            }
            "profile" => {
                self.enabled.insert("platform_indicators".into());
                let u = self.friends[0].clone();
                let data = model::Profile {
                    bio: "Never leave home. Life is evil.".into(),
                    pronouns: "she/her".into(),
                    mutual_servers: vec!["g1".into(), "g3".into()],
                    mutual_friends: 4,
                    connections: vec![("spotify".into(), "luna".into())],
                    ..Default::default()
                };
                self.profile = Some(ProfileView { user: u, avatar_url: None, in_sidebar: false, full_tab: None, data: Some(data), error: None });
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

    fn clear_session(&mut self) {
        self.send_voice_state_leave();
        self.reset_voice();
        self.phase = Phase::Login;
        self.settings_open = false;
        self.token = None;
        self.api = None;
        self.me = None;
        self.guilds.clear();
        self.channels.clear();
        self.dms.clear();
        self.profile_notes.clear();
        self.navigation = History::default();
        self.workspace_panel = None;
        self.revealed_embed_spoilers.clear();
        self.profile = None;
        self.emoji_guilds.clear();
        self.guild_emojis.clear();
        self.emojis.clear();
        self.input = text_editor::Content::new();
        self.drafts.clear();
        self.pending_sends.clear();
        self.failed_sends.clear();
        self.reply_to = None;
        self.staged.clear();
        self.editing = None;
        self.unread_dm_pops.clear();
        self.pending_unread_dms.clear();
        self.messages.clear();
        self.exhausted.clear();
        self.message_search = None;
        self.pins = None;
        self.loading_older.clear();
        self.current = None;
        self.gw = None;
        #[cfg(windows)]
        {
            self.gateway_session_id = None;
            self.screen_share_error = None;
        }
        self.unread_channels.clear();
        self.unread_guilds.clear();
        self.mentions.clear();
        self.guild_mentions.clear();
        self.session_epoch = self.session_epoch.wrapping_add(1);
        self.section = Section::Home;
        self.show_friends = true;
        self.gw_status = "Connecting…".into();
        self.voice_error = None;
        self.voice_users.clear();
        self.friends.clear();
        self.pending.clear();
        self.blocked.clear();
        self.presence.clear();
        self.typing.clear();
        self.member_lists.clear();
        self.guild_info.clear();
        self.owners.clear();
        self.images.clear();
        self.media.clear();
        self.images_pending.clear();
        self.media_pending.clear();
        self.collapsed.clear();
        self.dm_filter.clear();
        self.switcher = None;
        self.popup = None;
        self.viewer = None;
        self.hover_msg = None;
        self.hover_dm = None;
        self.chat_error = None;
        self.account_notice = None;
    }

    fn bot_session(&self) -> bool {
        self.api.as_ref().is_some_and(Api::is_bot)
    }

    fn start_login(&mut self, token: String, bot: bool) -> Task<Msg> {
        let token = token.trim().trim_matches('"').trim();
        let (token, bot) = match token.split_once(' ') {
            Some((prefix, raw)) if prefix.eq_ignore_ascii_case("bot") => (raw.trim(), true),
            _ => (token, bot),
        };
        let token = token.to_owned();
        if token.is_empty() || token.len() > 512 || !token.bytes().all(|byte| byte.is_ascii_graphic()) {
            self.account_error = Some("Enter a valid token without spaces.".into());
            return Task::none();
        }
        let api = Api::new(token.clone(), bot);
        self.login_secret = Some(token);
        self.login_candidate = Some(api.clone());
        self.account_busy = true;
        if self.phase != Phase::Ready && !self.account_open {
            self.phase = Phase::Loading;
        }
        self.error = None;
        self.account_error = None;
        Task::perform(bootstrap(api), Msg::Loaded)
    }

    fn save_config(&self) {
        if cfg!(test) {
            return;
        }
        config::save(&config::Config {
            token: None,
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
            status: self.my_status.clone(),
            notifications: self.notifications,
            reduce_motion: self.reduce_motion,
            voice: self.voice_settings.clone(),
        });
    }

    // ---- loading -------------------------------------------------------------------

    fn set_composer_text(&mut self, text: &str) {
        self.composer_mentions = ComposerMentions::default();
        self.input = text_editor::Content::with_text(text);
        self.input.perform(text_editor::Action::Move(text_editor::Motion::End.widen()));
    }

    fn composer_is_empty(&self) -> bool {
        self.input.is_empty() && self.reply_to.is_none() && self.staged.is_empty()
    }

    fn take_draft(&mut self) -> Draft {
        self.composer_mentions = ComposerMentions::default();
        Draft {
            content: std::mem::take(&mut self.input),
            reply_to: self.reply_to.take(),
            staged: std::mem::take(&mut self.staged),
        }
    }

    fn apply_draft(&mut self, draft: Draft) {
        self.composer_mentions = ComposerMentions::default();
        self.input = draft.content;
        self.reply_to = draft.reply_to;
        self.staged = draft.staged;
    }

    fn stash_draft(&mut self) {
        if let Some(channel) = &self.current {
            if !self.composer_is_empty() {
                let id = channel.id.clone();
                let draft = self.take_draft();
                self.drafts.insert(id, draft);
            }
        }
    }

    fn restore_draft(&mut self, channel_id: &str) {
        let draft = self.drafts.remove(channel_id).unwrap_or_default();
        self.apply_draft(draft);
    }

    fn cancel_edit(&mut self) {
        if self.editing.take().is_some() {
            if let Some(id) = self.current.as_ref().map(|channel| channel.id.clone()) {
                self.restore_draft(&id);
            }
        }
    }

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

    fn load_pins(&mut self, older: bool) -> Task<Msg> {
        let (Some(api), Some(channel), Some(pins)) =
            (self.api.clone(), self.current.as_ref(), self.pins.as_mut())
        else {
            return Task::none();
        };
        let before = if older {
            if pins.request.is_some() || pins.before.is_none() {
                return Task::none();
            }
            pins.before.clone()
        } else {
            None
        };

        self.pins_request = self.pins_request.wrapping_add(1);
        let request = self.pins_request;
        pins.request = Some(request);
        pins.error = None;
        let channel_id = channel.id.clone();
        Task::perform(
            async move {
                let result = api.pins(&channel_id, before.as_deref()).await.map_err(|e| e.to_string());
                (channel_id, result)
            },
            move |(channel_id, result)| Msg::PinsLoaded(channel_id, request, older, result),
        )
    }

    fn stage(&mut self, path: std::path::PathBuf) {
        Self::stage_in(&mut self.staged, StagedAttachment::File(path));
    }

    fn stage_in(files: &mut Vec<StagedAttachment>, file: StagedAttachment) {
        if files.len() < 10 && file.can_stage() && !files.contains(&file) {
            files.push(file);
        }
    }

    fn stage_in_channel(&mut self, id: String, files: impl IntoIterator<Item = StagedAttachment>) {
        let target = if self.editing.is_none() && self.current.as_ref().is_some_and(|channel| channel.id == id) {
            &mut self.staged
        } else {
            &mut self.drafts.entry(id).or_default().staged
        };
        for file in files {
            Self::stage_in(target, file);
        }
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
            avatars.extend(m.reactions.iter().filter_map(|reaction| reaction_image_url(&reaction.emoji)));
            avatars.extend(message_emoji_urls(m));
            if let Some(r) = m.referenced_message.as_ref().and_then(|r| r.author.as_ref()) {
                avatars.push(r.avatar_url());
            }
        }
        // Only fetch thumbnails for the newest messages.
        for m in list.iter().rev().take(25) {
            for a in m.attachments.iter().filter(|a| a.is_image()) {
                media.push(a.thumb_url());
            }
            media.extend(message_preview_urls(m));
        }
        Task::batch([self.want_images(avatars), self.want_media(media)])
    }

    /// The emoji font, when the AppleEmoji plugin is on and the font is loaded.
    fn emoji_font(&self) -> Option<Font> {
        if self.on("apple_emoji") { self.emoji_font } else { None }
    }

    /// One emoji as text, drawn with the emoji font when there is one.
    fn emoji_el<'a>(&self, e: &str, px: f32) -> Element<'a, Msg> {
        let mut t = text(e.to_string())
            .size(px * 0.8)
            .color(self.palette.text_normal)
            .shaping(iced::widget::text::Shaping::Advanced);
        if let Some(f) = self.emoji_font().filter(|_| emoji::has_emoji(e)) {
            t = t.font(f);
        }
        t.into()
    }

    /// Find the emoji font file and load it (does nothing unless the plugin is on).
    fn load_emoji_font(&mut self) -> Task<Msg> {
        if !self.on("apple_emoji") || self.emoji_font.is_some() || self.emoji_font_busy {
            return Task::none();
        }
        self.emoji_font_busy = true;
        self.emoji_font_status = "Looking for the emoji font...".into();
        Task::perform(emoji::find_font(), Msg::EmojiFontFound)
    }

    /// Ask Discord for the member list of the server this channel belongs to.
    fn subscribe_members(&self, ch: &Channel) {
        if self.bot_session() {
            return;
        }
        if let (Section::Guild(g), Some(gw)) = (&self.section, &self.gw) {
            if ch.is_text() {
                let _ = gw.try_send(GatewayCommand::SubscribeMembers {
                    guild_id: g.clone(),
                    channel_id: ch.id.clone(),
                });
            }
        }
    }

    fn stop_voice_transport(&mut self) {
        self.voice_attempt = self.voice_attempt.wrapping_add(1);
        self.voice_conn = None;
        self.voice_joined = false;
        self.voice_ready = false;
        self.audio_issue = None;
        self.call_roster = None;
        self.speaking.clear();
    }

    fn reset_voice(&mut self) {
        #[cfg(windows)]
        {
            self.stop_screen_preview();
            self.stop_screen_share();
        }
        self.stop_voice_transport();
        self.voice = None;
        self.server_call_stage = false;
        self.server_call_chat = false;
        self.call_expanded = false;
        self.hide_call_preview = false;
        self.voice_retry = None;
        self.voice_server = None;
        self.voice_server_pending = false;
        self.voice_session_id = None;
    }

    fn voice_join_watchdog(&self) -> Task<Msg> {
        let attempt = self.voice_attempt;
        Task::perform(
            async move {
                tokio::time::sleep(Duration::from_secs(15)).await;
                attempt
            },
            Msg::VoiceJoinTimeout,
        )
    }

    fn voice_state_changed(&mut self, state: &gateway::VoiceUserState) -> Task<Msg> {
        let Some(target) = &self.voice else { return Task::none() };
        if target.guild_id != state.guild_id {
            return Task::none();
        }
        let Some(channel_id) = &state.channel_id else {
            self.reset_voice();
            return Task::none();
        };
        let moved = target.channel.id != *channel_id;
        if moved {
            // Ignore a stale acknowledgement from the old channel during an explicit join.
            if target.guild_id.is_none() || self.voice_session_id.is_none() {
                return Task::none();
            }
            #[cfg(windows)]
            {
                self.stop_screen_preview();
                self.stop_screen_share();
            }
            let Some(target) = &self.voice else { return Task::none() };
            let guild = target.guild_id.as_deref().unwrap_or_default();
            let channel = self.channels.get(guild).and_then(|channels| {
                channels.iter().find(|channel| channel.id == *channel_id)
            }).cloned().unwrap_or_else(|| {
                let mut channel = target.channel.clone();
                channel.id = channel_id.clone();
                channel.name = Some("Voice channel".into());
                channel
            });
            self.voice = Some(VoiceSession { guild_id: state.guild_id.clone(), channel });
        }
        let session_changed = self.voice_session_id.is_some()
            && state.session_id.is_some() && self.voice_session_id != state.session_id;
        if moved || session_changed {
            #[cfg(windows)]
            self.stop_screen_share();
            self.stop_voice_transport();
            if !self.voice_server_pending {
                self.voice_server = None;
            }
            self.voice_status = "Reconnecting to voice…".into();
        }
        if state.session_id.is_some() {
            self.voice_session_id = state.session_id.clone();
        }
        let start = self.maybe_start_voice();
        if (moved || session_changed) && self.voice_conn.is_none() {
            return Task::batch([start, self.voice_join_watchdog()]);
        }
        start
    }

    fn load_voice_devices() -> Task<Msg> {
        Task::perform(
            async { tokio::task::spawn_blocking(audio::list_devices).await.ok() },
            |devices| devices.map_or(Msg::Noop, Msg::VoiceDevicesLoaded),
        )
    }

    fn apply_voice_devices(&mut self) {
        self.voice_test = None;
        if let Some(connection) = &self.voice_conn {
            connection.change_devices(self.voice_settings.clone());
        }
        self.save_config();
    }

    fn set_talk_key(&self, held: bool) {
        if let Some(connection) = &self.voice_conn {
            let active = held
                && self.voice_settings.input_mode == audio::InputMode::PushToTalk
                && FOCUSED.load(Ordering::Relaxed);
            connection.control.audio.set_talk_key(active);
        }
    }

    fn apply_live_audio_settings(&mut self) {
        self.voice_settings.normalize();
        if let Some(connection) = &self.voice_conn {
            connection.control.audio.apply(&self.voice_settings);
        }
    }

    fn sync_voice_flags(&self) {
        if let Some(c) = &self.voice_conn {
            use std::sync::atomic::Ordering::Relaxed;
            c.control.muted.store(self.mic_muted, Relaxed);
            c.control.deafened.store(self.deafened, Relaxed);
        }
    }

    /// Starts the audio connection once Discord has given us both the server and our session.
    fn maybe_start_voice(&mut self) -> Task<Msg> {
        if self.voice_conn.is_some() || !self.voice_server_pending {
            return Task::none();
        }
        let (Some(target), Some((id, token, endpoint)), Some(session), Some(me)) =
            (&self.voice, self.voice_server.clone(), self.voice_session_id.clone(), self.me.clone())
        else {
            return Task::none();
        };
        let (handle, rx) = voice::start(voice::VoiceParams {
            url: voice::voice_url(&endpoint),
            token,
            server_id: id,
            channel_id: target.channel.id.clone(),
            user_id: me.id,
            session_id: session,
        }, self.voice_settings.clone());
        self.voice_conn = Some(handle);
        self.voice_server_pending = false;
        self.sync_voice_flags();
        self.voice_attempt = self.voice_attempt.wrapping_add(1);
        let attempt = self.voice_attempt;
        Task::run(rx, move |event| Msg::VoiceEvent(attempt, event))
    }

    fn join_voice(&mut self, target: VoiceSession) -> Task<Msg> {
        if self.bot_session() && target.guild_id.is_none() {
            self.voice_error = Some("Bots can join server voice channels.".into());
            return Task::none();
        }
        if self.voice.as_ref().is_some_and(|call| call.channel.id == target.channel.id) {
            return Task::none();
        }
        if self.gw.is_none() {
            self.voice_error = Some("Connect to Discord before joining voice.".into());
            return Task::none();
        }
        self.reset_voice();
        self.voice_error = None;
        self.voice_status = "Waiting for Discord voice server…".into();
        self.voice = Some(target);
        self.send_voice_state();
        self.voice_join_watchdog()
    }

    fn send_voice_state(&self) {
        if let (Some(v), Some(gw)) = (&self.voice, &self.gw) {
            let _ = gw.try_send(GatewayCommand::VoiceState {
                guild_id: v.guild_id.clone(),
                channel_id: Some(v.channel.id.clone()),
                mute: self.mic_muted,
                deaf: self.deafened,
            });
        }
    }

    fn send_voice_state_leave(&self) {
        if let (Some(v), Some(gw)) = (&self.voice, &self.gw) {
            let _ = gw.try_send(GatewayCommand::VoiceState {
                guild_id: v.guild_id.clone(),
                channel_id: None,
                mute: self.mic_muted,
                deaf: self.deafened,
            });
        }
    }

    fn apply_list_ops(&mut self, guild: &str, ops: Vec<ListOp>) -> Task<Msg> {
        let mut urls = Vec::new();
        for op in &ops {
            let mut touch = |item: &ListItem| {
                if let ListItem::Member(member) = item {
                    self.presence.insert(member.user.id.clone(), member.info.clone());
                    urls.push(member.user.avatar_url());
                    if let Some(hash) = &member.avatar {
                        urls.push(User::guild_avatar_url(guild, &member.user.id, hash));
                    }
                }
            };
            match op {
                ListOp::Sync { items, .. } => items.iter().for_each(touch),
                ListOp::Insert(_, item) | ListOp::Update(_, item) => touch(item),
                ListOp::Delete(_) => {}
            }
        }
        let list = self.member_lists.entry(guild.to_string()).or_default();
        for op in ops {
            match op {
                ListOp::Sync { start, items } => {
                    if list.len() < start + items.len() {
                        list.resize(start + items.len(), None);
                    }
                    for (k, item) in items.into_iter().enumerate() {
                        list[start + k] = Some(item);
                    }
                }
                ListOp::Insert(i, item) => {
                    if list.len() < i {
                        list.resize(i, None);
                    }
                    list.insert(i, Some(item));
                }
                ListOp::Update(i, item) => {
                    if list.len() <= i {
                        list.resize(i + 1, None);
                    }
                    list[i] = Some(item);
                }
                ListOp::Delete(i) => {
                    if i < list.len() {
                        list.remove(i);
                    }
                }
            }
        }
        self.want_images(urls)
    }

    fn on(&self, id: &str) -> bool {
        self.enabled.contains(id)
    }

    fn setting(&self, id: &str) -> &str {
        self.plugin_settings.get(id).map(String::as_str).unwrap_or("")
    }

    fn send_activity(&self) {
        if self.bot_session() {
            return;
        }
        if let Some(gw) = &self.gw {
            let custom = self.setting("custom_rpc").trim();
            let activity = if self.on("custom_rpc") && !custom.is_empty() {
                Some(gateway::Activity {
                    name: custom.to_string(),
                    application_id: None,
                    large_image: None,
                })
            } else if self.report_games {
                self.game.as_ref().map(|g| gateway::Activity {
                    name: g.name.clone(),
                    application_id: g.app_id.clone(),
                    large_image: g.icon_url.clone(),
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
        let is_dm = m.guild_id.is_none();
        let focused = FOCUSED.load(Ordering::Relaxed);
        let is_current = self.current.as_ref().is_some_and(|c| c.id == m.channel_id)
            && (!is_dm || (focused && self.section == Section::Home && !self.show_friends && !self.settings_open));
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
            if is_dm {
                if let Some((author, _)) = self.unread_dm_pops.get_mut(&m.channel_id) {
                    *author = m.author.clone();
                } else {
                    self.unread_dm_pops.insert(m.channel_id.clone(), (m.author.clone(), Instant::now()));
                }
                let avatar = self.want_images(vec![m.author.avatar_url()]);
                task = Task::batch([task, avatar]);
                if !self.dms.iter().any(|dm| dm.id == m.channel_id) {
                    if let Some(api) = self.api.clone() {
                        let id = m.channel_id.clone();
                        if self.pending_unread_dms.insert(id.clone()) {
                            let load = Task::perform(
                                async move {
                                    let result = api.channel(&id).await.ok();
                                    (id, result)
                                },
                                |(id, channel)| Msg::UnreadDmLoaded(id, channel),
                            );
                            task = Task::batch([task, load]);
                        }
                    }
                }
            }
            if let Some(g) = &m.guild_id {
                self.unread_guilds.insert(g.clone());
            }
        }

        if !own {
            let mentions_me = m.mention_everyone
                || self
                    .me
                    .as_ref()
                    .is_some_and(|me| m.mentions.iter().any(|u| u.id == me.id));
            if is_dm || mentions_me {
                if !is_current {
                    *self.mentions.entry(m.channel_id.clone()).or_insert(0) += 1;
                    if let Some(g) = &m.guild_id {
                        *self.guild_mentions.entry(g.clone()).or_insert(0) += 1;
                    }
                }
                if self.notifications && self.my_status != "dnd" && (!is_current || !focused) {
                    let mut title = m.author.display().to_string();
                    if let Some(c) = self.channels.values().flatten().find(|c| c.id == m.channel_id) {
                        title = format!("{title} (#{})", c.label());
                    }
                    let mut body = markdown::resolve_tokens(
                        &m.content,
                        |id| m.mentions.iter().find(|u| u.id == id).map(|u| u.display().to_string()),
                        |_| None,
                    );
                    if body.trim().is_empty() {
                        body = if m.attachments.is_empty() {
                            "Sent a message".into()
                        } else {
                            "Sent an attachment".into()
                        };
                    }
                    task = Task::batch([
                        task,
                        Task::perform(toast::show(title, body), |_| Msg::Noop),
                    ]);
                }
            }
        }
        task
    }

    fn notification_count(&self) -> u32 {
        self.mentions.values().copied().fold(0, u32::saturating_add)
    }

    fn window_title(&self) -> String {
        let n = self.notification_count();
        if n > 0 {
            format!("({n}) Discord Lite")
        } else {
            "Discord Lite".into()
        }
    }

    /// Forget the unread/mention state of a channel.
    fn mark_read(&mut self, channel_id: &str) {
        self.unread_channels.remove(channel_id);
        self.unread_dm_pops.remove(channel_id);
        let n = self.mentions.remove(channel_id).unwrap_or(0);
        if n > 0 {
            if let Some(g) = self
                .channels
                .iter()
                .find(|(_, v)| v.iter().any(|c| c.id == channel_id))
                .map(|(g, _)| g.clone())
            {
                if let Some(c) = self.guild_mentions.get_mut(&g) {
                    *c = c.saturating_sub(n);
                }
            }
        }
    }

    fn first_text_channel(channels: &[Channel]) -> Option<Channel> {
        channel_rows(channels).into_iter().find_map(|row| match row {
            Row::Channel(channel) => Some(channel),
            Row::Category { .. } => None,
        })
    }

    fn active_channel(&self) -> Option<&Channel> {
        let channel = self.current.as_ref()?;
        match &self.section {
            Section::Home => (!self.show_friends && channel.is_dm()).then_some(channel),
            Section::Guild(guild) => self.channels.get(guild)?
                .iter().any(|member| member.id == channel.id).then_some(channel),
        }
    }

    fn route(&self) -> Option<Route> {
        if self.phase != Phase::Ready {
            return None;
        }
        let channel = self.active_channel().map(|channel| channel.id.clone());
        Some(match &self.section {
            Section::Home => channel.map_or(Route::Friends, Route::DirectMessage),
            Section::Guild(guild) => Route::Server { guild: guild.clone(), channel },
        })
    }

    fn history_target(&self, forward: bool) -> Option<(usize, Route)> {
        self.navigation.target(forward, |route| match route {
            Route::Friends => true,
            Route::DirectMessage(id) => self.dms.iter().any(|dm| dm.id == *id),
            Route::Server { guild, channel } => self.guilds.iter().any(|server| server.id == *guild)
                && channel.as_ref().is_none_or(|id| self.channels.get(guild)
                    .is_some_and(|channels| channels.iter().any(|channel| channel.id == *id))),
        })
    }

    fn navigate_history(&mut self, forward: bool) -> Task<Msg> {
        if self.phase != Phase::Ready || self.viewer.is_some() || self.switcher.is_some() {
            return Task::none();
        }
        let Some((index, route)) = self.history_target(forward) else {
            return Task::none();
        };
        self.popup = None;
        self.profile = None;
        self.workspace_panel = None;
        let task = match &route {
            Route::Friends => self.handle_message(Msg::SelectHome),
            Route::DirectMessage(id) => {
                let channel = self.dms.iter().find(|channel| channel.id == *id).cloned().unwrap();
                self.handle_message(Msg::SelectChannel(channel))
            }
            Route::Server { guild, channel: Some(id) } => {
                let channel = self.channels[guild].iter().find(|channel| channel.id == *id).cloned().unwrap();
                self.section = Section::Guild(guild.clone());
                self.handle_message(Msg::SelectChannel(channel))
            }
            Route::Server { guild, channel: None } => self.handle_message(Msg::SelectGuild(guild.clone())),
        };
        let destination = self.route().unwrap_or(route);
        self.navigation.visit(index, destination);
        task
    }

    // ---- update --------------------------------------------------------------------

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        let msg = match msg {
            Msg::SessionEvent(epoch, message) if epoch == self.session_epoch => *message,
            Msg::SessionEvent(..) => return Task::none(),
            message => message,
        };
        #[cfg(windows)]
        let previous = self.notification_count();
        let task = if let Msg::NavigateHistory(forward) = msg {
            self.navigate_history(forward)
        } else {
            let task = self.handle_message(msg);
            if let Some(route) = self.route() {
                self.navigation.record(route);
            }
            task
        };
        #[cfg(windows)]
        if self.screen_preview.is_some() && !self.voice.as_ref().is_some_and(|call| self.call_is_visible(call)) {
            self.stop_screen_preview();
        }
        #[cfg(windows)]
        if self.screen_share.is_some() && !self.voice.as_ref().is_some_and(|call| self.call_is_visible(call)) {
            self.stop_screen_share();
        }
        let epoch = self.session_epoch;
        let task = task.map(move |message| Msg::SessionEvent(epoch, Box::new(message)));
        #[cfg(windows)]
        if self.notification_count() != previous {
            return Task::batch([task, self.refresh_taskbar_badge()]);
        }
        task
    }

    #[cfg(windows)]
    fn refresh_taskbar_badge(&self) -> Task<Msg> {
        TASKBAR_COUNT.store(self.notification_count(), Ordering::Relaxed);
        if let Some(id) = self.window_id {
            iced::window::run(id, |window| {
                window_icon::set_badge(window, TASKBAR_COUNT.load(Ordering::Relaxed));
            })
            .map(|()| Msg::Noop)
        } else {
            Task::none()
        }
    }

    fn handle_message(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::WindowResized => {}
            #[cfg(windows)]
            Msg::WindowAction(action) => {
                use iced::window;
                let Some(id) = self.window_id else { return Task::none() };
                return match action {
                    WindowAction::Move => window::drag(id),
                    WindowAction::Minimize => window::minimize(id, true),
                    WindowAction::ToggleMaximize => window::toggle_maximize(id),
                    WindowAction::Close => window::close(id),
                    WindowAction::Resize(direction) => window::drag_resize(id, direction),
                };
            }
            #[cfg(windows)]
            Msg::WindowOpened(id) => {
                self.window_id = Some(id);
                return self.refresh_taskbar_badge();
            }
            Msg::WindowUnfocused => self.set_talk_key(false),
            Msg::VoiceTalkKey(key, held) => {
                if key == self.voice_settings.talk_key {
                    self.set_talk_key(held);
                }
            }
            Msg::WindowFocused => {
                if self.section == Section::Home && !self.show_friends && !self.settings_open {
                    if let Some(id) = self.current.as_ref().filter(|channel| channel.is_dm()).map(|channel| channel.id.clone()) {
                        self.mark_read(&id);
                    }
                }
                #[cfg(windows)]
                return self.refresh_taskbar_badge();
            }
            Msg::TokenChanged(t) if !self.account_busy => self.token_input = t,
            Msg::TokenChanged(_) => {}
            Msg::BotLoginToggled(bot) if !self.account_busy && self.account_target.is_none() => {
                self.bot_login = bot;
                self.account_error = None;
            }
            Msg::BotLoginToggled(_) => {}
            Msg::RememberToggled(v) => self.remember = cfg!(windows) && v,
            Msg::SessionEvent(..) => {}
            Msg::ManageAccounts if !self.account_busy => {
                self.close_account_manager();
                self.popup = None;
                self.account_open = true;
                self.account_adding = false;
                self.account_error = None;
            }
            Msg::CloseAccounts if !self.account_busy => self.close_account_manager(),
            Msg::AddAccount if !self.account_busy => {
                self.token_input.clear();
                self.bot_login = false;
                self.account_show_token = false;
                self.account_open = true;
                self.account_adding = true;
                self.account_error = None;
                self.account_target = None;
                self.account_label.clear();
            }
            Msg::SwitchAccount(id) if !self.account_busy => return self.switch_account(id),
            Msg::ReplaceAccount(id) if !self.account_busy => {
                self.token_input.clear();
                self.account_show_token = false;
                self.account_adding = true;
                self.account_target = Some(id.clone());
                self.account_error = None;
                if let Some(account) = self.accounts.accounts.iter().find(|account| account.user.id == id) {
                    self.account_label = account.label.clone();
                    self.bot_login = account.bot;
                }
            }
            Msg::RemoveSavedAccount(id) if !self.account_busy => {
                let active = self.me.as_ref().is_some_and(|user| user.id == id);
                if self.remove_saved(&id) && active {
                    self.clear_session();
                }
            }
            Msg::AccountLabel(label) if !self.account_busy => self.account_label = label.chars().take(40).collect(),
            Msg::ToggleAccountToken => self.account_show_token = !self.account_show_token,
            Msg::ClearAccountNotice(epoch) if epoch == self.session_epoch => self.account_notice = None,
            Msg::ManageAccounts | Msg::CloseAccounts | Msg::AddAccount | Msg::SwitchAccount(_)
            | Msg::ReplaceAccount(_) | Msg::RemoveSavedAccount(_) | Msg::AccountLabel(_) | Msg::ClearAccountNotice(_) => {}
            Msg::Login if self.account_busy => {}
            Msg::Login => {
                if self.token_input.trim().trim_matches('"').is_empty() {
                    self.account_error = Some("Paste your account token first.".into());
                } else {
                    let token = std::mem::take(&mut self.token_input);
                    return self.start_login(token, self.bot_login);
                }
            }
            Msg::Loaded(Ok(b)) => {
                self.account_busy = false;
                let Some(api) = self.login_candidate.take() else { return Task::none() };
                let Some(token) = self.login_secret.take() else { return Task::none() };
                if self.account_target.as_ref().is_some_and(|id| *id != b.me.id) {
                    if self.phase == Phase::Loading { self.phase = Phase::Login; }
                    self.account_error = Some("That token belongs to a different account.".into());
                    return Task::none();
                }
                if cfg!(windows) && (self.remember || self.account_adding || self.account_target.is_some())
                    && !self.save_login(&b.me, &token, api.is_bot())
                {
                    if self.phase == Phase::Loading { self.phase = Phase::Login; }
                    return Task::none();
                }
                let notice = self.me.is_some().then(|| format!("Switched to @{}", b.me.username));
                self.clear_session();
                self.close_account_manager();
                self.account_notice = notice;
                self.api = Some(api);
                self.token = Some(token);
                self.remember = false;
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
                    Some(api) if !api.is_bot() => Task::perform(
                        async move { api.friends().await.map_err(|e| e.to_string()) },
                        Msg::FriendsLoaded,
                    ),
                    _ => Task::none(),
                };
                let font = self.load_emoji_font();
                let notice = if self.account_notice.is_some() {
                    let epoch = self.session_epoch;
                    Task::perform(async { tokio::time::sleep(Duration::from_secs(2)).await },
                        move |_| Msg::ClearAccountNotice(epoch))
                } else { Task::none() };
                return Task::batch([self.want_images(urls), friends, font, notice]);
            }
            Msg::Loaded(Err(error)) => {
                if self.phase == Phase::Loading {
                    self.phase = Phase::Login;
                }
                self.account_busy = false;
                self.login_candidate = None;
                self.login_secret = None;
                if error.contains("(401)") {
                    if let Some(id) = &self.account_target {
                        if let Some(account) = self.accounts.accounts.iter_mut().find(|a| a.user.id == *id) {
                            account.token_valid = false;
                            let _ = self.accounts.save();
                        }
                    }
                    self.account_error = Some("Session expired or token invalid. Enter the token again.".into());
                } else {
                    self.account_error = Some("Couldn't connect to Discord. Try again.".into());
                }
            }
            Msg::Logout if self.account_busy => {}
            Msg::Logout => {
                if let Some(id) = self.me.as_ref().map(|user| user.id.clone()) {
                    if self.accounts.accounts.iter().any(|account| account.user.id == id) {
                        if !self.remove_saved(&id) { return Task::none() }
                    }
                }
                self.clear_session();
                self.close_account_manager();
                self.remember = false;
                self.save_config();
            }

            Msg::NavigateHistory(forward) => return self.navigate_history(forward),
            Msg::SetWorkspacePanel(panel) => {
                self.popup = None;
                self.workspace_panel = panel;
            }
            Msg::SelectHome | Msg::ShowFriends => {
                self.server_call_stage = false;
                self.close_dm_profile();
                self.settings_open = false;
                self.section = Section::Home;
                self.show_friends = true;
            }
            Msg::SelectGuild(id) => {
                self.server_call_stage = false;
                self.close_dm_profile();
                self.settings_open = false;
                self.show_friends = false;
                self.chat_error = None;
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
                if !self.guild_info.contains_key(&id) {
                    if let Some(api) = self.api.clone() {
                        let gid = id.clone();
                        tasks.push(Task::perform(
                            async move {
                                let info = api.guild_info(&gid).await.ok();
                                (gid, info)
                            },
                            |(gid, info)| Msg::GuildInfoLoaded(gid, info),
                        ));
                    }
                }
                if self.active_channel().is_none() {
                    if let Some(channel) = self.channels.get(&id).and_then(|channels| Self::first_text_channel(channels)) {
                        tasks.push(self.handle_message(Msg::SelectChannel(channel)));
                    }
                }
                return Task::batch(tasks);
            }
            Msg::ChannelsLoaded(id, result) => match result {
                Ok(chs) => {
                    let first = Self::first_text_channel(&chs);
                    self.channels.insert(id.clone(), chs);
                    self.refresh_guild_unread(&id);
                    let viewing = self.section == Section::Guild(id.clone());
                    let in_guild = self
                        .current
                        .as_ref()
                        .is_some_and(|c| self.channels[&id].iter().any(|g| g.id == c.id));
                    if viewing && !in_guild {
                        if let Some(c) = first {
                            return self.handle_message(Msg::SelectChannel(c));
                        }
                    }
                }
                Err(e) if self.section == Section::Guild(id) => self.chat_error = Some(e),
                Err(_) => {}
            },
            Msg::SelectChannel(ch) => {
                self.server_call_stage = false;
                self.call_expanded = false;
                if ch.is_dm() {
                    self.section = Section::Home;
                }
                self.settings_open = false;
                self.show_friends = false;
                self.mark_read(&ch.id);
                if self.current.as_ref().is_none_or(|current| current.id != ch.id) {
                    self.close_dm_profile();
                    self.message_search = None;
                    self.pins = None;
                    if self.editing.take().is_none() {
                        self.stash_draft();
                    }
                    self.restore_draft(&ch.id);
                }
                self.popup = None;
                let cached = self.messages.contains_key(&ch.id);
                let id = ch.id.clone();
                self.subscribe_members(&ch);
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

            Msg::ComposerAction(action) => {
                if !matches!(action, text_editor::Action::Scroll { .. }) {
                    self.composer_mentions = ComposerMentions::default();
                }
                self.input.perform(action);
            }
            Msg::MoveComposerMention(delta) => {
                let Some(channel) = &self.current else { return Task::none() };
                let Some((_, _, _, query)) = composer_mention(&self.input) else {
                    return Task::none();
                };
                let count = self.mention_candidates(channel, &query).len();
                if let Some(selected) = self.composer_mentions.selected(count) {
                    let index = (selected as i32 + delta).rem_euclid(count as i32);
                    self.composer_mentions = ComposerMentions::Selected(index as usize);
                }
            }
            Msg::InsertComposerEmoji(emoji) => {
                self.popup = None;
                if self.current.is_some() {
                    self.composer_mentions = ComposerMentions::default();
                    self.input.perform(text_editor::Action::Edit(text_editor::Edit::Paste(
                        std::sync::Arc::new(emoji),
                    )));
                }
            }
            Msg::InsertUserMention(id) => {
                if let (Some(channel), Some((line, start, end, query))) =
                    (&self.current, composer_mention(&self.input))
                {
                    let found = self
                        .mention_candidates(channel, &query)
                        .iter()
                        .any(|(user, _)| user.id == id);
                    if found {
                        self.input.move_to(text_editor::Cursor {
                            position: text_editor::Position { line, column: end },
                            selection: Some(text_editor::Position { line, column: start }),
                        });
                        let at_line_end = self.input.line(line).is_some_and(|text| end == text.text.len());
                        let separator = if at_line_end { " " } else { "" };
                        self.input.perform(text_editor::Action::Edit(text_editor::Edit::Paste(
                            std::sync::Arc::new(format!("<@{id}>{separator}")),
                        )));
                        self.composer_mentions = ComposerMentions::default();
                    }
                }
            }
            Msg::Send => {
                let content = self.input.text().trim().to_string();
                let has_files = !self.staged.is_empty() && self.editing.is_none();
                if content.is_empty() && !has_files {
                    return Task::none();
                }
                let (Some(api), Some(ch)) = (self.api.clone(), self.active_channel().cloned()) else {
                    return Task::none();
                };
                let focus = iced::widget::operation::focus(iced::widget::Id::new("chat-composer"));
                if self.editing.is_none()
                    && (self.pending_sends.contains_key(&ch.id) || self.failed_sends.contains_key(&ch.id))
                {
                    return Task::none();
                }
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
                if let Some(edit_id) = self.editing.take() {
                    self.restore_draft(&ch.id);
                    let edit = Task::perform(
                        async move {
                            api.edit_message(&ch.id, &edit_id, &content)
                                .await
                                .map_err(|e| e.to_string())
                        },
                        Msg::ActionDone,
                    );
                    return Task::batch([focus, edit]);
                }
                let draft = self.take_draft();
                let reply = draft.reply_to.as_ref().map(|(id, _)| id.clone());
                let guild = match &self.section {
                    Section::Guild(g) if !ch.is_dm() => Some(g.clone()),
                    _ => None,
                };
                let paths = draft.staged.clone();
                self.send_id = self.send_id.wrapping_add(1);
                let attempt = self.send_id;
                self.pending_sends.insert(ch.id.clone(), PendingSend { id: attempt, draft });
                let send = Task::perform(
                    async move {
                        let reference = reply.as_deref().map(|id| (id, guild.as_deref()));
                        let result = if paths.is_empty() {
                            api.send_reply(&ch.id, &content, reference).await.map_err(|e| e.to_string())
                        } else {
                            match api::read_files(paths).await {
                                Ok(files) => api.send_files(&ch.id, &content, reference, files)
                                    .await.map_err(|e| e.to_string()),
                                Err(e) => Err(e.to_string()),
                            }
                        };
                        (ch.id, result)
                    },
                    move |(id, result)| Msg::SendFinished(id, attempt, result),
                );
                return Task::batch([focus, send]);
            }
            Msg::PickFiles => {
                #[cfg(windows)]
                {
                    let Some(channel) = self.current.as_ref() else {
                        return Task::none();
                    };
                    let channel_id = channel.id.clone();
                    return Task::perform(
                        async move {
                            let paths = rfd::AsyncFileDialog::new()
                                .set_title("Upload a file")
                                .pick_files()
                                .await
                                .map(|files| {
                                    files.into_iter().map(|file| file.path().to_path_buf()).collect()
                                })
                                .unwrap_or_default();
                            (channel_id, paths)
                        },
                        |(id, paths)| Msg::FilesPicked(id, paths),
                    );
                }
                #[cfg(not(windows))]
                {
                    self.chat_error = Some("File picker is Windows-only here: drag files onto the window instead.".into());
                }
            }
            Msg::FilesPicked(id, paths) => {
                if self.phase != Phase::Ready || paths.is_empty() {
                    return Task::none();
                }
                self.stage_in_channel(id, paths.into_iter().map(StagedAttachment::File));
            }
            #[cfg(windows)]
            Msg::PasteMedia => {
                let Some(channel) = self.current.as_ref() else { return Task::none() };
                if self.phase != Phase::Ready || self.editing.is_some() {
                    return Task::none();
                }
                let id = channel.id.clone();
                return Task::perform(
                    async move {
                        let result = tokio::task::spawn_blocking(clipboard_media::read).await
                            .map_err(|error| error.to_string())
                            .and_then(|result| result.map_err(|error| error.to_string()));
                        (id, result)
                    },
                    |(id, result)| Msg::ClipboardMediaLoaded(id, result),
                );
            }
            #[cfg(windows)]
            Msg::ClipboardMediaLoaded(id, result) if self.phase == Phase::Ready => match result {
                Ok(files) if !files.is_empty() => self.stage_in_channel(id, files),
                Err(error) if self.current.as_ref().is_some_and(|channel| channel.id == id) => {
                    self.chat_error = Some(error);
                }
                _ => {}
            },
            #[cfg(windows)]
            Msg::ClipboardMediaLoaded(..) => {}
            Msg::FileDropped(path) => {
                if self.phase == Phase::Ready {
                    if let Some(channel) = &self.current {
                        if self.editing.is_some() {
                            let draft = self.drafts.entry(channel.id.clone()).or_default();
                            Self::stage_in(&mut draft.staged, StagedAttachment::File(path));
                        } else {
                            self.stage(path);
                        }
                    }
                }
            }
            Msg::RemoveStaged(i) => {
                if i < self.staged.len() {
                    self.staged.remove(i);
                }
            }
            Msg::ViewImage(url, name) => {
                let task = self.want_media(vec![url.clone()]);
                self.viewer = Some((url, name));
                return task;
            }
            Msg::CloseViewer => self.viewer = None,
            Msg::ToggleCallFocus => self.call_focus = !self.call_focus,
            Msg::ToggleCallExpanded => self.call_expanded = !self.call_expanded,
            Msg::ToggleCallPreview => self.hide_call_preview = !self.hide_call_preview,
            Msg::ToggleServerCallChat => self.server_call_chat = !self.server_call_chat,
            #[cfg(debug_assertions)]
            Msg::ShowDemoIncomingCall(visible) => self.demo_incoming_call = visible,
            #[cfg(debug_assertions)]
            Msg::AnswerDemoCall(accept) => {
                self.demo_incoming_call = false;
                if accept {
                    self.load_demo("voice");
                }
            }
            Msg::ShowActiveCall => {
                if let Some(call) = self.voice.clone() {
                    self.settings_open = false;
                    self.hide_call_preview = false;
                    if let Some(guild) = call.guild_id {
                        self.close_dm_profile();
                        self.section = Section::Guild(guild);
                        self.server_call_stage = true;
                    } else {
                        return self.handle_message(Msg::SelectChannel(call.channel));
                    }
                }
            }
            Msg::JoinVoice(channel) => {
                let guild_id = if channel.is_dm() {
                    None
                } else if let Section::Guild(guild) = &self.section {
                    Some(guild.clone())
                } else {
                    return Task::none();
                };
                let server = guild_id.is_some();
                let task = self.join_voice(VoiceSession { guild_id, channel });
                if server && self.voice.as_ref().is_some_and(|call| call.guild_id.is_some()) {
                    self.server_call_stage = true;
                    self.settings_open = false;
                }
                return task;
            }
            Msg::RetryVoiceJoin => {
                if let Some(target) = self.voice_retry.clone() {
                    return self.join_voice(target);
                }
            }
            Msg::VoiceJoinTimeout(attempt) => {
                if attempt == self.voice_attempt && self.voice.is_some() && self.voice_conn.is_none() {
                    let target = self.voice.take();
                    self.reset_voice();
                    self.voice_retry = target;
                    self.voice_error = Some("Discord did not provide a voice server for this conversation.".into());
                }
            }
            Msg::VoiceServerSettled(attempt) => {
                if attempt == self.voice_attempt && self.voice_server_pending {
                    self.stop_voice_transport();
                    self.voice_status = "Reconnecting to voice…".into();
                    return self.maybe_start_voice();
                }
            }
            Msg::VoiceFailureSettled(attempt, error) => {
                if attempt == self.voice_attempt && self.voice.is_some() {
                    let target = self.voice.take();
                    self.reset_voice();
                    self.voice_retry = target;
                    self.voice_error = Some(error);
                }
            }
            #[cfg(windows)]
            Msg::ToggleScreenPreview => {
                let target = self.voice.as_ref().filter(|_| self.voice_joined)
                    .map(|call| call.channel.id.clone());
                let start = self.screen_preview.is_none();
                self.stop_screen_preview();
                if start {
                    self.screen_preview = target;
                }
            }
            #[cfg(windows)]
            Msg::ScreenPreviewFrame(generation, result) => {
                if self.screen_preview_generation == generation && self.screen_preview.is_some() {
                    match result {
                        Ok(frame) => self.screen_preview_frame = Some(frame),
                        Err(error) => {
                            self.stop_screen_preview();
                            self.screen_preview_error = Some(error);
                        }
                    }
                }
            }
            #[cfg(windows)]
            Msg::ToggleScreenShare => return self.toggle_screen_share(),
            #[cfg(windows)]
            Msg::ScreenShareTimeout(generation) => {
                if self.screen_share.as_ref().is_some_and(|share| share.generation == generation && share.transport.is_none()) {
                    self.fail_screen_share("Discord didn't allocate a stream in time.".into());
                }
            }
            #[cfg(windows)]
            Msg::ScreenShareEvent(generation, event) => self.screen_share_event(generation, event),
            Msg::LeaveVoice => {
                self.send_voice_state_leave();
                self.reset_voice();
            }
            Msg::DismissVoiceError => {
                self.voice_error = None;
                self.voice_retry = None;
            }
            Msg::VoiceEvent(attempt, _) if attempt != self.voice_attempt => {}
            Msg::VoiceEvent(_, e) => match e {
                voice::VoiceEvent::Status(s) => self.voice_status = s,
                voice::VoiceEvent::AudioIssue(issue) => self.audio_issue = issue,
                voice::VoiceEvent::WaitingForPeer => {
                    self.voice_joined = true;
                    self.voice_ready = false;
                    self.voice_status.clear();
                }
                voice::VoiceEvent::SettingUp(status) => {
                    self.voice_joined = true;
                    self.voice_ready = false;
                    self.voice_status = status.into();
                }
                voice::VoiceEvent::Ready => {
                    self.voice_joined = true;
                    self.voice_ready = true;
                    self.voice_status.clear();
                }
                voice::VoiceEvent::Participants(ids) => {
                    self.call_roster = Some(ids.into_iter().collect());
                }
                voice::VoiceEvent::Speaking { user_id, speaking } => {
                    if speaking {
                        self.speaking.insert(user_id);
                    } else {
                        self.speaking.remove(&user_id);
                    }
                }
                voice::VoiceEvent::Terminated => {
                    let target = self.voice.take();
                    self.reset_voice();
                    self.voice_retry = target;
                    self.voice_error = Some(voice::close_reason(4022));
                }
                voice::VoiceEvent::Failed(error) => {
                    // The old server may close before Discord delivers a move.
                    let attempt = self.voice_attempt;
                    return Task::perform(async move {
                        tokio::time::sleep(Duration::from_millis(1200)).await;
                        (attempt, error)
                    }, |(attempt, error)| Msg::VoiceFailureSettled(attempt, error));
                }
            },
            Msg::ToggleMute => {
                if self.deafened {
                    self.deafened = false;
                    self.mic_muted = false;
                } else {
                    self.mic_muted = !self.mic_muted;
                }
                self.sync_voice_flags();
                self.send_voice_state();
            }
            Msg::ToggleDeafen => {
                self.deafened = !self.deafened;
                if self.deafened {
                    self.mic_muted = true;
                }
                self.sync_voice_flags();
                self.send_voice_state();
            }
            Msg::SendFinished(channel_id, attempt, result) => {
                if self.pending_sends.get(&channel_id).is_none_or(|send| send.id != attempt) {
                    return Task::none();
                }
                let pending = self.pending_sends.remove(&channel_id).unwrap();
                match result {
                    Ok(message) => return self.push_message(message),
                    Err(error) => {
                        self.failed_sends.insert(channel_id, FailedSend { draft: pending.draft, error });
                    }
                }
            }
            Msg::RestoreFailedSend => {
                if self.composer_is_empty() && self.editing.is_none() {
                    if let Some(id) = self.current.as_ref().map(|channel| channel.id.as_str()) {
                        if let Some(failed) = self.failed_sends.remove(id) {
                            self.apply_draft(failed.draft);
                            return iced::widget::operation::focus(iced::widget::Id::new("chat-composer"));
                        }
                    }
                }
            }
            Msg::DismissFailedSend => {
                if let Some(channel) = &self.current {
                    self.failed_sends.remove(&channel.id);
                }
            }

            Msg::Gateway(event) => match event {
                GatewayEvent::Connected(tx) => {
                    self.gw = Some(tx);
                    self.gw_status = "Connected".into();
                    self.send_activity();
                    if let Some(gw) = &self.gw {
                        let _ = gw.try_send(GatewayCommand::SetStatus(self.my_status.clone()));
                    }
                    if let Some(ch) = self.current.clone() {
                        self.subscribe_members(&ch);
                    }
                    // Catch up on anything missed while disconnected.
                    if let Some(c) = self.current.clone() {
                        return self.load_messages(&c.id);
                    }
                }
                GatewayEvent::Ready(u, _session) => {
                    #[cfg(windows)]
                    {
                        self.gateway_session_id = _session;
                    }
                    if self.me.is_none() {
                        self.me = Some(u);
                    }
                }
                GatewayEvent::MessageCreate(m) => return self.push_message(m),
                GatewayEvent::MessageUpdate(u) => {
                    if let Some(list) = self.messages.get_mut(&u.channel_id) {
                        if let Some(m) = list.iter_mut().find(|m| m.id == u.id) {
                            let content_changed = u.content.is_some();
                            if let Some(content) = u.content {
                                m.content = content;
                                m.edited_timestamp = u.edited_timestamp;
                            }
                            if let Some(r) = u.reactions {
                                m.reactions = r;
                            }
                            let refresh_previews = content_changed || u.embeds.is_some()
                                || u.attachments.is_some()
                                || u.flags.is_some();
                            if let Some(embeds) = u.embeds {
                                m.embeds = embeds;
                            }
                            if let Some(attachments) = u.attachments {
                                m.attachments = attachments;
                            }
                            if let Some(flags) = u.flags {
                                m.flags = flags;
                            }
                            if let Some(pinned) = u.pinned {
                                m.pinned = pinned;
                            }
                            if refresh_previews {
                                let message = m.clone();
                                return self.images_for(std::slice::from_ref(&message));
                            }
                        }
                    }
                }
                GatewayEvent::ChannelPinsUpdated(channel_id) => {
                    if self.current.as_ref().is_some_and(|channel| channel.id == channel_id) {
                        return self.load_pins(false);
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
                GatewayEvent::Reaction {
                    channel_id,
                    message_id,
                    user_id,
                    emoji,
                    add,
                } => {
                    let mine = self.me.as_ref().is_some_and(|u| u.id == user_id);
                    if let Some(m) = self
                        .messages
                        .get_mut(&channel_id)
                        .and_then(|l| l.iter_mut().find(|m| m.id == message_id))
                    {
                        let image = if add { reaction_image_url(&emoji) } else { None };
                        match m.reactions.iter_mut().find(|r| r.emoji == emoji) {
                            Some(r) if add => {
                                r.count += 1;
                                r.me |= mine;
                            }
                            Some(r) => {
                                r.count = r.count.saturating_sub(1);
                                if mine {
                                    r.me = false;
                                }
                            }
                            None if add => m.reactions.push(model::Reaction {
                                count: 1,
                                emoji,
                                me: mine,
                            }),
                            None => {}
                        }
                        m.reactions.retain(|r| r.count > 0);
                        if let Some(url) = image {
                            return self.want_images(vec![url]);
                        }
                    }
                }
                GatewayEvent::Voice(mut v) => {
                    let mine = self.is_me(&v.user_id);
                    let mut urls = Vec::new();
                    if v.channel_id.is_none() {
                        self.voice_users.remove(&v.user_id);
                        self.speaking.remove(&v.user_id);
                    } else {
                        if let Some(previous) = self.voice_users.get(&v.user_id)
                            .filter(|previous| previous.guild_id == v.guild_id && v.user.is_none())
                        {
                            v.user.clone_from(&previous.user);
                            if v.avatar.is_none() {
                                v.avatar.clone_from(&previous.avatar);
                            }
                            if v.name.is_empty() {
                                v.name.clone_from(&previous.name);
                            }
                        }
                        if let Some(user) = &v.user {
                            urls.push(user.avatar_url());
                        }
                        if let (Some(guild), Some(hash)) = (&v.guild_id, &v.avatar) {
                            urls.push(User::guild_avatar_url(guild, &v.user_id, hash));
                        }
                        self.voice_users.insert(v.user_id.clone(), v.clone());
                    }
                    let images = self.want_images(urls);
                    return if mine {
                        Task::batch([images, self.voice_state_changed(&v)])
                    } else {
                        images
                    };
                }
                #[cfg(windows)]
                GatewayEvent::StreamCreated { key, server_id, channel_id } => {
                    if let Some(share) = self.screen_share.as_mut().filter(|share| share.key == key) {
                        share.server = Some((server_id, channel_id));
                        return self.connect_screen_share();
                    }
                }
                #[cfg(windows)]
                GatewayEvent::StreamServer { key, endpoint, token } => {
                    if let Some(share) = self.screen_share.as_mut().filter(|share| share.key == key) {
                        if let Some(endpoint) = endpoint.filter(|_| !token.is_empty()) {
                            if share.transport.is_some() {
                                return Task::none();
                            }
                            share.endpoint = Some((endpoint, token));
                            return self.connect_screen_share();
                        }
                        if share.transport.is_some() {
                            self.fail_screen_share("Discord reset the screen share connection.".into());
                        }
                    }
                }
                #[cfg(windows)]
                GatewayEvent::StreamDeleted { key, reason } => {
                    if self.screen_share.as_ref().is_some_and(|share| share.key == key) {
                        self.end_screen_share(reason.as_deref());
                    }
                }
                #[cfg(not(windows))]
                GatewayEvent::StreamCreated { .. } | GatewayEvent::StreamServer { .. } | GatewayEvent::StreamDeleted { .. } => {}
                GatewayEvent::VoiceServer { id, token, endpoint } => {
                    let matches_call = self.voice.as_ref().is_some_and(|call| {
                        call.guild_id.as_deref().unwrap_or(&call.channel.id) == id.as_str()
                    });
                    if !matches_call {
                        return Task::none();
                    }
                    if let Some(endpoint) = endpoint {
                        let server = (id, token, endpoint);
                        if self.voice_server.as_ref() == Some(&server) {
                            return Task::none();
                        }
                        self.voice_server = Some(server);
                        self.voice_server_pending = true;
                        if self.voice_conn.is_some() {
                            let attempt = self.voice_attempt;
                            return Task::perform(async move {
                                tokio::time::sleep(Duration::from_millis(500)).await;
                                attempt
                            }, Msg::VoiceServerSettled);
                        }
                        return self.maybe_start_voice();
                    }
                    self.stop_voice_transport();
                    self.voice_server = None;
                    self.voice_server_pending = false;
                    self.voice_status = "Waiting for Discord to move the voice server…".into();
                    return self.voice_join_watchdog();
                }
                GatewayEvent::MemberList { guild_id, ops } => return self.apply_list_ops(&guild_id, ops),
                GatewayEvent::Presence { user_id, info } => {
                    if info.online() {
                        let artwork = self.profile.as_ref().filter(|profile| profile.user.id == user_id)
                            .and_then(|_| info.game.as_ref()?.artwork.clone());
                        self.presence.insert(user_id, info);
                        if let Some(url) = artwork {
                            return self.want_images(vec![url]);
                        }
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
                    #[cfg(windows)]
                    {
                        self.gateway_session_id = None;
                        self.stop_screen_share();
                    }
                    self.gw_status = format!("Reconnecting... ({reason})");
                }
            },

            Msg::GameTick(game) => {
                if game != self.game {
                    let previous = self.game.as_ref().map(|game| game.name.as_str());
                    let next = game.as_ref().map(|game| game.name.as_str());
                    if previous != next {
                        self.game_started = next.map(|_| Instant::now());
                    }
                    self.game = game;
                    self.send_activity();

                    let url = self.game.as_ref().and_then(|game| game.icon_url.clone());
                    let path = self.game.as_ref().and_then(|game| game.exe_path.clone());
                    let mut tasks = Vec::new();
                    if let Some(url) = url {
                        tasks.push(self.want_images(vec![url]));
                    }
                    // Try the executable even if a CDN icon is listed, in case that artwork
                    // is unavailable or slow to load.
                    if let Some(path) = path {
                        if !self.app_icons.contains_key(&path)
                            && self.app_icons_pending.insert(path.clone())
                        {
                            tasks.push(Task::perform(
                                async move {
                                    let result = appicon::extract(path.clone()).await;
                                    (path, result)
                                },
                                |(path, result)| Msg::AppIcon(path, result),
                            ));
                        }
                    }
                    return Task::batch(tasks);
                }
            }
            Msg::AppIcon(path, file) => {
                if let Some(f) = file {
                    self.app_icons.insert(path, Handle::from_path(f));
                }
            }
            Msg::DragStart(panel) => {
                let start = match panel {
                    Panel::Sidebar => self.sidebar_width(),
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
            Msg::CompactLayout => {
                self.text_scale = 0.90;
                TEXT_SCALE.store(self.text_scale.to_bits(), Ordering::Relaxed);
                self.sidebar_w = 244.0;
                self.right_w = 248.0;
                self.save_config();
            }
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
                self.popup = None;
                self.profile = None;
                let existing = self
                    .dms
                    .iter()
                    .find(|c| {
                        c.kind == model::CH_DM && c.recipients.first().is_some_and(|u| u.id == uid)
                    })
                    .cloned();
                if let Some(c) = existing {
                    return self.handle_message(Msg::SelectChannel(c));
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
                return Task::batch([task, self.handle_message(Msg::SelectChannel(ch))]);
            }
            Msg::DmOpened(Err(e)) => self.chat_error = Some(format!("Couldn't open DM: {e}")),
            Msg::UnreadDmLoaded(id, channel) => {
                self.pending_unread_dms.remove(&id);
                if self.phase == Phase::Ready && self.unread_dm_pops.contains_key(&id) {
                    if let Some(channel) = channel.filter(|channel| channel.is_dm() && channel.id == id) {
                        if !self.dms.iter().any(|dm| dm.id == id) {
                            let urls = channel.recipients.iter().map(User::avatar_url).collect();
                            self.dms.push(channel);
                            self.dms.sort_by_key(|dm| std::cmp::Reverse(snowflake(&dm.last_message_id)));
                            if let Some((_, started)) = self.unread_dm_pops.get_mut(&id) {
                                *started = Instant::now();
                            }
                            return self.want_images(urls);
                        }
                    }
                }
            }
            Msg::Noop => {}
            Msg::EmojiFontFound(r) => match r {
                Ok((name, bytes)) => {
                    self.emoji_font_status = format!("Loading {name}...");
                    return iced::font::load(bytes)
                        .map(move |r| Msg::EmojiFontLoaded(name.clone(), r.is_ok()));
                }
                Err(e) => {
                    self.emoji_font_busy = false;
                    self.emoji_font_status = e;
                }
            },
            Msg::EmojiFontLoaded(name, ok) => {
                self.emoji_font_busy = false;
                if ok {
                    self.emoji_font = Some(Font::with_name(Box::leak(name.clone().into_boxed_str())));
                    self.emoji_font_status = format!("Using the \"{name}\" font.");
                } else {
                    self.emoji_font_status = "That font file couldn't be loaded.".into();
                }
            }
            Msg::DownloadEmojiFont => {
                if !self.on("apple_emoji") || self.emoji_font_busy || self.emoji_font.is_some() {
                    return Task::none();
                }
                self.emoji_font_status = "Downloading the color emoji font (about 111 MB)…".into();
                self.emoji_font_busy = true;
                return Task::perform(emoji::download_font(), Msg::EmojiFontFound);
            }
            Msg::OpenAppFolder => {
                let dir = config::dir();
                let _ = std::fs::create_dir_all(&dir);
                config::open_external(&dir.to_string_lossy());
            }
            Msg::Context(menu) => {
                let (cx, cy) = (load_f(&CURSOR_X), load_f(&CURSOR_Y) - TITLE_HEIGHT);
                let (w, h) = self.menu_size(&menu);
                let (ww, wh) = (load_f(&WIN_W), load_f(&WIN_H) - TITLE_HEIGHT);
                let up = matches!(menu, Menu::Status);
                let x = cx.min(ww - w - 8.0).max(8.0);
                let y = if up { cy - h - 8.0 } else { cy }.min(wh - h - 8.0).max(8.0);
                self.popup = Some(Popup { menu, x, y });
            }
            Msg::ClosePopup => self.popup = None,
            Msg::SetStatus(st) => {
                self.popup = None;
                self.my_status = st.clone();
                self.save_config();
                if let Some(gw) = &self.gw {
                    let _ = gw.try_send(GatewayCommand::SetStatus(st));
                }
            }
            Msg::HoverMsg(id, true) => self.hover_msg = Some(id),
            Msg::HoverMsg(id, false) => {
                if self.hover_msg.as_deref() == Some(id.as_str()) {
                    self.hover_msg = None;
                }
            }
            Msg::HoverDm(id) => self.hover_dm = id,
            Msg::HoverRail(key, entered) => {
                if entered {
                    self.hover_rail = Some(key);
                } else if self.hover_rail.as_ref() == Some(&key) {
                    self.hover_rail = None;
                }
            }
            Msg::HoverAvatar(row, entered) => {
                if entered {
                    self.hover_avatar = Some(row);
                } else if self.hover_avatar.as_ref() == Some(&row) {
                    self.hover_avatar = None;
                }
            }
            Msg::React(ch, id, emoji, add) => {
                self.popup = None;
                if let Some(api) = self.api.clone() {
                    let part = emoji.url_part();
                    return Task::perform(
                        async move { api.react(&ch, &id, &part, add).await.map_err(|e| e.to_string()) },
                        Msg::ActionDone,
                    );
                }
            }
            Msg::ActionDone(r) => {
                if let Err(e) = r {
                    self.chat_error = Some(e);
                } else {
                    self.chat_error = None;
                }
            }
            Msg::ReplyTo(ch, id) => {
                self.popup = None;
                if let Some(m) = self.messages.get(&ch).and_then(|l| l.iter().find(|m| m.id == id)) {
                    let author = m.author.display().to_owned();
                    self.cancel_edit();
                    self.reply_to = Some((id, author));
                }
            }
            Msg::CancelReply => self.reply_to = None,
            Msg::EditStart(ch, id) => {
                self.popup = None;
                if let Some(m) = self.messages.get(&ch).and_then(|l| l.iter().find(|m| m.id == id)) {
                    let content = m.content.clone();
                    if self.editing.is_none() {
                        self.stash_draft();
                    }
                    self.set_composer_text(&content);
                    self.editing = Some(id);
                    self.reply_to = None;
                }
            }
            Msg::CancelEdit => self.cancel_edit(),
            Msg::DeleteMsg(ch, id) => {
                self.popup = None;
                if let Some(api) = self.api.clone() {
                    return Task::perform(
                        async move {
                            let r = api.delete_message(&ch, &id).await.map_err(|e| e.to_string());
                            (ch, id, r)
                        },
                        |(c, i, r)| Msg::Deleted(c, i, r),
                    );
                }
            }
            Msg::Deleted(ch, id, r) => match r {
                Ok(()) => {
                    if let Some(l) = self.messages.get_mut(&ch) {
                        l.retain(|m| m.id != id);
                    }
                }
                Err(e) => self.chat_error = Some(format!("Couldn't delete: {e}")),
            },
            Msg::SetPin(channel_id, message_id, pinned) => {
                self.popup = None;
                if let Some(api) = self.api.clone() {
                    return Task::perform(
                        async move {
                            let result = api.set_pin(&channel_id, &message_id, pinned)
                                .await.map_err(|e| e.to_string());
                            (channel_id, message_id, result)
                        },
                        move |(channel_id, message_id, result)| {
                            Msg::PinChanged(channel_id, message_id, pinned, result)
                        },
                    );
                }
            }
            Msg::PinChanged(channel_id, message_id, pinned, result) => {
                let current = self.current.as_ref().is_some_and(|channel| channel.id == channel_id);
                match result {
                    Ok(()) => {
                        if let Some(message) = self.messages.get_mut(&channel_id)
                            .and_then(|list| list.iter_mut().find(|message| message.id == message_id))
                        {
                            message.pinned = pinned;
                        }
                        if current {
                            return self.load_pins(false);
                        }
                    }
                    Err(error) if current => {
                        let action = if pinned { "pin" } else { "unpin" };
                        let error = format!("Couldn't {action} the message. {error}");
                        if let Some(pins) = &mut self.pins {
                            pins.error = Some(error);
                        } else {
                            self.chat_error = Some(error);
                        }
                    }
                    Err(_) => {}
                }
            }
            Msg::TogglePins => {
                if self.pins.take().is_none() && self.api.is_some() && self.current.is_some() {
                    self.pins = Some(PinsView::default());
                    self.message_search = None;
                    return self.load_pins(false);
                }
            }
            Msg::LoadPins(older) => return self.load_pins(older),
            Msg::PinsLoaded(channel_id, request, older, result) => {
                let Some(pins) = &mut self.pins else {
                    return Task::none();
                };
                if pins.request != Some(request)
                    || self.current.as_ref().is_none_or(|channel| channel.id != channel_id)
                {
                    return Task::none();
                }
                pins.request = None;
                match result {
                    Ok(page) => {
                        let before = page.items.last().filter(|_| page.has_more)
                            .map(|pin| pin.pinned_at.clone());
                        if page.has_more && (before.is_none() || (older && before == pins.before)) {
                            pins.before = None;
                            pins.error = Some("Discord returned an invalid cursor for older pins.".into());
                        } else {
                            pins.before = before;
                        }
                        if !older {
                            pins.items.clear();
                        }
                        let mut seen: HashSet<String> = pins.items.iter().map(|pin| pin.message.id.clone()).collect();
                        let added = page.items.into_iter().filter(|pin| {
                            pin.message.channel_id == channel_id && seen.insert(pin.message.id.clone())
                        });
                        let previous_count = pins.items.len();
                        pins.items.extend(added);
                        let avatars = pins.items[previous_count..].iter()
                            .map(|pin| pin.message.author.avatar_url()).collect();
                        return self.want_images(avatars);
                    }
                    Err(error) => pins.error = Some(format!("Couldn't load pinned messages. {error}")),
                }
            }
            Msg::CopyText(t) => {
                self.popup = None;
                return iced::clipboard::write(t);
            }
            Msg::CloseDm(id) => {
                self.popup = None;
                if let Some(api) = self.api.clone() {
                    return Task::perform(
                        async move {
                            let r = api.close_dm(&id).await.map_err(|e| e.to_string());
                            (id, r)
                        },
                        |(i, r)| Msg::DmClosed(i, r),
                    );
                }
            }
            Msg::DmClosed(id, r) => match r {
                Ok(()) => {
                    self.dms.retain(|c| c.id != id);
                    self.mark_read(&id);
                    self.drafts.remove(&id);
                    self.pending_sends.remove(&id);
                    self.failed_sends.remove(&id);
                    if self.current.as_ref().is_some_and(|c| c.id == id) {
                        self.close_dm_profile();
                        self.current = None;
                        self.editing = None;
                        self.restore_draft(&id);
                        self.message_search = None;
                        self.pins = None;
                        self.show_friends = true;
                    }
                }
                Err(e) => self.chat_error = Some(format!("Couldn't close the DM: {e}")),
            },
            Msg::MarkRead(id) => {
                self.popup = None;
                self.mark_read(&id);
            }
            Msg::OpenProfile(user) => return self.open_profile(user, false),
            Msg::OpenMemberProfile(user, avatar) => {
                return self.open_profile_with_avatar(user, false, avatar);
            }
            Msg::SetProfileTab(tab) => {
                if let Some(profile) = &mut self.profile {
                    profile.full_tab = Some(tab);
                }
            }
            Msg::ProfileNoteChanged(id, note) => {
                if self.profile.as_ref().is_some_and(|profile| profile.user.id == id) {
                    if note.is_empty() {
                        self.profile_notes.remove(&id);
                    } else {
                        self.profile_notes.insert(id, note.chars().take(500).collect());
                    }
                }
            }
            Msg::ToggleDmProfile => {
                if self.profile.as_ref().is_some_and(|profile| profile.in_sidebar) {
                    self.profile = None;
                } else if let Some(user) = self.current.as_ref()
                    .filter(|channel| channel.is_dm() && channel.recipients.len() == 1)
                    .map(|channel| channel.recipients[0].clone())
                {
                    return self.open_profile(user, true);
                }
            }
            Msg::ProfileLoaded(id, r) => {
                let mut urls = Vec::new();
                if let Some(pv) = self.profile.as_mut().filter(|pv| pv.user.id == id) {
                    match r {
                        Ok(d) => {
                            urls.extend(d.banner_url.clone());
                            if let Some(user) = d.user.as_ref().filter(|user| user.id == id) {
                                pv.user = user.clone();
                                urls.push(user.avatar_url());
                            }
                            pv.data = Some(d);
                        }
                        Err(e) => pv.error = Some(e),
                    }
                }
                return self.want_images(urls);
            }
            Msg::CloseProfile => self.profile = None,
            Msg::RemoveFriend(id) => {
                self.popup = None;
                if let Some(api) = self.api.clone() {
                    return Task::perform(
                        async move {
                            let r = api.remove_friend(&id).await.map_err(|e| e.to_string());
                            (id, r)
                        },
                        |(i, r)| Msg::FriendRemoved(i, r),
                    );
                }
            }
            Msg::BlockUser(id) => {
                self.popup = None;
                if let Some(api) = self.api.clone() {
                    return Task::perform(
                        async move {
                            let r = api.block(&id).await.map_err(|e| e.to_string());
                            (id, r)
                        },
                        |(i, r)| Msg::FriendRemoved(i, r),
                    );
                }
            }
            Msg::FriendRemoved(id, r) => match r {
                Ok(()) => self.friends.retain(|u| u.id != id),
                Err(e) => self.chat_error = Some(e),
            },
            Msg::ToggleNotify(v) => {
                self.notifications = v;
                self.save_config();
            }
            Msg::ReduceMotion(value) => {
                self.reduce_motion = value;
                self.save_config();
            }
            Msg::TestNotify => {
                return Task::perform(
                    toast::show("Discord Lite".into(), "Notifications are working.".into()),
                    |_| Msg::Noop,
                );
            }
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
                self.images_pending.remove(&url);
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
                if let Some(url) = model::web_link(&url) {
                    config::open_external(url);
                }
            }
            Msg::RevealEmbedSpoiler(key) => {
                self.revealed_embed_spoilers.insert(key);
            }

            Msg::OpenSettings => self.settings_open = true,
            Msg::OpenVoiceSettings => {
                self.settings_open = true;
                self.settings_tab = SettingsTab::Voice;
                return Self::load_voice_devices();
            }
            Msg::CloseSettings => self.settings_open = false,
            Msg::SetTab(tab) => {
                self.settings_tab = tab;
                if tab == SettingsTab::Voice {
                    return Self::load_voice_devices();
                }
            }
            Msg::RefreshVoiceDevices => return Self::load_voice_devices(),
            Msg::VoiceDevicesLoaded(devices) => self.voice_devices = devices,
            Msg::SelectVoiceInput(device) => {
                self.voice_settings.input = device;
                self.apply_voice_devices();
            }
            Msg::SelectVoiceOutput(device) => {
                self.voice_settings.output = device;
                self.apply_voice_devices();
            }
            Msg::VoiceInputVolume(volume) => {
                self.voice_settings.input_volume = volume;
                self.apply_live_audio_settings();
            }
            Msg::VoiceOutputVolume(volume) => {
                self.voice_settings.output_volume = volume;
                self.apply_live_audio_settings();
            }
            Msg::VoiceParticipantVolume(user_id, volume) => {
                self.voice_settings.participant_volumes.insert(user_id, volume);
                self.apply_live_audio_settings();
            }
            Msg::VoiceSensitivity(sensitivity) => {
                self.voice_settings.sensitivity = sensitivity;
                self.apply_live_audio_settings();
            }
            Msg::ChangeVoiceInputMode(mode) => {
                self.set_talk_key(false);
                self.voice_settings.input_mode = mode;
                self.apply_live_audio_settings();
                self.save_config();
            }
            Msg::ChangeTalkKey(key) => {
                self.set_talk_key(false);
                self.voice_settings.talk_key = key;
                self.save_config();
            }
            Msg::VoiceNoiseFilter(filter) => {
                self.voice_settings.noise_filter = filter;
                self.apply_live_audio_settings();
                self.save_config();
            }
            Msg::TestVoiceDevice(test) => {
                if !self.voice_test_running && self.voice_conn.is_none() {
                    self.voice_test_running = true;
                    self.voice_test = Some(match test {
                        audio::Test::Microphone => "Speak normally for a second…",
                        audio::Test::Speaker => "Playing a test tone…",
                    }.into());
                    let settings = self.voice_settings.clone();
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || audio::test_device(settings, test))
                                .await
                                .map_err(|error| format!("Audio test failed: {error}"))?
                        },
                        Msg::VoiceTestFinished,
                    );
                }
            }
            Msg::VoiceTestFinished(result) => {
                self.voice_test_running = false;
                self.voice_test = Some(match result {
                    Ok(message) | Err(message) => message,
                });
            }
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
                if id == "apple_emoji" && v {
                    return self.load_emoji_font();
                }
                if id == "custom_rpc" {
                    self.send_activity();
                }
            }
            Msg::PluginSetting(id, v) => {
                self.plugin_settings.insert(id, v);
                self.save_config();
            }
            Msg::PluginFilter(v) => self.plugin_filter = v,
            Msg::ApplyRpc => self.send_activity(),
            Msg::GuildInfoLoaded(gid, info) => {
                if let Some(info) = info {
                    if let Some(o) = &info.owner {
                        self.owners.insert(gid.clone(), o.clone());
                    }
                    self.guild_info.insert(gid, info);
                }
            }
            Msg::ToggleMembers => self.show_members = !self.show_members,
            Msg::ToggleMessageSearch if self.message_search.is_some() => {
                self.message_search = None;
                return iced::widget::operation::focus(iced::widget::Id::new("chat-composer"));
            }
            Msg::ToggleMessageSearch | Msg::OpenMessageSearch => {
                if self.current.is_some()
                    && !self.settings_open
                    && !(self.section == Section::Home && self.show_friends)
                    && self.switcher.is_none()
                    && self.workspace_panel.is_none()
                    && self.viewer.is_none()
                    && self.profile.as_ref().is_none_or(|profile| {
                        profile.in_sidebar && self.room_for_dm_profile()
                    })
                {
                    self.popup = None;
                    self.pins = None;
                    self.composer_mentions = ComposerMentions::Dismissed;
                    self.message_search.get_or_insert_with(String::new);
                    return iced::widget::operation::focus(iced::widget::Id::new("chat-search"));
                }
            }
            Msg::MessageSearchChanged(query) => {
                if let Some(search) = &mut self.message_search {
                    *search = query;
                }
            }
            Msg::LoadMoreSearchHistory => {
                if let Some(channel) = &self.current {
                    let id = channel.id.clone();
                    if !self.loading_older.contains(&id) && !self.exhausted.contains(&id) {
                        return self.load_older(&id);
                    }
                }
            }
            Msg::OpenSwitcher => {
                if self.phase == Phase::Ready {
                    self.popup = None;
                    self.profile = None;
                    self.workspace_panel = None;
                    self.switcher = Some(String::new());
                    return iced::widget::operation::focus(iced::widget::Id::new("switcher"));
                }
            }
            Msg::SwitcherInput(v) => self.switcher = Some(v),
            Msg::Escape => {
                if self.account_open {
                    return self.handle_message(Msg::CloseAccounts);
                }
                #[cfg(debug_assertions)]
                if self.demo_incoming_call {
                    return self.handle_message(Msg::ShowDemoIncomingCall(false));
                }
                if self.viewer.take().is_none()
                    && self.switcher.take().is_none()
                    && self.workspace_panel.take().is_none()
                    && self.popup.take().is_none()
                    && self.profile.take().is_none()
                    && !self.settings_open
                    && !(self.section == Section::Home && self.show_friends)
                {
                    if let (Some(channel), Some((_, _, _, query))) =
                        (&self.current, composer_mention(&self.input))
                    {
                        let count = self.mention_candidates(channel, &query).len();
                        if self.composer_mentions.selected(count).is_some() {
                            self.composer_mentions = ComposerMentions::Dismissed;
                            return Task::none();
                        }
                    }
                    if self.message_search.take().is_some() {
                        return iced::widget::operation::focus(iced::widget::Id::new("chat-composer"));
                    }
                    self.pins = None;
                }
            }
            Msg::SwitcherGo(target) => {
                if self.profile.as_ref().is_some_and(|profile| profile.full_tab.is_some()) {
                    self.profile = None;
                }
                self.switcher = None;
                self.workspace_panel = None;
                match target {
                    Target::Guild(g) => return self.handle_message(Msg::SelectGuild(g)),
                    Target::Channel(Some(g), c) => {
                        self.section = Section::Guild(g);
                        return self.handle_message(Msg::SelectChannel(c));
                    }
                    Target::Channel(None, c) => {
                        self.section = Section::Home;
                        return self.handle_message(Msg::SelectChannel(c));
                    }
                }
            }
            Msg::MarkGuildRead(g) => {
                self.popup = None;
                let ids: Vec<String> = self
                    .channels
                    .get(&g)
                    .map(|l| l.iter().map(|c| c.id.clone()).collect())
                    .unwrap_or_default();
                for id in ids {
                    self.mark_read(&id);
                }
                self.unread_guilds.remove(&g);
                self.guild_mentions.remove(&g);
            }
            Msg::EmojisLoaded(gid, result) => match result {
                Ok(mut list) if self.phase == Phase::Ready => {
                    list.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
                    for emoji in &list {
                        self.emojis.entry(emoji.name.clone()).or_insert_with(|| emoji.clone());
                    }
                    let urls = list.iter().take(64).filter_map(|emoji| custom_emoji_url(&emoji.id)).collect();
                    self.guild_emojis.insert(gid, list);
                    return self.want_images(urls);
                }
                Ok(_) => {}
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
        #[cfg(windows)]
        subs.push(iced::window::open_events().map(Msg::WindowOpened));
        #[cfg(windows)]
        if self.screen_preview.as_ref().is_some_and(|channel| {
            self.voice.as_ref().is_some_and(|call| &call.channel.id == channel)
        }) {
            subs.push(Subscription::run(screen_capture::preview)
                .with(self.screen_preview_generation)
                .map(|(generation, frame)| Msg::ScreenPreviewFrame(generation, frame)));
        }
        if self.phase == Phase::Ready {
            if let Some(token) = &self.token {
                subs.push(
                    Subscription::run_with((token.clone(), self.bot_session()), |(token, bot)| {
                        gateway::connect(token.clone(), *bot)
                    })
                        .with(self.session_epoch)
                        .map(|(epoch, event)| Msg::SessionEvent(epoch, Box::new(Msg::Gateway(event)))),
                );
            }
        }
        if self.settings_open && self.settings_tab == SettingsTab::Voice && self.voice_conn.is_some() {
            subs.push(iced::time::every(Duration::from_millis(150)).map(|_| Msg::Noop));
        }
        if !self.reduce_motion
            && self.unread_dm_pops.values().any(|(_, started)| started.elapsed() < DM_POP_DURATION)
        {
            subs.push(iced::time::every(Duration::from_millis(16)).map(|_| Msg::Noop));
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
        subs.push(iced::event::listen_with(track_events));
        let profile_elapsed = self.profile.as_ref().and_then(|profile| self.presence.get(&profile.user.id))
            .and_then(|info| info.game.as_ref()).is_some_and(|game| game.started_at.is_some());
        if !self.typing.is_empty() || profile_elapsed {
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Msg::Tick));
        }
        Subscription::batch(subs)
    }

    // ---- views ---------------------------------------------------------------------

    fn view(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let content: Element<'_, Msg> = match self.phase {
            Phase::Login => self.login_view(),
            Phase::Loading => container(text("Connecting to Discord...").size(ts(20.0)).color(p.text_normal))
                .center(Length::Fill)
                .style(bg(p.bg_primary))
                .into(),
            Phase::Ready => {
                let base: Element<'_, Msg> = row![
                    self.rail(), self.sidebar(), self.divider(Panel::Sidebar), self.main_pane(),
                ].height(Length::Fill).into();
                let mut layers = vec![base];
                if let Some(notice) = &self.account_notice {
                    layers.push(self.account_notice_view(notice));
                }
                if let Some(call) = self.voice.as_ref() {
                    if !self.call_is_visible(call) && !self.hide_call_preview {
                        layers.push(self.mini_call(call));
                    }
                }
                if let Some(pv) = &self.profile {
                    if pv.full_tab.is_some() || !pv.in_sidebar
                        || (!self.settings_open && !self.room_for_dm_profile()) {
                        layers.push(self.profile_layer(pv));
                    }
                }
                if let Some(pop) = &self.popup {
                    layers.push(self.popup_layer(pop));
                }
                if let Some(panel) = self.workspace_panel {
                    layers.push(self.workspace_panel(panel));
                }
                if let Some(q) = &self.switcher {
                    layers.push(self.switcher_layer(q));
                }
                if let Some((url, name)) = &self.viewer {
                    layers.push(self.viewer_layer(url, name));
                }
                #[cfg(debug_assertions)]
                if self.demo_incoming_call {
                    layers.push(self.demo_incoming_layer());
                }
                stack(layers).into()
            }
        };
        let content = if self.account_open {
            stack![content, self.account_layer()].into()
        } else { content };
        if cfg!(windows) || self.phase == Phase::Ready {
            column![self.navigation_bar(), content].height(Length::Fill).into()
        } else {
            content
        }
    }

    fn control_icon(
        &self, icon: icons::Icon, label: &'static str, size: f32, radius: f32,
        foreground: Color, surface: Option<Color>, action: Option<Msg>,
    ) -> Element<'_, Msg> {
        let p = self.palette;
        let face = container(icons::icon(icon, 17.0, foreground)).center(Length::Fill);
        let control = button(face)
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .padding(0)
            .on_press_maybe(action)
            .style(move |_, status| button::Style {
                background: match status {
                    button::Status::Hovered => Some(p.bg_modifier_hover),
                    button::Status::Pressed => Some(p.bg_modifier_active),
                    _ => surface,
                }.map(Background::Color),
                border: border::rounded(radius),
                ..Default::default()
            });
        iced::widget::tooltip(
            control,
            container(typography::subtext_muted(label, ts(1.0), p.text_normal))
                .padding(5).style(bg(p.bg_floating)),
            iced::widget::tooltip::Position::Bottom,
        ).into()
    }

    #[cfg(windows)]
    fn window_control(&self, icon: icons::Icon, action: WindowAction) -> Element<'_, Msg> {
        let p = self.palette;
        let close = matches!(action, WindowAction::Close);
        button(container(icons::icon(icon, 15.0, if close { p.text_header } else { p.text_normal }))
            .center(Length::Fill))
            .padding(0).width(44).height(Length::Fixed(TITLE_HEIGHT))
            .on_press_maybe(self.window_id.map(|_| Msg::WindowAction(action)))
            .style(move |_, state| button::Style {
                background: match state {
                    button::Status::Hovered if close => Some(p.status_dnd),
                    button::Status::Hovered => Some(p.bg_modifier_hover),
                    button::Status::Pressed => Some(p.bg_modifier_active),
                    _ => None,
                }.map(Background::Color),
                ..Default::default()
            }).into()
    }

    fn navigation_bar(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let ready = self.phase == Phase::Ready;
        let (icon, label) = if !ready {
            (icons::Icon::Discord, "Discord Lite".to_owned())
        } else if self.settings_open {
            (icons::Icon::Gear, "Settings".to_owned())
        } else if let Some(channel) = self.active_channel() {
            if channel.is_dm() {
                (icons::Icon::Message, channel.label())
            } else {
                (icons::Icon::Channel, channel.label())
            }
        } else {
            (icons::Icon::Friends, "Friends".to_owned())
        };
        let history_button = |forward, icon, hint| {
            let enabled = ready && self.history_target(forward).is_some();
            self.control_icon(icon, hint, 24.0, 4.0, if enabled { p.text_normal } else { p.text_muted },
                None, enabled.then_some(Msg::NavigateHistory(forward)))
        };
        let left = container(row![
            history_button(false, icons::Icon::Back, "Back (Alt+Left)"),
            history_button(true, icons::Icon::Forward, "Forward (Alt+Right)"),
        ].spacing(4)).padding(iced::Padding::ZERO.left(12.0));
        let title = container(row![
            icons::icon(icon, 16.0, p.text_muted),
            text(label).size(ts(12.0)).font(semibold()).color(p.text_header)
                .wrapping(iced::widget::text::Wrapping::None),
        ].spacing(6).align_y(Alignment::Center)).center(Length::Fill).clip(true);
        #[cfg(windows)]
        let title = mouse_area(title).on_press(Msg::WindowAction(WindowAction::Move))
            .on_double_click(Msg::WindowAction(WindowAction::ToggleMaximize));
        let right = row![
            self.control_icon(icons::Icon::Inbox, "Unread conversations", 32.0, 4.0,
                if self.unread_channels.is_empty() { p.text_muted } else { p.brand_blurple }, None,
                ready.then_some(Msg::SetWorkspacePanel(Some(WorkspacePanel::Unread)))),
            self.control_icon(icons::Icon::Help, "Keyboard shortcuts", 32.0, 4.0, p.text_muted, None,
                ready.then_some(Msg::SetWorkspacePanel(Some(WorkspacePanel::Shortcuts)))),
        ];
        #[cfg(windows)]
        let right = right
            .push(self.window_control(icons::Icon::Minimize, WindowAction::Minimize))
            .push(self.window_control(icons::Icon::Maximize, WindowAction::ToggleMaximize))
            .push(self.window_control(icons::Icon::Close, WindowAction::Close));
        container(row![left, title, right].align_y(Alignment::Center))
            .width(Length::Fill).height(Length::Fixed(TITLE_HEIGHT)).style(bg(p.bg_tertiary)).into()
    }

    fn unread_destinations(&self) -> Vec<(String, String, Target)> {
        let dms = self.dms.iter().filter(|dm| self.unread_channels.contains(&dm.id)).map(|dm| {
            (dm.label(), "Direct message".into(), Target::Channel(None, dm.clone()))
        });
        let channels = self.guilds.iter().flat_map(|guild| {
            self.channels.get(&guild.id).into_iter().flatten()
                .filter(|channel| channel.is_text() && self.unread_channels.contains(&channel.id))
                .map(move |channel| (format!("# {}", channel.label()), guild.name.clone(),
                    Target::Channel(Some(guild.id.clone()), channel.clone())))
        });
        dms.chain(channels).collect()
    }

    fn workspace_panel(&self, panel: WorkspacePanel) -> Element<'_, Msg> {
        let p = self.palette;
        let close = Msg::SetWorkspacePanel(None);
        let title = match panel {
            WorkspacePanel::Unread => "Unread conversations",
            WorkspacePanel::Shortcuts => "Keyboard shortcuts",
        };
        let mut rows = Column::new().spacing(4);
        match panel {
            WorkspacePanel::Unread => {
                let destinations = self.unread_destinations();
                if destinations.is_empty() {
                    let empty = if self.unread_channels.is_empty() {
                        "You're caught up."
                    } else {
                        "Open a server to load its unread conversations."
                    };
                    rows = rows.push(text(empty).size(ts(14.0)).color(p.text_muted));
                }
                for (label, context, target) in destinations {
                    rows = rows.push(button(row![
                        text(label).size(ts(14.0)).color(p.text_normal).width(Length::Fill),
                        text(context).size(ts(12.0)).color(p.text_muted),
                    ].spacing(8).align_y(Alignment::Center))
                    .width(Length::Fill).padding(8).on_press(Msg::SwitcherGo(target))
                    .style(self.sidebar_button_style(false, p.text_normal)));
                }
            }
            WorkspacePanel::Shortcuts => {
                let primary = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
                let shortcuts = [
                    ("Back", "Alt+Left".into()),
                    ("Forward", "Alt+Right".into()),
                    ("Find conversation", format!("{primary}+K")),
                    ("Find in loaded messages", format!("{primary}+F")),
                    ("Add a line to a message", "Shift+Enter".into()),
                    ("Send a message", "Enter".into()),
                    ("Dismiss this panel", "Esc".into()),
                ];
                for (label, key) in shortcuts {
                    rows = rows.push(row![
                        text(label).size(ts(14.0)).color(p.text_normal).width(Length::Fill),
                        text(key).size(ts(13.0)).color(p.text_muted),
                    ].spacing(8).padding([5, 0]));
                }
            }
        }
        let heading = row![
            text(title).font(bold()).size(ts(18.0)).color(p.text_header).width(Length::Fill),
            self.chat_header_action(icons::Icon::Close, "Close", false, Some(close.clone())),
        ].align_y(Alignment::Center);
        let card = container(column![
            heading,
            container(scrollable(rows).height(Length::Shrink)).max_height(330),
        ].spacing(10)).width(Length::Fill).max_width(440).padding(16)
            .style(move |_| container::Style {
                background: Some(Background::Color(p.bg_secondary_alt)),
                border: Border { color: p.bg_modifier_selected, width: 1.0, radius: 9.0.into() },
                ..Default::default()
            });
        let scrim = mouse_area(
            container(Space::new()).width(Length::Fill).height(Length::Fill)
                .style(bg(Color { a: 0.5, ..Color::BLACK })),
        ).on_press(close);
        let card = mouse_area(card).on_press(Msg::Noop);
        stack![scrim, container(card).center(Length::Fill).padding(12)].into()
    }

    fn login_view(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let mut card = Column::new()
            .spacing(14)
            .width(Length::Fixed(440.0))
            .push(text("Discord Lite").size(ts(28.0)).font(bold()).color(p.text_header))
            .push(
                text("Paste your account or bot token to sign in.")
                    .size(ts(14.0))
                    .color(p.text_muted),
            )
            .push(
                text_input(if self.bot_login { "Bot token" } else { "Account token" }, &self.token_input)
                    .secure(true)
                    .on_input(Msg::TokenChanged)
                    .on_submit(Msg::Login)
                    .padding(10)
                    .style(input_style(p)),
            )
            .push(
                checkbox(self.bot_login)
                    .label("Sign in as a bot")
                    .on_toggle(Msg::BotLoginToggled)
                    .text_size(14),
            )
            .push(
                checkbox(cfg!(windows) && self.remember)
                    .label("Remember me on this PC")
                    .on_toggle(Msg::RememberToggled)
                    .text_size(14),
            )
            .push(
                button(text(if self.account_busy { "Signing in…" } else { "Log in" }).color(Color::WHITE).center())
                    .width(Length::Fill)
                    .padding(10)
                    .on_press(Msg::Login)
                    .style(move |_, status| solid_button(p.brand_blurple, status)),
            );

        if cfg!(windows) && !self.accounts.accounts.is_empty() {
            card = card.push(self.manage_accounts_button());
        }
        if let Some(e) = self.account_error.as_ref().or(self.error.as_ref()) {
            card = card.push(text(e.clone()).size(ts(14.0)).color(p.status_dnd));
        }

        card = card.push(
            text(
                "Unofficial client. Using a third-party client with a user account is against \
                 Discord's Terms of Service and can get the account disabled. Never share your \
                 token with anyone.",
            )
            .size(ts(12.0))
            .color(p.text_muted),
        );

        container(container(card).padding(32).style(move |_| container::Style {
            background: Some(Background::Color(p.bg_secondary)),
            border: border::rounded(8),
            ..Default::default()
        }))
        .center(Length::Fill)
        .style(bg(p.bg_primary))
        .into()
    }

    fn sidebar_width(&self) -> f32 {
        responsive_sidebar_width(self.sidebar_w, load_f(&WIN_W))
    }

    fn room_for_right_panel(&self) -> bool {
        load_f(&WIN_W)
            >= RAIL_WIDTH + self.sidebar_width() + 2.0 * DIVIDER_WIDTH
                + MIN_CHAT_WIDTH + self.right_w
    }

    /// A thin strip you can drag to resize the panel next to it.
    fn divider(&self, panel: Panel) -> Element<'_, Msg> {
        let p = self.palette;
        mouse_area(
            container(Space::new())
                .width(Length::Fixed(DIVIDER_WIDTH))
                .height(Length::Fill)
                .style(bg(p.bg_tertiary)),
        )
        .on_press(Msg::DragStart(panel))
        .interaction(iced::mouse::Interaction::ResizingHorizontally)
        .into()
    }

    fn main_pane(&self) -> Element<'_, Msg> {
        if self.settings_open {
            self.settings_view()
        } else if self.server_call_stage {
            if let Some(call) = self.voice.as_ref().filter(|call| self.call_is_visible(call)) {
                let stage = self.call_stage(&call.channel, true);
                if self.server_call_chat && self.active_channel().is_some() {
                    return row![
                        container(stage).width(Length::FillPortion(3)),
                        container(self.chat_column()).width(Length::FillPortion(2)),
                    ].height(Length::Fill).into();
                }
                return stage;
            }
            self.chat()
        } else if self.section == Section::Home && self.bot_session() {
            let p = self.palette;
            container(column![
                text("Bot account").size(ts(22.0)).font(bold()).color(p.text_header),
                text(if self.guilds.is_empty() {
                    "Invite this bot to a server to browse its channels and join voice."
                } else {
                    "Select a server to browse its channels or join voice."
                }).size(ts(14.0)).color(p.text_muted),
            ].spacing(8)).padding(20).center(Length::Fill).style(bg(p.bg_primary)).into()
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
        let home_badge: u32 = self
            .dms
            .iter()
            .map(|c| self.mentions.get(&c.id).copied().unwrap_or(0))
            .sum();

        let mut list = Column::new().spacing(5).padding([7, 0]);
        list = list.push(rail_button(
            p,
            RailIcon::Home,
            "home".to_owned(),
            self.hover_rail.as_deref() == Some("home"),
            self.section == Section::Home,
            home_unread,
            home_badge,
            Msg::SelectHome,
            "Direct Messages".into(),
            None,
        ));
        list = list.push(
            container(Space::new())
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(2.0))
                .style(bg(p.bg_modifier_selected)),
        );
        for dm in self.dms.iter().filter(|dm| self.unread_channels.contains(&dm.id)) {
            let pop = self.unread_dm_pops.get(&dm.id);
            let author = pop.map(|(user, _)| user).or_else(|| dm.recipients.first());
            let progress = if self.reduce_motion {
                1.0
            } else {
                pop.map_or(1.0, |(_, started)| {
                    (started.elapsed().as_secs_f32() / DM_POP_DURATION.as_secs_f32()).min(1.0)
                })
            };
            let icon = RailIcon::UnreadDm {
                image: author.and_then(|user| self.images.get(&user.avatar_url())).cloned(),
                label: initials(author.map_or_else(|| dm.label(), |user| user.display().to_owned()).as_str()),
                progress,
            };
            let key = format!("dm:{}", dm.id);
            let hovered = self.hover_rail.as_ref() == Some(&key);
            list = list.push(rail_button(
                p, icon, key, hovered,
                false,
                true,
                self.mentions.get(&dm.id).copied().unwrap_or(0),
                Msg::SwitcherGo(Target::Channel(None, dm.clone())),
                dm.label(),
                Some(Msg::Context(Menu::Dm(dm.clone()))),
            ));
        }
        for g in &self.guilds {
            let icon = match g.icon_url().and_then(|u| self.images.get(&u)) {
                Some(h) => RailIcon::Image(h.clone()),
                None => RailIcon::Text(initials(&g.name)),
            };
            let key = format!("guild:{}", g.id);
            let hovered = self.hover_rail.as_ref() == Some(&key);
            list = list.push(rail_button(
                p, icon, key, hovered,
                self.section == Section::Guild(g.id.clone()),
                self.unread_guilds.contains(&g.id),
                self.guild_mentions.get(&g.id).copied().unwrap_or(0),
                Msg::SelectGuild(g.id.clone()),
                g.name.clone(),
                Some(Msg::Context(Menu::Guild(g.id.clone()))),
            ));
        }

        container(scrollable(list.align_x(Alignment::Center)).width(Length::Fixed(RAIL_WIDTH)))
            .width(Length::Fixed(RAIL_WIDTH))
            .height(Length::Fill)
            .style(bg(p.bg_tertiary))
            .into()
    }

    fn sidebar(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let body: Element<'_, Msg> = match &self.section {
            Section::Home => self.home_sidebar(),
            Section::Guild(id) => self.guild_sidebar(id),
        };
        container(column![body, self.voice_panel(), self.user_panel()])
            .width(Length::Fixed(self.sidebar_width()))
            .height(Length::Fill)
            .clip(true)
            .style(move |_| container::Style {
                background: Some(Background::Color(p.bg_secondary)),
                border: border::rounded(iced::border::Radius::default().top_left(8)),
                ..Default::default()
            })
            .into()
    }

    fn home_sidebar(&self) -> Element<'_, Msg> {
        let p = self.palette;
        if self.bot_session() {
            return column![workspace_header(text("Bot account").font(semibold()).color(p.text_header),
                p.bg_secondary, p.border_subtle), Space::new().height(Length::Fill)].into();
        }
        let search = workspace_header(
            button(container(row![
                icons::icon(icons::Icon::Search, 14.0, p.text_muted),
                text("Find or start a conversation").size(ts(12.0)).color(p.text_normal)
                    .wrapping(iced::widget::text::Wrapping::None),
            ].spacing(6).align_y(Alignment::Center)).center_y(Length::Fill).clip(true))
                .width(Length::Fill).height(28).padding([0, 8])
                .on_press(Msg::OpenSwitcher)
                .style(move |_, state| button::Style {
                    background: Some(Background::Color(if matches!(state, button::Status::Hovered) {
                        p.bg_modifier_hover
                    } else {
                        p.bg_tertiary
                    })),
                    border: border::rounded(4),
                    ..Default::default()
                }),
            p.bg_secondary,
            p.border_subtle,
        );
        let filter = container(text_input("Filter direct messages", &self.dm_filter)
            .on_input(Msg::DmFilter).padding([4, 6]).size(ts(12.0)).style(input_style(p)))
            .padding([0, 8]);

        let sel = self.show_friends;
        let color = if sel { p.text_header } else { p.text_muted };
        let friends_btn = container(
            button(row![
                icons::icon(icons::Icon::Friends, 17.0, color),
                typography::channel_item("Friends", ts(1.0), color),
            ].spacing(8).align_y(Alignment::Center))
                .width(Length::Fill)
                .padding([8, 10])
                .on_press(Msg::ShowFriends)
                .style(self.sidebar_button_style(sel, color)),
        )
        .padding([0, 8]);

        let label = container(section_label("Direct messages", p.text_muted)).padding([10, 16]);

        let f = self.dm_filter.to_lowercase();
        let items: Vec<Element<'_, Msg>> = self
            .dms
            .iter()
            .filter(|c| f.is_empty() || c.label().to_lowercase().contains(&f))
            .map(|c| self.dm_item(c))
            .collect();
        let list =
            scrollable(Column::with_children(items).spacing(1).padding([0, 8])).height(Length::Fill);

        column![search, friends_btn, label, filter, list].spacing(3).into()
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
                for r in channel_rows_with(chs, true) {
                    match r {
                        Row::Category { id: cid, name } => {
                            hidden = self.collapsed.contains(&cid);
                            let arrow = if hidden { icons::Icon::ChevronRight } else { icons::Icon::ChevronDown };
                            items.push(
                                button(
                                    row![
                                        icons::icon(arrow, 12.0, p.text_muted),
                                        section_label(name, p.text_muted),
                                    ]
                                    .spacing(6)
                                    .align_y(Alignment::Center),
                                )
                                .padding([14, 8])
                                .on_press(Msg::ToggleCategory(cid))
                                .style(move |_, _| button::Style {
                                    background: None,
                                    text_color: p.text_muted,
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
            None => items.push(text("Loading channels...").size(ts(13.0)).color(p.text_muted).into()),
        }

        let header = workspace_header(text(name).size(ts(16.0)).font(semibold()).color(p.text_header), p.bg_secondary, p.border_subtle);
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
                Some(p.bg_modifier_selected)
            } else if matches!(status, button::Status::Hovered) {
                Some(p.bg_modifier_hover)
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

    fn voice_identity(&self, channel: &Channel, id: &str) -> (Option<&User>, Option<String>) {
        let state = self.voice_users.get(id).filter(|state| state.channel_id.as_deref() == Some(channel.id.as_str()));
        let guild = state.and_then(|state| state.guild_id.as_ref()).or_else(|| {
            self.voice.as_ref().filter(|call| call.channel.id == channel.id)
                .and_then(|call| call.guild_id.as_ref())
        });
        let member = guild.and_then(|guild| self.member_lists.get(guild))
            .into_iter().flatten().flatten().find_map(|entry| match entry {
                ListItem::Member(member) if member.user.id == id => Some(member),
                _ => None,
            });
        let user = state.and_then(|state| state.user.as_ref())
            .or_else(|| member.map(|member| &member.user))
            .or_else(|| self.me.iter().chain(self.friends.iter()).find(|user| user.id == id));
        let hash = state.and_then(|state| state.avatar.as_deref())
            .or_else(|| member.and_then(|member| member.avatar.as_deref()));
        let avatar = guild.zip(hash).map(|(guild, hash)| User::guild_avatar_url(guild, id, hash));
        (user, avatar)
    }

    fn voice_item(&self, c: &Channel) -> Element<'_, Msg> {
        let p = self.palette;
        let joined = self.voice.as_ref().is_some_and(|v| v.channel.id == c.id);
        let color = if joined { p.text_header } else { p.text_muted };
        let head = button(
            row![
                icons::icon(icons::Icon::Speaker, 16.0, color),
                typography::channel_item(c.label(), ts(1.0), color),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([6, 10])
        .on_press(Msg::JoinVoice(c.clone()))
        .style(self.sidebar_button_style(false, color));
        let mut col = Column::new().push(head).spacing(1);
        let mut users: Vec<&gateway::VoiceUserState> = self
            .voice_users
            .values()
            .filter(|u| u.channel_id.as_deref() == Some(c.id.as_str()))
            .collect();
        users.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        for u in users {
            let (user, avatar) = self.voice_identity(c, &u.user_id);
            let name = if u.name.is_empty() { user.map_or("Participant", User::display) } else { &u.name };
            let ring = self.speaking.contains(&u.user_id);
            let green = p.status_online;
            let face = container(match user {
                Some(user) => self.avatar_with_image(user, 22.0, avatar.as_deref()),
                None => letter_avatar(&u.user_id, &initials(name), 22.0),
            })
                .padding(1)
                .style(move |_| container::Style {
                    border: Border { color: if ring { green } else { Color::TRANSPARENT }, width: 2.0, radius: 13.0.into() },
                    ..Default::default()
                });
            let mut r = row![
                face,
                text(name.to_owned()).size(ts(14.0)).color(p.text_muted).width(Length::Fill),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if u.streaming {
                r = r.push(self.live_stream_badge());
            }
            if u.deafened {
                r = r.push(icons::icon(icons::Icon::HeadsetOff, 14.0, p.text_muted));
            } else if u.muted {
                r = r.push(icons::icon(icons::Icon::MicOff, 14.0, p.text_muted));
            }
            let target = voice_profile_user(user, &u.user_id, name);
            col = col.push(mouse_area(container(r).padding(iced::Padding {
                left: 30.0, ..iced::Padding::new(2.0)
            })).on_press(Msg::OpenMemberProfile(target, avatar)));
        }
        col.into()
    }

    fn channel_item(&self, c: &Channel) -> Element<'_, Msg> {
        if c.is_voice() {
            return self.voice_item(c);
        }
        let p = self.palette;
        let selected = self.current.as_ref().is_some_and(|cur| cur.id == c.id);
        let unread = self.unread_channels.contains(&c.id);
        let color = if selected || unread { p.text_header } else { p.text_muted };
        let mut t = typography::channel_item(c.label(), ts(1.0), color);
        if unread && !selected {
            t = t.font(bold());
        }
        mouse_area(
            button(row![icons::icon(icons::Icon::Channel, 16.0, p.text_muted), t]
                .spacing(8).align_y(Alignment::Center))
                .width(Length::Fill)
                .padding([5, 10])
                .on_press(Msg::SelectChannel(c.clone()))
                .style(self.sidebar_button_style(selected, color)),
        )
        .on_right_press(Msg::Context(Menu::Channel(c.clone())))
        .into()
    }

    fn dm_item(&self, c: &Channel) -> Element<'_, Msg> {
        let p = self.palette;
        let selected = self.current.as_ref().is_some_and(|cur| cur.id == c.id);
        let unread = self.unread_channels.contains(&c.id);
        let color = if selected || unread { p.text_header } else { p.text_muted };
        let mut t = typography::channel_item(c.label(), ts(1.0), color)
            .wrapping(iced::widget::text::Wrapping::None);
        if unread && !selected {
            t = t.font(bold());
        }
        let hovered = self.hover_dm.as_deref() == Some(c.id.as_str());
        let surface = if selected { p.bg_modifier_selected } else if hovered { p.bg_modifier_hover } else { p.bg_secondary };

        let (face, subtitle): (Element<'_, Msg>, Option<String>) =
            match (c.kind == model::CH_DM, c.recipients.first()) {
                (true, Some(u)) => {
                    let info = self.presence.get(&u.id);
                    let status = info.map(|i| i.status.as_str()).unwrap_or("offline");
                    (
                        self.status_avatar(u, 32.0, status, surface),
                        info.and_then(|i| i.activity.clone()),
                    )
                }
                _ => (
                    container(icons::icon(icons::Icon::Friends, 17.0, p.text_normal))
                        .center(Length::Fixed(32.0)).style(move |_| container::Style {
                            background: Some(Background::Color(p.bg_secondary_alt)),
                            border: border::rounded(16.0),
                            ..Default::default()
                        }).into(),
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
            names = names.push(typography::subtext_muted(s, ts(1.0), p.text_muted)
                .wrapping(iced::widget::text::Wrapping::None));
        }
        let names = container(names).width(Length::Fill).clip(true)
            .padding(iced::Padding::ZERO.right(if hovered || self.mentions.contains_key(&c.id) { 28.0 } else { 0.0 }));
        let main = button(container(row![face, names].spacing(8).align_y(Alignment::Center))
            .center_y(Length::Fill))
            .width(Length::Fill)
            .height(42)
            .padding([0, 8])
            .on_press(Msg::SelectChannel(c.clone()))
            .style(self.sidebar_button_style(selected, color));

        let badge = self.mentions.get(&c.id).copied().unwrap_or(0);
        let mut layers: Vec<Element<'_, Msg>> = vec![main.into()];
        if hovered {
            let x = button(icons::icon(icons::Icon::Close, 14.0, p.text_normal))
                .padding(5)
                .on_press(Msg::CloseDm(c.id.clone()))
                .style(move |_, st| button::Style {
                    background: matches!(st, button::Status::Hovered)
                        .then(|| Background::Color(p.bg_modifier_selected)),
                    border: border::rounded(10),
                    ..Default::default()
                });
            layers.push(
                container(x)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Right)
                    .center_y(Length::Fill)
                    .padding([0, 6])
                    .into(),
            );
        } else if badge > 0 {
            layers.push(
                container(count_badge(p, badge))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(iced::alignment::Horizontal::Right)
                    .center_y(Length::Fill)
                    .padding([0, 8])
                    .into(),
            );
        }
        mouse_area(stack(layers).width(Length::Fill))
            .on_enter(Msg::HoverDm(Some(c.id.clone())))
            .on_exit(Msg::HoverDm(None))
            .on_right_press(Msg::Context(Menu::Dm(c.clone())))
            .into()
    }

    /// The cutout takes the color of the surface directly behind the avatar.
    fn status_avatar(&self, u: &User, size: f32, status: &str, surface: Color) -> Element<'_, Msg> {
        self.status_avatar_with_image(u, size, status, surface, None)
    }

    fn status_avatar_with_image(
        &self, u: &User, size: f32, status: &str, surface: Color, preferred: Option<&str>,
    ) -> Element<'_, Msg> {
        let face = self.avatar_with_image(u, size, preferred);
        let dot_color = self.palette.status_color(status);
        let d = size * 0.38;
        let dot = container(Space::new())
            .width(Length::Fixed(d))
            .height(Length::Fixed(d))
            .style(move |_| container::Style {
                background: Some(Background::Color(dot_color)),
                border: Border {
                    color: surface,
                    width: 3.0,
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
        self.avatar_with_image(u, size, None)
    }

    fn avatar_with_image(&self, u: &User, size: f32, preferred: Option<&str>) -> Element<'_, Msg> {
        match preferred.and_then(|url| self.images.get(url)).or_else(|| self.images.get(&u.avatar_url())) {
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

    fn voice_panel(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let Some(v) = &self.voice else {
            return match &self.voice_error {
                Some(e) => {
                    let mut notice = column![text(e.clone()).size(ts(12.0)).color(p.status_dnd)]
                        .spacing(4)
                        .width(Length::Fill);
                    if self.voice_retry.is_some() {
                        notice = notice.push(
                            button(text("Try again").size(ts(12.0)).color(p.text_normal))
                                .padding([4, 7])
                                .on_press_maybe(self.gw.is_some().then_some(Msg::RetryVoiceJoin))
                                .style(self.sidebar_button_style(false, p.text_normal)),
                        );
                    }
                    container(
                        container(
                            row![
                                notice,
                                button(icons::icon(icons::Icon::Close, 12.0, p.text_muted))
                                    .padding(4)
                                    .on_press(Msg::DismissVoiceError)
                                    .style(|_, _| button::Style::default()),
                            ]
                            .align_y(Alignment::Center),
                        )
                        .padding(10)
                        .width(Length::Fill)
                        .style(move |_| container::Style {
                            background: Some(Background::Color(p.bg_secondary_alt)),
                            border: border::rounded(8),
                            ..Default::default()
                        }),
                    )
                    .padding(iced::Padding { top: 8.0, right: 8.0, bottom: 0.0, left: 8.0 })
                    .into()
                }
                None => Column::new().into(),
            };
        };
        let guild = v
            .guild_id
            .as_ref()
            .and_then(|g| self.guilds.iter().find(|x| &x.id == g))
            .map(|g| g.name.clone())
            .unwrap_or_else(|| "Direct call".into());
        let signal_color = if self.voice_joined { p.status_online } else { p.text_muted };
        let info = column![
            row![
                icons::icon(icons::Icon::Signal, 14.0, signal_color),
                text(if self.voice_joined { "Voice Connected" } else { "Connecting..." })
                    .size(ts(13.0)).font(semibold()).color(signal_color),
            ].spacing(6).align_y(Alignment::Center),
            text(self.audio_issue.clone().unwrap_or_else(|| {
                if self.voice_ready || self.voice_status.is_empty() {
                    format!("{} / {}", v.channel.label(), guild)
                } else {
                    self.voice_status.clone()
                }
            }))
            .size(ts(12.0))
            .color(if self.audio_issue.is_some() { p.status_dnd } else { p.text_muted }),
        ]
        .spacing(2)
        .width(Length::Fill);
        let hang = self.control_icon(icons::Icon::Hangup, "Disconnect", 32.0, 4.0,
            p.text_normal, Some(p.bg_modifier_selected), Some(Msg::LeaveVoice));
        let show_call = self.control_icon(icons::Icon::Phone, "Open call stage", 28.0, 4.0,
            p.text_muted, None, Some(Msg::ShowActiveCall));
        let settings = iced::widget::tooltip(
            button(icons::icon(icons::Icon::Gear, 16.0, p.text_muted))
                .padding(6)
                .on_press(Msg::OpenVoiceSettings)
                .style(self.sidebar_button_style(false, p.text_normal)),
            container(text("Voice settings").size(ts(12.0)).color(p.text_normal))
                .padding(6)
                .style(bg(p.bg_floating)),
            iced::widget::tooltip::Position::Top,
        );
        container(
            container(column![
                container(row![info, show_call, settings, hang].spacing(4).align_y(Alignment::Center)).padding([8, 10]),
                container(Space::new()).height(1).width(Length::Fill).style(bg(p.border_subtle)),
            ])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.bg_secondary_alt)),
                    border: border::rounded(8),
                    ..Default::default()
                }),
        )
        .padding(iced::Padding { top: 8.0, right: 8.0, bottom: 0.0, left: 8.0 })
        .width(Length::Fill)
        .into()
    }

    fn current_activity(&self) -> Option<(&str, Option<&games::Detected>)> {
        let custom = self.setting("custom_rpc").trim();
        if self.on("custom_rpc") && !custom.is_empty() {
            Some((custom, None))
        } else if self.report_games {
            self.game.as_ref().map(|game| (game.name.as_str(), Some(game)))
        } else {
            None
        }
    }

    fn activity_icon(&self, name: &str, detected: Option<&games::Detected>, size: f32) -> Element<'_, Msg> {
        let handle = detected.and_then(|game| {
            game.icon_url.as_ref().and_then(|url| self.images.get(url))
                .or_else(|| game.exe_path.as_ref().and_then(|path| self.app_icons.get(path)))
        });
        match handle {
            Some(handle) => image(handle.clone())
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .content_fit(iced::ContentFit::Contain)
                .border_radius(6.0)
                .into(),
            None => app_tile(name, size),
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

        let subtitle: Element<'_, Msg> = match self.current_activity().filter(|_| !self.bot_session()) {
            Some((name, detected)) => row![
                self.activity_icon(name, detected, 16.0),
                text(format!("Playing {name}")).size(ts(12.0)).color(p.status_online),
            ]
            .spacing(5)
            .align_y(Alignment::Center)
            .into(),
            None => text(if connected {
                if self.bot_session() { "Bot account".into() } else { status_label(&self.my_status).to_string() }
            } else {
                self.gw_status.clone()
            })
            .size(ts(12.0))
            .color(p.text_muted)
            .into(),
        };

        let info = column![
            text(name).size(ts(14.0)).font(semibold()).color(p.text_header)
                .wrapping(iced::widget::text::Wrapping::None),
            subtitle,
        ]
            .spacing(2)
            .width(Length::Fill);

        let status = if connected { self.my_status.as_str() } else { "offline" };
        let profile_hovered = self.hover_avatar == Some(AvatarRow::Dock);
        let surface = if profile_hovered { p.bg_modifier_hover } else { p.bg_secondary_alt };
        let face: Element<'_, Msg> = match &self.me {
            Some(u) => self.status_avatar(u, 32.0, status, surface),
            None => letter_avatar("0", "?", 32.0),
        };

        let who = button(row![face, info].spacing(10).align_y(Alignment::Center))
            .width(Length::Fill)
            .padding(4)
            .on_press(Msg::Context(Menu::Status))
            .style(move |_, st| button::Style {
                background: matches!(st, button::Status::Hovered)
                    .then(|| Background::Color(p.bg_modifier_hover)),
                text_color: p.text_normal,
                border: border::rounded(6),
                ..Default::default()
            });
        let who = mouse_area(container(who).clip(true))
            .on_enter(Msg::HoverAvatar(AvatarRow::Dock, true))
            .on_exit(Msg::HoverAvatar(AvatarRow::Dock, false));
        let top = row![
            who,
            self.control_icon(
                if self.mic_muted { icons::Icon::MicOff } else { icons::Icon::Mic },
                if self.mic_muted { "Unmute microphone" } else { "Mute microphone" },
                32.0, 4.0, if self.mic_muted { p.status_dnd } else { p.text_muted }, None, Some(Msg::ToggleMute),
            ),
            self.control_icon(
                if self.deafened { icons::Icon::HeadsetOff } else { icons::Icon::Headset },
                if self.deafened { "Undeafen" } else { "Deafen" },
                32.0, 4.0, if self.deafened { p.status_dnd } else { p.text_muted }, None, Some(Msg::ToggleDeafen),
            ),
            self.control_icon(icons::Icon::Gear, "Settings", 32.0, 4.0, p.text_muted, None, Some(Msg::OpenSettings)),
        ]
        .spacing(3)
        .align_y(Alignment::Center);

        container(
            container(top)
                .padding([0, 8])
                .center_y(Length::Fixed(52.0))
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.bg_secondary_alt)),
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
            button(text(label).size(ts(15.0)).color(if sel { p.text_header } else { p.text_muted }))
                .padding([4, 8])
                .on_press(Msg::SetHomeTab(t))
                .style(move |_, st| {
                    let bgc = if sel {
                        Some(p.bg_modifier_selected)
                    } else if matches!(st, button::Status::Hovered) {
                        Some(p.bg_modifier_hover)
                    } else {
                        None
                    };
                    button::Style {
                        background: bgc.map(Background::Color),
                        text_color: p.text_normal,
                        border: border::rounded(4),
                        ..Default::default()
                    }
                })
        };

        let tabs = row![
            icons::icon(icons::Icon::Friends, 18.0, p.text_muted),
            typography::username_header("Friends", ts(1.0), p.text_header),
            container(Space::new()).width(1).height(24).style(bg(p.border_subtle)),
            tab("Online", HomeTab::Online),
            tab("All", HomeTab::All),
            tab("Pending", HomeTab::Pending),
            tab("Blocked", HomeTab::Blocked),
            iced::widget::tooltip(
                button(text("Add friend").size(ts(13.0)).font(semibold()).color(Color::WHITE))
                    .padding([4, 8]).on_press(Msg::OpenLink("https://discord.com/channels/@me".into()))
                    .style(move |_, state| solid_button(p.status_online, state)),
                text("Open Discord to add a friend").size(ts(12.0)),
                iced::widget::tooltip::Position::Bottom,
            ),
        ].spacing(6).align_y(Alignment::Center);
        let header = workspace_header(
            scrollable(tabs).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new().width(0).scroller_width(0))),
            p.bg_primary, p.border_subtle,
        );

        // A row without status or actions (pending requests and blocked users).
        let plain_row = |u: &User, sub: &str| -> Element<'_, Msg> {
            container(
                row![
                    self.avatar(u, 36.0),
                    column![
                        text(u.display().to_string()).size(ts(16.0)).font(semibold()).color(p.text_header),
                        text(sub.to_string()).size(ts(13.0)).color(p.text_muted),
                    ]
                    .spacing(1),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding([10, 12])
            .into()
        };

        let mut list = Column::new().padding([8, 20]);
        match self.home_tab {
            HomeTab::Pending => {
                list = list.push(
                    container(section_label(format!("Pending · {}", self.pending.len()), p.text_muted))
                    .padding([8, 0]),
                );
                if self.pending.is_empty() {
                    list = list.push(
                        text("There are no pending friend requests.").size(ts(14.0)).color(p.text_muted),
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
                    container(section_label(format!("Blocked · {}", self.blocked.len()), p.text_muted))
                    .padding([8, 0]),
                );
                if self.blocked.is_empty() {
                    list = list.push(text("You haven't blocked anyone.").size(ts(14.0)).color(p.text_muted));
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
                list = list.push(container(section_label(title, p.text_muted)).padding([8, 0]));
                if shown.is_empty() {
                    list = list.push(
                        text(if self.friends.is_empty() {
                            "No friends to show yet."
                        } else {
                            "Nobody is online right now."
                        })
                        .size(ts(14.0))
                        .color(p.text_muted),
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
                        text(u.display().to_string()).size(ts(16.0)).font(semibold()).color(p.text_header),
                        text(u.username.clone()).size(ts(13.0)).color(p.text_muted),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center);
                    if self.on("platform_indicators") {
                        if let Some(ic) = self.platform_icons(&u.id) {
                            name_row = name_row.push(ic);
                        }
                    }
                    let row_id = AvatarRow::Friend(u.id.clone());
                    let surface = if self.hover_avatar.as_ref() == Some(&row_id) { p.bg_modifier_hover } else { p.bg_primary };
                    let info = row![
                        self.status_avatar(u, 32.0, status, surface),
                        column![name_row, text(sub).size(ts(13.0)).color(p.text_muted)]
                            .spacing(1).width(Length::Fill),
                    ].spacing(10).align_y(Alignment::Center);
                    let open_dm = Msg::OpenDm(u.id.clone());
                    let menu = Msg::Context(Menu::User(u.clone()));
                    let profile = button(info).width(Length::Fill).padding(0)
                        .on_press(open_dm.clone()).style(|_, _| button::Style::default());
                    let actions = row![
                        profile,
                        self.control_icon(icons::Icon::Message, "Message", 36.0, 18.0, p.text_normal, Some(p.bg_secondary), Some(open_dm)),
                        self.control_icon(icons::Icon::MoreVertical, "More actions", 36.0, 18.0, p.text_normal, Some(p.bg_secondary), Some(menu.clone())),
                    ].spacing(8).align_y(Alignment::Center);
                    list = list.push(mouse_area(
                        column![
                            container(Space::new()).width(Length::Fill).height(1).style(bg(p.border_subtle)),
                            container(actions).width(Length::Fill).center_y(Length::Fixed(61.0))
                                .padding([0, 10]).style(move |_| container::Style {
                                    background: Some(Background::Color(surface)),
                                    border: border::rounded(8),
                                    ..Default::default()
                                }),
                        ]
                    ).on_enter(Msg::HoverAvatar(row_id.clone(), true))
                     .on_exit(Msg::HoverAvatar(row_id, false))
                     .on_right_press(menu));
                }
            }
        }

        let mut body = row![scrollable(list).width(Length::Fill).height(Length::Fill)];
        if load_f(&WIN_W) >= RAIL_WIDTH + self.sidebar_width() + MIN_CHAT_WIDTH + ACTIVE_NOW_WIDTH {
            body = body.push(container(Space::new()).width(1).height(Length::Fill).style(bg(p.border_subtle)))
                .push(self.active_now());
        }

        container(column![header, body])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(bg(p.bg_primary))
            .into()
    }

    /// "Active Now": friends who are doing something right now.
    fn active_now(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let mut col = Column::new()
            .spacing(12)
            .push(text("Active Now").size(ts(20.0)).font(bold()).color(p.text_header));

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
                container(column![
                    text("It's quiet for now").size(ts(16.0)).font(semibold()).color(p.text_header),
                    typography::subtext_muted("Friends' activities appear here.", ts(1.0), p.text_muted),
                ].spacing(5).align_x(Alignment::Center))
                    .center_x(Length::Fill).padding(16).style(move |_| container::Style {
                        background: Some(Background::Color(p.bg_secondary)),
                        border: border::rounded(8),
                        ..Default::default()
                    }),
            );
        }
        for (u, info) in active {
            col = col.push(
                container(
                    row![
                        self.status_avatar(u, 40.0, &info.status, p.bg_secondary),
                        column![
                            text(u.display().to_string()).size(ts(15.0)).font(bold()).color(p.text_header),
                            text(info.activity.clone().unwrap_or_default())
                                .size(ts(13.0))
                                .color(p.text_muted),
                        ]
                        .spacing(2),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .padding(12)
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.bg_secondary)),
                    border: border::rounded(8),
                    ..Default::default()
                }),
            );
        }

        container(col)
            .width(Length::Fixed(ACTIVE_NOW_WIDTH))
            .height(Length::Fill)
            .padding(16)
            .into()
    }

    /// Status-colored Desktop / Mobile / Web / game icons, like Vencord's PlatformIndicators.
    fn platform_icons<'a>(&self, user_id: &str) -> Option<Element<'a, Msg>> {
        let info = self.presence.get(user_id).filter(|i| i.online())?;
        let c = self.palette.status_color(&info.status);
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
                container(text("->").size(ts(16.0)).font(bold()).color(p.status_online))
                    .width(Length::Fixed(40.0))
                    .center_x(Length::Fixed(40.0)),
                row![
                    text(m.author.display().to_string())
                        .size(ts(16.0))
                        .font(bold())
                        .color(p.text_header),
                    text(" joined the server.").size(ts(16.0)).color(p.text_muted),
                    text(format!("   {stamp}")).size(ts(12.0)).color(p.text_muted),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(14)
            .align_y(Alignment::Center),
        )
        .padding([6, 0])
        .into()
    }

    fn open_profile(&mut self, user: User, in_sidebar: bool) -> Task<Msg> {
        self.open_profile_with_avatar(user, in_sidebar, None)
    }

    fn open_profile_with_avatar(&mut self, user: User, in_sidebar: bool, avatar_url: Option<String>) -> Task<Msg> {
        self.popup = None;
        if let Some(profile) = self.profile.as_mut()
            .filter(|profile| profile.user.id == user.id && profile.avatar_url == avatar_url && profile.error.is_none())
        {
            profile.in_sidebar = in_sidebar;
            profile.full_tab = None;
            return Task::none();
        }
        let id = user.id.clone();
        let avatar = user.avatar_url();
        let mut urls = vec![avatar];
        urls.extend(avatar_url.iter().cloned());
        self.profile = Some(ProfileView { user, avatar_url, in_sidebar, full_tab: None, data: None, error: None });
        urls.extend(self.presence.get(&id).and_then(|presence| presence.game.as_ref())
            .and_then(|game| game.artwork.clone()));
        let avatars = self.want_images(urls);
        let Some(api) = self.api.clone() else { return avatars };
        let profile = Task::perform(
            async move {
                let result = api.profile(&id).await.map_err(|error| error.to_string());
                (id, result)
            },
            |(id, result)| Msg::ProfileLoaded(id, result),
        );
        Task::batch([avatars, profile])
    }

    fn close_dm_profile(&mut self) {
        if self.profile.as_ref().is_some_and(|profile| profile.in_sidebar) {
            self.profile = None;
        }
    }

    fn chat(&self) -> Element<'_, Msg> {
        let guild = match &self.section {
            Section::Guild(g) if self.active_channel().is_some() => Some(g.clone()),
            _ => None,
        };
        if self.room_for_dm_profile() {
            if let Some(profile) = self.profile.as_ref().filter(|profile| profile.in_sidebar) {
                return row![
                    self.chat_column(),
                    container(Space::new()).width(1).height(Length::Fill).style(bg(self.palette.border_subtle)),
                    self.dm_profile_panel(profile),
                ].into();
            }
        }
        match guild {
            Some(g) if self.show_members && self.room_for_right_panel() => row![
                self.chat_column(),
                self.divider(Panel::Right),
                self.members_panel(&g)
            ]
            .into(),
            _ => self.chat_column(),
        }
    }

    fn chat_header_action(
        &self, icon: icons::Icon, label: &'static str, active: bool, message: Option<Msg>,
    ) -> Element<'_, Msg> {
        let p = self.palette;
        let color = if active { p.text_header } else { p.text_muted };
        let control = button(icons::icon(icon, 18.0, color))
            .padding(6)
            .on_press_maybe(message)
            .style(self.sidebar_button_style(active, color));
        iced::widget::tooltip(
            control,
            container(typography::subtext_muted(label, ts(1.0), p.text_normal))
                .padding(5).style(bg(p.bg_floating)),
            iced::widget::tooltip::Position::Bottom,
        ).into()
    }

    fn mention_candidates<'a>(
        &'a self,
        channel: &'a Channel,
        query: &str,
    ) -> Vec<(&'a User, &'a str)> {
        let members = match &self.section {
            Section::Guild(guild) if !channel.is_dm() => self.member_lists.get(guild),
            _ => None,
        };
        let members = members.into_iter().flatten().flatten().filter_map(|item| {
            match item {
                ListItem::Member(member) => {
                    let user = &member.user;
                    Some((user, member.nick.as_deref().unwrap_or_else(|| user.display())))
                }
                ListItem::Group { .. } => None,
            }
        });
        let recipients = channel.recipients.iter().map(|user| (user, user.display()));
        let authors = self.messages.get(&channel.id).into_iter().flatten().rev().map(|message| {
            (&message.author, message.author.display())
        });
        let query = query.to_lowercase();
        let mut seen = HashSet::new();
        recipients.chain(members).chain(authors)
            .filter(|(user, label)| {
                !self.is_me(&user.id)
                    && (label.to_lowercase().starts_with(query.as_str())
                        || user.display().to_lowercase().starts_with(query.as_str())
                        || user.username.to_lowercase().starts_with(query.as_str()))
                    && seen.insert(user.id.as_str())
            })
            .take(4)
            .collect()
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
        self.rich_colored(spans, size, None)
    }

    fn rich_colored(&self, spans: &[markdown::Span], size: f32, color: Option<Color>) -> Element<'static, Msg> {
        if spans.iter().all(|span| span.custom_emoji.is_none()) {
            return self.rich_run(spans, size, color);
        }

        let mut line = iced::widget::Row::new().align_y(Alignment::Center);
        let mut start = 0;
        for (index, span) in spans.iter().enumerate() {
            if let Some(emoji) = &span.custom_emoji {
                if start < index {
                    line = line.push(self.rich_run(&spans[start..index], size, color));
                }
                line = line.push(self.custom_emoji(&emoji.id, &emoji.name, size * 1.42));
                start = index + 1;
            }
        }
        if start < spans.len() {
            line = line.push(self.rich_run(&spans[start..], size, color));
        }
        line.wrap().into()
    }

    fn custom_emoji(&self, id: &str, name: &str, size: f32) -> Element<'static, Msg> {
        let handle = custom_emoji_url(id).and_then(|url| self.images.get(&url)).cloned();
        if let Some(handle) = handle {
            iced::widget::tooltip(
                image(handle)
                    .width(Length::Fixed(size))
                    .height(Length::Fixed(size))
                    .content_fit(iced::ContentFit::Contain),
                text(format!(":{name}:")).size(ts(12.0)),
                iced::widget::tooltip::Position::Top,
            ).into()
        } else {
            text(format!(":{name}:")).size(size / 1.42).color(self.palette.text_normal).into()
        }
    }

    fn rich_run(&self, spans: &[markdown::Span], size: f32, color: Option<Color>) -> Element<'static, Msg> {
        let p = self.palette;
        let emoji_font = self.emoji_font();
        let items: Vec<iced::widget::text::Span<'static, String, Font>> = spans
            .iter()
            .flat_map(|s| {
                // Split out emoji so they can use the emoji font.
                let pieces: Vec<(String, bool)> = match emoji_font {
                    Some(_) if !s.spoiler && !s.code && emoji::has_emoji(&s.text) => emoji::split(&s.text)
                        .into_iter()
                        .map(|g| match g {
                            emoji::Seg::Text(t) => (t, false),
                            emoji::Seg::Emoji(e) => (e, true),
                        })
                        .collect(),
                    _ if s.spoiler => vec![(format!("||{}||", s.text), false)],
                    _ => vec![(s.text.clone(), false)],
                };
                pieces.into_iter().map(move |(piece, is_emoji)| (s, piece, is_emoji))
            })
            .map(|(s, piece, is_emoji)| {
                let mut f = FONT_REGULAR;
                if s.style.bold {
                    f.weight = Weight::Bold;
                }
                if s.style.italic {
                    f.style = font::Style::Italic;
                }
                if let (true, Some(ef)) = (is_emoji, emoji_font) {
                    f = ef;
                }
                let mut sp = span::<String, Font>(piece)
                    .font(f)
                    .color(color.unwrap_or(p.text_normal))
                    .underline(s.style.underline)
                    .strikethrough(s.style.strike);
                if s.code {
                    sp = sp
                        .font(FONT_MONO)
                        .background(Background::Color(p.bg_secondary_alt))
                        .padding([0, 4]);
                }
                if s.link {
                    sp = sp.color(p.text_link).link(s.url.clone().unwrap_or_else(|| s.text.clone()));
                }
                if s.mention {
                    sp = sp
                        .color(lighten(p.brand_blurple))
                        .background(Background::Color(Color { a: 0.25, ..p.brand_blurple }))
                        .padding([0, 2]);
                }
                sp
            })
            .collect();
        rich_text(items)
            .on_link_click(Msg::OpenLink)
            .size(size)
            .line_height(CHAT_LINE_HEIGHT)
            .into()
    }

    fn inline_preview(&self, url: &str, width: f32, height: f32) -> Option<Element<'_, Msg>> {
        let handle = self.media.get(url)?.clone();
        Some(
            mouse_area(
                image(handle)
                    .width(Length::Fixed(width))
                    .height(Length::Fixed(height))
                    .content_fit(iced::ContentFit::Contain)
                    .border_radius(6.0),
            )
            .on_press(Msg::ViewImage(url.to_owned(), "Image preview".into()))
            .interaction(iced::mouse::Interaction::Pointer)
            .into(),
        )
    }

    // ---- settings ------------------------------------------------------------------

    fn settings_view(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let tab_btn = |label: &'static str, tab: SettingsTab| {
            let selected = self.settings_tab == tab;
            button(text(label).size(ts(14.0)).color(if selected { p.text_header } else { p.text_muted }))
                .padding([8, 14])
                .on_press(Msg::SetTab(tab))
                .style(move |_, status| {
                    let bgc = if selected {
                        Some(p.bg_modifier_selected)
                    } else if matches!(status, button::Status::Hovered) {
                        Some(p.bg_modifier_hover)
                    } else {
                        None
                    };
                    button::Style {
                        background: bgc.map(Background::Color),
                        text_color: p.text_normal,
                        border: border::rounded(4),
                        ..Default::default()
                    }
                })
        };

        let header = workspace_header(
            row![
                text("Settings").size(ts(16.0)).font(semibold()).color(p.text_header),
                Space::new().width(Length::Fill),
                button(text("Close").size(ts(13.0)).color(Color::WHITE))
                    .padding([6, 14])
                    .on_press(Msg::CloseSettings)
                    .style(move |_, s| solid_button(p.brand_blurple, s)),
            ]
            .align_y(Alignment::Center),
            p.bg_primary,
            p.bg_tertiary,
        );

        let tabs = row![
            tab_btn("Appearance", SettingsTab::Appearance),
            tab_btn("Plugins", SettingsTab::Plugins),
            tab_btn("Account", SettingsTab::Account),
            tab_btn("Voice", SettingsTab::Voice),
        ]
        .spacing(6)
        .padding([10, 16]);

        let content: Element<'_, Msg> = match self.settings_tab {
            SettingsTab::Appearance => self.appearance_tab(),
            SettingsTab::Plugins => self.plugins_tab(),
            SettingsTab::Account => self.account_tab(),
            SettingsTab::Voice => self.voice_tab(),
        };

        container(column![
            header,
            tabs,
            scrollable(container(content).padding([6, 16])).height(Length::Fill)
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(bg(p.bg_primary))
        .into()
    }

    fn call_participants_for_volume(&self) -> Vec<(String, String)> {
        let Some(call) = &self.voice else { return Vec::new() };
        let ids: Vec<_> = match &self.call_roster {
            Some(roster) => roster.iter().map(String::as_str).collect(),
            None => self.voice_users.values()
                .filter(|state| state.channel_id.as_deref() == Some(call.channel.id.as_str()))
                .map(|state| state.user_id.as_str())
                .collect(),
        };
        let mut participants: Vec<_> = ids.into_iter()
            .filter(|id| !self.is_me(id))
            .map(|id| {
                let name = call.channel.recipients.iter()
                    .find(|user| user.id == id)
                    .map(User::display)
                    .or_else(|| self.voice_users.get(id).map(|state| state.name.as_str()).filter(|name| !name.is_empty()))
                    .unwrap_or("Participant");
                (id.to_owned(), name.to_owned())
            })
            .collect();
        participants.sort_by(|left, right| left.1.cmp(&right.1).then_with(|| left.0.cmp(&right.0)));
        participants
    }

    fn voice_tab(&self) -> Element<'_, Msg> {
        use iced::widget::{pick_list, progress_bar};

        let p = self.palette;
        let heading = |label: &'static str| text(label).size(ts(15.0)).font(bold()).color(p.text_header);
        let detail = |label: &'static str| text(label).size(ts(12.0)).color(p.text_muted);
        let button_style = |label: &'static str, message| {
            button(text(label).size(ts(13.0)))
                .padding([7, 12])
                .on_press_maybe(message)
                .style(self.sidebar_button_style(false, p.text_normal))
        };
        let choices = |available: &[audio::Device], selected: &audio::Device| {
            let mut options = available.to_vec();
            if !options.contains(selected) {
                options.push(selected.clone());
            }
            options
        };
        let settings = &self.voice_settings;
        let input = pick_list(
            choices(&self.voice_devices.input, &settings.input),
            Some(settings.input.clone()),
            Msg::SelectVoiceInput,
        )
        .width(Length::Fill);
        let output = pick_list(
            choices(&self.voice_devices.output, &settings.output),
            Some(settings.output.clone()),
            Msg::SelectVoiceOutput,
        )
        .width(Length::Fill);
        let volumes = |label, current, update: fn(u32) -> Msg| {
            column![
                text(format!("{label} · {current}%")).size(ts(13.0)).color(p.text_normal),
                slider(0..=200, current, update).on_release(Msg::SaveLayout),
            ]
            .spacing(5)
        };
        let can_test = cfg!(windows) && !self.voice_test_running && self.voice_conn.is_none();
        let mut controls = column![
            heading("Microphone"),
            input,
            volumes("Input volume", settings.input_volume, Msg::VoiceInputVolume),
            heading("Speaker"),
            output,
            volumes("Output volume", settings.output_volume, Msg::VoiceOutputVolume),
            row![
                button_style("Refresh devices", cfg!(windows).then_some(Msg::RefreshVoiceDevices)),
                button_style("Test microphone", can_test.then_some(Msg::TestVoiceDevice(audio::Test::Microphone))),
                button_style("Play test tone", can_test.then_some(Msg::TestVoiceDevice(audio::Test::Speaker))),
            ]
            .spacing(8)
            .wrap(),
        ]
        .spacing(10);
        if let Some(result) = &self.voice_test {
            controls = controls.push(text(result.clone()).size(ts(13.0)).color(p.text_normal));
        }
        if let Some(issue) = &self.audio_issue {
            controls = controls.push(text(issue.clone()).size(ts(13.0)).color(p.status_dnd));
        }
        if let Some(connection) = &self.voice_conn {
            controls = controls.push(detail("Device tests are available outside calls."));
            let audio = &connection.control.audio;
            controls = controls.push(detail("Live microphone level"))
                .push(progress_bar(0.0..=100.0, audio.mic_level.load(Ordering::Relaxed) as f32).girth(6));
            controls = controls.push(detail("Live speaker level"))
                .push(progress_bar(0.0..=100.0, audio.speaker_level.load(Ordering::Relaxed) as f32).girth(6));
            controls = controls
                .push(heading("Call audio"))
                .push(text(format!(
                    "{} UDP packets received · {} audio frames decoded",
                    audio.udp_packets.load(Ordering::Relaxed),
                    audio.decoded_frames.load(Ordering::Relaxed),
                )).size(ts(12.0)).color(p.text_muted));
            let participants = self.call_participants_for_volume();
            if !participants.is_empty() {
                controls = controls.push(heading("Participant volume"));
                for (id, name) in participants {
                    let current = settings.participant_volumes.get(&id).copied().unwrap_or(100);
                    controls = controls
                        .push(text(format!("{name} · {current}%")).size(ts(13.0)).color(p.text_normal))
                        .push(slider(0..=200, current, move |volume| {
                            Msg::VoiceParticipantVolume(id.clone(), volume)
                        }).on_release(Msg::SaveLayout));
                }
            }
        }
        controls = controls
            .push(heading("Input mode"))
            .push(pick_list(
                [audio::InputMode::VoiceActivation, audio::InputMode::PushToTalk],
                Some(settings.input_mode),
                Msg::ChangeVoiceInputMode,
            ));
        if settings.input_mode == audio::InputMode::PushToTalk {
            controls = controls
                .push(detail("Hold the selected key while LiteDiscord is focused to talk."))
                .push(pick_list(
                    [audio::TalkKey::F7, audio::TalkKey::F8, audio::TalkKey::F9],
                    Some(settings.talk_key),
                    Msg::ChangeTalkKey,
                ));
        }
        controls = controls
            .push(heading("Background noise"))
            .push(pick_list(
                [audio::NoiseFilter::None, audio::NoiseFilter::NoiseGate],
                Some(settings.noise_filter),
                Msg::VoiceNoiseFilter,
            ))
            .push(detail("The noise gate filters quiet input in voice activation mode."));
        if settings.input_mode == audio::InputMode::VoiceActivation && settings.noise_filter == audio::NoiseFilter::NoiseGate {
            controls = controls
                .push(text(format!("Gate threshold · {}%", settings.sensitivity)).size(ts(13.0)).color(p.text_normal))
                .push(slider(1..=25, settings.sensitivity, Msg::VoiceSensitivity).on_release(Msg::SaveLayout));
        }
        container(controls).width(Length::Fill).max_width(590).padding(16).into()
    }

    fn appearance_tab(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let pct = |v: f32| format!("{}%", (v * 100.0).round() as i32);
        let mut col = Column::new()
            .spacing(6)
            .push(text("Size and layout").size(ts(14.0)).font(bold()).color(p.text_header))
            .push(
                row![
                    text("Text size").size(ts(14.0)).color(p.text_normal).width(Length::Fixed(110.0)),
                    slider(0.7..=1.6, self.text_scale, Msg::TextScale)
                        .step(0.05_f32)
                        .on_release(Msg::SaveLayout)
                        .width(Length::Fixed(260.0)),
                    text(pct(self.text_scale)).size(ts(13.0)).color(p.text_muted),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .push(
                row![
                    text("Interface size").size(ts(14.0)).color(p.text_normal).width(Length::Fixed(110.0)),
                    slider(0.7..=1.6, self.ui_scale_pending, Msg::UiScalePreview)
                        .step(0.05_f32)
                        .on_release(Msg::UiScaleApply)
                        .width(Length::Fixed(260.0)),
                    text(pct(self.ui_scale_pending)).size(ts(13.0)).color(p.text_muted),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .push(
                text("Drag the thin edge between panels to make the side panels wider or narrower. \
                      Interface size applies when you let go of the slider.")
                    .size(ts(12.0))
                    .color(p.text_muted),
            )
            .push(
                button(text("Reset size and layout").size(ts(13.0)).color(Color::WHITE))
                    .padding([6, 12])
                    .on_press(Msg::ResetLayout)
                    .style(move |_, st| solid_button(p.brand_blurple, st)),
            )
            .push(
                button(text("Use compact layout").size(ts(13.0)).color(p.text_normal))
                    .padding([6, 10])
                    .on_press(Msg::CompactLayout)
                    .style(self.sidebar_button_style(false, p.text_normal)),
            )
            .push(
                checkbox(self.reduce_motion)
                    .label("Reduce motion")
                    .on_toggle(Msg::ReduceMotion)
                    .text_size(ts(14.0)),
            )
            .push(Space::new().height(Length::Fixed(14.0)))
            .push(text("Color theme").size(ts(14.0)).font(bold()).color(p.text_header));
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
                        swatch(pal.bg_tertiary),
                        swatch(pal.bg_secondary),
                        swatch(pal.bg_primary),
                        swatch(pal.brand_blurple),
                        text(t.name.clone()).size(ts(14.0)).color(p.text_normal),
                        Space::new().width(Length::Fill),
                        text(if selected { "Selected" } else { "" })
                            .size(ts(12.0))
                            .color(p.status_online),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([8, 12])
                .on_press(Msg::SetTheme(t.name.clone()))
                .style(move |_, status| {
                    let bgc = if selected {
                        p.bg_modifier_selected
                    } else if matches!(status, button::Status::Hovered) {
                        p.bg_modifier_hover
                    } else {
                        p.bg_secondary
                    };
                    button::Style {
                        background: Some(Background::Color(bgc)),
                        text_color: p.text_normal,
                        border: Border {
                            color: if selected {
                                p.brand_blurple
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
                        .style(move |_, s| solid_button(p.brand_blurple, s)),
                    button(text("Reload themes").size(ts(13.0)).color(Color::WHITE))
                        .padding([6, 12])
                        .on_press(Msg::ReloadThemes)
                        .style(move |_, s| solid_button(p.brand_blurple, s)),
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
                .color(p.text_muted),
            );
        col.into()
    }

    fn plugins_tab(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let filter = self.plugin_filter.to_lowercase();
        let enabled_count = self.enabled.len();

        let mut col = Column::new().spacing(8).push(
            row![
                text("Plugins").size(ts(14.0)).font(bold()).color(p.text_header),
                text(format!("{enabled_count} enabled, all off by default"))
                    .size(ts(12.0))
                    .color(p.text_muted),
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
            card = card.push(text(info.desc).size(ts(12.0)).color(p.text_muted));
            if info.id == "apple_emoji" && on {
                let small = move |label: &'static str, msg: Option<Msg>| {
                    button(text(label).size(ts(13.0)).color(p.text_normal))
                        .padding([6, 12])
                        .on_press_maybe(msg)
                        .style(move |_, st| button::Style {
                            background: Some(Background::Color(if matches!(st, button::Status::Hovered) {
                                p.bg_modifier_hover
                            } else {
                                p.bg_modifier_selected
                            })),
                            text_color: p.text_normal,
                            border: border::rounded(6),
                            ..Default::default()
                        })
                };
                let status = if self.emoji_font_status.is_empty() {
                    "Needs an Apple emoji font file.".to_string()
                } else {
                    self.emoji_font_status.clone()
                };
                card = card.push(text(status).size(ts(12.0)).color(p.text_normal));
                if self.emoji_font().is_some() {
                    let preview = row![
                        text("Preview").size(ts(12.0)).color(p.text_muted),
                        self.emoji_el("😂 ❤️ 👍🏽 👩‍💻 🇺🇸", ts(30.0)),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center);
                    card = card.push(preview);
                }
                let can_load = !self.emoji_font_busy && self.emoji_font.is_none();
                card = card.push(
                    row![
                        small("Download font", can_load.then_some(Msg::DownloadEmojiFont)),
                        small("Open app folder", Some(Msg::OpenAppFolder)),
                        small("Find local font", can_load.then_some(Msg::TogglePlugin("apple_emoji".into(), true))),
                    ]
                    .spacing(8),
                );
                card = card.push(
                    text("Uses an app-local font for Unicode emoji. Put a compatible font with emoji in its filename in the app folder to load it manually.")
                        .size(ts(11.0))
                        .color(p.text_muted),
                );
            }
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
                        background: Some(Background::Color(p.bg_secondary)),
                        border: Border {
                            color: if on { p.brand_blurple } else { Color::TRANSPARENT },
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
            .color(p.text_muted),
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
            text(name).size(ts(14.0)).color(p.text_normal),
            checkbox(self.report_games)
                .label("Share game activity (Playing ...)")
                .on_toggle(Msg::ToggleGames)
                .text_size(14),
            checkbox(self.notifications)
                .label("Desktop notifications for DMs and mentions (muted in Do Not Disturb)")
                .on_toggle(Msg::ToggleNotify)
                .text_size(14),
            button(text("Send a test notification").size(ts(13.0)).color(p.text_normal))
                .padding([6, 14])
                .on_press(Msg::TestNotify)
                .style(move |_, st| button::Style {
                    background: Some(Background::Color(if matches!(st, button::Status::Hovered) {
                        p.bg_modifier_hover
                    } else {
                        p.bg_modifier_selected
                    })),
                    text_color: p.text_normal,
                    border: border::rounded(6),
                    ..Default::default()
                }),
            button(text("Log out").size(ts(13.0)).color(Color::WHITE))
                .padding([6, 14])
                .on_press(Msg::Logout)
                .style(move |_, s| solid_button(p.status_dnd, s)),
        ]
        .spacing(12)
        .into()
    }
}

// ---- member list --------------------------------------------------------------------

impl App {
    fn members_panel(&self, guild: &str) -> Element<'_, Msg> {
        let p = self.palette;
        let info = self.guild_info.get(guild);
        let mut col = Column::new().padding([12, 8]).spacing(1);
        match self.member_lists.get(guild).filter(|l| !l.is_empty()) {
            None => {
                col = col.push(
                    container(text("Loading members...").size(ts(13.0)).color(p.text_muted)).padding(12),
                );
            }
            Some(list) => {
                let mut items = list.iter().flatten().peekable();
                while let Some(item) = items.next() {
                    match item {
                        ListItem::Group { id, count } => {
                            let visible_members = items.clone()
                                .take_while(|item| matches!(item, ListItem::Member(_)))
                                .count();
                            let count = (*count as usize).max(visible_members);
                            let name = match id.as_str() {
                                "online" => "Online".to_string(),
                                "offline" => "Offline".to_string(),
                                rid => info
                                    .and_then(|i| i.role_name(rid))
                                    .unwrap_or("Role")
                                    .to_string(),
                            };
                            col = col.push(
                                container(
                                    section_label(format!("{name} · {count}"), p.text_muted),
                                )
                                .padding(iced::Padding {
                                    top: 14.0,
                                    right: 8.0,
                                    bottom: 4.0,
                                    left: 8.0,
                                }),
                            );
                        }
                        ListItem::Member(m) => col = col.push(self.member_row(guild, m, info)),
                    }
                }
            }
        }
        container(column![
            workspace_header(text("Members").size(ts(16.0)).font(semibold()).color(p.text_header), p.bg_secondary, p.border_subtle),
            scrollable(col).height(Length::Fill),
        ])
            .width(Length::Fixed(self.right_w))
            .height(Length::Fill)
            .style(bg(p.bg_secondary))
            .into()
    }

    fn member_row<'a>(
        &'a self,
        guild: &str,
        m: &'a ListMember,
        info: Option<&model::GuildInfo>,
    ) -> Element<'a, Msg> {
        let p = self.palette;
        let offline = !m.info.online();
        let name = m.nick.clone().unwrap_or_else(|| m.user.display().to_string());
        let role_color = info
            .and_then(|i| i.name_color(&m.roles))
            .map(|c| Color::from_rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8));
        let luminance = |color: Color| 0.213 * color.r + 0.715 * color.g + 0.072 * color.b;
        let mut name_color = role_color
            .filter(|color| (luminance(*color) - luminance(p.bg_secondary)).abs() >= 0.24)
            .unwrap_or(p.text_normal);
        if offline {
            name_color = Color { a: 0.45, ..name_color };
        }
        let mut line = row![typography::channel_item(name, ts(1.0), name_color)]
            .spacing(6)
            .align_y(Alignment::Center);
        if self.on("force_owner_crown") && self.owners.get(guild).is_some_and(|o| *o == m.user.id) {
            line = line.push(icons::icon(icons::Icon::Crown, 15.0, Color::from_rgb8(0xF0, 0xB1, 0x32)));
        }
        if self.on("platform_indicators") {
            if let Some(icons) = self.platform_icons(&m.user.id) {
                line = line.push(icons);
            }
        }
        let mut names = Column::new().push(line);
        if let Some(a) = &m.info.activity {
            names = names.push(text(a.clone()).size(ts(12.0)).color(p.text_muted));
        }
        let row_id = AvatarRow::Member(m.user.id.clone());
        let surface = if self.hover_avatar.as_ref() == Some(&row_id) { p.bg_modifier_hover } else { p.bg_secondary };
        let avatar = m.avatar.as_ref().map(|hash| User::guild_avatar_url(guild, &m.user.id, hash));
        let face = self.status_avatar_with_image(&m.user, 32.0, &m.info.status, surface, avatar.as_deref());
        let face: Element<'a, Msg> = if offline {
            container(face).style(|_| container::Style::default()).into()
        } else {
            face
        };
        mouse_area(
            button(row![face, names].spacing(10).align_y(Alignment::Center))
                .width(Length::Fill)
                .padding([5, 8])
                .on_press(Msg::OpenMemberProfile(m.user.clone(), avatar))
                .style(move |_, st| button::Style {
                    background: matches!(st, button::Status::Hovered)
                        .then(|| Background::Color(p.bg_modifier_hover)),
                    text_color: p.text_normal,
                    border: border::rounded(6),
                    ..Default::default()
                }),
        )
        .on_enter(Msg::HoverAvatar(row_id.clone(), true))
        .on_exit(Msg::HoverAvatar(row_id, false))
        .on_right_press(Msg::Context(Menu::User(m.user.clone())))
        .into()
    }
}

// ---- quick switcher -------------------------------------------------------------------

impl App {
    fn switcher_results(&self, q: &str) -> Vec<(String, String, Target)> {
        let q = q.trim().to_lowercase();
        let mut all: Vec<(String, String, Target)> = Vec::new();
        for c in &self.dms {
            all.push((c.label(), "Direct Message".into(), Target::Channel(None, c.clone())));
        }
        for g in &self.guilds {
            all.push((g.name.clone(), "Server".into(), Target::Guild(g.id.clone())));
            for c in self.channels.get(&g.id).into_iter().flatten().filter(|c| c.is_text()) {
                all.push((format!("# {}", c.label()), g.name.clone(), Target::Channel(Some(g.id.clone()), c.clone())));
            }
        }
        if q.is_empty() {
            return all.into_iter().take(8).collect();
        }
        let mut scored: Vec<(u8, (String, String, Target))> = all
            .into_iter()
            .filter_map(|e| {
                let name = e.0.trim_start_matches("# ").to_lowercase();
                if name.starts_with(&q) {
                    Some((0, e))
                } else if name.contains(&q) {
                    Some((1, e))
                } else if e.1.to_lowercase().contains(&q) {
                    Some((2, e))
                } else {
                    None
                }
            })
            .collect();
        scored.sort_by_key(|(s, _)| *s);
        scored.into_iter().take(8).map(|(_, e)| e).collect()
    }

    fn viewer_layer(&self, url: &str, name: &str) -> Element<'_, Msg> {
        let p = self.palette;
        let scrim = iced::widget::mouse_area(
            container(text(""))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.85))),
                    ..Default::default()
                }),
        )
        .on_press(Msg::CloseViewer);
        let pic: Element<'_, Msg> = match self.media.get(url) {
            Some(h) => iced::widget::mouse_area(
                image(h.clone()).content_fit(iced::ContentFit::Contain).width(Length::Shrink),
            )
            .on_press(Msg::Noop)
            .into(),
            None => text("Loading...").color(p.text_muted).into(),
        };
        let bar = row![
            text(name.to_string()).size(ts(14.0)).color(Color::WHITE),
            button(text("Open original").size(ts(13.0)).color(p.text_link))
                .padding([4, 8])
                .on_press(Msg::OpenLink(url.to_string()))
                .style(|_, _| button::Style::default()),
            button(icons::icon(icons::Icon::Close, 18.0, Color::WHITE))
                .padding(6)
                .on_press(Msg::CloseViewer)
                .style(|_, _| button::Style::default()),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        stack![
            scrim,
            container(column![container(pic).center(Length::Fill), bar].spacing(10).align_x(Alignment::Center))
                .padding(30)
                .center(Length::Fill)
        ]
        .into()
    }

    fn switcher_layer(&self, q: &str) -> Element<'_, Msg> {
        let p = self.palette;
        let results = self.switcher_results(q);
        let first = results.first().map(|r| Msg::SwitcherGo(r.2.clone()));
        let mut input = text_input("Where would you like to go?", q)
            .id(iced::widget::Id::new("switcher"))
            .on_input(Msg::SwitcherInput)
            .padding(14)
            .size(ts(18.0))
            .style(input_style(p));
        if let Some(m) = first {
            input = input.on_submit(m);
        }
        let mut list = Column::new().spacing(2);
        for (label, hint, target) in results {
            list = list.push(
                button(
                    row![
                        text(label).size(ts(15.0)).color(p.text_header).width(Length::Fill),
                        text(hint).size(ts(12.0)).color(p.text_muted),
                    ]
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([8, 12])
                .on_press(Msg::SwitcherGo(target))
                .style(move |_, st| button::Style {
                    background: matches!(st, button::Status::Hovered)
                        .then(|| Background::Color(p.bg_modifier_hover)),
                    text_color: p.text_normal,
                    border: border::rounded(6),
                    ..Default::default()
                }),
            );
        }
        let card = mouse_area(
            container(column![input, list].spacing(10).padding(14))
                .width(Length::Fixed(540.0))
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.bg_secondary_alt)),
                    border: Border {
                        color: p.bg_modifier_selected,
                        width: 1.0,
                        radius: 10.0.into(),
                    },
                    ..Default::default()
                }),
        )
        .on_press(Msg::Noop);
        let scrim = mouse_area(
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(bg(Color { a: 0.55, ..Color::BLACK })),
        )
        .on_press(Msg::Escape);
        stack![
            scrim,
            container(card)
                .width(Length::Fill)
                .align_x(iced::alignment::Horizontal::Center)
                .padding(iced::Padding::ZERO.top(110.0))
        ]
        .into()
    }
}

// ---- menus, hover bar, profile ------------------------------------------------------

impl App {
    fn is_me(&self, id: &str) -> bool {
        self.me.as_ref().is_some_and(|u| u.id == id)
    }

    fn entries(&self, menu: &Menu) -> Vec<Entry> {
        use icons::Icon as I;
        let item = |i: I, l: &str, m: Msg| Entry::Item(Some(i), l.to_string(), m, false);
        match menu {
            Menu::Message(ch, id) => {
                let Some(m) = self
                    .messages
                    .get(ch)
                    .and_then(|l| l.iter().find(|m| m.id == *id))
                else {
                    return vec![];
                };
                let own = self.is_me(&m.author.id);
                let guild = m.guild_id.clone().or_else(|| match &self.section {
                    Section::Guild(g) => Some(g.clone()),
                    Section::Home => None,
                });
                let link = format!(
                    "https://discord.com/channels/{}/{ch}/{id}",
                    guild.as_deref().unwrap_or("@me")
                );
                let mut v = vec![
                    Entry::Quick(ch.clone(), id.clone()),
                    item(I::Smile, "Add Reaction", Msg::Context(Menu::Emoji(ch.clone(), id.clone()))),
                    Entry::Sep,
                    item(I::Reply, "Reply", Msg::ReplyTo(ch.clone(), id.clone())),
                ];
                if own {
                    v.push(item(I::Edit, "Edit Message", Msg::EditStart(ch.clone(), id.clone())));
                }
                v.push(Entry::Sep);
                if !m.content.is_empty() {
                    v.push(item(I::Copy, "Copy Text", Msg::CopyText(m.content.clone())));
                }
                v.push(item(
                    I::Pin,
                    if m.pinned { "Unpin Message" } else { "Pin Message" },
                    Msg::SetPin(ch.clone(), id.clone(), !m.pinned),
                ));
                v.push(item(I::Link, "Copy Message Link", Msg::CopyText(link)));
                v.push(item(I::Copy, "Copy Message ID", Msg::CopyText(id.clone())));
                v.push(item(I::Person, "Profile", Msg::OpenProfile(m.author.clone())));
                if own {
                    v.push(Entry::Sep);
                    v.push(Entry::Item(
                        Some(I::Trash),
                        "Delete Message".into(),
                        Msg::DeleteMsg(ch.clone(), id.clone()),
                        true,
                    ));
                }
                v
            }
            Menu::Dm(c) => {
                let mut v = vec![item(I::Check, "Mark As Read", Msg::MarkRead(c.id.clone())), Entry::Sep];
                if let (true, Some(u)) = (c.kind == model::CH_DM, c.recipients.first()) {
                    v.push(item(I::Person, "Profile", Msg::OpenProfile(u.clone())));
                    v.push(item(I::Copy, "Copy User ID", Msg::CopyText(u.id.clone())));
                    v.push(Entry::Sep);
                    if self.friends.iter().any(|f| f.id == u.id) {
                        v.push(Entry::Item(None, "Remove Friend".into(), Msg::RemoveFriend(u.id.clone()), true));
                    }
                    v.push(Entry::Item(None, "Block".into(), Msg::BlockUser(u.id.clone()), true));
                    v.push(Entry::Sep);
                }
                v.push(item(I::Close, "Close DM", Msg::CloseDm(c.id.clone())));
                v
            }
            Menu::User(u) => {
                let mut v = vec![
                    item(I::Person, "Profile", Msg::OpenProfile(u.clone())),
                    item(I::Reply, "Message", Msg::OpenDm(u.id.clone())),
                    item(I::Copy, "Copy User ID", Msg::CopyText(u.id.clone())),
                    Entry::Sep,
                ];
                if self.friends.iter().any(|f| f.id == u.id) {
                    v.push(Entry::Item(None, "Remove Friend".into(), Msg::RemoveFriend(u.id.clone()), true));
                }
                v.push(Entry::Item(None, "Block".into(), Msg::BlockUser(u.id.clone()), true));
                v
            }
            Menu::Guild(id) => vec![
                item(I::Check, "Mark As Read", Msg::MarkGuildRead(id.clone())),
                item(I::Copy, "Copy Server ID", Msg::CopyText(id.clone())),
            ],
            Menu::Channel(c) => {
                let guild = match &self.section {
                    Section::Guild(g) => g.clone(),
                    Section::Home => "@me".into(),
                };
                vec![
                    item(I::Check, "Mark As Read", Msg::MarkRead(c.id.clone())),
                    Entry::Sep,
                    item(
                        I::Link,
                        "Copy Channel Link",
                        Msg::CopyText(format!("https://discord.com/channels/{guild}/{}", c.id)),
                    ),
                    item(I::Copy, "Copy Channel ID", Msg::CopyText(c.id.clone())),
                ]
            }
            Menu::Status | Menu::Emoji(..) | Menu::ComposerEmoji => vec![],
        }
    }

    /// Estimated size of a menu, used to keep it inside the window.
    fn menu_size(&self, menu: &Menu) -> (f32, f32) {
        let row_h = ts(14.0) * 1.3 + 14.0 + 2.0;
        match menu {
            Menu::Status => {
                let rows = 4.0 * (ts(14.0) * 1.3 + ts(12.0) * 1.3 + 22.0);
                let activity = if self.current_activity().is_some() { 84.0 } else { 0.0 };
                (270.0, rows + activity + 68.0)
            }
            Menu::Emoji(..) | Menu::ComposerEmoji => (8.0 * 38.0 + 32.0, 5.0 * 38.0 + 32.0),
            other => {
                let mut h = 16.0;
                for e in self.entries(other) {
                    h += match e {
                        Entry::Sep => 11.0,
                        Entry::Quick(..) => 50.0,
                        Entry::Item(..) => row_h,
                    };
                }
                (230.0, h)
            }
        }
    }

    fn menu_box<'a>(&self, inner: Element<'a, Msg>, width: f32) -> Element<'a, Msg> {
        let p = self.palette;
        mouse_area(
            container(inner)
                .width(Length::Fixed(width))
                .padding(8)
                .style(move |_| container::Style {
                    background: Some(Background::Color(p.bg_floating)),
                    border: Border {
                        color: p.border_subtle,
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                }),
        )
        .on_press(Msg::Noop)
        .on_right_press(Msg::Noop)
        .into()
    }

    fn popup_layer(&self, pop: &Popup) -> Element<'_, Msg> {
        let (w, _) = self.menu_size(&pop.menu);
        let content: Element<'_, Msg> = match &pop.menu {
            Menu::Status => self.status_menu(),
            Menu::Emoji(ch, id) => self.emoji_picker(|emoji| {
                Msg::React(ch.clone(), id.clone(), model::Emoji::unicode(emoji), true)
            }),
            Menu::ComposerEmoji => self.composer_emoji_picker(),
            other => self.entries_menu(self.entries(other)),
        };
        let positioned = container(self.menu_box(content, w))
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(iced::Padding {
                top: pop.y,
                left: pop.x,
                right: 0.0,
                bottom: 0.0,
            });
        let scrim = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
            .on_press(Msg::ClosePopup)
            .on_right_press(Msg::ClosePopup);
        stack![scrim, positioned].into()
    }

    fn entries_menu(&self, entries: Vec<Entry>) -> Element<'_, Msg> {
        let p = self.palette;
        let mut col = Column::new().spacing(2);
        for e in entries {
            match e {
                Entry::Sep => {
                    col = col.push(
                        container(
                            container(Space::new())
                                .width(Length::Fill)
                                .height(Length::Fixed(1.0))
                                .style(bg(p.bg_modifier_selected)),
                        )
                        .padding([4, 2]),
                    );
                }
                Entry::Quick(ch, id) => {
                    let mut r = row![].spacing(6);
                    for e in QUICK_EMOJI {
                        r = r.push(
                            button(self.emoji_el(e, ts(26.0)))
                                .padding([6, 8])
                                .on_press(Msg::React(
                                    ch.clone(),
                                    id.clone(),
                                    model::Emoji::unicode(e),
                                    true,
                                ))
                                .style(move |_, st| button::Style {
                                    background: Some(Background::Color(
                                        if matches!(st, button::Status::Hovered) {
                                            p.bg_modifier_hover
                                        } else {
                                            p.bg_secondary_alt
                                        },
                                    )),
                                    text_color: p.text_normal,
                                    border: border::rounded(6),
                                    ..Default::default()
                                }),
                        );
                    }
                    col = col.push(container(r).padding([2, 0]));
                }
                Entry::Item(icon, label, msg, danger) => {
                    let color = if danger { p.status_dnd } else { p.text_normal };
                    let mut r = row![].spacing(10).align_y(Alignment::Center);
                    if let Some(i) = icon {
                        r = r.push(icons::icon(i, 16.0, color));
                    }
                    r = r.push(text(label).size(ts(14.0)).color(color));
                    col = col.push(
                        button(r)
                            .width(Length::Fill)
                            .padding([7, 10])
                            .on_press(msg)
                            .style(move |_, st| {
                                let hovered = matches!(st, button::Status::Hovered);
                                button::Style {
                                    background: hovered.then(|| {
                                        Background::Color(if danger { p.status_dnd } else { p.brand_blurple })
                                    }),
                                    text_color: if hovered && !danger { Color::WHITE } else { color },
                                    border: border::rounded(4),
                                    ..Default::default()
                                }
                            }),
                    );
                }
            }
        }
        col.into()
    }

    fn status_menu(&self) -> Element<'_, Msg> {
        let p = self.palette;
        let items = [
            ("online", "Online", ""),
            ("idle", "Idle", ""),
            ("dnd", "Do Not Disturb", "You will not receive desktop notifications"),
            ("invisible", "Invisible", "You will appear offline"),
        ];
        let mut col = Column::new().spacing(2);
        if let Some((name, detected)) = self.current_activity() {
            let mut details = column![
                text("Playing").size(ts(11.0)).color(p.text_muted),
                text(name.to_owned()).size(ts(15.0)).font(bold()).color(p.text_header)
                    .wrapping(iced::widget::text::Wrapping::None),
            ]
            .spacing(3);
            if let (Some(_), Some(start)) = (detected, self.game_started) {
                let elapsed = start.elapsed().as_secs();
                details = details.push(
                    text(format!("{}:{:02} elapsed", elapsed / 60, elapsed % 60))
                        .size(ts(11.0))
                        .color(p.status_online),
                );
            }
            let activity = row![
                self.activity_icon(name, detected, 46.0),
                container(details).width(Length::Fill).clip(true),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            col = col.push(
                container(activity)
                    .padding(10)
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(p.bg_secondary_alt)),
                        border: border::rounded(8),
                        ..Default::default()
                    }),
            );
        }
        for (key, label, desc) in items {
            let dot_color = p.status_color(key);
            let dot = container(Space::new())
                .width(Length::Fixed(12.0))
                .height(Length::Fixed(12.0))
                .style(move |_| container::Style {
                    background: Some(Background::Color(dot_color)),
                    border: border::rounded(6),
                    ..Default::default()
                });
            let mut names = Column::new().push(text(label).size(ts(14.0)).color(p.text_normal));
            if !desc.is_empty() {
                names = names.push(text(desc).size(ts(12.0)).color(p.text_muted));
            }
            let mut r = row![dot, names.width(Length::Fill)]
                .spacing(10)
                .align_y(Alignment::Center);
            if self.my_status == key {
                r = r.push(icons::icon(icons::Icon::Check, 16.0, p.text_normal));
            }
            col = col.push(
                button(r)
                    .width(Length::Fill)
                    .padding([8, 10])
                    .on_press(Msg::SetStatus(key.to_string()))
                    .style(move |_, st| button::Style {
                        background: matches!(st, button::Status::Hovered)
                            .then(|| Background::Color(p.brand_blurple)),
                        text_color: p.text_normal,
                        border: border::rounded(4),
                        ..Default::default()
                    }),
            );
        }
        col = col.push(self.manage_accounts_button());
        col.into()
    }

    fn composer_emoji_picker(&self) -> Element<'_, Msg> {
        let standard = self.emoji_picker(|emoji| Msg::InsertComposerEmoji(emoji.into()));
        let Section::Guild(guild) = &self.section else { return standard };
        let Some(emojis) = self.guild_emojis.get(guild).filter(|emojis| !emojis.is_empty()) else {
            return standard;
        };
        let p = self.palette;
        let mut grid = iced::widget::Row::new().spacing(2);
        for emoji in emojis.iter().take(64) {
            if custom_emoji_url(&emoji.id).is_none() {
                continue;
            }
            let prefix = if emoji.animated { "a:" } else { ":" };
            let token = format!("<{prefix}{}:{}>", emoji.name, emoji.id);
            grid = grid.push(
                button(container(self.custom_emoji(&emoji.id, &emoji.name, 23.0)).center_x(Length::Fill))
                    .width(34)
                    .padding([5, 0])
                    .on_press(Msg::InsertComposerEmoji(token))
                    .style(self.sidebar_button_style(false, p.text_normal)),
            );
        }
        let body = column![
            text("Server emoji").size(ts(12.0)).color(p.text_muted),
            grid.wrap(),
            text("Standard emoji").size(ts(12.0)).color(p.text_muted),
            standard,
        ].spacing(4);
        container(scrollable(body).height(Length::Shrink)).max_height(214).into()
    }

    fn emoji_picker(&self, pick: impl Fn(&str) -> Msg) -> Element<'_, Msg> {
        let p = self.palette;
        let mut col = Column::new().spacing(2);
        for chunk in EMOJI_GRID.chunks(8) {
            let mut r = row![].spacing(2);
            for e in chunk {
                r = r.push(
                    button(container(self.emoji_el(e, ts(26.0))).center_x(Length::Fill))
                        .width(Length::Fixed(34.0))
                        .padding([5, 0])
                        .on_press(pick(e))
                        .style(move |_, st| button::Style {
                            background: matches!(st, button::Status::Hovered)
                                .then(|| Background::Color(p.bg_modifier_hover)),
                            text_color: p.text_normal,
                            border: border::rounded(6),
                            ..Default::default()
                        }),
                );
            }
            col = col.push(r);
        }
        col.into()
    }

    /// The floating toolbar shown over a hovered message.
    fn hover_bar(&self, m: &Message) -> Element<'_, Msg> {
        use icons::Icon as I;
        let p = self.palette;
        let (ch, id) = (m.channel_id.clone(), m.id.clone());
        let flat = move |st: button::Status| button::Style {
            background: matches!(st, button::Status::Hovered).then(|| Background::Color(p.bg_modifier_hover)),
            text_color: p.text_normal,
            border: border::rounded(4),
            ..Default::default()
        };
        let ic = |icon: I, color: Color, msg: Msg| {
            button(icons::icon(icon, 18.0, color))
                .width(Length::Fixed(MESSAGE_ACTION_WIDTH))
                .height(Length::Fixed(MESSAGE_ACTION_HEIGHT))
                .padding([2, 5])
                .on_press(msg)
                .style(move |_, st| flat(st))
        };
        let mut r = row![].spacing(0).align_y(Alignment::Center);
        for e in QUICK_EMOJI.iter().take(3) {
            r = r.push(
                button(self.emoji_el(e, ts(20.0)))
                    .width(Length::Fixed(MESSAGE_ACTION_WIDTH))
                    .height(Length::Fixed(MESSAGE_ACTION_HEIGHT))
                    .padding([1, 4])
                    .on_press(Msg::React(ch.clone(), id.clone(), model::Emoji::unicode(e), true))
                    .style(move |_, st| flat(st)),
            );
        }
        r = r.push(ic(I::Smile, p.text_normal, Msg::Context(Menu::Emoji(ch.clone(), id.clone()))));
        r = r.push(ic(I::Reply, p.text_normal, Msg::ReplyTo(ch.clone(), id.clone())));
        if self.is_me(&m.author.id) {
            r = r.push(ic(I::Edit, p.text_normal, Msg::EditStart(ch.clone(), id.clone())));
            r = r.push(ic(I::Trash, p.status_dnd, Msg::DeleteMsg(ch.clone(), id.clone())));
        }
        r = r.push(ic(I::More, p.text_normal, Msg::Context(Menu::Message(ch, id))));
        container(r)
            .padding(MESSAGE_ACTION_INSET)
            .style(move |_| container::Style {
                background: Some(Background::Color(p.bg_primary)),
                border: Border {
                    color: p.border_subtle,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            })
            .into()
    }

    /// "Replying to X" / "Editing message" strip above the input box.
    fn failed_send_panel<'a>(&'a self, failed: &'a FailedSend) -> Element<'a, Msg> {
        let p = self.palette;
        let restore = self.composer_is_empty() && self.editing.is_none();
        let saved = failed.draft.content.text();
        let mut controls = row![
            button(text("Restore draft").size(ts(13.0)))
                .padding([4, 8])
                .on_press_maybe(restore.then_some(Msg::RestoreFailedSend))
                .style(self.sidebar_button_style(false, p.text_normal)),
        ].spacing(5);
        if !saved.is_empty() {
            controls = controls.push(
                button(text("Copy text").size(ts(13.0)))
                    .padding([4, 8])
                    .on_press(Msg::CopyText(saved))
                    .style(self.sidebar_button_style(false, p.text_normal)),
            );
        }
        controls = controls.push(
            button(text("Discard failed draft").size(ts(13.0)))
                .padding([4, 8])
                .on_press(Msg::DismissFailedSend)
                .style(self.sidebar_button_style(false, p.text_normal)),
        );
        let mut panel = column![
            text(format!("Send couldn’t be confirmed. {}", failed.error)).size(ts(13.0)).color(p.status_dnd),
            controls,
        ].spacing(5);
        if !restore {
            panel = panel.push(text("Clear the composer to restore the failed draft.")
                .size(ts(12.0)).color(p.text_muted));
        }
        container(panel).padding([6, 16]).width(Length::Fill).style(bg(p.bg_secondary_alt)).into()
    }

    fn pins_panel<'a>(&'a self, channel: &Channel, pins: &'a PinsView) -> Element<'a, Msg> {
        let p = self.palette;
        let loading = pins.request.is_some();
        let refresh = button(text(if loading { "Loading…" } else { "Refresh" }).size(ts(13.0)))
            .padding([4, 8])
            .on_press_maybe((!loading).then_some(Msg::LoadPins(false)))
            .style(self.sidebar_button_style(false, p.text_normal));
        let mut panel = column![row![
            text("Pinned messages").font(bold()).size(ts(15.0)).color(p.text_header),
            Space::new().width(Length::Fill),
            refresh,
        ].align_y(Alignment::Center)]
        .spacing(6);

        if let Some(error) = &pins.error {
            panel = panel.push(text(error.as_str()).size(ts(13.0)).color(p.status_dnd));
        }
        if pins.items.is_empty() && pins.error.is_none() && !loading {
            panel = panel.push(text("There are no pinned messages here yet.").size(ts(13.0)).color(p.text_muted));
        }

        if !pins.items.is_empty() {
            let mut list = Column::new().spacing(6);
            let guild = match &self.section {
                Section::Guild(id) if !channel.is_dm() => id.as_str(),
                _ => "@me",
            };
            for pin in &pins.items {
                let message = &pin.message;
                let preview = if !message.content.trim().is_empty() {
                    let mut chars = message.content.chars();
                    let body: String = chars.by_ref().take(400).collect();
                    if chars.next().is_some() { format!("{body}…") } else { body }
                } else if !message.attachments.is_empty() {
                    message.attachments.iter().map(|file| file.filename.as_str())
                        .take(3).collect::<Vec<_>>().join(", ")
                } else {
                    message.embeds.first().and_then(|embed| embed.title.as_deref())
                        .unwrap_or("Message has no text").to_owned()
                };

                let link = format!("https://discord.com/channels/{}/{}/{}",
                    message.guild_id.as_deref().unwrap_or(guild), channel.id, message.id);
                let copy = button(text("Copy link").size(ts(12.0)))
                    .padding([4, 7])
                    .on_press(Msg::CopyText(link.clone()))
                    .style(self.sidebar_button_style(false, p.text_normal));
                let open = button(text("Open in Discord").size(ts(12.0)))
                    .padding([4, 7])
                    .on_press(Msg::OpenLink(link))
                    .style(self.sidebar_button_style(false, p.text_normal));
                let unpin = button(text("Unpin").size(ts(12.0)))
                    .padding([4, 7])
                    .on_press(Msg::SetPin(channel.id.clone(), message.id.clone(), false))
                    .style(self.sidebar_button_style(false, p.status_dnd));
                let author = row![
                    self.avatar(&message.author, 22.0),
                    text(message.author.display()).size(ts(13.0)).font(bold()).color(p.text_header),
                ].spacing(6).align_y(Alignment::Center);
                let card = column![
                    author,
                    text(preview).size(ts(13.0)).color(p.text_normal),
                    row![copy, open, unpin].spacing(4),
                ].spacing(4);
                list = list.push(container(card).width(Length::Fill).padding([6, 8]).style(bg(p.input_bg)));
            }
            let list = scrollable(list).height(Length::Shrink);
            panel = panel.push(container(list).width(Length::Fill).max_height(224.0));
        }

        if pins.before.is_some() {
            panel = panel.push(
                button(text("Load older pins").size(ts(13.0)))
                    .padding([4, 8])
                    .on_press_maybe((!loading).then_some(Msg::LoadPins(true)))
                    .style(self.sidebar_button_style(false, p.text_normal)),
            );
        }
        container(panel).padding([8, 16]).width(Length::Fill).style(bg(p.bg_secondary_alt)).into()
    }

    fn input_bar(&self, label: String, cancel: Msg) -> Element<'_, Msg> {
        let p = self.palette;
        container(
            container(
                row![
                    text(label).size(ts(13.0)).color(p.text_muted).width(Length::Fill),
                    button(icons::icon(icons::Icon::Close, 14.0, p.text_muted))
                        .padding(4)
                        .on_press(cancel)
                        .style(|_, _| button::Style::default()),
                ]
                .align_y(Alignment::Center),
            )
            .padding([6, 12])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(p.bg_secondary_alt)),
                border: border::rounded(iced::border::Radius::default().top(8)),
                ..Default::default()
            }),
        )
        .padding([0, 16])
        .into()
    }


}

async fn bootstrap(api: Api) -> Result<Bootstrap, String> {
    let me = api.me().await.map_err(|e| e.to_string())?;
    let guilds = api.guilds().await.map_err(|e| e.to_string())?;
    let dms = if api.is_bot() { Vec::new() } else { api.dms().await.unwrap_or_default() };
    Ok(Bootstrap { me, guilds, dms })
}

// ---- view helpers ------------------------------------------------------------------

fn bold() -> Font {
    FONT_BOLD
}

fn semibold() -> Font {
    FONT_SEMIBOLD
}

fn section_label<'a>(label: impl AsRef<str>, color: Color) -> iced::widget::Text<'a> {
    typography::section_header(label, ts(1.0), color)
}

fn workspace_header<'a>(
    content: impl Into<Element<'a, Msg>>, surface: Color, divider: Color,
) -> Element<'a, Msg> {
    container(column![
        container(content)
            .width(Length::Fill)
            .center_y(Length::Fixed(WORKSPACE_HEADER_HEIGHT - 1.0))
            .padding([0, 12])
            .clip(true),
        container(Space::new()).width(Length::Fill).height(1).style(bg(divider)),
    ]).width(Length::Fill).style(bg(surface)).into()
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

fn status_label(status: &str) -> &'static str {
    match status {
        "idle" => "Idle",
        "dnd" => "Do Not Disturb",
        "invisible" => "Invisible",
        _ => "Online",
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
        background: Background::Color(p.input_bg),
        border: border::rounded(8),
        icon: p.text_muted,
        placeholder: p.text_muted,
        value: p.text_normal,
        selection: Color { a: 0.4, ..p.brand_blurple },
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

fn message_preview_urls(message: &Message) -> Vec<String> {
    if message.previews_suppressed() {
        return Vec::new();
    }
    let mut urls: Vec<_> = message.embeds.iter()
        .flat_map(|embed| [embed.image.as_ref(), embed.thumbnail.as_ref()])
        .flatten()
        .filter_map(|image| image.trusted_url())
        .map(str::to_owned)
        .collect();
    urls.extend(message.embeds.iter().take(10).flat_map(model::Embed::icons).flatten().map(str::to_owned));
    urls.extend(message.content.lines().map(str::trim).filter(|line| model::discord_image_link(line)).take(10).map(str::to_owned));
    urls
}

fn responsive_sidebar_width(preferred: f32, window: f32) -> f32 {
    let chat_budget = window - RAIL_WIDTH - DIVIDER_WIDTH - MIN_CHAT_WIDTH;
    let sidebar_budget = (window * 0.26).max(244.0);
    preferred.min(chat_budget.min(sidebar_budget).max(180.0))
}

fn message_emoji_urls(message: &Message) -> impl Iterator<Item = String> + '_ {
    let embed_text = message.embeds.iter().filter(|_| !message.previews_suppressed()).flat_map(|embed| {
        embed.title.iter().chain(embed.description.iter())
            .chain(embed.fields.iter().flat_map(|field| [&field.name, &field.value]))
    });
    std::iter::once(&message.content).chain(embed_text)
        .flat_map(|text| markdown::custom_emojis(text))
        .filter_map(|emoji| custom_emoji_url(&emoji.id))
        .take(40)
}

fn reaction_image_url(emoji: &model::Emoji) -> Option<String> {
    custom_emoji_url(emoji.id.as_deref()?)
}

fn custom_emoji_url(id: &str) -> Option<String> {
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(format!("https://cdn.discordapp.com/emojis/{id}.png?size=32"))
}

fn mention_query_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '.'
}

fn composer_mention(input: &text_editor::Content) -> Option<(usize, usize, usize, String)> {
    let cursor = input.cursor();
    if cursor.selection.is_some() {
        return None;
    }
    let text_editor::Position { line, column } = cursor.position;
    let text = input.line(line)?.text;
    let (start, query) = trailing_mention_query(text.get(..column)?)?;
    let rest = text.get(column..)?;
    let suffix = rest.chars().take_while(|ch| mention_query_char(*ch)).map(char::len_utf8).sum::<usize>();
    Some((line, start, column + suffix, query.to_owned()))
}

fn trailing_mention_query(input: &str) -> Option<(usize, &str)> {
    let token = input.rsplit(char::is_whitespace).next()?;
    let start = input.len() - token.len();
    let query = token.strip_prefix('@')?;
    query
        .chars()
        .all(mention_query_char)
        .then_some((start, query))
}

fn message_matches(message: &Message, needle: &str) -> bool {
    message.content.to_lowercase().contains(needle)
        || message.author.display().to_lowercase().contains(needle)
        || message.author.username.to_lowercase().contains(needle)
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

fn voice_profile_user(user: Option<&User>, id: &str, name: &str) -> User {
    user.cloned().unwrap_or_else(|| User {
        id: id.to_owned(),
        username: name.to_owned(),
        global_name: None,
        avatar: None,
    })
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
    Home,
    UnreadDm { image: Option<Handle>, label: String, progress: f32 },
    Text(String),
    Image(Handle),
}

fn rail_button<'a>(
    p: Palette,
    icon: RailIcon,
    key: String,
    hovered: bool,
    selected: bool,
    unread: bool,
    badge: u32,
    msg: Msg,
    tip: String,
    ctx: Option<Msg>,
) -> Element<'a, Msg> {
    let pill_h = if selected {
        38.0
    } else if hovered {
        20.0
    } else if unread {
        8.0
    } else {
        0.0
    };
    let pill = container(Space::new())
        .width(Length::Fixed(4.0))
        .height(Length::Fixed(pill_h))
        .style(move |_| container::Style {
            background: Some(Background::Color(p.text_header)),
            border: border::rounded(iced::border::Radius::default().right(4)),
            ..Default::default()
        });

    let home = matches!(&icon, RailIcon::Home);
    let radius = if selected || hovered { 14.0 } else { RAIL_ICON_SIZE / 2.0 };
    let face: Element<'a, Msg> = match icon {
        RailIcon::Home => {
            let brightness = 0.299 * p.brand_blurple.r + 0.587 * p.brand_blurple.g + 0.114 * p.brand_blurple.b;
            let foreground = if brightness > 0.64 { Color::BLACK } else { Color::WHITE };
            container(icons::icon(icons::Icon::Discord, 22.0, foreground))
                .center(Length::Fixed(RAIL_ICON_SIZE))
                .into()
        }
        RailIcon::UnreadDm { image: handle, label, progress } => {
            let ease = 1.0 - (1.0 - progress).powi(3);
            let size = RAIL_ICON_SIZE * (0.58 + 0.42 * ease);
            let avatar: Element<'a, Msg> = if let Some(handle) = handle {
                image(handle)
                    .width(Length::Fixed(size))
                    .height(Length::Fixed(size))
                    .border_radius(size / 2.0)
                    .opacity(ease)
                    .into()
            } else {
                text(label).size(ts(14.0) * (0.7 + 0.3 * ease))
                    .color(Color { a: ease, ..p.text_normal }).into()
            };
            container(avatar).center(Length::Fixed(RAIL_ICON_SIZE)).into()
        }
        RailIcon::Text(label) => container(text(label).size(ts(15.0)).color(if selected {
            Color::WHITE
        } else {
            p.text_normal
        }))
        .center(Length::Fixed(RAIL_ICON_SIZE))
        .into(),
        RailIcon::Image(h) => image(h)
            .width(Length::Fixed(RAIL_ICON_SIZE))
            .height(Length::Fixed(RAIL_ICON_SIZE))
            .border_radius(radius)
            .into(),
    };

    let btn = button(face).padding(0).on_press(msg).style(move |_, status| {
        let color = if home || selected || hovered || matches!(status, button::Status::Pressed) {
            p.brand_blurple
        } else {
            p.bg_primary
        };
        button::Style {
            background: Some(Background::Color(color)),
            text_color: Color::WHITE,
            border: border::rounded(radius),
            ..Default::default()
        }
    });

    let face: Element<'a, Msg> = if badge > 0 {
        stack![
            btn,
            container(count_badge(p, badge))
                .width(Length::Fixed(RAIL_ICON_SIZE))
                .height(Length::Fixed(RAIL_ICON_SIZE))
                .align_x(iced::alignment::Horizontal::Right)
                .align_y(iced::alignment::Vertical::Bottom)
        ]
        .into()
    } else {
        btn.into()
    };

    let face: Element<'a, Msg> = iced::widget::tooltip(
        face,
        container(text(tip).size(ts(14.0)).font(bold()).color(p.text_header))
            .padding([6, 10])
            .style(move |_| container::Style {
                background: Some(Background::Color(p.bg_tertiary)),
                border: Border {
                    color: p.bg_modifier_selected,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            }),
        iced::widget::tooltip::Position::Right,
    )
    .delay(std::time::Duration::from_millis(400))
    .gap(8)
    .into();
    let face: Element<'a, Msg> = match ctx {
        Some(m) => mouse_area(face).on_right_press(m).into(),
        None => face,
    };

    let face = mouse_area(face)
        .on_enter(Msg::HoverRail(key.clone(), true))
        .on_exit(Msg::HoverRail(key, false));
    stack![
        container(face).center(Length::Fill),
        container(pill).width(Length::Fill).height(Length::Fill).center_y(Length::Fill),
    ].width(Length::Fixed(RAIL_WIDTH)).height(Length::Fixed(RAIL_ICON_SIZE)).into()
}

/// Red pill with an unread/mention count.
fn count_badge<'a>(p: Palette, n: u32) -> Element<'a, Msg> {
    let label = if n > 99 { "99+".to_string() } else { n.to_string() };
    container(text(label).size(ts(11.0)).font(bold()).color(Color::WHITE))
        .padding([1, 5])
        .style(move |_| container::Style {
            background: Some(Background::Color(p.status_dnd)),
            border: Border {
                color: p.bg_tertiary,
                width: 2.0,
                radius: 10.0.into(),
            },
            ..Default::default()
        })
        .into()
}

fn day_divider<'a>(p: Palette, label: &str) -> Element<'a, Msg> {
    let line = || {
        container(Space::new())
            .width(Length::Fill)
            .height(Length::Fixed(1.0))
            .style(bg(p.bg_modifier_selected))
    };
    container(
        row![
            line(),
            text(label.to_string()).size(ts(12.0)).font(bold()).color(p.text_muted),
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
            topic: None,
        }
    }

    #[test]
    fn member_list_queues_account_and_server_avatars() {
        let (mut app, _) = App::new();
        let ops = gateway::parse_list_ops(&serde_json::json!([
            {"op": "INSERT", "index": 0, "item": {"member": {
                "user": {"id": "42", "username": "member", "avatar": "account_hash"},
                "avatar": "server_hash"
            }}}
        ]));
        let _ = app.apply_list_ops("9", ops);
        assert!(app.images_pending.contains("https://cdn.discordapp.com/avatars/42/account_hash.png?size=64"));
        assert!(app.images_pending.contains("https://cdn.discordapp.com/guilds/9/users/42/avatars/server_hash.png?size=64"));
    }

    #[cfg(windows)]
    #[test]
    fn frameless_resize_only_captures_window_edges() {
        use iced::window::Direction::*;
        assert!(matches!(resize_edge(2.0, 1.0, 900.0, 650.0), Some(NorthWest)));
        assert!(matches!(resize_edge(898.0, 647.0, 900.0, 650.0), Some(SouthEast)));
        assert!(resize_edge(450.0, 34.0, 900.0, 650.0).is_none());
    }

    #[test]
    fn account_switch_rejects_queued_messages_from_the_previous_account() {
        let mut app = App::new().0;
        let previous = app.session_epoch;
        app.clear_session();
        let event = Msg::SessionEvent(previous, Box::new(Msg::TokenChanged("stale".into())));
        let _ = app.update(event);
        assert!(app.token_input.is_empty());
    }

    #[test]
    fn stage_limits_and_dedupes() {
        let mut app = App::new().0;
        let f = std::env::temp_dir().join("dl_stage_test.txt");
        std::fs::write(&f, b"x").unwrap();
        app.stage(f.clone());
        app.stage(f.clone());
        app.stage("/nonexistent/file".into());
        assert_eq!(app.staged.len(), 1);
        let _ = std::fs::remove_file(f);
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
        assert_eq!(app.text_scale, 1.5);
        let _ = app.update(Msg::ResetLayout);
        assert_eq!((app.sidebar_w, app.text_scale), (240.0, 1.0));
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
        app.show_friends = false;
        app.current = Some(ch("c1", 0, "general", None, 0));
        app.messages
            .insert("c1".into(), ids.map(|i| msg(i, &format!("m{i}"))).collect());
        app
    }

    #[test]
    fn embed_mentions_can_resolve_the_signed_in_user_without_a_mentions_array() {
        let mut app = app_with_messages(1..=1);
        app.me = Some(serde_json::from_value(serde_json::json!({
            "id": "42", "username": "username", "global_name": "Owner"
        })).unwrap());
        assert_eq!(app.message_user_name(&app.messages["c1"][0], "42").as_deref(), Some("Owner"));
    }

    #[test]
    fn unread_panel_lists_available_conversations_and_opening_marks_one_read() {
        let mut app = App::new().0;
        app.phase = Phase::Ready;
        let dm = ch("dm1", model::CH_DM, "one", None, 0);
        app.dms.push(dm);
        app.unread_channels.extend(["dm1".into(), "uncached".into()]);
        let destinations = app.unread_destinations();
        assert_eq!(destinations.len(), 1);
        let (_, _, target) = destinations.into_iter().next().unwrap();
        let _ = app.update(Msg::SwitcherGo(target));
        assert!(!app.unread_channels.contains("dm1"));
        assert!(app.unread_channels.contains("uncached"));
    }

    #[test]
    fn history_reopens_dms_without_losing_unsent_drafts() {
        let mut app = App::new().0;
        app.phase = Phase::Ready;
        let dm = ch("dm1", model::CH_DM, "one", None, 0);
        let other = ch("dm2", model::CH_DM, "two", None, 0);
        app.dms = vec![dm.clone(), other.clone()];
        let _ = app.update(Msg::SelectHome);
        let _ = app.update(Msg::SelectChannel(dm));
        app.set_composer_text("Draft for one");
        let _ = app.update(Msg::SelectChannel(other));
        app.set_composer_text("Draft for two");
        let _ = app.update(Msg::NavigateHistory(false));
        assert_eq!(app.route(), Some(Route::DirectMessage("dm1".into())));
        assert_eq!(app.input.text(), "Draft for one");
        let _ = app.update(Msg::NavigateHistory(true));
        assert_eq!(app.route(), Some(Route::DirectMessage("dm2".into())));
        assert_eq!(app.input.text(), "Draft for two");
        let _ = app.update(Msg::DmClosed("dm2".into(), Ok(())));
        assert!(app.history_target(false).is_some());
    }

    #[test]
    fn message_search_matches_content_display_name_and_username() {
        let mut message = msg(1, "Release Notes");
        message.author.global_name = Some("Test Member".into());
        message.author.username = "MemberExample".into();
        assert!(message_matches(&message, "release notes"));
        assert!(message_matches(&message, "test member"));
        assert!(message_matches(&message, "memberexample"));
        assert!(!message_matches(&message, "unrelated"));
    }

    #[test]
    fn mention_completion_is_limited_to_the_trailing_token() {
        assert_eq!(trailing_mention_query("@"), Some((0, "")));
        assert_eq!(trailing_mention_query("hi\u{2003}@É"), Some((5, "É")));
        assert_eq!(trailing_mention_query("mail@example.com"), None);
        assert_eq!(trailing_mention_query("hi @someone "), None);
        assert_eq!(trailing_mention_query("<@123>"), None);
    }

    #[test]
    fn selecting_a_mention_replaces_the_query_and_keeps_the_draft() {
        let mut app = app_with_messages(1..=1);
        let author = &mut app.messages.get_mut("c1").unwrap()[0].author;
        author.id = "42".into();
        author.username = "example".into();
        app.set_composer_text("Hello @EXA");

        let _ = app.update(Msg::InsertUserMention("7".into()));
        assert_eq!(app.input.text(), "Hello @EXA");
        let _ = app.update(Msg::InsertUserMention("42".into()));
        assert_eq!(app.input.text(), "Hello <@42> ");
    }

    #[test]
    fn a_failed_background_send_can_be_restored_without_overwriting_a_new_draft() {
        let mut app = app_with_messages(1..=1);
        app.set_composer_text("Original message\nSecond line");
        app.reply_to = Some(("1".into(), "Test".into()));
        let path = std::path::PathBuf::from("attachment.txt");
        app.staged.push(StagedAttachment::File(path.clone()));
        let draft = app.take_draft();
        app.pending_sends.insert("c1".into(), PendingSend { id: 7, draft });
        app.set_composer_text("New draft");

        let _ = app.update(Msg::SelectChannel(ch("c2", 0, "other", None, 0)));
        app.set_composer_text("Other channel");
        let _ = app.update(Msg::SendFinished("c1".into(), 6, Err("Old request".into())));
        assert!(!app.failed_sends.contains_key("c1"));
        let _ = app.update(Msg::SendFinished("c1".into(), 7, Err("Network error".into())));
        let _ = app.update(Msg::RestoreFailedSend);
        assert_eq!(app.input.text(), "Other channel");

        let _ = app.update(Msg::SelectChannel(ch("c1", 0, "general", None, 0)));
        let _ = app.update(Msg::RestoreFailedSend);
        assert_eq!(app.input.text(), "New draft");
        assert!(app.failed_sends.contains_key("c1"));

        app.set_composer_text("");
        let _ = app.update(Msg::RestoreFailedSend);
        assert_eq!(app.input.text(), "Original message\nSecond line");
        assert_eq!(app.reply_to.as_ref().map(|reply| reply.0.as_str()), Some("1"));
        assert_eq!(app.staged, vec![StagedAttachment::File(path)]);
        assert!(!app.failed_sends.contains_key("c1"));
    }

    #[test]
    fn search_shortcut_keeps_the_query_and_escape_closes_it() {
        let mut app = app_with_messages(1..=1);
        let _ = app.update(Msg::OpenMessageSearch);
        let _ = app.update(Msg::MessageSearchChanged("hello".into()));
        let _ = app.update(Msg::OpenMessageSearch);
        assert_eq!(app.message_search.as_deref(), Some("hello"));
        let _ = app.update(Msg::Escape);
        assert_eq!(app.message_search, None);
    }

    #[test]
    fn reduce_motion_defaults_to_off_and_can_be_changed() {
        let config: config::Config = serde_json::from_str("{}").unwrap();
        assert!(!config.reduce_motion);
        let mut app = App::new().0;
        let _ = app.update(Msg::ReduceMotion(true));
        assert!(app.reduce_motion);
    }

    #[test]
    fn mention_replacement_uses_the_caret_in_a_multiline_unicode_draft() {
        let mut app = app_with_messages(1..=1);
        let author = &mut app.messages.get_mut("c1").unwrap()[0].author;
        author.id = "42".into();
        author.username = "example".into();
        app.set_composer_text("First line\n👋 @example, keep this\nLast line");
        app.input.move_to(text_editor::Cursor {
            position: text_editor::Position { line: 1, column: "👋 @exa".len() },
            selection: None,
        });

        let _ = app.update(Msg::InsertUserMention("42".into()));
        assert_eq!(app.input.text(), "First line\n👋 <@42>, keep this\nLast line");
    }

    #[test]
    fn mention_selection_wraps_and_dismisses_until_the_editor_changes() {
        let mut app = app_with_messages(1..=2);
        let authors = &mut app.messages.get_mut("c1").unwrap();
        authors[0].author.id = "41".into();
        authors[0].author.username = "erin".into();
        authors[1].author.id = "42".into();
        authors[1].author.username = "ella".into();
        app.set_composer_text("@e");

        let _ = app.update(Msg::MoveComposerMention(-1));
        assert_eq!(app.composer_mentions.selected(2), Some(1));
        let _ = app.update(Msg::MoveComposerMention(1));
        assert_eq!(app.composer_mentions.selected(2), Some(0));
        let _ = app.update(Msg::Escape);
        assert_eq!(app.composer_mentions.selected(2), None);
        let _ = app.update(Msg::ComposerAction(text_editor::Action::Edit(
            text_editor::Edit::Insert('l'),
        )));
        assert_eq!(app.composer_mentions.selected(1), Some(0));
    }

    #[test]
    fn pin_pages_ignore_stale_results_and_keep_unique_messages() {
        let mut app = app_with_messages(1..=2);
        app.pins = Some(PinsView { request: Some(2), ..PinsView::default() });
        let page = |id, date: &str| api::PinsPage {
            items: vec![api::Pin { message: msg(id, "Pinned"), pinned_at: date.into() }],
            has_more: true,
        };
        let _ = app.update(Msg::PinsLoaded("c1".into(), 1, false, Ok(page(1, "date-1"))));
        let _ = app.update(Msg::PinsLoaded("c2".into(), 2, false, Ok(page(1, "date-1"))));
        assert!(app.pins.as_ref().unwrap().items.is_empty());
        let _ = app.update(Msg::PinsLoaded("c1".into(), 2, false, Ok(page(1, "date-1"))));
        let pins = app.pins.as_mut().unwrap();
        assert_eq!(pins.items[0].message.id, "1");
        assert_eq!(pins.before.as_deref(), Some("date-1"));
        pins.request = Some(3);
        let mut second = page(1, "date-1");
        second.items.extend(page(2, "date-2").items);
        let _ = app.update(Msg::PinsLoaded("c1".into(), 3, true, Ok(second)));
        let pins = app.pins.as_ref().unwrap();
        assert_eq!(pins.items.len(), 2);
        assert_eq!(pins.items[1].message.id, "2");
        assert_eq!(pins.before.as_deref(), Some("date-2"));
    }

    #[test]
    fn channel_drafts_keep_newlines_and_reply_state_when_switching() {
        let mut app = app_with_messages(1..=1);
        app.set_composer_text("First line\nSecond line");
        app.reply_to = Some(("42".into(), "Test".into()));
        let _ = app.update(Msg::SelectChannel(ch("c2", 0, "other", None, 0)));
        assert!(app.input.is_empty());
        app.set_composer_text("Other draft");
        let _ = app.update(Msg::SelectChannel(ch("c1", 0, "general", None, 0)));
        assert_eq!(app.input.text(), "First line\nSecond line");
        assert_eq!(app.reply_to.as_ref().map(|reply| reply.0.as_str()), Some("42"));
    }

    #[test]
    fn cancelling_an_edit_restores_the_unsent_draft() {
        let mut app = app_with_messages(1..=1);
        app.set_composer_text("Unsent text");
        let _ = app.update(Msg::EditStart("c1".into(), "1".into()));
        assert_eq!(app.input.text(), "m1");
        let _ = app.update(Msg::CancelEdit);
        assert_eq!(app.input.text(), "Unsent text");
    }

    #[test]
    fn composer_picker_appends_emoji_to_the_current_draft() {
        let mut app = app_with_messages(1..=1);
        app.set_composer_text("Hello ");
        let _ = app.update(Msg::InsertComposerEmoji("👋".into()));
        assert_eq!(app.input.text(), "Hello 👋");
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

    #[test]
    fn reaction_events_update_counts_and_mine() {
        let (mut app, _) = App::new();
        app.load_demo("guild");
        let emoji = model::Emoji::unicode("💀");
        let ev = |user: &str, add: bool| {
            Msg::Gateway(GatewayEvent::Reaction {
                channel_id: "chat".into(),
                message_id: "109".into(),
                user_id: user.into(),
                emoji: emoji.clone(),
                add,
            })
        };
        let count = |app: &App| {
            app.messages["chat"].iter().find(|m| m.id == "109").unwrap().reactions.iter()
                .find(|r| r.emoji.name.as_deref() == Some("💀")).map(|r| (r.count, r.me))
        };
        assert_eq!(count(&app), Some((2, true)));
        let _ = app.update(ev("9", true));
        assert_eq!(count(&app), Some((3, true)));
        let _ = app.update(ev("1", false)); // me removes mine
        assert_eq!(count(&app), Some((2, false)));
        let _ = app.update(ev("9", false));
        let _ = app.update(ev("8", false));
        assert_eq!(count(&app), None); // gone at zero
    }

    #[test]
    fn receiving_more_unread_dms_keeps_the_first_animation_and_read_clears_it() {
        let mut app = app_with_messages(1..=1);
        app.notifications = false;
        let mut incoming = msg(50, "hello");
        incoming.channel_id = "dm1".into();
        let _ = app.update(Msg::Gateway(GatewayEvent::MessageCreate(incoming.clone())));
        let first = app.unread_dm_pops["dm1"].1;
        incoming.id = "51".into();
        let _ = app.update(Msg::Gateway(GatewayEvent::MessageCreate(incoming)));
        assert_eq!(app.unread_dm_pops["dm1"].1, first);
        assert_eq!(app.mentions.get("dm1"), Some(&2));
        let _ = app.update(Msg::MarkRead("dm1".into()));
        assert!(!app.unread_dm_pops.contains_key("dm1"));
    }

    #[test]
    fn dm_mentions_badge_and_mark_read() {
        let (mut app, _) = App::new();
        app.load_demo("guild");
        let m: Message = serde_json::from_value(serde_json::json!({
            "id": "500", "channel_id": "dm1", "content": "hi",
            "timestamp": "2026-11-27T01:32:00+00:00",
            "author": {"id": "3", "username": "tav"}
        })).unwrap();
        app.notifications = false;
        let _ = app.update(Msg::Gateway(GatewayEvent::MessageCreate(m)));
        assert_eq!(app.mentions.get("dm1"), Some(&1));
        assert!(app.window_title().starts_with("(1)"));
        let _ = app.update(Msg::MarkRead("dm1".into()));
        assert_eq!(app.window_title(), "Discord Lite");
    }

    #[test]
    fn closing_a_dm_removes_it_and_status_is_saved_in_state() {
        let (mut app, _) = App::new();
        app.load_demo("guild");
        let n = app.dms.len();
        let _ = app.update(Msg::DmClosed("dm0".into(), Ok(())));
        assert_eq!(app.dms.len(), n - 1);
        let _ = app.update(Msg::SetStatus("dnd".into()));
        assert_eq!(app.my_status, "dnd");
    }

    #[test]
    fn remote_voice_move_discards_the_consumed_credentials_and_ignores_old_failures() {
        let mut app = app_with_messages(1..=1);
        let source = ch("voice", 2, "general", None, 0);
        let destination = ch("next", 2, "next room", None, 1);
        app.channels.insert("guild".into(), vec![source.clone(), destination]);
        app.voice = Some(VoiceSession { guild_id: Some("guild".into()), channel: source });
        app.voice_session_id = Some("session".into());
        app.voice_server = Some(("guild".into(), "old token".into(), "old.example".into()));
        let old_attempt = app.voice_attempt;
        let change = gateway::VoiceUserState {
            user_id: "1".into(), guild_id: Some("guild".into()),
            channel_id: Some("next".into()), name: "Local".into(), user: None, avatar: None,
            session_id: Some("session".into()), muted: false, deafened: false, streaming: false,
        };
        let _ = app.voice_state_changed(&change);
        assert_eq!(app.voice.as_ref().unwrap().channel.id, "next");
        assert!(app.voice_server.is_none());
        let _ = app.update(Msg::VoiceFailureSettled(old_attempt, "Old socket closed".into()));
        assert_eq!(app.voice.as_ref().unwrap().channel.label(), "next room");
        assert!(app.voice_error.is_none());
    }

    #[test]
    fn remote_voice_move_keeps_new_credentials_that_arrive_first() {
        let mut app = app_with_messages(1..=1);
        app.voice = Some(VoiceSession {
            guild_id: Some("guild".into()), channel: ch("old", 2, "old", None, 0),
        });
        app.voice_session_id = Some("session".into());
        let server = ("guild".into(), "new token".into(), "new.example".into());
        app.voice_server = Some(server.clone());
        app.voice_server_pending = true;
        let change = gateway::VoiceUserState {
            user_id: "1".into(), guild_id: Some("guild".into()),
            channel_id: Some("next".into()), name: "Local".into(), user: None, avatar: None,
            session_id: Some("session".into()), muted: false, deafened: false, streaming: false,
        };
        let _ = app.voice_state_changed(&change);
        assert_eq!(app.voice_server.as_ref(), Some(&server));
        assert!(app.voice_server_pending);
    }

    #[test]
    fn solo_voice_is_joined_before_media_keys_are_ready() {
        let mut app = app_with_messages(1..=1);
        let attempt = app.voice_attempt;
        let _ = app.update(Msg::VoiceEvent(attempt, voice::VoiceEvent::WaitingForPeer));
        assert!(app.voice_joined);
        assert!(!app.voice_ready);
        assert!(app.voice_status.is_empty());
    }

    #[test]
    fn terminated_voice_ends_the_session_and_offers_a_fresh_join() {
        let mut app = app_with_messages(1..=1);
        app.voice = Some(VoiceSession {
            guild_id: Some("guild".into()),
            channel: ch("voice", model::CH_VOICE, "Voice", None, 0),
        });
        app.voice_ready = true;
        let attempt = app.voice_attempt;
        let _ = app.update(Msg::VoiceEvent(attempt, voice::VoiceEvent::Terminated));
        assert!(app.voice.is_none());
        assert!(!app.voice_ready);
        assert_eq!(app.voice_retry.as_ref().unwrap().channel.id, "voice");
    }

    #[test]
    fn leaving_one_message_cannot_clear_hover_on_the_next() {
        let mut app = app_with_messages(1..=2);
        let _ = app.update(Msg::HoverMsg("1".into(), true));
        let _ = app.update(Msg::HoverMsg("2".into(), true));
        let _ = app.update(Msg::HoverMsg("1".into(), false));
        assert_eq!(app.hover_msg.as_deref(), Some("2"));
    }

    #[test]
    fn narrow_window_keeps_chat_wider_than_the_sidebar() {
        assert_eq!(responsive_sidebar_width(350.0, 960.0), 960.0 * 0.26);
        assert_eq!(responsive_sidebar_width(350.0, 1920.0), 350.0);
    }

    #[test]
    fn message_update_can_add_an_embed_without_replacing_chat_text() {
        let mut app = app_with_messages(1..=1);
        let update = serde_json::from_value(serde_json::json!({
            "id": "1",
            "channel_id": "c1",
            "embeds": [{"type": "rich", "title": "Rules", "description": "**Welcome**"}]
        })).unwrap();
        let _ = app.update(Msg::Gateway(GatewayEvent::MessageUpdate(update)));
        let message = &app.messages["c1"][0];
        assert_eq!(message.content, "m1");
        assert_eq!(message.embeds[0].title.as_deref(), Some("Rules"));
    }

    #[test]
    fn preview_requests_use_discord_media_and_respect_suppression() {
        let mut message = msg(1, "https://cdn.discordapp.com/attachments/1/2/rules.png?ex=signed");
        message.embeds = serde_json::from_value(serde_json::json!([
            {"image": {"url": "https://example.test/image.png", "proxy_url": "https://media.discordapp.net/image.png"}},
            {"thumbnail": {"url": "https://example.test/private.png"}}
        ])).unwrap();
        assert_eq!(message_preview_urls(&message), vec![
            "https://media.discordapp.net/image.png",
            "https://cdn.discordapp.com/attachments/1/2/rules.png?ex=signed",
        ]);
        message.flags = 1 << 2;
        assert!(message_preview_urls(&message).is_empty());
    }

    #[test]
    fn custom_reaction_image_requires_a_numeric_id() {
        let mut emoji = model::Emoji { id: Some("123".into()), name: Some("party".into()) };
        assert_eq!(reaction_image_url(&emoji).as_deref(), Some("https://cdn.discordapp.com/emojis/123.png?size=32"));
        emoji.id = Some("../other".into());
        assert!(reaction_image_url(&emoji).is_none());
    }

    #[test]
    fn emoji_url_parts() {
        assert_eq!(model::Emoji::unicode("👍").url_part(), "%F0%9F%91%8D");
        let custom = model::Emoji { id: Some("12".into()), name: Some("pog".into()) };
        assert_eq!(custom.url_part(), "pog:12");
    }

    #[test]
    fn quick_switcher_finds_dms_channels_and_servers() {
        let (mut app, _) = App::new();
        app.load_demo("guild");
        let all = app.switcher_results("");
        assert!(!all.is_empty() && all.len() <= 8);
        let hits = app.switcher_results("chat");
        assert!(hits.iter().any(|(l, _, t)| l == "# chat" && matches!(t, Target::Channel(Some(_), _))));
        assert!(app.switcher_results("zzzzzz-nothing").is_empty());
        // prefix matches come before substring matches
        let hits = app.switcher_results("c");
        let first = hits[0].0.trim_start_matches("# ").to_lowercase();
        assert!(first.starts_with('c'));
    }
}
