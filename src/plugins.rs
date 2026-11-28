//! Plugin registry. Every plugin is off by default and is switched on or off
//! in Settings > Plugins. A disabled plugin costs nothing: the app just skips it.

pub struct PluginInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    /// Placeholder for a plugin that has a text setting.
    pub setting: Option<&'static str>,
}

pub const PLUGINS: &[PluginInfo] = &[
    PluginInfo {
        id: "message_logger",
        name: "MessageLogger",
        desc: "Keeps deleted messages visible, tinted red.",
        setting: None,
    },
    PluginInfo {
        id: "platform_indicators",
        name: "PlatformIndicators",
        desc: "Shows Desktop / Mobile / Web next to people's names.",
        setting: None,
    },
    PluginInfo {
        id: "fake_nitro",
        name: "FakeNitro",
        desc: "Use other servers' emoji as :name: (sent as image links).",
        setting: None,
    },
    PluginInfo {
        id: "force_owner_crown",
        name: "ForceOwnerCrown",
        desc: "Marks the server owner with a gold Owner badge next to their name.",
        setting: None,
    },
    PluginInfo {
        id: "apple_emoji",
        name: "AppleEmoji",
        desc: "Shows iPhone-style emoji pictures in messages, reactions and pickers. Downloads the images when first seen and caches them.",
        setting: None,
    },
    PluginInfo {
        id: "clock24",
        name: "24HourClock",
        desc: "Shows message times in 24-hour format.",
        setting: None,
    },
    PluginInfo {
        id: "show_me_your_name",
        name: "ShowMeYourName",
        desc: "Shows the real username next to display names.",
        setting: None,
    },
    PluginInfo {
        id: "clear_urls",
        name: "ClearURLs",
        desc: "Removes tracking parameters (utm_*, fbclid, ...) from links you send.",
        setting: None,
    },
    PluginInfo {
        id: "text_replace",
        name: "TextReplace",
        desc: "Find and replace in messages you send. One rule per line: find=>replace",
        setting: Some("brb=>be right back"),
    },
    PluginInfo {
        id: "custom_rpc",
        name: "CustomRPC",
        desc: "Shows your own \"Playing ...\" text instead of detected games. Press Enter to apply.",
        setting: Some("Playing text, e.g. Rust"),
    },
];

const TRACKING_KEYS: &[&str] = &[
    "fbclid", "gclid", "dclid", "msclkid", "igshid", "mc_cid", "mc_eid", "ref_src", "si", "_ga",
    "yclid", "twclid", "ttclid", "wbraid", "gbraid",
];

fn is_tracking(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    k.starts_with("utm_") || TRACKING_KEYS.contains(&k.as_str())
}

/// Strips tracking query parameters from every link in `text`.
pub fn clear_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut first = true;
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end_matches(char::is_whitespace);
        let tail = &piece[word.len()..];
        if !first {
            // split_inclusive keeps the whitespace on the previous piece
        }
        first = false;
        if word.starts_with("http://") || word.starts_with("https://") {
            out.push_str(&clear_one(word));
        } else {
            out.push_str(word);
        }
        out.push_str(tail);
    }
    out
}

fn clear_one(url: &str) -> String {
    let (before_frag, frag) = match url.split_once('#') {
        Some((a, b)) => (a, Some(b)),
        None => (url, None),
    };
    let Some((base, query)) = before_frag.split_once('?') else {
        return url.to_string();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|kv| !kv.is_empty() && !is_tracking(kv.split('=').next().unwrap_or("")))
        .collect();
    let mut out = base.to_string();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

/// Applies `find=>replace` rules (one per line). Empty `find` lines are ignored.
pub fn text_replace(text: &str, rules: &str) -> String {
    let mut out = text.to_string();
    for line in rules.lines() {
        if let Some((find, replace)) = line.split_once("=>") {
            let find = find.trim();
            if !find.is_empty() {
                out = out.replace(find, replace.trim());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_tracking_but_keeps_real_params() {
        assert_eq!(
            clear_urls("see https://a.com/p?id=3&utm_source=x&fbclid=abc#top ok"),
            "see https://a.com/p?id=3#top ok"
        );
        assert_eq!(clear_urls("https://a.com/?utm_medium=z"), "https://a.com/");
        assert_eq!(clear_urls("no links, a?b=1"), "no links, a?b=1");
        assert_eq!(
            clear_urls("https://youtu.be/x?si=abc&t=30"),
            "https://youtu.be/x?t=30"
        );
    }

    #[test]
    fn replaces_with_rules() {
        let rules = "brb=>be right back\n=>ignored\nnope\n teh => the ";
        assert_eq!(text_replace("brb, teh cat", rules), "be right back, the cat");
    }

    #[test]
    fn registry_ids_are_unique() {
        let mut ids: Vec<_> = PLUGINS.iter().map(|p| p.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), PLUGINS.len());
    }
}
