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
    pub mention: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Text(Vec<Span>),
    Quote(Vec<Span>),
    Code(String),
}

pub fn parse(src: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut in_code = false;
    let mut code = String::new();

    for line in src.lines() {
        if line.trim_start().starts_with("```") {
            if in_code {
                blocks.push(Block::Code(std::mem::take(&mut code)));
                in_code = false;
            } else {
                in_code = true;
            }
            continue;
        }
        if in_code {
            if !code.is_empty() {
                code.push('\n');
            }
            code.push_str(line);
            continue;
        }
        let mut spans = Vec::new();
        if let Some(q) = line.strip_prefix("> ") {
            inline(q, Style::default(), &mut spans);
            blocks.push(Block::Quote(spans));
        } else {
            inline(line, Style::default(), &mut spans);
            blocks.push(Block::Text(spans));
        }
    }
    if in_code && !code.is_empty() {
        blocks.push(Block::Code(code));
    }
    blocks
}

fn push(buf: &mut String, st: Style, out: &mut Vec<Span>) {
    if !buf.is_empty() {
        out.push(Span {
            text: std::mem::take(buf),
            style: st,
            code: false,
            link: false,
            mention: false,
        });
    }
}

fn inline(s: &str, st: Style, out: &mut Vec<Span>) {
    let mut buf = String::new();
    let mut i = 0;
    let mut prev: Option<char> = None;

    'outer: while i < s.len() {
        let rest = &s[i..];

        if rest.starts_with(MENTION_START) {
            if let Some(end) = rest.find(MENTION_END) {
                push(&mut buf, st, out);
                out.push(Span {
                    text: rest[MENTION_START.len_utf8()..end].to_string(),
                    style: st,
                    code: false,
                    link: false,
                    mention: true,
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
                        mention: false,
                    });
                    i += end + 2;
                    prev = Some('`');
                    continue;
                }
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
                mention: false,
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
        } else if let Some(emoji) = token
            .strip_prefix("a:")
            .or_else(|| token.strip_prefix(':'))
        {
            emoji.split(':').next().map(|n| format!(":{n}:"))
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
                "hey {MENTION_START}@Alice{MENTION_END} in {MENTION_START}#general{MENTION_END} :pepe: :wave:"
            )
        );
        let blocks = parse(&out);
        let Block::Text(spans) = &blocks[0] else { panic!() };
        assert!(spans.iter().any(|s| s.mention && s.text == "@Alice"));
    }
}
