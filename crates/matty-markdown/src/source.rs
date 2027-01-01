//! Entities as `matty://` links in the Markdown source itself, for a view
//! that parses Markdown on its own (the gpuicn rich text view, PLAN §6.8).
//!
//! [`link_entities`](crate::link_entities) rewrites the AST; this rewrites
//! the text, so `@ana` becomes `[@ana](matty://user/ana)` and everything else
//! stays byte for byte as written. The same rules decide what is an entity:
//! text inside code, links, images and bare URLs is left alone.

use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag, TagEnd};

use crate::autolink::{is_gfm, link_spans, shown};
use crate::entities::find;
use crate::parse::options;

/// The tables and code blocks of a message, each as written in the
/// source, for a view wide enough to read them (#1664). Ones inside a
/// list or quote count too.
pub fn wide_blocks(text: &str) -> Vec<String> {
    Parser::new_ext(text, options())
        .into_offset_iter()
        .filter(|(event, _)| matches!(event, Event::Start(Tag::Table(_) | Tag::CodeBlock(_))))
        .map(|(_, range)| text[range].trim_end().to_string())
        .collect()
}

/// The code blocks of a message (#1755): each one's language, the first
/// word of a fence's info string when it has one, and its contents
/// without the fences.
pub fn code_blocks(text: &str) -> Vec<(Option<String>, String)> {
    let mut blocks = Vec::new();
    let mut open: Option<(Option<String>, String)> = None;
    for event in Parser::new_ext(text, options()) {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let language = match kind {
                    pulldown_cmark::CodeBlockKind::Fenced(info) => info
                        .split_whitespace()
                        .next()
                        .map(|word| word.to_lowercase()),
                    pulldown_cmark::CodeBlockKind::Indented => None,
                };
                open = Some((language, String::new()));
            }
            Event::Text(code) => {
                if let Some((_, body)) = open.as_mut() {
                    body.push_str(&code);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(block) = open.take() {
                    blocks.push(block);
                }
            }
            _ => {}
        }
    }
    blocks
}

/// `text` with each of `edits`, which are in order, made; one that starts
/// inside the edit before it is dropped.
fn splice(text: &str, edits: Vec<(Range<usize>, String)>) -> String {
    let mut out = String::with_capacity(text.len() + edits.len() * 8);
    let mut copied = 0;
    for (range, replacement) in edits {
        if range.start < copied {
            continue;
        }
        out.push_str(&text[copied..range.start]);
        out.push_str(&replacement);
        copied = range.end;
    }
    out.push_str(&text[copied..]);
    out
}

/// Whether one of `spans`, which are in order and apart, shares a byte
/// with `range`. Found by halving: a message of a thousand links and a
/// thousand mentions asks a thousand times.
fn overlaps(spans: &[Range<usize>], range: &Range<usize>) -> bool {
    spans
        .get(spans.partition_point(|span| span.end <= range.start))
        .is_some_and(|span| span.start < range.end)
}

