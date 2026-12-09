//! Discord-flavoured markdown: bold, italic, underline, strikethrough, inline
//! code, code blocks, block quotes, links and mentions.

pub const MENTION_START: char = '\u{E000}';
pub const MENTION_END: char = '\u{E001}';

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: Style,
    pub code: bool,
    pub link: bool,
    /// Where a masked link points (`[text](url)`); plain links use their own text.
    pub url: Option<String>,
    pub mention: bool,
    pub custom_emoji: Option<CustomEmoji>,
    pub spoiler: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CustomEmoji {
    pub name: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Text(Vec<Span>),
    Quote(Vec<Span>),
    Code(String),
    /// `#`, `##`, `###` headers (level 1-3).
    Heading(u8, Vec<Span>),
    /// `-# small text`
    Subtext(Vec<Span>),
    /// `- item` / `* item`, with the nesting level.
    Bullet(usize, Vec<Span>),
    /// An empty line: Discord keeps the gap.
    Blank,
    /// An underscore-only spacer intentionally occupies a blank line.
    Spacer,
}

pub fn parse(src: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut in_code = false;
    let mut quote_rest = false;
    let mut code = String::new();

    let spans_of = |text: &str| {
        let mut spans = Vec::new();
        inline(text, Style::default(), &mut spans);
        spans
    };

    for line in src.lines() {
        if in_code {
            if line.trim_end().ends_with("```") {
                let before = line.trim_end().trim_end_matches("```");
                if !before.is_empty() {
                    if !code.is_empty() {
                        code.push('\n');
                    }
                    code.push_str(before);
                }
                blocks.push(Block::Code(std::mem::take(&mut code)));
                in_code = false;
            } else {
                if !code.is_empty() {
                    code.push('\n');
                }
                code.push_str(line);
            }
            continue;
        }
        let t = line.trim_start();
        if let Some(after) = t.strip_prefix("```") {
            // ```code``` on one line
            if let Some(end) = after.find("```") {
                blocks.push(Block::Code(after[..end].trim().to_string()));
                continue;
            }
            // the rest of the opening line is the language tag, which we don't use
            in_code = true;
            continue;
        }
        if quote_rest {
            blocks.push(Block::Quote(spans_of(line)));
            continue;
        }
        if let Some(q) = line.strip_prefix(">>> ") {
            quote_rest = true;
            blocks.push(Block::Quote(spans_of(q)));
            continue;
        }
        if let Some(q) = line.strip_prefix("> ") {
            blocks.push(Block::Quote(spans_of(q)));
            continue;
        }
        if is_underscore_spacer(line) {
            blocks.push(Block::Spacer);
            continue;
        }
        if line.trim().is_empty() {
            blocks.push(Block::Blank);
            continue;
        }
        if let Some(h) = line.strip_prefix("### ") {
            blocks.push(Block::Heading(3, spans_of(h)));
        } else if let Some(h) = line.strip_prefix("## ") {
            blocks.push(Block::Heading(2, spans_of(h)));
        } else if let Some(h) = line.strip_prefix("# ") {
            blocks.push(Block::Heading(1, spans_of(h)));
        } else if let Some(h) = line.strip_prefix("-# ") {
            blocks.push(Block::Subtext(spans_of(h)));
        } else if let Some(item) = bullet(line) {
            blocks.push(Block::Bullet(item.0, spans_of(item.1)));
        } else {
            blocks.push(Block::Text(spans_of(line)));
        }
    }
    if in_code && !code.is_empty() {
        blocks.push(Block::Code(code));
    }
    // Blank lines at the very start or end add nothing.
    while matches!(blocks.last(), Some(Block::Blank)) {
        blocks.pop();
    }
    let lead = blocks.iter().take_while(|b| matches!(b, Block::Blank)).count();
    blocks.drain(..lead);
    blocks
}

fn is_underscore_spacer(line: &str) -> bool {
    let line = line.trim_end();
    let line = line.strip_suffix('\\').unwrap_or(line);
    let mut parts = line.split_whitespace();
    let is_marker = |part: &str| matches!(part, "_" | r"\_");
    parts.next().is_some_and(is_marker)
        && parts.next().is_some_and(is_marker)
        && parts.all(is_marker)
}

fn custom_emoji_at(text: &str) -> Option<(usize, CustomEmoji)> {
    let body = text.strip_prefix("<:").or_else(|| text.strip_prefix("<a:"))?;
    let (token, _) = body.split_once('>')?;
    let (name, id) = token.split_once(':')?;
    if name.is_empty() || name.len() > 32 || id.is_empty() || id.len() > 20
        || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        || !id.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    Some((text.len() - body.len() + token.len() + 1, CustomEmoji {
        name: name.to_owned(),
        id: id.to_owned(),
    }))
}

