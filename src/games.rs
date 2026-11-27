use futures_util::{SinkExt, Stream};
use std::collections::HashMap;
use std::time::Duration;
use sysinfo::{ProcessesToUpdate, System};

/// (process name lowercase, display name, is_game)
const BUILTIN: &[(&str, &str, bool)] = &[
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
    ("witcher3.exe", "The Witcher 3", true),
    ("destiny2.exe", "Destiny 2", true),
    ("tslgame.exe", "PUBG: BATTLEGROUNDS", true),
    ("rainbowsix.exe", "Rainbow Six Siege", true),
    ("eurotrucks2.exe", "Euro Truck Simulator 2", true),
    ("terraria.exe", "Terraria", true),
    ("stardew valley.exe", "Stardew Valley", true),
    ("hollow_knight.exe", "Hollow Knight", true),
    ("genshinimpact.exe", "Genshin Impact", true),
    ("wow.exe", "World of Warcraft", true),
    ("hearthstone.exe", "Hearthstone", true),
    ("factorio.exe", "Factorio", true),
    ("rustclient.exe", "Rust", true),
    ("helldivers2.exe", "HELLDIVERS 2", true),
    ("bg3.exe", "Baldur's Gate 3", true),
    ("fifa23.exe", "EA SPORTS FIFA 23", true),
    ("code.exe", "Visual Studio Code", false),
    ("spotify.exe", "Spotify", false),
    ("vlc.exe", "VLC media player", false),
    ("obs64.exe", "OBS Studio", false),
    ("blender.exe", "Blender", false),
    ("photoshop.exe", "Adobe Photoshop", false),
];

/// Builds the lookup table: built-in entries plus anything in `games.json`
/// (a flat `{"process.exe": "Display Name"}` object) next to the executable
/// or in the config folder. Custom entries are treated as games.
fn table() -> HashMap<String, (String, bool)> {
    let mut map: HashMap<String, (String, bool)> = BUILTIN
        .iter()
        .map(|(exe, name, game)| (exe.to_string(), (name.to_string(), *game)))
        .collect();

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
                    map.insert(exe.to_lowercase(), (name, true));
                }
            }
        }
    }
    map
}

/// Returns the display name of a running game, or failing that, a known app.
fn scan(table: &HashMap<String, (String, bool)>) -> Option<String> {
    let Ok(mut sys) = System::new() else {
        return None;
    };
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let mut app: Option<String> = None;
    for process in sys.processes().values() {
        let name = process.name().to_string_lossy().to_lowercase();
        if let Some((display, is_game)) = table.get(&name) {
            if *is_game {
                return Some(display.clone());
            }
            app.get_or_insert_with(|| display.clone());
        }
    }
    app
}

/// Emits the currently detected game/app every 15 seconds.
pub fn watch() -> impl Stream<Item = Option<String>> {
    iced::stream::channel(8, async |mut out| {
        let table = table();
        loop {
            let t = table.clone();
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

    #[test]
    fn prefers_games_over_apps() {
        let t = table();
        // The scan itself depends on what is running, so test the table logic.
        assert_eq!(t.get("valorant-win64-shipping.exe").map(|e| e.1), Some(true));
        assert_eq!(t.get("spotify.exe").map(|e| e.1), Some(false));
        // scan() must not panic on a real process list.
        let _ = scan(&t);
    }
}
