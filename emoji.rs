//! Apple-style emoji: finds emoji in text and loads their images on demand.
//! Images come from the public iamcal/emoji-data set, are cached in
//! `%APPDATA%\discord-lite\emoji`, and are only fetched when the AppleEmoji plugin is on.

#[derive(Debug, Clone, PartialEq)]
pub enum Seg {
    Text(String),
    Emoji(String),
}

const ZWJ: char = '\u{200D}';
const VS16: char = '\u{FE0F}';
const KEYCAP: char = '\u{20E3}';

/// Emoji that show as pictures without a variation selector.
fn default_emoji(c: u32) -> bool {
    matches!(c,
        0x1F000..=0x1FAFF
        | 0x231A..=0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD..=0x25FE
        | 0x2614..=0x2615 | 0x2648..=0x2653 | 0x267F | 0x2693 | 0x26A1 | 0x26AA..=0x26AB
        | 0x26BD..=0x26BE | 0x26C4..=0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2..=0x26F3
        | 0x26F5 | 0x26FA | 0x26FD | 0x2705 | 0x270A..=0x270B | 0x2728 | 0x274C | 0x274E
        | 0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797 | 0x27B0 | 0x27BF | 0x2B1B..=0x2B1C
        | 0x2B50 | 0x2B55)
}

/// Symbols that are plain text unless followed by U+FE0F (©, ™, ❤, ☺ ...).
fn needs_selector(c: u32) -> bool {
    matches!(c,
        0xA9 | 0xAE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x21AA | 0x2328 | 0x23CF
        | 0x23ED..=0x23EF | 0x23F1..=0x23F2 | 0x23F8..=0x23FA | 0x24C2 | 0x25AA..=0x25AB
        | 0x25B6 | 0x25C0 | 0x25FB..=0x25FC | 0x2600..=0x27BF | 0x2934..=0x2935
        | 0x2B05..=0x2B07 | 0x3030 | 0x303D | 0x3297 | 0x3299)
}

fn is_modifier(c: char) -> bool {
    ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)
}

