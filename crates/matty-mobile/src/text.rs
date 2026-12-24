//! Message Markdown into the blocks and spans the app draws.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use matty_markdown::{Block, Inline};
use matty_notify::MentionKeys;

use crate::api::rows::{EmojiChoice, RichBlock, Span};

/// The desktop app's own list. `E` lines are emoji: group, character, names,
/// words. `T` lines are their skin tones.
const EMOJI: &str = include_str!("../../matty-app/src/emoji.tsv");

/// Every standard emoji, in the order Mattermost shows them.
pub fn emoji_choices() -> impl Iterator<Item = EmojiChoice> {
    EMOJI.lines().filter_map(|line| {
        let ["E", _, character, names, ref words @ ..] = line.split('\t').collect::<Vec<_>>()[..]
        else {
            return None;
        };
        Some(EmojiChoice {
            name: names.split(' ').next()?.to_owned(),
            emoji: character.to_owned(),
            words: format!("{names} {}", words.join(" ")),
        })
    })
}

/// The character for a standard emoji's Mattermost name.
pub fn emoji(name: &str) -> Option<&'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            let mut table = HashMap::new();
            for line in EMOJI.lines() {
                let (character, names) = match line.split('\t').collect::<Vec<_>>()[..] {
                    ["E", _, character, names, ..] | ["T", character, names] => (character, names),
                    _ => continue,
                };
                for name in names.split(' ') {
                    table.entry(name).or_insert(character);
                }
            }
            table
        })
        .get(name)
        .copied()
}

/// Parses `message`, marking what mentions the user by `keys`. `groups` are the
/// names of all groups in lowercase, and `is_custom` knows the server's own
/// emoji.
pub fn blocks(
    message: &str,
    keys: &MentionKeys,
    groups: &HashSet<String>,
    is_custom: &dyn Fn(&str) -> bool,
) -> Vec<RichBlock> {
    let is_emoji = |name: &str| emoji(name).is_some() || is_custom(name);
    let marks: Vec<String> = keys.marks().cloned().collect();
    let document = if marks.is_empty() {
        matty_markdown::parse_with(message, &is_emoji)
    } else {
        // Mentions become links first, so a word inside one is left alone.
        let source = matty_markdown::link_entities_in_source(message, &is_emoji);
        let source = matty_markdown::mark_words_in_source(&source, &marks);
        matty_markdown::parse_with(&source, &is_emoji)
    };
    let mut blocks = Vec::new();
    Reader { keys, groups }.push_blocks(&document.blocks, 0, &mut blocks);
    blocks
}

/// `blocks` as one run of text, for a line that shows a whole message.
pub fn one_line(blocks: Vec<RichBlock>) -> Vec<Span> {
    let mut line: Vec<Span> = Vec::new();
    for block in blocks {
        let spans = match block {
            RichBlock::Paragraph { spans }
            | RichBlock::Heading { spans, .. }
            | RichBlock::ListItem { spans, .. } => spans,
            RichBlock::Quote { blocks } => one_line(blocks),
            RichBlock::Code { code, .. } => vec![Span {
                text: code,
                code: true,
                ..Span::default()
            }],
            RichBlock::Table { rows } => vec![Span {
                text: rows.concat().join(" "),
                ..Span::default()
            }],
            RichBlock::Rule => continue,
        };
        if !line.is_empty() && !spans.is_empty() {
            line.push(Span {
                text: " ".into(),
                ..Span::default()
            });
        }
        line.extend(spans.into_iter().map(|span| Span {
            text: span.text.replace('\n', " "),
            url: None,
            ..span
        }));
    }
    line
}

struct Reader<'a> {
    keys: &'a MentionKeys,
    groups: &'a HashSet<String>,
}