/// `text` with a backslash before each of the `special` characters.
fn escape(text: &str, special: &[char]) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if special.contains(&c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn has_key(text: &str, rules: &[(&str, &str)]) -> bool {
    rules.iter().any(|(prefix, _)| text.contains(prefix))
}

/// Issue keys as links (#1507): for each `(prefix, url)` rule, `PROJ-123`
/// (the prefix, then digits, as a whole word) becomes `[PROJ-123](url)`
/// with `{id}` in `url` the digits and `{key}` the whole key.
fn find_key_replacements(
    run_text: &str,
    rules: &[(&str, &str)],
    urls: &[Range<usize>],
    taken_spans: &[Range<usize>],
) -> Vec<(Range<usize>, String)> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = Vec::new();
    let mut at = 0;
    while at < run_text.len() {
        let found = rules.iter().find_map(|(prefix, url)| {
            let rest = run_text[at..].strip_prefix(prefix)?;
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            (digits > 0).then(|| (prefix.len() + digits, prefix.len(), *url))
        });
        let before_ok = !run_text[..at].chars().next_back().is_some_and(word);
        let Some((len, prefix_len, url)) = found.filter(|_| before_ok) else {
            at += run_text[at..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        let end = at + len;
        let taken = overlaps(urls, &(at..end)) || overlaps(taken_spans, &(at..end));
        if taken || run_text[end..].chars().next().is_some_and(word) {
            at = end;
            continue;
        }
        let key = &run_text[at..end];
        let id = &key[prefix_len..];
        let url = url.replace("{id}", id).replace("{key}", key);
        let replacement = format!("[{}]({url})", key.replace('_', "\\_"));
        out.push((at..end, replacement));
        at = end;
    }
    out
}

fn has_entity_trigger(text: &str) -> bool {
    text.as_bytes()
        .iter()
        .any(|&b| matches!(b, b'@' | b'~' | b'#' | b':'))
}

/// How a message's emoji are read: the shortcodes it may use, the glyph a
/// shortcode is drawn as, and the shortcode of a typed glyph.
struct Emoji<'a> {
    known: &'a dyn Fn(&str) -> bool,
    glyph: &'a dyn Fn(&str) -> Option<String>,
    glyph_name: &'a dyn Fn(&str) -> Option<String>,
}

/// The mentions, channels and hashtags of a `run` as Markdown links to their
/// `matty://` URLs, and its emoji as `![:name:](emoji:name)` images, the form
/// gpuicn's `CustomEmoji` draws. System emoji are drawn from the font, but
/// still as `![🤡](emoji:clown_face)` images so the application can name each
/// on hover: the codes [`Emoji::glyph`] knows, and the glyphs typed as they
/// are that [`Emoji::glyph_name`] names.
fn collect_entity_and_glyph_spans(
    text: &str,
    run: &Range<usize>,
    urls: &[Range<usize>],
    emojis: &Emoji<'_>,
) -> Vec<(Range<usize>, String)> {
    let run_text = &text[run.clone()];
    let mut spans: Vec<(Range<usize>, String)> = Vec::new();
    if has_entity_trigger(run_text) {
        for entity in find(run_text, emojis.known) {
            if overlaps(urls, &(entity.start..entity.end)) {
                continue;
            }
            // `\@ana`: the writer escaped it, so it stays text.
            if text[..run.start + entity.start].ends_with('\\') {
                continue;
            }
            let written = &run_text[entity.start..entity.end];
            let emoji = entity.url.strip_prefix("matty://emoji/");
            let replacement = match (emoji, emoji.and_then(emojis.glyph)) {
                (Some(name), Some(glyph)) => format!("![{glyph}](emoji:{name})"),
                (Some(name), None) => format!("![{}](emoji:{name})", escaped(written)),
                (None, _) => format!("[{}]({})", escaped(written), entity.url),
            };
            spans.push((entity.start..entity.end, replacement));
        }
    }
    for url in urls {
        let address = &run_text[url.clone()];
        if !is_gfm(address) {
            // In `<…>`, so that a parenthesis in it ends nothing.
            let target = address.replace('\\', "%5C").replace('>', "%3E");
            let link = format!("[{}](<{target}>)", escaped(shown(address)));
            spans.push((url.clone(), link));
        }
    }
    spans.sort_by_key(|(span, _)| span.start);
    if !run_text.is_ascii() {
        // Both are in order and apart, so the one around an offset is
        // found by halving.
        let taken = |at: usize| {
            let entity = spans.partition_point(|(span, _)| span.end <= at);
            spans
                .get(entity)
                .is_some_and(|(span, _)| span.contains(&at))
                || overlaps(urls, &(at..at + 1))
        };
        let mut glyphs = Vec::new();
        let mut from = 0;
        while let Some((at, found, name)) = next_glyph(run_text, from, emojis.glyph_name) {
            from = at + found.len();
            if !taken(at) {
                glyphs.push((at..from, format!("![{found}](emoji:{name})")));
            }
        }
        spans.extend(glyphs);
    }
    spans.sort_by_key(|(span, _)| span.start);
    spans
}

/// Runs Mattermost's full source rewrite pipeline (`close_fences_with_trailing_text`,
/// `mattermost_blocks`, `image_dimensions`, optional `emoticons_as_emoji_codes`, `mattermost_strong`,
/// then a single `pulldown_cmark` pass for entities, emoji, issue-key links, and
/// hard line breaks / numbered-list splits).
///
/// Every soft line break is written as a hard one (two spaces before the
/// newline). Mattermost keeps the line breaks a message was typed with, so
/// `one\ntwo` shows on two lines, where CommonMark would join them. The break
/// is spaces and not a `\`: a bare URL ending a line would take a backslash
/// into its link (a GFM autolink runs to the next space), showing it and
/// breaking the link.
///
/// A line that starts a numbered list starts the list there, as in
/// Mattermost, even right after a line of text and from a number other than
/// 1 (`Steps:\n3. Open`), where CommonMark reads the line as more of the
/// paragraph: the paragraph ends before it.
///
/// Code and image descriptions keep their line breaks as written.
pub fn rewrite_source(
    text: &str,
    emoticons: bool,
    is_emoji: &dyn Fn(&str) -> bool,
    glyph: &dyn Fn(&str) -> Option<String>,
    glyph_name: &dyn Fn(&str) -> Option<String>,
    key_rules: &[(&str, &str)],
) -> String {
    let body = crate::flavor::close_fences_with_trailing_text(text);
    let body = crate::blocks::mattermost_blocks(&body);
    let (body, _) = crate::flavor::image_dimensions(&body);
    let body = if emoticons {
        emoticons_as_emoji_codes(&body)
    } else {
        body
    };
    let body = crate::flavor::mattermost_strong(&body);
    let text = body.as_str();
    let entities = !text.is_ascii() || has_entity_trigger(text);
    let keys = has_key(text, key_rules);
    let breaks = text.contains(['\n', '\r']);
    if !entities && !keys && !breaks && !text.contains('~') {
        return crate::flavor::strong_beside_words(body);
    }
    let emoji = Emoji {
        known: is_emoji,
        glyph,
        glyph_name,
    };
    let mut scan = Scan::of(text);
    let split = breaks
        .then(|| crate::flavor::split_numbered_lines(text, &scan.numbered_lines))
        .flatten();
    let text = split.as_deref().unwrap_or(text);
    if split.is_some() {
        scan = Scan::of(text);
    }
    let mut edits = Vec::new();
    if entities || keys {
        edits = link_edits(text, &scan, &emoji, key_rules);
    }
    edits.extend(scan.soft_breaks.iter().map(|&at| (at..at, "  ".to_owned())));
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    // One that starts a channel link is not in the text any more.
    let linked = |at: usize| {
        let after = edits.partition_point(|(range, _)| range.end <= at);
        edits
            .get(after)
            .is_some_and(|(range, _)| range.contains(&at))
    };
    let tildes: Vec<_> = scan
        .single_tildes
        .iter()
        .filter(|&&at| !linked(at))
        .map(|&at| (at..at, "\\".to_owned()))
        .collect();
    edits.extend(tildes);
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    crate::flavor::strong_beside_words(splice(text, edits))
}

/// The links and emoji images to write into the plain text of `text`.
fn link_edits(
    text: &str,
    scan: &Scan,
    emoji: &Emoji,
    key_rules: &[(&str, &str)],
) -> Vec<(Range<usize>, String)> {
    let mut edits = Vec::new();
    for run in &scan.runs {
        let run_text = &text[run.clone()];
        let urls = link_spans(run_text);
        let mut spans = collect_entity_and_glyph_spans(text, run, &urls, emoji);
        if has_key(run_text, key_rules) {
            let taken: Vec<Range<usize>> = spans.iter().map(|(span, _)| span.clone()).collect();
            spans.extend(find_key_replacements(run_text, key_rules, &urls, &taken));
        }
        for (span, replacement) in spans {
            edits.push((run.start + span.start..run.start + span.end, replacement));
        }
    }
    edits
}

/// `text` with its mentions, channels and hashtags written as Markdown links
/// to their `matty://` URLs, and the emoji `is_emoji` knows as
/// `![:name:](emoji:name)` images. Nothing else changes.
pub fn link_entities_in_source(text: &str, is_emoji: &dyn Fn(&str) -> bool) -> String {
    let emoji = Emoji {
        known: is_emoji,
        glyph: &|_| None,
        glyph_name: &|_| None,
    };
    let mut edits = link_edits(text, &Scan::of(text), &emoji, &[]);
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    splice(text, edits)
}

/// What a parse of a message says about where its source can be edited.
#[derive(Default)]
struct Scan {
    /// The source ranges of plain text outside code, links and images,
    /// where the source reads exactly as the text (no escapes or character
    /// references), joining adjacent text events.
    runs: Vec<Range<usize>>,
    /// The newline of each soft line break, outside image descriptions.
    soft_breaks: Vec<usize>,
    /// The lines of a paragraph that start as a numbered list item does.
    numbered_lines: Vec<usize>,
    /// The `~` around text that GitHub strikes through and Mattermost, which
    /// wants two, does not.
    single_tildes: Vec<usize>,
}

impl Scan {
    fn of(text: &str) -> Self {
        let mut scan = Self::default();
        let mut current: Option<(Range<usize>, String)> = None;
        let (mut images, mut links, mut code) = (0usize, 0usize, 0usize);
        for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
            if let Event::Text(decoded) = &event
                && images + links + code == 0
            {
                match &mut current {
                    Some((run, joined)) if run.end == range.start => {
                        run.end = range.end;
                        joined.push_str(decoded);
                    }
                    _ => {
                        scan.end_run(text, current.take());
                        current = Some((range, decoded.to_string()));
                    }
                }
                continue;
            }
            scan.end_run(text, current.take());
            match event {
                Event::Start(Tag::Strikethrough) if !text[range.start..].starts_with("~~") => {
                    scan.single_tildes.extend([range.start, range.end - 1]);
                }
                Event::Start(Tag::Image { .. }) => images += 1,
                Event::End(TagEnd::Image) => images = images.saturating_sub(1),
                Event::Start(Tag::Link { .. }) => links += 1,
                Event::End(TagEnd::Link) => links = links.saturating_sub(1),
                Event::Start(Tag::CodeBlock(_)) => code += 1,
                Event::End(TagEnd::CodeBlock) => code = code.saturating_sub(1),
                Event::SoftBreak => {
                    let line_break = &text[range.clone()];
                    if images == 0
                        && let Some(newline) = line_break.find(['\n', '\r'])
                    {
                        scan.soft_breaks.push(range.start + newline);
                    }
                    if images + links == 0
                        && let Some(newline) = line_break.find('\n')
                    {
                        let line = range.start + newline + 1;
                        if crate::flavor::starts_numbered_item(&text[line..]) {
                            scan.numbered_lines.push(line);
                        }
                    }
                }
                _ => {}
            }
        }
        scan.end_run(text, current.take());
        scan
    }

    fn end_run(&mut self, text: &str, run: Option<(Range<usize>, String)>) {
        if let Some((range, decoded)) = run
            && text[range.clone()] == decoded
        {
            self.runs.push(range);
        }
    }
}