fn is_regional(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

/// End index (exclusive) of the emoji starting at `i`, if there is one.
fn scan(ch: &[char], i: usize) -> Option<usize> {
    let c = ch[i];
    let u = c as u32;
    // Keycaps: 1️⃣ #️⃣ *️⃣
    if matches!(c, '0'..='9' | '#' | '*') {
        let mut j = i + 1;
        if ch.get(j) == Some(&VS16) {
            j += 1;
        }
        return (ch.get(j) == Some(&KEYCAP)).then_some(j + 1);
    }
    // Flags: two regional indicators.
    if is_regional(c) {
        return ch.get(i + 1).filter(|n| is_regional(**n)).map(|_| i + 2);
    }
    let base = |j: usize| {
        let u = ch[j] as u32;
        default_emoji(u) || (needs_selector(u) && ch.get(j + 1) == Some(&VS16))
    };
    if !(default_emoji(u) || (needs_selector(u) && ch.get(i + 1) == Some(&VS16))) {
        return None;
    }
    let mut j = i + 1;
    loop {
        while j < ch.len() && (ch[j] == VS16 || is_modifier(ch[j]) || ('\u{E0020}'..='\u{E007F}').contains(&ch[j])) {
            j += 1;
        }
        // ZWJ sequences: 👨‍💻, 🏳️‍🌈, 🧑‍🤝‍🧑
        if ch.get(j) == Some(&ZWJ) && j + 1 < ch.len() {
            let n = ch[j + 1] as u32;
            if default_emoji(n) || needs_selector(n) || base(j + 1) {
                j += 2;
                continue;
            }
        }
        break;
    }
    Some(j)
}

pub fn split(s: &str) -> Vec<Seg> {
    let ch: Vec<char> = s.chars().collect();
    let mut out: Vec<Seg> = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    while i < ch.len() {
        match scan(&ch, i) {
            Some(end) => {
                if !text.is_empty() {
                    out.push(Seg::Text(std::mem::take(&mut text)));
                }
                out.push(Seg::Emoji(ch[i..end].iter().collect()));
                i = end;
            }
            None => {
                text.push(ch[i]);
                i += 1;
            }
        }
    }
    if !text.is_empty() {
        out.push(Seg::Text(text));
    }
    out
}

pub fn has_emoji(s: &str) -> bool {
    split(s).iter().any(|g| matches!(g, Seg::Emoji(_)))
}

fn stem(cps: &[char]) -> String {
    cps.iter()
        .map(|c| format!("{:x}", *c as u32))
        .collect::<Vec<_>>()
        .join("-")
}

/// File names to try for an emoji (the set is inconsistent about U+FE0F).
pub fn candidates(e: &str) -> Vec<String> {
    let all: Vec<char> = e.chars().collect();
    let bare: Vec<char> = all.iter().copied().filter(|c| *c != VS16).collect();
    let mut with_first = bare.clone();
    with_first.insert(1.min(with_first.len()), VS16);
    let mut with_last = bare.clone();
    with_last.push(VS16);
    let mut out: Vec<String> = Vec::new();
    for v in [all, bare, with_first, with_last] {
        let s = stem(&v);
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

fn cache_dir() -> std::path::PathBuf {
    crate::config::dir().join("emoji")
}

/// PNG bytes for an emoji: from the disk cache, else downloaded and cached.
pub async fn load(e: String) -> Option<Vec<u8>> {
    let dir = cache_dir();
    let names = candidates(&e);
    for n in &names {
        if let Ok(b) = tokio::fs::read(dir.join(format!("{n}.png"))).await {
            return Some(b);
        }
    }
    for n in &names {
        let url = format!(
            "https://raw.githubusercontent.com/iamcal/emoji-data/master/img-apple-64/{n}.png"
        );
        if let Some(b) = crate::api::fetch_bytes(&url).await {
            let _ = tokio::fs::create_dir_all(&dir).await;
            let _ = tokio::fs::write(dir.join(format!("{n}.png")), &b).await;
            return Some(b);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emojis(s: &str) -> Vec<String> {
        split(s)
            .into_iter()
            .filter_map(|g| if let Seg::Emoji(e) = g { Some(e) } else { None })
            .collect()
    }

    #[test]
    fn finds_plain_emoji_and_keeps_text() {
        assert_eq!(emojis("hi 👍 there 😂!"), vec!["👍", "😂"]);
        assert_eq!(split("a👍b"), vec![
            Seg::Text("a".into()),
            Seg::Emoji("👍".into()),
            Seg::Text("b".into())
        ]);
    }

    #[test]
    fn text_symbols_need_selector() {
        assert!(emojis("© ™ ↔ ♥ 1 # *").is_empty());
        assert_eq!(emojis("❤️ ©️"), vec!["❤️", "©️"]);
    }

    #[test]
    fn sequences_stay_together() {
        assert_eq!(emojis("👍🏽"), vec!["👍🏽"]); // skin tone
        assert_eq!(emojis("👨‍💻"), vec!["👨‍💻"]); // zwj
        assert_eq!(emojis("🇪🇬🇺🇸"), vec!["🇪🇬", "🇺🇸"]); // flags
        assert_eq!(emojis("1️⃣"), vec!["1️⃣"]); // keycap
        assert_eq!(emojis("🏳️‍🌈"), vec!["🏳️‍🌈"]);
        assert!(emojis("🇪").is_empty()); // lone regional indicator
    }

    #[test]
    fn file_name_candidates() {
        assert_eq!(candidates("👍"), vec!["1f44d", "1f44d-fe0f"]);
        assert_eq!(candidates("❤️"), vec!["2764-fe0f", "2764"]);
        assert!(candidates("😶‍🌫").contains(&"1f636-200d-1f32b-fe0f".to_string()));
    }
}
