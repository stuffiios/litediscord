//! Game / app detection. Uses Discord's public "detectable applications" list
//! (thousands of games with their executables and icons), plus a small built-in
//! list and your own `games.json` as a fallback.

use futures_util::{SinkExt, Stream};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::RwLock;
use std::time::Duration;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

#[derive(Debug, Clone, PartialEq)]
pub struct Detected {
    pub name: String,
    pub app_id: Option<String>,
    pub icon_url: Option<String>,
    /// Full path of the running program, used to pull its icon when Discord has none.
    pub exe_path: Option<String>,
}

#[derive(Debug, Clone)]
struct Entry {
    name: String,
    app_id: Option<String>,
    icon: Option<String>,
    /// Required path ending, for executables listed with a folder (`bin/win64/game.exe`).
    suffix: Option<String>,
    is_game: bool,
}

impl Entry {
    fn detected(&self) -> Detected {
        Detected {
            name: self.name.clone(),
            app_id: self.app_id.clone(),
            icon_url: match (&self.app_id, &self.icon) {
                (Some(id), Some(hash)) => Some(format!(
                    "https://cdn.discordapp.com/app-icons/{id}/{hash}.png?size=64"
                )),
                _ => None,
            },
            exe_path: None,
        }
    }
}

type Table = HashMap<String, Vec<Entry>>;

static DETECTABLE: RwLock<Option<Table>> = RwLock::new(None);

/// Executable names too generic to identify a game on their own.
const GENERIC: &[&str] = &[
    "game.exe", "launcher.exe", "client.exe", "main.exe", "app.exe", "start.exe", "setup.exe",
    "update.exe", "updater.exe", "install.exe", "bootstrapper.exe", "crashhandler.exe",
    "unitycrashhandler64.exe", "unitycrashhandler32.exe", "cmd.exe", "java.exe", "javaw.exe",
    "python.exe", "pythonw.exe", "node.exe", "steam.exe", "chrome.exe", "explorer.exe",
    "server.exe", "editor.exe", "bin.exe", "run.exe", "play.exe", "win64.exe", "win32.exe",
];

/// (process name lowercase, display name, is_game)
const BUILTIN: &[(&str, &str, bool)] = &[
    ("code.exe", "Visual Studio Code", false),
    ("devenv.exe", "Visual Studio", false),
    ("idea64.exe", "IntelliJ IDEA", false),
    ("pycharm64.exe", "PyCharm", false),
    ("rustrover64.exe", "RustRover", false),
    ("notion.exe", "Notion", false),
    ("figma.exe", "Figma", false),
    ("telegram.exe", "Telegram", false),
    ("whatsapp.exe", "WhatsApp", false),
    ("obsidian.exe", "Obsidian", false),
    ("postman.exe", "Postman", false),
    ("premiere pro.exe", "Adobe Premiere Pro", false),
    ("afterfx.exe", "Adobe After Effects", false),
    ("resolve.exe", "DaVinci Resolve", false),
    ("unity.exe", "Unity", false),
    ("godot.exe", "Godot Engine", false),
    ("aseprite.exe", "Aseprite", false),
    ("fl64.exe", "FL Studio", false),
    ("ableton live 12 suite.exe", "Ableton Live", false),
    ("winword.exe", "Microsoft Word", false),
    ("excel.exe", "Microsoft Excel", false),
    ("powerpnt.exe", "Microsoft PowerPoint", false),
    ("musicbee.exe", "MusicBee", false),
    ("foobar2000.exe", "foobar2000", false),
    ("vlc.exe", "VLC media player", false),
    ("obs64.exe", "OBS Studio", false),
    ("blender.exe", "Blender", false),
    ("photoshop.exe", "Adobe Photoshop", false),
    ("valorant-win64-shipping.exe", "VALORANT", true),
    ("cs2.exe", "Counter-Strike 2", true),
    ("league of legends.exe", "League of Legends", true),
    ("fortniteclient-win64-shipping.exe", "Fortnite", true),
    ("gta5.exe", "Grand Theft Auto V", true),
    ("robloxplayerbeta.exe", "Roblox", true),
    ("dota2.exe", "Dota 2", true),
    ("overwatch.exe", "Overwatch 2", true),
    ("r5apex.exe", "Apex Legends", true),
    ("rocketleague.exe", "Rocket League", true),
    ("eldenring.exe", "ELDEN RING", true),
    ("cyberpunk2077.exe", "Cyberpunk 2077", true),
    ("minecraft.exe", "Minecraft", true),
    ("terraria.exe", "Terraria", true),
    ("stardew valley.exe", "Stardew Valley", true),
];