/// The longest emoji ZWJ sequence, in code points, that a glyph is looked
/// up by (a family with skin tones).
const LONGEST_GLYPH: usize = 12;

/// The first emoji glyph in `text` from byte `from` that `glyph_name`
/// names, with where it starts and its name: the longest sequence it
/// knows, so 👍🏽 is one emoji and not 👍 then a tone.
fn next_glyph<'a>(
    text: &'a str,
    from: usize,
    glyph_name: &dyn Fn(&str) -> Option<String>,
) -> Option<(usize, &'a str, String)> {
    let rest = &text[from..];
    for (offset, c) in rest.char_indices() {
        // Letters of any script, spaces and ASCII are never emoji on their
        // own, and skipping them keeps long messages cheap.
        if c.is_ascii() || c.is_alphanumeric() || c.is_whitespace() {
            continue;
        }
        let at = from + offset;
        let ends: Vec<usize> = text[at..]
            .char_indices()
            .skip(1)
            .map(|(end, _)| at + end)
            .chain(std::iter::once(text.len()))
            .take(LONGEST_GLYPH)
            .collect();
        for &end in ends.iter().rev() {
            let found = &text[at..end];
            // ©, ™ or ↔ alone are text unless U+FE0F asks for the emoji.
            let symbol = found.chars().count() == 1 && u32::from(c) < 0x1f000;
            if !symbol && let Some(name) = glyph_name(found) {
                return Some((at, found, name));
            }
        }
    }
    None
}

