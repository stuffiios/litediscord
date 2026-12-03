//! Color themes: built-in presets, JSON themes, and a best-effort importer for
//! BetterDiscord / Vencord `.css` themes (it reads their CSS color variables).

use iced::Color;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub bg_tertiary: Color,
    pub bg_secondary: Color,
    pub bg_secondary_alt: Color,
    pub bg_primary: Color,
    pub input_bg: Color,
    pub bg_modifier_hover: Color,
    pub bg_modifier_selected: Color,
    pub text_normal: Color,
    pub text_muted: Color,
    pub text_header: Color,
    pub brand_blurple: Color,
    pub text_link: Color,
    pub status_online: Color,
    pub status_dnd: Color,
    pub status_idle: Color,
    pub status_offline: Color,
    pub bg_floating: Color,
    pub bg_modifier_active: Color,
    pub border_subtle: Color,
}

#[derive(Debug, Clone)]
pub struct NamedTheme {
    pub name: String,
    pub palette: Palette,
}

const fn c(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb8(r, g, b)
}

impl Palette {
    pub fn status_color(&self, status: &str) -> Color {
        match status {
            "online" => self.status_online,
            "idle" => self.status_idle,
            "dnd" => self.status_dnd,
            _ => self.status_offline,
        }
    }

    pub const LITE: Palette = Palette {
        bg_tertiary: c(16, 24, 27),
        bg_secondary: c(24, 36, 40),
        bg_secondary_alt: c(29, 44, 48),
        bg_primary: c(19, 30, 34),
        input_bg: c(32, 48, 52),
        bg_modifier_hover: c(36, 54, 58),
        bg_modifier_selected: c(46, 66, 71),
        text_normal: c(224, 235, 234),
        text_muted: c(163, 185, 186),
        text_header: c(243, 250, 249),
        brand_blurple: c(22, 110, 102),
        text_link: c(114, 221, 202),
        status_online: c(111, 215, 167),
        status_dnd: c(197, 66, 79),
        status_idle: c(240, 178, 50),
        status_offline: c(128, 132, 142),
        bg_floating: c(16, 24, 27),
        bg_modifier_active: c(56, 77, 82),
        border_subtle: c(36, 54, 58),
    };

    pub const DARK: Palette = Palette {
        bg_tertiary: c(30, 31, 34),
        bg_secondary: c(43, 45, 49),
        bg_secondary_alt: c(35, 36, 40),
        bg_primary: c(49, 51, 56),
        input_bg: c(56, 58, 64),
        bg_modifier_hover: c(53, 55, 60),
        bg_modifier_selected: c(64, 66, 73),
        text_normal: c(219, 222, 225),
        text_muted: c(148, 155, 164),
        text_header: c(255, 255, 255),
        brand_blurple: c(88, 101, 242),
        text_link: c(0, 168, 252),
        status_online: c(35, 165, 90),
        status_dnd: c(237, 66, 69),
        status_idle: c(240, 178, 50),
        status_offline: c(128, 132, 142),
        bg_floating: c(20, 22, 27),
        bg_modifier_active: c(72, 74, 80),
        border_subtle: c(32, 34, 38),
    };

    /// Colors sampled from Discord's current dark theme.
    pub const DISCORD: Palette = Palette {
        bg_tertiary: c(18, 18, 20),
        bg_secondary: c(18, 18, 20),
        bg_secondary_alt: c(32, 32, 36),
        bg_primary: c(26, 26, 30),
        input_bg: c(34, 35, 39),
        bg_modifier_hover: c(35, 35, 40),
        bg_modifier_selected: c(44, 44, 48),
        text_normal: c(220, 221, 224),
        text_muted: c(139, 140, 148),
        text_header: c(242, 243, 245),
        brand_blurple: c(88, 101, 242),
        text_link: c(0, 168, 252),
        status_online: c(35, 165, 90),
        status_dnd: c(242, 63, 67),
        status_idle: c(240, 178, 50),
        status_offline: c(128, 132, 142),
        bg_floating: c(17, 18, 20),
        bg_modifier_active: c(51, 51, 57),
        border_subtle: c(35, 36, 41),
    };