fn entry(name: &str, is_game: bool) -> Entry {
    Entry {
        name: name.to_string(),
        app_id: None,
        icon: None,
        suffix: None,
        is_game,
    }
}

/// Built-in entries plus anything in `games.json` (a flat
/// `{"process.exe": "Display Name"}` object) next to the exe or in the config folder.
fn local_table() -> Table {
    let mut map = Table::new();
    for (exe, name, game) in BUILTIN {
        map.entry(exe.to_string()).or_default().push(entry(name, *game));
    }
    let mut paths = vec![crate::config::dir().join("games.json")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            paths.push(parent.join("games.json"));
        }
    }
    for p in paths {
        if let Ok(text) = std::fs::read_to_string(p) {
            if let Ok(custom) = serde_json::from_str::<HashMap<String, String>>(&text) {
                for (exe, name) in custom {
                    map.entry(exe.to_lowercase())
                        .or_default()
                        .insert(0, entry(&name, true));
                }
            }
        }
    }
    map
}

#[derive(Deserialize)]
struct RawExe {
    name: String,
    #[serde(default)]
    os: String,
    #[serde(default)]
    is_launcher: bool,
}

#[derive(Deserialize)]
struct RawApp {
    id: String,
    name: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    executables: Vec<RawExe>,
}

fn parse_detectable(bytes: &[u8]) -> Option<Table> {
    let apps: Vec<RawApp> = serde_json::from_slice(bytes).ok()?;
    let mut table = Table::new();
    for app in apps {
        for exe in app.executables {
            if exe.os != "win32" || exe.is_launcher {
                continue;
            }
            let raw = exe.name.trim_start_matches('>').replace('\\', "/").to_lowercase();
            let (base, suffix) = match raw.rsplit_once('/') {
                Some((_, base)) => (base.to_string(), Some(raw.clone())),
                None => (raw.clone(), None),
            };
            if base.is_empty() || GENERIC.contains(&base.as_str()) {
                continue;
            }
            table.entry(base).or_default().push(Entry {
                name: app.name.clone(),
                app_id: Some(app.id.clone()),
                icon: app.icon.clone(),
                suffix,
                is_game: true,
            });
        }
    }
    Some(table)
}

/// Installs Discord's detectable list; returns how many executable names it knows.
pub fn install_detectable(bytes: &[u8]) -> usize {
    match parse_detectable(bytes) {
        Some(table) => {
            let n = table.len();
            if let Ok(mut guard) = DETECTABLE.write() {
                *guard = Some(table);
            }
            n
        }
        None => 0,
    }
}

const DETECTABLE_URL: &str = "https://discord.com/api/v9/applications/detectable";

/// Reads the cached list (refreshed weekly) or downloads it.
pub async fn load_detectable() -> Option<Vec<u8>> {
    let path = crate::config::dir().join("detectable.json");
    let fresh = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < Duration::from_secs(7 * 24 * 3600));
    if fresh {
        if let Ok(bytes) = std::fs::read(&path) {
            return Some(bytes);
        }
    }
    match crate::api::fetch_bytes(DETECTABLE_URL).await {
        Some(bytes) => {
            let _ = std::fs::create_dir_all(crate::config::dir());
            let _ = std::fs::write(&path, &bytes);
            Some(bytes)
        }
        None => std::fs::read(&path).ok(),
    }
}

fn pick<'a>(entries: &'a [Entry], path: &str) -> Option<&'a Entry> {
    entries.iter().rev()
        .filter(|entry| entry.suffix.as_ref().is_none_or(|suffix| {
            path == suffix || path.strip_suffix(suffix).is_some_and(|parent| parent.ends_with('/'))
        }))
        .max_by_key(|entry| entry.suffix.as_ref().map_or(0, String::len))
}

fn detected_match(local: Option<&Entry>, catalog: Option<&Entry>) -> Option<(Detected, bool)> {
    let entry = local.or(catalog)?;
    if [local, catalog].into_iter().flatten().any(|entry| entry.name.eq_ignore_ascii_case("Spotify")) {
        return None;
    }
    let mut detected = entry.detected();
    if let Some(catalog) = catalog {
        let artwork = catalog.detected();
        detected.app_id = artwork.app_id;
        detected.icon_url = artwork.icon_url;
    }
    Some((detected, entry.is_game))
}