/// `text` as literal inline Markdown: each character that could start or
/// end emphasis, code, a link, strikethrough, math, an entity or HTML is
/// escaped with a backslash, so a name written inside `**…**` stays that
/// name, in bold.
pub fn escape_inline(text: &str) -> String {
    escape(text, &['\\', '*', '_', '`', '[', ']', '~', '<', '&', '$'])
}

/// `text` with the characters that would end or mark up a link's label
/// escaped.
fn escaped(text: &str) -> String {
    escape(text, &['\\', '*', '_', '[', ']', '`'])
}

/// `source` with each `~name` channel link that [`rewrite_source`]
/// wrote resolved against the channels `display_name` knows, as Mattermost
/// resolves a channel mention: a known channel's link labeled `~Display
/// Name`, and an unknown name back to the text it was written as, so "it
/// took ~12 years" keeps its `~12` (with the tilde escaped, so it starts no
/// strikethrough). A link the writer labeled themselves stays as it is.
pub fn resolve_channel_links(
    source: &str,
    display_name: &dyn Fn(&str) -> Option<String>,
) -> String {
    const TARGET: &str = "](matty://channel/";
    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    let mut from = 0;
    while let Some(found) = source[from..].find(TARGET) {
        let close = from + found;
        let name_start = close + TARGET.len();
        from = name_start;
        let Some(name_len) = source[name_start..].find(')') else {
            break;
        };
        let name = &source[name_start..name_start + name_len];
        // The label is what a name is written with, back to its `[~`. Read
        // from its end, so text with no label is not searched again for
        // every link after it.
        let before = &source[copied..close];
        let label_len = before
            .bytes()
            .rev()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'\\'))
            .count();
        let label_start = before.len() - label_len;
        if label_len == 0 || !before[..label_start].ends_with("[~") {
            continue;
        }
        let open = copied + label_start - 2;
        let label = &source[open + 2..close];
        out.push_str(&source[copied..open]);
        match display_name(name) {
            Some(shown) => {
                out.push_str("[~");
                let special = ['\\', '*', '_', '[', ']', '`', '<', '>', '~'];
                out.push_str(&escape(&shown, &special));
                copied = close;
            }
            None => {
                out.push_str("\\~");
                out.push_str(label);
                copied = name_start + name_len + 1;
                from = copied;
            }
        }
    }
    out.push_str(&source[copied..]);
    out
}

/// `text` (Markdown source) with each of `words` written as a link to
/// `mark:`, for a view to draw highlighted: the reader's keywords in a
/// message, or the terms of a search among its results. A word matches
/// whole and in any case; one ending in `*` matches as a prefix, and one
/// with spaces matches as a phrase. Text inside code, links (mentions
/// included), images and bare URLs is left alone.
pub fn mark_words_in_source(text: &str, words: &[String]) -> String {
    let words: Vec<(Vec<char>, bool)> = words
        .iter()
        .filter_map(|word| {
            let (word, prefix) = match word.strip_suffix('*') {
                Some(stem) => (stem, true),
                None => (word.as_str(), false),
            };
            let chars: Vec<char> = word.trim().chars().flat_map(char::to_lowercase).collect();
            (!chars.is_empty()).then_some((chars, prefix))
        })
        .collect();
    if words.is_empty() {
        return text.to_owned();
    }
    let mut edits = Vec::new();
    for run in Scan::of(text).runs {
        let run_text = &text[run.clone()];
        let urls = link_spans(run_text);
        for found in word_matches(run_text, &words) {
            if !overlaps(&urls, &found) {
                let marked = format!("[{}](mark:)", escaped(&run_text[found.clone()]));
                edits.push((run.start + found.start..run.start + found.end, marked));
            }
        }
    }
    splice(text, edits)
}

