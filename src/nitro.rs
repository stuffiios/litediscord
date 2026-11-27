//! "Fake Nitro": lets you use custom emoji from other servers without Nitro by
//! sending the emoji's CDN image link instead of the `<:name:id>` token that
//! Discord would reject. Discord shows the link as a small inline image.
//! This does not unlock any real Nitro feature.

use crate::model::GuildEmoji;
use std::collections::HashMap;

pub fn emoji_url(e: &GuildEmoji) -> String {
    let ext = if e.animated { "gif" } else { "webp" };
    format!(
        "https://cdn.discordapp.com/emojis/{}.{ext}?size=48&name={}&quality=lossless",
        e.id, e.name
    )
}

/// Replaces `:name:` with the emoji link when `name` is a known custom emoji.
/// Real tokens like `<:name:123>` and unknown names are left untouched.
pub fn rewrite(content: &str, emojis: &HashMap<String, GuildEmoji>) -> String {
    if emojis.is_empty() || !content.contains(':') {
        return content.to_string();
    }
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find(':') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let name_len = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(after.len());
        let closes = after[name_len..].starts_with(':');
        let name = &after[..name_len];
        // `<:name:123>` / `<a:name:123>`: already a real token, keep as is.
        let inside_token = out.ends_with('<') || out.ends_with("<a");
        let found = (closes && (2..=32).contains(&name.len()) && !inside_token)
            .then(|| emojis.get(name))
            .flatten();
        match found {
            Some(e) => {
                if !out.is_empty() && !out.ends_with(char::is_whitespace) {
                    out.push(' ');
                }
                out.push_str(&emoji_url(e));
                rest = &after[name_len + 1..];
            }
            None => {
                out.push(':');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> HashMap<String, GuildEmoji> {
        let mut m = HashMap::new();
        m.insert(
            "pepe".into(),
            GuildEmoji { id: "111".into(), name: "pepe".into(), animated: false },
        );
        m.insert(
            "dance".into(),
            GuildEmoji { id: "222".into(), name: "dance".into(), animated: true },
        );
        m
    }

    #[test]
    fn rewrites_known_emoji_only() {
        let out = rewrite("hi :pepe: and :nope: 12:30:45 :dance:", &table());
        assert_eq!(
            out,
            "hi https://cdn.discordapp.com/emojis/111.webp?size=48&name=pepe&quality=lossless \
             and :nope: 12:30:45 \
             https://cdn.discordapp.com/emojis/222.gif?size=48&name=dance&quality=lossless"
        );
    }

    #[test]
    fn leaves_real_tokens_and_plain_text_alone() {
        let t = table();
        assert_eq!(rewrite("<:pepe:111> ok", &t), "<:pepe:111> ok");
        assert_eq!(rewrite("<a:dance:222>", &t), "<a:dance:222>");
        assert_eq!(rewrite("no colons here", &t), "no colons here");
        assert_eq!(rewrite("a::b: :", &t), "a::b: :");
    }
}
