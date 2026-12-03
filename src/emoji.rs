//! Detects Unicode emoji sequences and loads an app-local color emoji font.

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

/// Up to three Unicode emoji, with no surrounding text other than whitespace.
pub fn standalone(text: &str) -> Option<Vec<String>> {
    let mut glyphs = Vec::new();
    for segment in split(text) {
        match segment {
            Seg::Emoji(emoji) if glyphs.len() < 3 => glyphs.push(emoji),
            Seg::Text(text) if text.trim().is_empty() => {}
            _ => return None,
        }
    }
    (!glyphs.is_empty()).then_some(glyphs)
}

pub fn has_emoji(s: &str) -> bool {
    split(s).iter().any(|g| matches!(g, Seg::Emoji(_)))
}

// ---- emoji font -------------------------------------------------------------------

fn be16(d: &[u8], o: usize) -> Option<usize> {
    Some(u16::from_be_bytes(d.get(o..o + 2)?.try_into().ok()?) as usize)
}

fn be32(d: &[u8], o: usize) -> Option<usize> {
    Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize)
}

/// Family name from a TrueType/OpenType font (or the first font of a .ttc).
pub fn family_name(d: &[u8]) -> Option<String> {
    let base = if d.get(0..4)? == b"ttcf" { be32(d, 12)? } else { 0 };
    let tables = be16(d, base + 4)?;
    for i in 0..tables {
        let rec = base + 12 + i * 16;
        if d.get(rec..rec + 4)? == b"name" {
            return name_from_table(d, be32(d, rec + 8)?);
        }
    }
    None
}

fn name_from_table(d: &[u8], off: usize) -> Option<String> {
    let count = be16(d, off + 2)?;
    let strings = off + be16(d, off + 4)?;
    let mut best: Option<(u8, String)> = None;
    for i in 0..count {
        let r = off + 6 + i * 12;
        let (platform, name_id, len, o) = (be16(d, r)?, be16(d, r + 6)?, be16(d, r + 8)?, be16(d, r + 10)?);
        if name_id != 1 {
            continue;
        }
        let Some(raw) = d.get(strings + o..strings + o + len) else { continue };
        let (rank, text) = match platform {
            0 | 3 => {
                let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
                (2, String::from_utf16_lossy(&units))
            }
            1 => (1, raw.iter().map(|b| *b as char).collect()),
            _ => continue,
        };
        if !text.is_empty() && best.as_ref().is_none_or(|(r0, _)| rank > *r0) {
            best = Some((rank, text));
        }
    }
    best.map(|(_, t)| t)
}

const MAX_FONT_BYTES: u64 = 192 * 1024 * 1024;
const FONT_FILE: &str = "AppleColorEmoji-Linux.ttf";
// This build has a distinct family name and uses CBDT/CBLC, which iced's renderer reads.
const FONT_URL: &str = "https://github.com/samuelngs/apple-emoji-ttf/releases/download/macos-26-20260722-484daf4e/AppleColorEmoji-Linux.ttf";

fn validate_font(bytes: &[u8]) -> Result<String, String> {
    let family = family_name(bytes).ok_or("The file has no readable font family.")?;
    if family.eq_ignore_ascii_case("Segoe UI Emoji") {
        return Err("This file shares the Windows emoji family name. Use the standalone Apple Color Emoji font.".into());
    }
    let base = if bytes.starts_with(b"ttcf") {
        be32(bytes, 12).ok_or("Invalid font collection.")?
    } else {
        0
    };
    let table_count = be16(bytes, base + 4).ok_or("Invalid font table directory.")?;
    let mut has_cmap = false;
    let mut has_color = false;
    for index in 0..table_count {
        let record = base + 12 + index * 16;
        let tag = bytes.get(record..record + 4).ok_or("Truncated font table directory.")?;
        let offset = be32(bytes, record + 8).ok_or("Invalid font table offset.")?;
        let length = be32(bytes, record + 12).ok_or("Invalid font table length.")?;
        if length == 0 || offset.checked_add(length).is_none_or(|end| end > bytes.len()) {
            continue;
        }
        has_cmap |= tag == b"cmap";
        has_color |= tag == b"CBDT" || tag == b"sbix" || tag == b"COLR";
    }
    if !has_cmap || !has_color {
        return Err("The file has no readable color emoji tables.".into());
    }
    Ok(family)
}

async fn read_font(path: &std::path::Path) -> Result<(String, Vec<u8>), String> {
    use tokio::io::AsyncReadExt;
    let file = tokio::fs::File::open(path).await.map_err(|err| err.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_FONT_BYTES + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|err| err.to_string())?;
    if bytes.len() as u64 > MAX_FONT_BYTES {
        return Err("Font file exceeds the 192 MiB limit.".into());
    }
    Ok((validate_font(&bytes)?, bytes))
}