    /// Light mode colors taken from the user's reference stylesheet.
    pub const DISCORD_LIGHT: Palette = Palette {
        bg_tertiary: c(228, 229, 233),
        bg_secondary: c(242, 243, 245),
        bg_secondary_alt: c(236, 237, 239),
        bg_primary: c(255, 255, 255),
        input_bg: c(228, 229, 233),
        bg_modifier_hover: c(216, 217, 221),
        bg_modifier_selected: c(216, 217, 221),
        text_normal: c(46, 51, 56),
        text_muted: c(91, 94, 101),
        text_header: c(6, 6, 6),
        brand_blurple: c(88, 101, 242),
        text_link: c(0, 108, 231),
        status_online: c(34, 165, 89),
        status_dnd: c(217, 54, 59),
        status_idle: c(240, 178, 50),
        status_offline: c(128, 132, 142),
        bg_floating: c(255, 255, 255),
        bg_modifier_active: c(207, 210, 216),
        border_subtle: c(209, 212, 218),
    };

    pub const ASH: Palette = Palette {
        bg_tertiary: c(35, 38, 41),
        bg_secondary: c(46, 49, 54),
        bg_secondary_alt: c(40, 43, 48),
        bg_primary: c(54, 57, 63),
        input_bg: c(64, 68, 75),
        bg_modifier_hover: c(60, 63, 69),
        bg_modifier_selected: c(70, 74, 81),
        bg_floating: c(30, 33, 37),
        bg_modifier_active: c(78, 82, 90),
        border_subtle: c(39, 42, 47),
        ..Palette::DARK
    };

    pub const ONYX: Palette = Palette {
        bg_tertiary: c(0, 0, 0),
        bg_secondary: c(10, 10, 10),
        bg_secondary_alt: c(5, 5, 5),
        bg_primary: c(0, 0, 0),
        input_bg: c(24, 24, 24),
        bg_modifier_hover: c(22, 22, 22),
        bg_modifier_selected: c(34, 34, 34),
        bg_floating: c(12, 12, 12),
        bg_modifier_active: c(43, 43, 43),
        border_subtle: c(28, 28, 28),
        ..Palette::DARK
    };

    pub const LIGHT: Palette = Palette {
        bg_tertiary: c(227, 229, 232),
        bg_secondary: c(242, 243, 245),
        bg_secondary_alt: c(235, 237, 239),
        bg_primary: c(255, 255, 255),
        input_bg: c(235, 237, 239),
        bg_modifier_hover: c(237, 239, 241),
        bg_modifier_selected: c(227, 229, 232),
        text_normal: c(46, 51, 56),
        text_muted: c(94, 103, 114),
        text_header: c(6, 6, 7),
        brand_blurple: c(88, 101, 242),
        text_link: c(0, 103, 224),
        status_online: c(36, 128, 70),
        status_dnd: c(218, 55, 60),
        status_idle: c(240, 178, 50),
        status_offline: c(128, 132, 142),
        bg_floating: c(255, 255, 255),
        bg_modifier_active: c(216, 220, 226),
        border_subtle: c(212, 216, 223),
    };
}