/// The byte ranges in `text` where one of `words` (lowercase, and whether
/// each is a prefix) stands as a word, earliest first, without overlaps;
/// at one place the longest match wins.
fn word_matches(text: &str, words: &[(Vec<char>, bool)]) -> Vec<Range<usize>> {
    if text.is_ascii()
        && words
            .iter()
            .all(|(chars, _)| chars.iter().all(char::is_ascii))
    {
        // Bytes and characters are the same here, which keeps long
        // messages cheap.
        return matches_in(
            text.as_bytes(),
            words,
            |byte| byte.is_ascii_alphanumeric() || *byte == b'_',
            |byte, letter| char::from(byte.to_ascii_lowercase()) == letter,
        );
    }
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let byte_at = |at: usize| chars.get(at).map_or(text.len(), |(index, _)| *index);
    matches_in(
        &chars,
        words,
        |(_, c)| c.is_alphanumeric() || *c == '_',
        |(_, c), letter| {
            let mut lower = c.to_lowercase();
            lower.next() == Some(letter) && lower.next().is_none()
        },
    )
    .into_iter()
    .map(|found| byte_at(found.start)..byte_at(found.end))
    .collect()
}

/// [`word_matches`] over a text's bytes or characters, as ranges of those:
/// `in_word` tells the ones words are made of, and `reads_as` whether one
/// is a lowercase letter in either case.
fn matches_in<T>(
    text: &[T],
    words: &[(Vec<char>, bool)],
    in_word: impl Fn(&T) -> bool,
    reads_as: impl Fn(&T, char) -> bool,
) -> Vec<Range<usize>> {
    let match_end = |at: usize, word: &[char], prefix: bool| {
        let mut end = at + word.len();
        let read = text.get(at..end)?;
        if !read.iter().zip(word).all(|(unit, w)| reads_as(unit, *w)) {
            return None;
        }
        let rest = text[end..].iter().take_while(|unit| in_word(unit)).count();
        if prefix {
            end += rest;
        }
        (prefix || rest == 0).then_some(end)
    };
    let mut found = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let starts = at == 0 || !in_word(&text[at - 1]);
        let longest = words
            .iter()
            .filter(|_| starts)
            .filter_map(|(word, prefix)| match_end(at, word, *prefix))
            .max();
        match longest {
            Some(end) => {
                found.push(at..end);
                at = end;
            }
            None => at += 1,
        }
    }
    found
}

/// Mattermost's emoticons and the emoji each one shows as, longest first
/// where one starts another. Letters match in either case.
const EMOTICONS: &[(&str, &str)] = &[
    (":-)", "slightly_smiling_face"),
    (":)", "slightly_smiling_face"),
    (";-)", "wink"),
    (";)", "wink"),
    (":-o", "scream"),
    (":o", "open_mouth"),
    (":-]", "smirk"),
    (":]", "smirk"),
    (":-d", "smile"),
    (":d", "smile"),
    ("x-d", "stuck_out_tongue_closed_eyes"),
    (":-p", "stuck_out_tongue"),
    (":p", "stuck_out_tongue"),
    (":-[", "rage"),
    (":[", "rage"),
    (":-@", "rage"),
    (":@", "rage"),
    (":`-(", "cry"),
    (":'-(", "cry"),
    (":\u{2019}-(", "cry"),
    (":`(", "cry"),
    (":'(", "cry"),
    (":\u{2019}(", "cry"),
    (":-(", "slightly_frowning_face"),
    (":(", "slightly_frowning_face"),
    (":-/", "confused"),
    (":/", "confused"),
    (":-s", "confounded"),
    (":s", "confounded"),
    (":-|", "neutral_face"),
    (":|", "neutral_face"),
    (":-$", "flushed"),
    (":$", "flushed"),
    (":-x", "mask"),
    ("</3", "broken_heart"),
    ("<3", "heart"),
];

/// `text` with its emoticons, such as `:)` and `<3`, written as the
/// `:name:` codes of the emoji Mattermost shows for them. As there, one
/// counts only between non-word characters, and code, links and URLs are
/// left alone.
pub fn emoticons_as_emoji_codes(text: &str) -> String {
    if !text
        .as_bytes()
        .iter()
        .any(|&b| matches!(b, b':' | b';' | b'x' | b'X' | b'<'))
    {
        return text.to_owned();
    }
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut edits = Vec::new();
    for run in Scan::of(text).runs {
        let run_text = &text[run.clone()];
        let urls = link_spans(run_text);
        let mut at = 0;
        while at < run_text.len() {
            let rest = &run_text[at..];
            let after_word = run_text[..at].chars().next_back().is_some_and(word);
            let found = (!after_word)
                .then(|| {
                    EMOTICONS.iter().find(|(emoticon, _)| {
                        rest.get(..emoticon.len())
                            .is_some_and(|head| head.eq_ignore_ascii_case(emoticon))
                            && !rest[emoticon.len()..].chars().next().is_some_and(word)
                    })
                })
                .flatten()
                .filter(|(emoticon, _)| !overlaps(&urls, &(at..at + emoticon.len())));
            match found {
                Some((emoticon, name)) => {
                    let start = run.start + at;
                    edits.push((start..start + emoticon.len(), format!(":{name}:")));
                    at += emoticon.len();
                }
                None => at += rest.chars().next().map_or(1, char::len_utf8),
            }
        }
    }
    splice(text, edits)
}