impl Reader<'_> {
    fn push_blocks(&self, from: &[Block], depth: i32, out: &mut Vec<RichBlock>) {
        for block in from {
            match block {
                Block::Paragraph(inlines) => out.push(RichBlock::Paragraph {
                    spans: self.spans(inlines),
                }),
                Block::Heading { level, content } => out.push(RichBlock::Heading {
                    level: i32::from(*level),
                    spans: self.spans(content),
                }),
                Block::CodeBlock { language, code } => out.push(RichBlock::Code {
                    language: language.clone().unwrap_or_default(),
                    code: code.trim_end().to_owned(),
                }),
                Block::BlockQuote(inner) => {
                    let mut blocks = Vec::new();
                    self.push_blocks(inner, 0, &mut blocks);
                    out.push(RichBlock::Quote { blocks });
                }
                Block::List { start, items } => {
                    for (ix, item) in items.iter().enumerate() {
                        let marker = match (item.checked, start) {
                            (Some(true), _) => "☑".to_owned(),
                            (Some(false), _) => "☐".to_owned(),
                            (None, Some(start)) => format!("{}.", start + ix as u64),
                            (None, None) => "•".to_owned(),
                        };
                        let mut rest = item.blocks.as_slice();
                        let mut spans = Vec::new();
                        if let Some((Block::Paragraph(inlines), tail)) = rest.split_first() {
                            spans = self.spans(inlines);
                            rest = tail;
                        }
                        out.push(RichBlock::ListItem {
                            depth,
                            marker,
                            spans,
                        });
                        self.push_blocks(rest, depth + 1, out);
                    }
                }
                Block::Table { header, rows, .. } => {
                    let text = |cells: &Vec<Vec<Inline>>| {
                        cells
                            .iter()
                            .map(|c| {
                                self.spans(c)
                                    .into_iter()
                                    .map(|s| s.text)
                                    .collect::<String>()
                            })
                            .collect::<Vec<_>>()
                    };
                    let mut all = vec![text(header)];
                    all.extend(rows.iter().map(text));
                    out.push(RichBlock::Table { rows: all });
                }
                Block::ThematicBreak => out.push(RichBlock::Rule),
            }
        }
    }

    fn spans(&self, inlines: &[Inline]) -> Vec<Span> {
        let mut out = Vec::new();
        self.walk(inlines, &Span::default(), &mut out);
        out
    }

    fn walk(&self, inlines: &[Inline], style: &Span, out: &mut Vec<Span>) {
        for inline in inlines {
            let mut s = style.clone();
            match inline {
                Inline::Text(text) => s.text = text.clone(),
                Inline::Code(text) | Inline::Math(text) => {
                    s.text = text.clone();
                    s.code = true;
                }
                Inline::Emphasis(inner) => {
                    s.italic = true;
                    self.walk(inner, &s, out);
                    continue;
                }
                Inline::Strong(inner) => {
                    s.bold = true;
                    self.walk(inner, &s, out);
                    continue;
                }
                Inline::Strikethrough(inner) => {
                    s.strike = true;
                    self.walk(inner, &s, out);
                    continue;
                }
                Inline::Link { url, children, .. } => {
                    if let Some(name) = url.strip_prefix("matty://emoji/") {
                        show_emoji(name, &mut s);
                    } else if url == "mark:" {
                        s.mentions_me = true;
                        self.walk(children, &s, out);
                        continue;
                    } else if let Some(entity) = url.strip_prefix("matty://") {
                        s.mention = true;
                        let (kind, name) = entity.split_once('/').unwrap_or((entity, ""));
                        s.mentions_me = match kind {
                            "special" => self.keys.channel_wide,
                            "user" => std::iter::once(&self.keys.username)
                                .chain(&self.keys.groups)
                                .any(|mine| mine.eq_ignore_ascii_case(name)),
                            _ => false,
                        };
                        let opens = match kind {
                            "user" => !self.groups.contains(&name.to_lowercase()),
                            "channel" | "hashtag" => true,
                            _ => false,
                        };
                        s.url = opens.then(|| url.clone());
                        self.walk(children, &s, out);
                        continue;
                    } else {
                        s.url = openable(url);
                        self.walk(children, &s, out);
                        continue;
                    }
                }
                Inline::Image { url, .. } if url.starts_with("emoji:") => {
                    show_emoji(&url["emoji:".len()..], &mut s);
                }
                Inline::Image { url, alt, .. } => {
                    s.text = if alt.is_empty() {
                        url.clone()
                    } else {
                        alt.clone()
                    };
                    s.url = openable(url);
                }
                Inline::SoftBreak | Inline::HardBreak => s.text = "\n".into(),
            }
            out.push(s);
        }
    }
}

/// Makes `span` show the emoji called `name`.
fn show_emoji(name: &str, span: &mut Span) {
    match emoji(name) {
        Some(character) => span.text = character.to_owned(),
        None => {
            span.text = format!(":{name}:");
            span.custom_emoji = Some(name.to_owned());
        }
    }
}

/// `url` when a tap may open it: a web page or an email. Anyone can write a
/// link, and other schemes can act inside other apps on the phone.
fn openable(url: &str) -> Option<String> {
    let (scheme, _) = url.split_once(':')?;
    ["http", "https", "mailto"]
        .iter()
        .any(|safe| scheme.eq_ignore_ascii_case(safe))
        .then(|| url.to_owned())
}