pub fn presets() -> Vec<NamedTheme> {
    let mk = |name: &str, palette: Palette| NamedTheme {
        name: name.into(),
        palette,
    };
    vec![
        mk("Lite", Palette::LITE),
        mk("Discord", Palette::DISCORD),
        mk("Dark", Palette::DARK),
        mk("Ash", Palette::ASH),
        mk("Onyx", Palette::ONYX),
        mk("Light", Palette::LIGHT),
        mk("Discord Light", Palette::DISCORD_LIGHT),
        mk(
            "Nord",
            Palette {
                bg_tertiary: c(36, 41, 51),
                bg_secondary: c(46, 52, 64),
                bg_secondary_alt: c(41, 46, 57),
                bg_primary: c(59, 66, 82),
                input_bg: c(67, 76, 94),
                bg_modifier_hover: c(67, 76, 94),
                bg_modifier_selected: c(76, 86, 106),
                text_normal: c(216, 222, 233),
                text_muted: c(144, 155, 177),
                brand_blurple: c(136, 192, 208),
                text_link: c(129, 161, 193),
                status_online: c(163, 190, 140),
                status_dnd: c(191, 97, 106),
                bg_floating: c(36, 41, 51),
                border_subtle: c(67, 76, 94),
                bg_modifier_active: c(76, 86, 106),
                ..Palette::DARK
            },
        ),
        mk(
            "Catppuccin Mocha",
            Palette {
                bg_tertiary: c(17, 17, 27),
                bg_secondary: c(24, 24, 37),
                bg_secondary_alt: c(17, 17, 27),
                bg_primary: c(30, 30, 46),
                input_bg: c(49, 50, 68),
                bg_modifier_hover: c(49, 50, 68),
                bg_modifier_selected: c(69, 71, 90),
                text_normal: c(205, 214, 244),
                text_muted: c(147, 153, 178),
                brand_blurple: c(203, 166, 247),
                text_link: c(137, 180, 250),
                status_online: c(166, 227, 161),
                status_dnd: c(243, 139, 168),
                bg_floating: c(17, 17, 27),
                border_subtle: c(49, 50, 68),
                bg_modifier_active: c(69, 71, 90),
                ..Palette::DARK
            },
        ),
        mk(
            "Dracula",
            Palette {
                bg_tertiary: c(33, 34, 44),
                bg_secondary: c(40, 42, 54),
                bg_secondary_alt: c(33, 34, 44),
                bg_primary: c(40, 42, 54),
                input_bg: c(68, 71, 90),
                bg_modifier_hover: c(68, 71, 90),
                bg_modifier_selected: c(68, 71, 90),
                text_normal: c(248, 248, 242),
                text_muted: c(139, 148, 190),
                brand_blurple: c(189, 147, 249),
                text_link: c(139, 233, 253),
                status_online: c(80, 250, 123),
                status_dnd: c(255, 85, 85),
                bg_floating: c(33, 34, 44),
                border_subtle: c(68, 71, 90),
                bg_modifier_active: c(68, 71, 90),
                ..Palette::DARK
            },
        ),
        mk(
            "Midnight Red",
            Palette {
                bg_tertiary: c(10, 5, 7),
                bg_secondary: c(20, 9, 12),
                bg_secondary_alt: c(14, 7, 9),
                bg_primary: c(26, 11, 15),
                input_bg: c(38, 17, 23),
                bg_modifier_hover: c(42, 18, 25),
                bg_modifier_selected: c(53, 23, 31),
                text_normal: c(232, 220, 223),
                text_muted: c(160, 138, 144),
                brand_blurple: c(224, 36, 59),
                text_link: c(255, 107, 129),
                status_dnd: c(255, 92, 92),
                bg_floating: c(10, 5, 7),
                border_subtle: c(42, 18, 25),
                bg_modifier_active: c(53, 23, 31),
                ..Palette::DARK
            },
        ),
        mk(
            "Midnight Blue",
            Palette {
                bg_tertiary: c(9, 13, 24),
                bg_secondary: c(15, 21, 37),
                bg_secondary_alt: c(11, 16, 29),
                bg_primary: c(19, 27, 47),
                input_bg: c(28, 39, 66),
                bg_modifier_hover: c(25, 35, 60),
                bg_modifier_selected: c(34, 47, 79),
                brand_blurple: c(76, 139, 245),
                bg_floating: c(9, 13, 24),
                border_subtle: c(25, 35, 60),
                bg_modifier_active: c(34, 47, 79),
                ..Palette::DARK
            },
        ),
    ]
}

// ---- parsing -------------------------------------------------------------------

/// Parses `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb(...)`, `rgba(...)` and the bare
/// `r, g, b` triples some themes use. Returns the color and its alpha.
pub fn parse_color(s: &str) -> Option<(Color, f32)> {
    let s = s.trim().trim_end_matches("!important").trim();
    if let Some(hex) = s.strip_prefix('#') {
        let h = |i: usize, len: usize| u8::from_str_radix(&hex[i..i + len], 16).ok();
        return match hex.len() {
            3 => {
                let d = |i: usize| h(i, 1).map(|v| v * 17);
                Some((c(d(0)?, d(1)?, d(2)?), 1.0))
            }
            6 => Some((c(h(0, 2)?, h(2, 2)?, h(4, 2)?), 1.0)),
            8 => Some((c(h(0, 2)?, h(2, 2)?, h(4, 2)?), h(6, 2)? as f32 / 255.0)),
            _ => None,
        };
    }
    let inner = s
        .strip_prefix("rgba(")
        .or_else(|| s.strip_prefix("rgb("))
        .and_then(|r| r.strip_suffix(')'))
        .unwrap_or(s);
    let parts: Vec<&str> = inner
        .split(|ch: char| ch == ',' || ch == ' ' || ch == '/')
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() < 3 {
        return None;
    }
    let ch = |p: &str| p.trim().parse::<f32>().ok().map(|v| v.clamp(0.0, 255.0) as u8);
    let alpha = parts
        .get(3)
        .and_then(|a| a.trim_end_matches('%').parse::<f32>().ok())
        .map(|a| if a > 1.0 { a / 100.0 } else { a })
        .unwrap_or(1.0);
    Some((c(ch(parts[0])?, ch(parts[1])?, ch(parts[2])?), alpha))
}