#[cfg(test)]
mod wide_tests {
    use super::wide_blocks;

    #[test]
    fn tables_and_code_blocks_come_out_as_written() {
        let text = "Numbers:\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nthen\n\n```rust\nfn main() {}\n```\n\n`inline` stays";
        assert_eq!(
            wide_blocks(text),
            [
                "| a | b |\n|---|---|\n| 1 | 2 |",
                "```rust\nfn main() {}\n```"
            ]
        );
        assert!(wide_blocks("just `code` and words").is_empty());
    }
}

#[cfg(test)]
mod key_tests {
    fn link_keys_in_source(text: &str, rules: &[(&str, &str)]) -> String {
        super::rewrite_source(text, false, &|_| false, &|_| None, &|_| None, rules)
    }

    #[test]
    fn issue_keys_link_outside_code_and_links() {
        let rules = [("PROJ-", "https://tracker.example.com/browse/PROJ-{id}")];
        assert_eq!(
            link_keys_in_source("Fixed PROJ-12 and PROJ-7.", &rules),
            "Fixed [PROJ-12](https://tracker.example.com/browse/PROJ-12) and \
             [PROJ-7](https://tracker.example.com/browse/PROJ-7)."
        );
        assert_eq!(link_keys_in_source("`PROJ-12`", &rules), "`PROJ-12`");
        assert_eq!(
            link_keys_in_source("XPROJ-12 PROJ-12a PROJ-", &rules),
            "XPROJ-12 PROJ-12a PROJ-"
        );
        assert_eq!(
            link_keys_in_source(
                "[see](https://x.example/PROJ-12) https://y.example/PROJ-3",
                &rules
            ),
            "[see](https://x.example/PROJ-12) https://y.example/PROJ-3"
        );
        assert_eq!(
            link_keys_in_source("ticket 42", &[("ticket ", "https://t.example/{key}")]),
            "[ticket 42](https://t.example/ticket 42)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_channel_link_labeled_with_its_name_is_resolved() {
        let name = |name: &str| (name == "town-square").then(|| "Town Square".to_owned());
        assert_eq!(
            resolve_channel_links(
                "](matty://channel/a) [~town-square](matty://channel/town-square) \
                 [x](matty://channel/b) [~12](matty://channel/12)",
                &name
            ),
            "](matty://channel/a) [~Town Square](matty://channel/town-square) \
             [x](matty://channel/b) \\~12"
        );
        assert_eq!(
            resolve_channel_links(
                "[~ [~a_b\\_c](matty://channel/zz) [~](matty://channel/q) ~[~a](matty://channel/a",
                &name
            ),
            "[~ \\~a_b\\_c [~](matty://channel/q) ~[~a](matty://channel/a"
        );
    }

    /// Glyphs, entities, issue keys and addresses in one run of text each
    /// keep out of the others.
    #[test]
    fn entities_glyphs_and_keys_keep_out_of_addresses() {
        let glyph_name = |glyph: &str| (glyph == "👍").then(|| "+1".to_owned());
        assert_eq!(
            rewrite_source(
                "👍@ana 👍 http://a.b/👍 :tada: ana@b.co ~a PROJ-1 http://x.y/PROJ-2 @ben👍",
                true,
                &|name| name == "tada",
                &|_| None,
                &glyph_name,
                &[("PROJ-", "https://t/{id}")]
            ),
            "![👍](emoji:+1)[@ana](matty://user/ana) ![👍](emoji:+1) http://a.b/👍 \
             ![:tada:](emoji:tada) ana@b.co [~a](matty://channel/a) [PROJ-1](https://t/1) \
             http://x.y/PROJ-2 [@ben](matty://user/ben)![👍](emoji:+1)"
        );
    }

    #[test]
    fn code_blocks_come_without_their_fences() {
        let text = "See:\n```Rust title\nfn main() {}\n```\n- item\n\n  ~~~\n  a\n  ~~~\n";
        assert_eq!(
            code_blocks(text),
            [
                (Some("rust".to_string()), "fn main() {}\n".to_string()),
                (None, "a\n".to_string()),
            ]
        );
    }

    #[test]
    fn marked_words_are_whole_words_outside_code_and_links() {
        let words = |list: &[&str]| list.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            mark_words_in_source("Deploy the deployer, deploy!", &words(&["deploy"])),
            "[Deploy](mark:) the deployer, [deploy](mark:)!"
        );
        assert_eq!(
            mark_words_in_source("deploying and deploys", &words(&["deploy*"])),
            "[deploying](mark:) and [deploys](mark:)"
        );
        assert_eq!(
            mark_words_in_source(
                "the staging server is down",
                &words(&["staging server", "staging"])
            ),
            "the [staging server](mark:) is down"
        );
        for text in [
            "`deploy` and\n```\ndeploy\n```",
            "[deploy](https://example.com)",
            "https://example.com/deploy",
            "[@deploy](matty://user/deploy)",
        ] {
            assert_eq!(mark_words_in_source(text, &words(&["deploy"])), text);
        }
        assert_eq!(
            mark_words_in_source("**Größe** and größer", &words(&["GRÖSSE", "größe"])),
            "**[Größe](mark:)** and größer"
        );
        assert_eq!(mark_words_in_source("a_b", &words(&["_"])), "a_b");
        assert_eq!(
            mark_words_in_source("snake_case", &words(&["snake_case"])),
            "[snake\\_case](mark:)"
        );
    }