/// Try the downloaded font first, then user-provided files in a stable order.
pub async fn find_font() -> Result<(String, Vec<u8>), String> {
    let dir = crate::config::dir();
    let missing = "No emoji font found. Download it or put a color emoji font in the app folder.";
    let mut entries = tokio::fs::read_dir(&dir).await.map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound { missing.into() } else { err.to_string() }
    })?;
    let mut candidates = Vec::new();
    while let Some(entry) = entries.next_entry().await.map_err(|err| err.to_string())? {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if name.contains("emoji") && [".ttf", ".ttc", ".otf"].iter().any(|ext| name.ends_with(*ext)) {
            candidates.push(entry.path());
        }
    }
    let preferred = dir.join(FONT_FILE);
    candidates.sort_by(|a, b| (a != &preferred, a).cmp(&(b != &preferred, b)));
    let mut first_error = None;
    for path in candidates {
        match read_font(&path).await {
            Ok(font) => return Ok(font),
            Err(err) => {
                first_error.get_or_insert_with(|| {
                    format!("{}: {err}", path.file_name().unwrap_or_default().to_string_lossy())
                });
            }
        }
    }
    Err(first_error.unwrap_or_else(|| missing.into()))
}

/// Download to a temporary file. Only cache complete, validated fonts.
pub async fn download_font() -> Result<(String, Vec<u8>), String> {
    let dir = crate::config::dir();
    tokio::fs::create_dir_all(&dir).await.map_err(|err| err.to_string())?;
    let part = dir.join("AppleEmoji.download.part");
    let result = download_to(&part, &dir.join(FONT_FILE)).await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
    }
    result
}

async fn download_to(
    part: &std::path::Path,
    destination: &std::path::Path,
) -> Result<(String, Vec<u8>), String> {
    use tokio::io::AsyncWriteExt;
    let mut response = reqwest::Client::new()
        .get(FONT_URL)
        .timeout(std::time::Duration::from_secs(600))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|err| format!("Could not download the emoji font: {err}"))?;
    let mut file = tokio::fs::File::create(part).await.map_err(|err| err.to_string())?;
    let mut size = 0;
    while let Some(chunk) = response.chunk().await.map_err(|err| err.to_string())? {
        size += chunk.len() as u64;
        if size > MAX_FONT_BYTES {
            return Err("Downloaded font exceeds the 192 MiB limit.".into());
        }
        file.write_all(&chunk).await.map_err(|err| err.to_string())?;
    }
    file.flush().await.map_err(|err| err.to_string())?;
    drop(file);
    let font = read_font(part).await?;
    tokio::fs::rename(part, destination).await.map_err(|err| err.to_string())?;
    Ok(font)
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
    fn standalone_emoji_accepts_clusters_and_rejects_mixed_content() {
        assert_eq!(standalone(" 👍🏽 ☠️ "), Some(vec!["👍🏽".into(), "☠️".into()]));
        assert_eq!(standalone("🇪🇬").unwrap().len(), 1);
        assert!(standalone("hello ☠️").is_none());
        assert!(standalone("😂😂😂😂").is_none());
        assert!(standalone("`☠️`").is_none());
        assert!(standalone(" ").is_none());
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

    /// Builds a minimal font file holding only a name table.
    fn fake_font(family: &str, ttc: bool) -> Vec<u8> {
        let units: Vec<u8> = family.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        let mut name = vec![0, 0, 0, 1, 0, 18, 0, 3, 0, 1, 0, 0, 0, 1, 0, units.len() as u8, 0, 0];
        name.extend(&units);
        let header = if ttc { 16 } else { 0 };
        let name_off = header + 12 + 16;
        let mut out = Vec::new();
        if ttc {
            out.extend(b"ttcf\0\x01\0\0\0\0\0\x01");
            out.extend(&16u32.to_be_bytes());
        }
        out.extend(&[0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        out.extend(b"name");
        out.extend(&[0, 0, 0, 0]);
        out.extend(&(name_off as u32).to_be_bytes());
        out.extend(&(name.len() as u32).to_be_bytes());
        out.extend(name);
        out
    }

    #[test]
    fn reads_family_name_from_font_files() {
        assert_eq!(family_name(&fake_font("Apple Color Emoji", false)).as_deref(), Some("Apple Color Emoji"));
        assert_eq!(family_name(&fake_font("Apple Color Emoji", true)).as_deref(), Some("Apple Color Emoji"));
        assert_eq!(family_name(b"not a font"), None);
    }

    #[test]
    fn rejects_name_collisions_and_fonts_without_color_tables() {
        let duplicate = validate_font(&fake_font("Segoe UI Emoji", false)).unwrap_err();
        assert!(duplicate.contains("family name"));
        let incomplete = validate_font(&fake_font("Apple Color Emoji", true)).unwrap_err();
        assert!(incomplete.contains("color emoji tables"));
    }

    #[test]
    fn reads_a_real_font_if_present() {
        if let Ok(b) = std::fs::read("/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf") {
            assert_eq!(family_name(&b).as_deref(), Some("Noto Color Emoji"));
        }
    }
}