fn blend(top: (Color, f32), under: Color) -> Color {
    let (t, a) = top;
    Color::from_rgb(
        t.r * a + under.r * (1.0 - a),
        t.g * a + under.g * (1.0 - a),
        t.b * a + under.b * (1.0 - a),
    )
}

/// JSON theme: `{"name": "...", "chat": "#313338", ...}`. Missing keys fall
/// back to the default dark palette.
#[derive(Deserialize)]
struct JsonTheme {
    name: Option<String>,
    #[serde(flatten)]
    colors: HashMap<String, String>,
}

pub fn from_json(text: &str, fallback_name: &str) -> Option<NamedTheme> {
    let t: JsonTheme = serde_json::from_str(text).ok()?;
    let mut p = Palette::DARK;
    let get = |k: &str| t.colors.get(k).and_then(|v| parse_color(v)).map(|(c, _)| c);
    macro_rules! fields {
        ($($field:ident => $legacy:literal),+ $(,)?) => {
            $(if let Some(color) = get(stringify!($field)).or_else(|| get($legacy)) {
                p.$field = color;
            })+
        };
    }
    fields!(
        bg_tertiary => "rail",
        bg_secondary => "sidebar",
        bg_secondary_alt => "panel",
        bg_primary => "chat",
        input_bg => "input",
        bg_modifier_hover => "hover",
        bg_modifier_selected => "selected",
        text_normal => "text",
        text_muted => "muted",
        text_header => "header",
        brand_blurple => "accent",
        text_link => "link",
        status_online => "green",
        status_dnd => "red",
        bg_floating => "floating",
        bg_modifier_active => "active",
        border_subtle => "border",
        status_idle => "idle",
        status_offline => "offline",
    );
    p.bg_floating = get("bg_floating").or_else(|| get("floating")).unwrap_or(p.bg_tertiary);
    p.bg_modifier_active = get("bg_modifier_active").or_else(|| get("active")).unwrap_or(p.bg_modifier_selected);
    p.border_subtle = get("border_subtle").or_else(|| get("border")).unwrap_or(p.bg_modifier_hover);
    Some(NamedTheme {
        name: t.name.unwrap_or_else(|| fallback_name.to_string()),
        palette: p,
    })
}

/// Collects `--variable: value;` declarations from a stylesheet, skipping blocks
/// that only apply to the light theme.
fn css_variables(css: &str) -> HashMap<String, String> {
    // strip comments
    let mut clean = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        clean.push_str(&rest[..start]);
        rest = match rest[start..].find("*/") {
            Some(end) => &rest[start + end + 2..],
            None => "",
        };
    }
    clean.push_str(rest);

    let mut vars = HashMap::new();
    let mut selectors: Vec<String> = Vec::new();
    let mut current = String::new();
    for ch in clean.chars() {
        match ch {
            '{' => {
                selectors.push(std::mem::take(&mut current));
            }
            '}' => {
                selectors.pop();
                current.clear();
            }
            ';' => {
                let decl = std::mem::take(&mut current);
                let light = selectors.iter().any(|s| s.contains("theme-light"));
                if !light {
                    if let Some((k, v)) = decl.split_once(':') {
                        let k = k.trim();
                        if k.starts_with("--") {
                            vars.insert(k.to_string(), v.trim().to_string());
                        }
                    }
                }
            }
            _ => current.push(ch),
        }
    }
    vars
}

fn resolve(vars: &HashMap<String, String>, name: &str, depth: u8) -> Option<(Color, f32)> {
    let raw = vars.get(name)?;
    resolve_value(vars, raw, depth)
}