    #[test]
    fn emoticons_become_emoji_codes_between_words_only() {
        assert_eq!(
            emoticons_as_emoji_codes("hi :) ok :-D ;) <3 </3 :'( X-D :P"),
            "hi :slightly_smiling_face: ok :smile: :wink: :heart: :broken_heart: :cry: \
             :stuck_out_tongue_closed_eyes: :stuck_out_tongue:"
        );
        assert_eq!(
            emoticons_as_emoji_codes("(nice :))"),
            "(nice :slightly_smiling_face:)"
        );
        for text in [
            "a:) :pizza: :ok_hand: :Dx",
            "C:/path and https://example.com/a:)b",
            "`:)` and\n```\n:(\n```",
            "[:)](https://example.com)",
        ] {
            assert_eq!(emoticons_as_emoji_codes(text), text);
        }
    }

    fn rewrite(text: &str) -> String {
        let tada = |name: &str| name == "tada";
        rewrite_source(text, false, &tada, &|_| None, &|_| None, &[])
    }

    #[test]
    fn channel_links_show_display_names() {
        let names = |name: &str| (name == "town-square").then(|| "Town Square [HQ]".to_owned());
        assert_eq!(
            resolve_channel_links(
                &rewrite("see ~Town-Square, and [here](matty://channel/town-square)"),
                &names
            ),
            "see [~Town Square \\[HQ\\]](matty://channel/town-square), \
             and [here](matty://channel/town-square)"
        );
    }

    /// As in Mattermost, `~name` links only when it names a channel the
    /// client knows; anything else stays the text it was written as.
    #[test]
    fn an_unknown_channel_mention_stays_text() {
        let names = |name: &str| {
            ["town-square", "off_topic", "release-2026-11"]
                .contains(&name)
                .then(|| name.to_uppercase())
        };
        let resolved = |text: &str| resolve_channel_links(&rewrite(text), &names);
        for (text, shown) in [
            ("it took ~12 years", "it took \\~12 years"),
            (
                "~nope, but ~town-square.",
                "\\~nope, but [~TOWN-SQUARE](matty://channel/town-square).",
            ),
            // Names with underscores and hyphens, punctuation after them.
            ("~off_topic!", "[~OFF\\_TOPIC](matty://channel/off_topic)!"),
            (
                "(~release-2026-11)",
                "([~RELEASE-2026-11](matty://channel/release-2026-11))",
            ),
            (
                "~release-2026-11-",
                "[~RELEASE-2026-11](matty://channel/release-2026-11)-",
            ),
            // An unknown name with an underscore keeps its escape.
            ("~not_here", "\\~not\\_here"),
            // A tilde alone, strikethrough, and an approximate range.
            ("~ alone", "~ alone"),
            ("~~struck~~", "~~struck~~"),
            ("~12 to ~15 years", "\\~12 to \\~15 years"),
            // Direct and group message names are known only when told.
            ("~abc__def", "\\~abc\\_\\_def"),
        ] {
            assert_eq!(resolved(text), shown, "{text}");
        }
    }

    #[test]
    fn entities_become_links() {
        assert_eq!(
            rewrite("hi @ana, see ~town-square and #release :tada:"),
            "hi [@ana](matty://user/ana), see [~town-square](matty://channel/town-square) \
             and [#release](matty://hashtag/release) ![:tada:](emoji:tada)"
        );
    }

    #[test]
    fn system_emoji_become_named_glyphs() {
        let glyph = |name: &str| match name {
            "clown_face" => Some("🤡".to_owned()),
            "+1_medium_skin_tone" => Some("👍🏽".to_owned()),
            _ => None,
        };
        let glyph_name = |glyph: &str| match glyph {
            "🤡" => Some("clown_face".to_owned()),
            "👍" => Some("+1".to_owned()),
            "©" => Some("copyright".to_owned()),
            "👍🏽" => Some("+1_medium_skin_tone".to_owned()),
            _ => None,
        };
        let known = |name: &str| glyph(name).is_some() || name == "tada";
        let rewrite = |text| rewrite_source(text, false, &known, &glyph, &glyph_name, &[]);
        assert_eq!(
            rewrite("lol :clown_face: :+1_medium_skin_tone: :tada: :nope: `:clown_face:`"),
            "lol ![🤡](emoji:clown_face) ![👍🏽](emoji:+1_medium_skin_tone) \
             ![:tada:](emoji:tada) :nope: `:clown_face:`"
        );
        // Typed as glyphs: the longest one known, never inside code, and
        // other scripts' letters stay as they are.
        assert_eq!(
            rewrite("ок 👍🏽👍 — `🤡` 🤡 ©"),
            "ок ![👍🏽](emoji:+1_medium_skin_tone)![👍](emoji:+1) — `🤡` ![🤡](emoji:clown_face) ©"
        );
    }