pub fn standalone_custom_emojis(mut text: &str) -> Option<Vec<CustomEmoji>> {
    let mut emojis = Vec::new();
    text = text.trim();
    while !text.is_empty() {
        if emojis.len() == 3 {
            return None;
        }
        let (length, emoji) = custom_emoji_at(text)?;
        emojis.push(emoji);
        text = text[length..].trim_start();
    }
    (!emojis.is_empty()).then_some(emojis)
}

pub fn custom_emojis(text: &str) -> impl Iterator<Item = CustomEmoji> + '_ {
    text.match_indices('<').filter_map(|(index, _)| custom_emoji_at(&text[index..]).map(|(_, token)| token))
}

/// `- item` / `* item` with optional leading spaces; returns (level, item text).
fn bullet(line: &str) -> Option<(usize, &str)> {
    let t = line.trim_start_matches(' ');
    let indent = line.len() - t.len();
    let rest = t.strip_prefix("- ").or_else(|| t.strip_prefix("* "))?;
    Some(((indent / 2).min(4), rest))
}

fn push(buf: &mut String, st: Style, out: &mut Vec<Span>) {
    if !buf.is_empty() {
        out.push(Span {
            text: std::mem::take(buf),
            style: st,
            code: false,
            link: false,
            url: None,
            mention: false,
            custom_emoji: None,
            spoiler: false,
        });
    }
}

fn inline(s: &str, st: Style, out: &mut Vec<Span>) {
    let mut buf = String::new();
    let mut i = 0;
    let mut prev: Option<char> = None;

    'outer: while i < s.len() {
        let rest = &s[i..];

        // Backslash escapes: \* \_ \~ \` \| \> \# \[ ...
        if let Some(after) = rest.strip_prefix('\\') {
            if let Some(c) = after.chars().next().filter(|c| c.is_ascii_punctuation()) {
                buf.push(c);
                i += 1 + c.len_utf8();
                prev = Some(c);
                continue;
            }
        }

        if let Some((length, emoji)) = custom_emoji_at(rest) {
            push(&mut buf, st, out);
            out.push(Span {
                text: format!(":{}:", emoji.name),
                style: st,
                code: false,
                link: false,
                url: None,
                mention: false,
                custom_emoji: Some(emoji),
                spoiler: false,
            });
            i += length;
            prev = Some('>');
            continue;
        }

        // Masked link: [text](https://...)
        if rest.starts_with('[') {
            if let Some(mid) = rest.find("](") {
                if let Some(close) = rest[mid + 2..].find(')') {
                    let url = &rest[mid + 2..mid + 2 + close];
                    if url.starts_with("http://") || url.starts_with("https://") {
                        push(&mut buf, st, out);
                        out.push(Span {
                            text: rest[1..mid].to_string(),
                            style: st,
                            code: false,
                            link: true,
                            url: Some(url.to_string()),
                            mention: false,
                            custom_emoji: None,
                            spoiler: false,
                        });
                        i += mid + 2 + close + 1;
                        prev = Some(')');
                        continue;
                    }
                }
            }
        }

        // <https://...> shows as a plain link without the brackets.
        if rest.starts_with("<http") {
            if let Some(end) = rest.find('>') {
                let url = &rest[1..end];
                if !url.contains(char::is_whitespace) {
                    push(&mut buf, st, out);
                    out.push(Span {
                        text: url.to_string(),
                        style: st,
                        code: false,
                        link: true,
                        url: None,
                        mention: false,
                        custom_emoji: None,
                        spoiler: false,
                    });
                    i += end + 1;
                    prev = Some('>');
                    continue;
                }
            }
        }

        if rest.starts_with(MENTION_START) {
            if let Some(end) = rest.find(MENTION_END) {
                push(&mut buf, st, out);
                out.push(Span {
                    text: rest[MENTION_START.len_utf8()..end].to_string(),
                    style: st,
                    code: false,
                    link: false,
                    url: None,
                    mention: true,
                    custom_emoji: None,
                    spoiler: false,
                });
                i += end + MENTION_END.len_utf8();
                prev = Some(MENTION_END);
                continue;
            }
        }

        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                if end > 0 {
                    push(&mut buf, st, out);
                    out.push(Span {
                        text: after[..end].to_string(),
                        style: st,
                        code: true,
                        link: false,
                        url: None,
                        mention: false,
                        custom_emoji: None,
                        spoiler: false,
                    });
                    i += end + 2;
                    prev = Some('`');
                    continue;
                }
            }
        }

        if let Some(after) = rest.strip_prefix("||") {
            if let Some(end) = after.find("||").filter(|end| *end > 0) {
                push(&mut buf, st, out);
                out.push(Span {
                    text: after[..end].to_owned(), style: st, code: false,
                    link: false, url: None, mention: false, custom_emoji: None,
                    spoiler: true,
                });
                i += end + 4;
                prev = Some('|');
                continue;
            }
        }

        type Apply = fn(&mut Style);
        let pairs: [(&str, Apply); 3] = [
            ("**", |s| s.bold = true),
            ("__", |s| s.underline = true),
            ("~~", |s| s.strike = true),
        ];
        for (delim, apply) in pairs {
            if let Some(after) = rest.strip_prefix(delim) {
                if let Some(end) = after.find(delim) {
                    if end > 0 {
                        push(&mut buf, st, out);
                        let mut inner = st;
                        apply(&mut inner);
                        inline(&after[..end], inner, out);
                        i += end + delim.len() * 2;
                        prev = delim.chars().last();
                        continue 'outer;
                    }
                }
            }
        }

        for delim in ['*', '_'] {
            if let Some(after) = rest.strip_prefix(delim) {
                // `_` inside a word (snake_case) is not italic.
                if delim == '_' && prev.is_some_and(|p| p.is_alphanumeric()) {
                    continue;
                }
                if let Some(end) = after.find(delim) {
                    if end > 0 && !after.starts_with(' ') {
                        push(&mut buf, st, out);
                        let mut inner = st;
                        inner.italic = true;
                        inline(&after[..end], inner, out);
                        i += end + 2;
                        prev = Some(delim);
                        continue 'outer;
                    }
                }
            }
        }

        if rest.starts_with("http://") || rest.starts_with("https://") {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '>')
                .unwrap_or(rest.len());
            push(&mut buf, st, out);
            out.push(Span {
                text: rest[..end].to_string(),
                style: st,
                code: false,
                link: true,
                url: None,
                mention: false,
                custom_emoji: None,
                spoiler: false,
            });
            i += end;
            prev = Some('/');
            continue;
        }

        let ch = rest.chars().next().unwrap();
        buf.push(ch);
        i += ch.len_utf8();
        prev = Some(ch);
    }
    push(&mut buf, st, out);
}