fn resolve_value(vars: &HashMap<String, String>, raw: &str, depth: u8) -> Option<(Color, f32)> {
    if depth > 6 {
        return None;
    }
    let raw = raw.trim();
    if let Some(inner) = raw.strip_prefix("var(").and_then(|r| r.strip_suffix(')')) {
        let (first, fallback) = match inner.split_once(',') {
            Some((a, b)) => (a.trim(), Some(b.trim())),
            None => (inner.trim(), None),
        };
        return resolve(vars, first, depth + 1)
            .or_else(|| fallback.and_then(|f| resolve_value(vars, f, depth + 1)));
    }
    parse_color(raw)
}

/// Best-effort import of a BetterDiscord / Vencord theme. Returns `None` when
/// the stylesheet doesn't define any of the usual Discord color variables.
pub fn from_css(css: &str, fallback_name: &str) -> Option<NamedTheme> {
    let vars = css_variables(css);
    let first = |names: &[&str]| -> Option<(Color, f32)> {
        names.iter().find_map(|n| resolve(&vars, n, 0))
    };

    let chat = first(&["--background-primary", "--bg-overlay-chat", "--background-base-lower", "--bg-base-primary"]);
    let sidebar = first(&["--background-secondary", "--bg-overlay-3", "--background-base-low", "--bg-base-secondary"]);
    let rail = first(&["--background-tertiary", "--bg-overlay-1", "--background-base-lowest", "--bg-base-tertiary"]);
    if chat.is_none() && sidebar.is_none() && rail.is_none() {
        return None;
    }

    let mut p = Palette::DARK;
    if let Some((col, _)) = chat {
        p.bg_primary = col;
    }
    if let Some((col, _)) = sidebar {
        p.bg_secondary = col;
    }
    if let Some((col, _)) = rail {
        p.bg_tertiary = col;
    }
    p.bg_secondary_alt = first(&["--background-secondary-alt", "--bg-overlay-2"])
        .map(|(c, _)| c)
        .unwrap_or_else(|| mix(p.bg_tertiary, p.bg_secondary));
    p.input_bg = first(&["--channeltextarea-background", "--input-background"])
        .map(|v| blend(v, p.bg_primary))
        .unwrap_or_else(|| lighten(p.bg_primary, 0.05));
    p.bg_modifier_hover = first(&["--background-modifier-hover"])
        .map(|v| blend(v, p.bg_secondary))
        .unwrap_or_else(|| lighten(p.bg_secondary, 0.04));
    p.bg_modifier_selected = first(&["--background-modifier-selected", "--background-modifier-active"])
        .map(|v| blend(v, p.bg_secondary))
        .unwrap_or_else(|| lighten(p.bg_secondary, 0.09));
    p.bg_modifier_active = first(&["--background-modifier-active"])
        .map(|value| blend(value, p.bg_secondary)).unwrap_or(p.bg_modifier_selected);
    p.bg_floating = first(&["--background-floating"])
        .map(|value| blend(value, p.bg_tertiary)).unwrap_or(p.bg_tertiary);
    p.border_subtle = first(&["--border-subtle", "--background-modifier-accent"])
        .map(|value| blend(value, p.bg_secondary)).unwrap_or(p.bg_modifier_hover);
    if let Some((color, _)) = first(&["--status-idle", "--status-warning", "--yellow-300"]) {
        p.status_idle = color;
    }
    if let Some((color, _)) = first(&["--status-offline", "--primary-400"]) {
        p.status_offline = color;
    }
    if let Some((col, _)) = first(&["--text-normal", "--interactive-normal"]) {
        p.text_normal = col;
    }
    if let Some((col, _)) = first(&["--text-muted", "--channels-default", "--text-secondary"]) {
        p.text_muted = col;
    }
    if let Some((col, _)) = first(&["--header-primary", "--interactive-active"]) {
        p.text_header = col;
    }
    if let Some((col, _)) = first(&["--brand-experiment", "--brand-500", "--brand-experiment-500", "--accent", "--accent-color", "--bg-brand"]) {
        p.brand_blurple = col;
    }
    if let Some((col, _)) = first(&["--text-link", "--link"]) {
        p.text_link = col;
    }
    if let Some((col, _)) = first(&["--status-positive", "--green-360", "--status-positive-background"]) {
        p.status_online = col;
    }
    if let Some((col, _)) = first(&["--status-danger", "--red-400", "--status-danger-background"]) {
        p.status_dnd = col;
    }

    Some(NamedTheme {
        name: first_name(css).unwrap_or_else(|| fallback_name.to_string()),
        palette: p,
    })
}