    #[test]
    fn specials_and_markup_around_entities() {
        assert_eq!(
            rewrite("**@here** _~dev_"),
            "**[@here](matty://special/here)** _[~dev](matty://channel/dev)_"
        );
    }

    #[test]
    fn code_links_and_urls_are_left_alone() {
        for text in [
            "`@ana`",
            "```\n@ana ~dev\n```",
            "[@ana](https://example.com)",
            "see https://example.com/~dev/#section ok",
            "mail ana@example.com",
        ] {
            assert_eq!(rewrite(text), text);
        }
    }

    #[test]
    fn labels_are_escaped() {
        assert_eq!(
            rewrite("@first_last"),
            r"[@first\_last](matty://user/first_last)"
        );
    }

    /// A name with Markdown's special characters in it, escaped, reads as
    /// itself, and in `**…**` is one bold run of it.
    #[test]
    fn escaped_inline_text_reads_as_written() {
        for name in [
            "Ada *the* Countess",
            "snake_case_name",
            "a`b`",
            "[x](https://example.com)",
            "back\\slash",
            "~~gone~~",
            "$x^2$",
            "<b>bold</b>",
            "Tom &amp; Jerry",
            "**",
        ] {
            let escaped = escape_inline(name);
            let doc = crate::parse(&format!("**{escaped}**"));
            assert!(
                matches!(
                    doc.blocks.as_slice(),
                    [crate::Block::Paragraph(inlines)]
                        if matches!(inlines.as_slice(), [crate::Inline::Strong(_)])
                ),
                "{name:?} is one bold run: {doc:?}"
            );
            assert_eq!(crate::to_plain(&doc).trim(), name, "{name:?}");
        }
    }

    #[test]
    fn escaped_text_is_kept() {
        assert_eq!(rewrite(r"\@ana \#tag"), r"\@ana \#tag");
    }

    /// The view links only what GFM does; the rest is written out for it.
    #[test]
    fn addresses_outside_gfm_become_written_links() {
        assert_eq!(
            rewrite("tel:+15550100 ftp://a.b/c_d(1) https://a.b www.a.b ada@a.b mailto:ada@a.b"),
            "[+15550100](<tel:+15550100>) [ftp://a.b/c\\_d(1)](<ftp://a.b/c_d(1)>) https://a.b www.a.b \
             ada@a.b mailto:ada@a.b"
        );
    }

    #[test]
    fn tables_and_lists() {
        assert_eq!(
            rewrite("- @ana\n\n| a |\n| - |\n| ~dev |"),
            "- [@ana](matty://user/ana)\n\n| a |\n| - |\n| [~dev](matty://channel/dev) |"
        );
    }

    /// The passes and edits of the rewrite, several to a text.
    #[test]
    fn the_passes_work_together() {
        let glyph = |name: &str| (name == "slightly_smiling_face").then(|| "🙂".to_owned());
        let glyph_name = |glyph: &str| (glyph == "🤡").then(|| "clown_face".to_owned());
        let known = |name: &str| glyph(name).is_some() || name == "tada";
        let rules = [("PROJ-", "https://t.example/{id}")];
        for (text, emoticons, rewritten) in [
            (
                "hi @ana :tada: 🤡 :)\nsee PROJ-4",
                true,
                "hi [@ana](matty://user/ana) ![:tada:](emoji:tada) ![🤡](emoji:clown_face) \
                 ![🙂](emoji:slightly_smiling_face)  \nsee [PROJ-4](https://t.example/4)",
            ),
            (
                "@PROJ-1 and PROJ-2 :)",
                false,
                "[@PROJ-1](matty://user/proj-1) and [PROJ-2](https://t.example/2) :)",
            ),
            (
                "Steps:\n3. First PROJ-4 @ana\n4. Second",
                false,
                "Steps:\n\n3. First [PROJ-4](https://t.example/4) [@ana](matty://user/ana)\n4. Second",
            ),
            (
                "> Quote\n> 3. Item PROJ-7",
                false,
                "> Quote\n>\n> 3. Item [PROJ-7](https://t.example/7)",
            ),
            (
                "```\n@ana PROJ-8\n``` by @ana",
                false,
                "```\n@ana PROJ-8\n```\nby [@ana](matty://user/ana)",
            ),
            (
                "** spaced ** ![a](a.png =10x5)\nnext",
                false,
                "**spaced** ![a](a.png)  \nnext",
            ),
        ] {
            assert_eq!(
                rewrite_source(text, emoticons, &known, &glyph, &glyph_name, &rules),
                rewritten,
                "{text:?}"
            );
        }
    }
}
