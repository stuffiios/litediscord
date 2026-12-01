use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default = "yes")]
    pub report_games: bool,
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Ids of enabled plugins. Everything is off by default.
    #[serde(default)]
    pub plugins: Vec<String>,
    #[serde(default)]
    pub plugin_settings: std::collections::HashMap<String, String>,
    #[serde(default = "one")]
    pub ui_scale: f32,
    #[serde(default = "one")]
    pub text_scale: f32,
    #[serde(default = "sidebar_w")]
    pub sidebar_w: f32,
    #[serde(default = "right_w")]
    pub right_w: f32,
    #[serde(default = "online")]
    pub status: String,
    #[serde(default = "yes")]
    pub notifications: bool,
    #[serde(default)]
    pub reduce_motion: bool,
    #[serde(default)]
    pub voice: crate::audio::Settings,
}

fn online() -> String {
    "online".into()
}

fn one() -> f32 {
    1.0
}

fn sidebar_w() -> f32 {
    240.0
}

fn right_w() -> f32 {
    300.0
}

impl Default for Config {
    fn default() -> Self {
        Config {
            token: None,
            report_games: true,
            theme: default_theme(),
            plugins: Vec::new(),
            plugin_settings: Default::default(),
            ui_scale: 1.0,
            text_scale: 1.0,
            sidebar_w: 240.0,
            right_w: 300.0,
            status: online(),
            notifications: true,
            reduce_motion: false,
            voice: crate::audio::Settings::default(),
        }
    }
}

fn yes() -> bool {
    true
}

fn default_theme() -> String {
    "Lite".into()
}

pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("discord-lite")
}

pub fn themes_dir() -> PathBuf {
    dir().join("themes")
}

fn path() -> PathBuf {
    dir().join("config.json")
}

pub fn load() -> Config {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(cfg: &Config) {
    let _ = std::fs::create_dir_all(dir());
    if let Ok(text) = serde_json::to_string_pretty(cfg) {
        let _ = std::fs::write(path(), text);
    }
}

/// Opens a URL or folder with the system's default handler.
pub fn open_external(target: &str) {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(target).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(target).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(target).spawn();
}