/// Reads `//META{"name":"X"}//` or a `@name X` banner line.
fn first_name(css: &str) -> Option<String> {
    for line in css.lines().take(40) {
        let line = line.trim().trim_start_matches(['*', '/', ' ']);
        if let Some(rest) = line.strip_prefix("@name") {
            let n = rest.trim().trim_end_matches("*/").trim();
            if !n.is_empty() {
                return Some(n.to_string());
            }
        }
        if let Some(i) = line.find("\"name\"") {
            let after = &line[i + 6..];
            if let Some(q1) = after.find('"') {
                if let Some(q2) = after[q1 + 1..].find('"') {
                    return Some(after[q1 + 1..q1 + 1 + q2].to_string());
                }
            }
        }
    }
    None
}

fn lighten(col: Color, amount: f32) -> Color {
    let l = |v: f32| (v + (1.0 - v) * amount).min(1.0);
    let dark = (col.r + col.g + col.b) / 3.0 < 0.5;
    if dark {
        Color::from_rgb(l(col.r), l(col.g), l(col.b))
    } else {
        Color::from_rgb(col.r * (1.0 - amount), col.g * (1.0 - amount), col.b * (1.0 - amount))
    }
}

fn mix(a: Color, b: Color) -> Color {
    Color::from_rgb((a.r + b.r) / 2.0, (a.g + b.g) / 2.0, (a.b + b.b) / 2.0)
}

/// Loads every `.json` / `.css` theme from the themes folder.
pub fn load_custom(dir: &std::path::Path) -> Vec<NamedTheme> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().replace(".theme", ""))
            .unwrap_or_default();
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let theme = match path.extension().and_then(|e| e.to_str()) {
            Some("json") => from_json(&text, &stem),
            Some("css") => from_css(&text, &stem),
            _ => None,
        };
        if let Some(t) = theme {
            out.push(t);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_colors() {
        assert_eq!(parse_color("#fff").unwrap().0, c(255, 255, 255));
        assert_eq!(parse_color("#1e1f22").unwrap().0, c(30, 31, 34));
        let (col, a) = parse_color("rgba(0, 0, 0, 0.5)").unwrap();
        assert_eq!(col, c(0, 0, 0));
        assert!((a - 0.5).abs() < 0.01);
        assert_eq!(parse_color("88, 101, 242").unwrap().0, c(88, 101, 242));
    }

    #[test]
    fn imports_a_betterdiscord_style_theme() {
        let css = r#"
        /**
         * @name Midnight Test
         */
        :root {
            --base: #101820;
            --background-primary: var(--base);
            --background-secondary: #0c1218;
            --background-tertiary: #080c10;
            --text-normal: #e0e6ed;
            --brand-experiment: #ff5500;
            --background-modifier-hover: rgba(255,255,255,0.1);
        }
        .theme-light {
            --background-primary: #ffffff;
        }
        "#;
        let t = from_css(css, "fallback").unwrap();
        assert_eq!(t.name, "Midnight Test");
        assert_eq!(t.palette.bg_primary, c(0x10, 0x18, 0x20)); // var() resolved, light block ignored
        assert_eq!(t.palette.bg_tertiary, c(0x08, 0x0c, 0x10));
        assert_eq!(t.palette.brand_blurple, c(0xff, 0x55, 0x00));
        assert!(t.palette.bg_modifier_hover.r > t.palette.bg_secondary.r); // translucent white blended
    }

    #[test]
    fn rejects_css_without_discord_variables() {
        assert!(from_css("body { color: red; }", "x").is_none());
    }

    #[test]
    fn semantic_json_colors_override_legacy_keys_and_related_tokens_fall_back() {
        let theme = from_json(r##"{"chat":"#000000","bg_primary":"#ffffff","rail":"#123456","selected":"#234567"}"##, "Mixed").unwrap();
        assert_eq!(theme.palette.bg_primary, c(255, 255, 255));
        assert_eq!(theme.palette.bg_floating, c(18, 52, 86));
        assert_eq!(theme.palette.bg_modifier_active, c(35, 69, 103));
    }

    #[test]
    fn json_theme_falls_back_to_dark() {
        let t = from_json(r##"{"name":"Mine","chat":"#000000"}"##, "x").unwrap();
        assert_eq!(t.name, "Mine");
        assert_eq!(t.palette.bg_primary, c(0, 0, 0));
        assert_eq!(t.palette.bg_tertiary, Palette::DARK.bg_tertiary);
    }
}