/// Replaces Discord's wire formats (`<@id>`, `<#id>`, `<:name:id>`, ...) with
/// readable text. Mentions are wrapped in private markers so the parser can
/// highlight them.
pub fn resolve_tokens(
    content: &str,
    user_name: impl Fn(&str) -> Option<String>,
    channel_name: impl Fn(&str) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let Some(end) = tail.find('>') else {
            out.push_str(tail);
            return out;
        };
        let token = &tail[1..end];
        let replacement = if let Some(id) = token.strip_prefix("@&") {
            let _ = id;
            Some(format!("{MENTION_START}@role{MENTION_END}"))
        } else if let Some(id) = token.strip_prefix("@!").or_else(|| token.strip_prefix('@')) {
            Some(format!(
                "{MENTION_START}@{}{MENTION_END}",
                user_name(id).unwrap_or_else(|| "unknown-user".into())
            ))
        } else if let Some(id) = token.strip_prefix('#') {
            Some(format!(
                "{MENTION_START}#{}{MENTION_END}",
                channel_name(id).unwrap_or_else(|| "unknown-channel".into())
            ))
        } else {
            None
        };
        match replacement {
            Some(r) => {
                out.push_str(&r);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(spans: &[Span]) -> Vec<(&str, bool, bool)> {
        spans
            .iter()
            .map(|s| (s.text.as_str(), s.style.bold, s.style.italic))
            .collect()
    }

    #[test]
    fn inline_styles() {
        let blocks = parse("hi **bold** and *it* and `code` x");
        let Block::Text(spans) = &blocks[0] else { panic!() };
        assert_eq!(
            texts(spans),
            [
                ("hi ", false, false),
                ("bold", true, false),
                (" and ", false, false),
                ("it", false, true),
                (" and ", false, false),
                ("code", false, false),
                (" x", false, false),
            ]
        );
        assert!(spans[5].code);
    }

    #[test]
    fn nested_and_stray_markers() {
        let blocks = parse("***both*** 2 * 3 = 6 snake_case_name");
        let Block::Text(spans) = &blocks[0] else { panic!() };
        assert!(spans[0].style.bold);
        let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
        assert!(joined.contains("2 * 3 = 6"));
        assert!(joined.contains("snake_case_name"));
    }

    #[test]
    fn blocks_and_links() {
        let blocks = parse("> quoted\n```\nlet x = 1;\n```\nsee https://example.com now");
        assert!(matches!(&blocks[0], Block::Quote(_)));
        assert_eq!(blocks[1], Block::Code("let x = 1;".into()));
        let Block::Text(spans) = &blocks[2] else { panic!() };
        assert!(spans.iter().any(|s| s.link && s.text == "https://example.com"));
    }

    #[test]
    fn resolves_discord_tokens() {
        let out = resolve_tokens(
            "hey <@123> in <#9> <:pepe:555> <a:wave:1>",
            |id| (id == "123").then(|| "Alice".to_string()),
            |id| (id == "9").then(|| "general".to_string()),
        );
        assert_eq!(
            out,
            format!(
                "hey {MENTION_START}@Alice{MENTION_END} in {MENTION_START}#general{MENTION_END} <:pepe:555> <a:wave:1>"
            )
        );
        let blocks = parse(&out);
        let Block::Text(spans) = &blocks[0] else { panic!() };
        assert!(spans.iter().any(|s| s.mention && s.text == "@Alice"));
    }

    #[test]
    fn headers_subtext_and_blank_lines() {
        let b = parse("# Big Header\n\n## Smaller Header\n\n### Even Smaller\n-# tiny");
        assert!(matches!(&b[0], Block::Heading(1, _)));
        assert_eq!(b[1], Block::Blank);
        assert!(matches!(&b[2], Block::Heading(2, _)));
        assert!(matches!(&b[4], Block::Heading(3, _)));
        assert!(matches!(&b[5], Block::Subtext(_)));
        // a "#" without a space is just text
        assert!(matches!(&parse("#hashtag")[0], Block::Text(_)));
        // leading/trailing blank lines are dropped
        assert_eq!(parse("\n\nhi\n\n").len(), 1);
    }

    #[test]
    fn lists_and_nesting() {
        let b = parse("- one\n  - nested\n* star\n*italic* not a list");
        assert!(matches!(&b[0], Block::Bullet(0, _)));
        assert!(matches!(&b[1], Block::Bullet(1, _)));
        assert!(matches!(&b[2], Block::Bullet(0, _)));
        assert!(matches!(&b[3], Block::Text(_)));
    }

    #[test]
    fn masked_links_escapes_and_angle_links() {
        let b = parse("see [the docs](https://example.com/x) and \\*not italic\\* and <https://a.b>");
        let Block::Text(spans) = &b[0] else { panic!() };
        let masked = spans.iter().find(|s| s.link && s.text == "the docs").unwrap();
        assert_eq!(masked.url.as_deref(), Some("https://example.com/x"));
        let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
        assert!(joined.contains("*not italic*"));
        assert!(spans.iter().any(|s| s.link && s.text == "https://a.b" && s.url.is_none()));
        // not a link: no http target
        let b = parse("[x](nothing)");
        let Block::Text(spans) = &b[0] else { panic!() };
        assert!(!spans.iter().any(|s| s.link));
    }

    #[test]
    fn custom_emoji_stays_structured_and_spacers_are_invisible() {
        let parsed = parse("**<:hello:123>**\n_ _\n\\_ \\_\n`<a:test:9>`\n_an actual italic line_");
        let Block::Text(emoji) = &parsed[0] else { panic!() };
        assert_eq!(emoji[0].custom_emoji.as_ref().unwrap().id, "123");
        assert!(emoji[0].style.bold);
        assert_eq!(parsed[1], Block::Spacer);
        assert_eq!(parsed[2], Block::Spacer);
        let Block::Text(code) = &parsed[3] else { panic!() };
        assert!(code[0].custom_emoji.is_none());
        assert!(code[0].code);
        assert_eq!(custom_emojis("<:broken:x> <a:valid:456>").count(), 1);
        assert_eq!(standalone_custom_emojis("<:one:1><a:two:2>").unwrap().len(), 2);
        assert!(standalone_custom_emojis("<:one:1> text").is_none());
    }

    #[test]
    fn spoilers_are_separate_from_code() {
        let parsed = parse("start ||hidden|| and `||literal||`");
        let Block::Text(spans) = &parsed[0] else { panic!() };
        assert_eq!(spans.iter().find(|span| span.spoiler).unwrap().text, "hidden");
        assert!(spans.iter().any(|span| span.code && !span.spoiler));
    }

    #[test]
    fn multiline_quote_and_code_forms() {
        let b = parse(">>> line one\nline two\nline three");
        assert_eq!(b.len(), 3);
        assert!(b.iter().all(|x| matches!(x, Block::Quote(_))));
        assert_eq!(parse("```rust\nlet a = 1;\n```")[0], Block::Code("let a = 1;".into()));
        assert_eq!(parse("```inline code```")[0], Block::Code("inline code".into()));
        assert_eq!(parse("```\nclosing on text```")[0], Block::Code("closing on text".into()));
    }
}