/// Finds a running game (preferred) or known app.
fn scan(local: &Table) -> Option<Detected> {
    let Ok(mut sys) = System::new() else {
        return None;
    };
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );

    let guard = DETECTABLE.read().ok();
    let detect = guard.as_ref().and_then(|g| g.as_ref());

    let mut selected: Option<((bool, bool, u64), Detected)> = None;
    for process in sys.processes().values() {
        let name = process.name().to_string_lossy().to_lowercase();
        if matches!(name.as_str(), "spotify.exe" | "spotify") {
            continue;
        }
        let path = process
            .exe()
            .map(|e| e.to_string_lossy().replace('\\', "/").to_lowercase())
            .unwrap_or_default();
        let local_entry = local.get(&name).and_then(|entries| pick(entries, &path));
        let catalog_entry = detect.and_then(|table| table.get(&name)).and_then(|entries| pick(entries, &path));
        if let Some((mut activity, is_game)) = detected_match(local_entry, catalog_entry) {
            activity.exe_path = process.exe().map(|exe| exe.to_string_lossy().into_owned());
            let rank = (is_game, activity.exe_path.is_some(), process.start_time());
            if selected.as_ref().is_none_or(|(best, current)| {
                rank > *best || (rank == *best && activity.name < current.name)
            }) {
                selected = Some((rank, activity));
            }
        }
    }
    selected.map(|(_, activity)| activity)
}

/// Emits the currently detected game/app every 15 seconds.
pub fn watch() -> impl Stream<Item = Option<Detected>> {
    iced::stream::channel(8, async |mut out| {
        let local = local_table();
        loop {
            let t = local.clone();
            let found = tokio::task::spawn_blocking(move || scan(&t))
                .await
                .unwrap_or(None);
            if out.send(found).await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(15)).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
      {"id":"100","name":"Void Stranger","icon":"abc123","executables":[
        {"name":"void stranger.exe","os":"win32","is_launcher":false},
        {"name":"void stranger","os":"linux","is_launcher":false}]},
      {"id":"200","name":"Deep Game","icon":null,"executables":[
        {"name":">bin/win64/deep.exe","os":"win32","is_launcher":false},
        {"name":"game.exe","os":"win32","is_launcher":false},
        {"name":"deeplauncher.exe","os":"win32","is_launcher":true}]}
    ]"#;

    #[test]
    fn parses_windows_executables_only() {
        let t = parse_detectable(SAMPLE.as_bytes()).unwrap();
        assert!(t.contains_key("void stranger.exe"));
        assert!(t.contains_key("deep.exe"));
        assert!(!t.contains_key("game.exe"), "generic names are skipped");
        assert!(!t.contains_key("deeplauncher.exe"), "launchers are skipped");
        assert!(!t.contains_key("void stranger"), "linux entries are skipped");
    }

    #[test]
    fn path_suffix_and_icon_url() {
        let t = parse_detectable(SAMPLE.as_bytes()).unwrap();
        let deep = &t["deep.exe"];
        assert!(pick(deep, "c:/games/deep/bin/win64/deep.exe").is_some());
        assert!(pick(deep, "c:/other/deep.exe").is_none());
        let d = t["void stranger.exe"][0].detected();
        assert_eq!(d.app_id.as_deref(), Some("100"));
        assert_eq!(
            d.icon_url.as_deref(),
            Some("https://cdn.discordapp.com/app-icons/100/abc123.png?size=64")
        );
        assert!(t["deep.exe"][0].detected().icon_url.is_none());
    }

    #[test]
    fn local_name_can_use_catalog_artwork() {
        let table = parse_detectable(SAMPLE.as_bytes()).unwrap();
        let local = entry("Custom display name", false);
        let (matched, is_game) = detected_match(Some(&local), Some(&table["void stranger.exe"][0])).unwrap();
        assert_eq!(matched.name, "Custom display name");
        assert_eq!(matched.app_id.as_deref(), Some("100"));
        assert!(matched.icon_url.is_some());
        assert!(!is_game);
        assert!(pick(&table["deep.exe"], "c:/testbin/win64/deep.exe").is_none());
    }

    #[test]
    fn spotify_is_not_reported_from_the_catalog_or_local_overrides() {
        let spotify = entry("Spotify", false);
        let override_name = entry("Custom name", false);
        assert!(detected_match(None, Some(&spotify)).is_none());
        assert!(detected_match(Some(&override_name), Some(&spotify)).is_none());
        assert!(detected_match(Some(&spotify), None).is_none());
    }

    #[test]
    fn scan_does_not_panic_on_real_process_list() {
        let _ = scan(&local_table());
    }
}
