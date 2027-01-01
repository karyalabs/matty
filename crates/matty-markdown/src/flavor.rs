//! Source rewrites that make a CommonMark view read a message the way
//! Mattermost shows it, for a view that parses Markdown on its own (the
//! gpuicn rich text view).

use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag, TagEnd};

use crate::parse::options;

/// Inserts a blank line (inside the same quotes) before each line in `lines`
/// that genuinely starts a numbered list in CommonMark when split off.
/// Returns `None` if none of the candidate splits turn into a list.
pub(crate) fn split_numbered_lines(text: &str, lines: &[usize]) -> Option<String> {
    if lines.is_empty() {
        return None;
    }
    let split_at = |lines: &[usize]| {
        let mut out = String::with_capacity(text.len() + lines.len() * 2);
        let mut copied = 0;
        for &line in lines {
            out.push_str(&text[copied..line]);
            out.push_str(quote_prefix(&text[line..]));
            out.push('\n');
            copied = line;
        }
        out.push_str(&text[copied..]);
        out
    };
    // Keep only the splits that made a list: one indented as far as code,
    // say, would make a code block instead.
    let split = split_at(lines);
    let list_starts: Vec<usize> = Parser::new_ext(&split, options())
        .into_offset_iter()
        .filter_map(|(event, range)| {
            matches!(event, Event::Start(Tag::List(Some(_)))).then_some(range.start)
        })
        .collect();
    let mut shift = 0;
    let made_lists: Vec<usize> = lines
        .iter()
        .copied()
        .filter(|&line| {
            shift += quote_prefix(&text[line..]).len() + 1;
            let start = line + shift;
            let end = split[start..]
                .find('\n')
                .map_or(split.len(), |at| start + at);
            // In the order of the source: the first at or after the line's
            // start is the one that could be on it.
            list_starts
                .get(list_starts.partition_point(|&at| at < start))
                .is_some_and(|&at| at < end)
        })
        .collect();
    match made_lists.len() {
        0 => None,
        n if n == lines.len() => Some(split),
        _ => Some(split_at(&made_lists)),
    }
}

/// Whether `line`, after its quote markers, starts the way a Mattermost
/// numbered list item does: a number, a dot, a space and some text.
pub(crate) fn starts_numbered_item(line: &str) -> bool {
    let line = line.trim_start_matches([' ', '\t', '>']);
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let Some(rest) = line[digits..].strip_prefix('.') else {
        return false;
    };
    let item = rest.lines().next().unwrap_or("");
    (1..=9).contains(&digits) && rest.starts_with([' ', '\t']) && !item.trim().is_empty()
}

/// The quote markers `line` starts with, up to its last `>`, for a blank
/// line that stays in the same quote.
fn quote_prefix(line: &str) -> &str {
    let lead = line.len() - line.trim_start_matches([' ', '\t', '>']).len();
    line[..lead].rfind('>').map_or("", |at| &line[..=at])
}

/// `text` with each `**bold**` or `__bold__` that Mattermost shows bold but
/// CommonMark leaves as literal asterisks made readable to CommonMark.
/// Mattermost's parser takes everything between two `**` as bold, so
/// `** spaced **` and a closing `**` at the start of the next line both
/// count; CommonMark needs the delimiters to touch the words. The spaces
/// and line breaks just inside the delimiters move outside them, or go
/// when they would start or end a line, and a line the move starts with
/// a block marker (`1.`, `-`, `#`, `>`) has the marker escaped, so the
/// message keeps its blocks.
pub fn mattermost_strong(text: &str) -> String {
    if !text.contains("**") && !text.contains("__") {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut copied = 0;
    for (open, close) in unmatched_strong_pairs(text) {
        let inner = &text[open + 2..close];
        let content = inner.trim();
        if content.is_empty() || content.len() == inner.len() {
            continue;
        }
        let leading = &inner[..inner.len() - inner.trim_start().len()];
        let trailing = &inner[inner.trim_end().len()..];
        let marker = &text[open..open + 2];
        out.push_str(&text[copied..open]);
        let space_before = text[..open].ends_with(char::is_whitespace);
        if !at_line_start(text, open) && (leading.contains('\n') || !space_before) {
            out.push_str(leading);
        }
        out.push_str(marker);
        out.push_str(content);
        out.push_str(marker);
        copied = close + 2;
        let space_after = text[copied..].starts_with(char::is_whitespace);
        if !at_line_end(text, copied) && (trailing.contains('\n') || !space_after) {
            out.push_str(trailing);
            if trailing.contains('\n') {
                copied += escape_block_start(&text[copied..], &mut out);
            }
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// `text` with the bold that CommonMark doesn't see because a word touches it,
/// as in `**Note:**read` or `see**(here)**`, made readable to CommonMark. It
/// wants a space or punctuation there, so the letter beside the marks is
/// written as a character reference, which starts with punctuation. Only for
/// the finished source: nothing reads that letter as part of a name or a
/// link afterwards.
pub(crate) fn strong_beside_words(text: String) -> String {
    if !text.contains("**") && !text.contains("__") {
        return text;
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut copied = 0;
    for (open, close) in unmatched_strong_pairs(&text) {
        let inner = &text[open + 2..close];
        if inner.is_empty() || inner.trim().len() != inner.len() {
            continue;
        }
        out.push_str(&text[copied..open]);
        let word = text[copied..open].rsplit(char::is_whitespace).next();
        // Not in an address or a name.
        if !inner.starts_with(char::is_alphanumeric)
            && word.is_some_and(|word| !word.contains(['@', '#', '~', '/', ';']))
            && let Some(letter) = text[copied..open].chars().next_back()
            && letter.is_alphanumeric()
        {
            out.truncate(out.len() - letter.len_utf8());
            out.push_str(&format!("&#{};", u32::from(letter)));
        }
        out.push_str(&text[open..close + 2]);
        copied = close + 2;
        let after = &text[copied..];
        if !inner.ends_with(char::is_alphanumeric)
            && let Some(letter) = after.chars().next()
            && letter.is_alphanumeric()
        {
            if ["http", "www."].iter().any(|link| after.starts_with(link)) {
                out.push(' ');
            } else {
                out.push_str(&format!("&#{};", u32::from(letter)));
                copied += letter.len_utf8();
            }
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// The byte offsets of each pair of `**` or `__` that CommonMark leaves as
/// text but Mattermost reads as bold, paired in order within one run of
/// inline text (a paragraph, heading or table cell, outside any link or
/// emphasis), the way Mattermost pairs them.
fn unmatched_strong_pairs(text: &str) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    // The text of the current block: each run's range and its container,
    // the count of inline starts seen when the run's parent opened.
    let mut runs: Vec<(Range<usize>, usize)> = Vec::new();
    let mut containers = vec![0usize];
    let mut starts = 0usize;
    let mut in_inline_block = false;
    for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Paragraph | Tag::Heading { .. } | Tag::TableCell) => {
                in_inline_block = true;
                runs.clear();
            }
            // A tight list has no paragraphs: an item holds its text itself.
            Event::Start(Tag::Item) => {
                in_inline_block = true;
                runs.clear();
            }
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::TableCell | TagEnd::Item,
            )
            | Event::Start(Tag::List(_) | Tag::BlockQuote(_) | Tag::CodeBlock(_))
                if in_inline_block =>
            {
                in_inline_block = false;
                pair_strong_delimiters(text, &runs, &mut pairs);
            }
            Event::Start(
                Tag::Emphasis
                | Tag::Strong
                | Tag::Strikethrough
                | Tag::Link { .. }
                | Tag::Image { .. },
            ) => {
                starts += 1;
                containers.push(starts);
            }
            Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Link
                | TagEnd::Image,
            ) => {
                containers.pop();
            }
            Event::Text(_) if in_inline_block => {
                runs.push((range, containers.last().copied().unwrap_or_default()));
            }
            _ => {}
        }
    }
    pairs
}

/// Pairs, in order, the `**` and `__` in a block's text `runs` that sit in
/// the same container.
fn pair_strong_delimiters(
    text: &str,
    runs: &[(Range<usize>, usize)],
    pairs: &mut Vec<(usize, usize)>,
) {
    // The runs are in the order of the source, so the one that holds an
    // offset is found by halving: a walk over all of them for each
    // delimiter took the square of a long paragraph's length.
    let container_of = |at: usize| {
        let (range, container) = runs.get(runs.partition_point(|(range, _)| range.end <= at))?;
        range.contains(&at).then_some(*container)
    };
    let mut open: Option<(usize, u8, usize)> = None;
    for (range, container) in runs {
        for at in strong_delimiters(text, range.clone()) {
            // CommonMark can split a run of delimiters into several texts;
            // all of it must be text, in this container.
            if container_of(at + 1) != Some(*container) {
                continue;
            }
            let marker = text.as_bytes()[at];
            match open {
                Some((start, open_marker, open_container))
                    if open_marker == marker && open_container == *container =>
                {
                    pairs.push((start, at));
                    open = None;
                }
                _ if marker == b'_' && ends_word(&text[..at]) => {}
                _ => open = Some((at, marker, *container)),
            }
        }
    }
}

/// The offsets in `range` of `text` where an unescaped run of exactly two
/// `*` or `_` starts. A `__` inside a word is left out: Mattermost, like
/// CommonMark, keeps `snake__case__name` as written.
fn strong_delimiters(text: &str, range: Range<usize>) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    for at in range {
        let byte = bytes[at];
        if (byte != b'*' && byte != b'_') || (at > 0 && bytes[at - 1] == byte) {
            continue;
        }
        let run = bytes[at..].iter().take_while(|&&b| b == byte).count();
        let escaped = bytes[..at]
            .iter()
            .rev()
            .take_while(|&&b| b == b'\\')
            .count()
            % 2
            == 1;
        let inside_word = ends_word(&text[..at])
            && text[at + run..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric);
        if run == 2 && !escaped && !(byte == b'_' && inside_word) {
            found.push(at);
        }
    }
    found
}

/// Whether `before` ends in a word, so a `__` after it cannot open bold.
fn ends_word(before: &str) -> bool {
    before
        .chars()
        .next_back()
        .is_some_and(char::is_alphanumeric)
}

/// Whether only spaces come before `at` on its line.
fn at_line_start(text: &str, at: usize) -> bool {
    // Stops at the first word, not at the start of a line of any length.
    text[..at]
        .chars()
        .rev()
        .take_while(|&c| c != '\n')
        .all(char::is_whitespace)
}

/// Whether only spaces come after `at` on its line.
fn at_line_end(text: &str, at: usize) -> bool {
    text[at..]
        .chars()
        .take_while(|&c| c != '\n')
        .all(char::is_whitespace)
}

/// Copies the start of `line` to `out` with a block marker it opens with
/// escaped, so a line that used to follow `**` stays paragraph text.
/// Returns how many bytes of `line` it copied.
fn escape_block_start(line: &str, out: &mut String) -> usize {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let marker_at = match rest.as_bytes().get(digits) {
        Some(b'.' | b')') if digits > 0 => indent + digits,
        Some(b'#' | b'>' | b'-' | b'+' | b'*' | b'=' | b'_' | b'|' | b'<' | b'`' | b'~')
            if digits == 0 =>
        {
            indent
        }
        _ => return 0,
    };
    out.push_str(&line[..marker_at]);
    out.push('\\');
    marker_at
}

/// `text` with a code fence that never closes ended at its first line that
/// starts like a closing fence but has text after it, such as
/// ```` ``` #783 ````, as Mattermost reads it. CommonMark keeps such a line
/// as code, so the rest of the message would show as code; the text after
/// the fence moves to its own line, below the block. A fence that does
/// close later is left alone.
pub fn close_fences_with_trailing_text(text: &str) -> String {
    if !text.contains("```") && !text.contains("~~~") {
        return text.to_owned();
    }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let slot = |mark: char| usize::from(mark == '~');
    // The longest closing fence (one with nothing after it) of each
    // character on a line or after it, so whether a block closes later is
    // known where it opens. Reading on to find out, and starting over
    // after each split, took the square of the lines of a message of
    // ```` ``` a ```` lines: seconds for a long one.
    let mut closes = vec![[0usize; 2]; lines.len() + 1];
    for (index, line) in lines.iter().enumerate().rev() {
        closes[index] = closes[index + 1];
        if let Some((mark, len, after)) = crate::fence::fence_of(line, Some(3))
            && after.trim().is_empty()
        {
            let longest = &mut closes[index][slot(mark)];
            *longest = (*longest).max(len);
        }
    }
    let mut out = String::with_capacity(text.len() + 8);
    // The open fence's character and length, and whether it closes later.
    let mut open: Option<(char, usize, bool)> = None;
    // What followed a fence that was split off its line.
    let mut carried: Option<&str> = None;
    let mut index = 0;
    while let Some(line) = carried.take().or_else(|| lines.get(index).copied()) {
        match (open, crate::fence::fence_of(line, Some(3))) {
            // A backtick fence's info string cannot hold a backtick.
            (None, Some((mark, len, after))) if !(mark == '`' && after.contains('`')) => {
                open = Some((mark, len, closes[index + 1][slot(mark)] >= len));
            }
            (Some((mark, len, closes_later)), Some((found, found_len, after)))
                if found == mark && found_len >= len =>
            {
                if after.trim().is_empty() {
                    open = None;
                } else if !closes_later {
                    // The first line that starts like its closing fence
                    // ends the block; what follows is a line of its own.
                    let indent = line.len() - line.trim_start_matches(' ').len();
                    let fence_end = indent + found_len;
                    out.push_str(&line[..fence_end]);
                    out.push('\n');
                    carried = Some(line[fence_end..].trim_start_matches([' ', '\t']));
                    open = None;
                    continue;
                }
            }
            _ => {}
        }
        out.push_str(line);
        index += 1;
    }
    out
}

/// An image's size as a message gives it with Mattermost's
/// `![alt](url =WIDTHxHEIGHT)` syntax: the width, the height, or both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageDimensions {
    /// The image's source, as its other sizes are keyed.
    pub url: String,
    /// The width it asks for, in pixels.
    pub width: Option<u32>,
    /// The height it asks for, in pixels.
    pub height: Option<u32>,
}

/// `text` with Mattermost's image size syntax taken out of each image,
/// `![alt](url =100x50 "title")` becoming `![alt](url "title")`, which
/// CommonMark reads as an image, and the sizes it gave. `=100` gives the
/// width alone and `=x50` the height. Code keeps it as typed.
pub fn image_dimensions(text: &str) -> (String, Vec<ImageDimensions>) {
    let mut sizes = Vec::new();
    if !text.contains("![") || !text.contains('=') {
        return (text.to_owned(), sizes);
    }
    let code: Vec<Range<usize>> = Parser::new_ext(text, options())
        .into_offset_iter()
        .filter(|(event, _)| matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_))))
        .map(|(_, range)| range)
        .collect();
    let mut out = String::with_capacity(text.len());
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        out.push_str(&sized_images_in_line(line, offset, &code, &mut sizes));
        offset += line.len();
    }
    (out, sizes)
}

/// `line`, which starts at `offset` in the message, without the sizes of
/// its images outside `code`.
fn sized_images_in_line(
    line: &str,
    offset: usize,
    code: &[Range<usize>],
    sizes: &mut Vec<ImageDimensions>,
) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find("![") {
        let at = offset + line.len() - rest.len() + start;
        // The code ranges are in order and apart, so the one around an
        // offset is found by halving.
        let around = code.get(code.partition_point(|code| code.end <= at));
        if let Some(code) = around.filter(|code| code.contains(&at)) {
            let end = (start + code.end - at).min(rest.len());
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let Some(close) = rest[start..].find("](").map(|at| start + at + 2) else {
            break;
        };
        let Some(end) = image_end(&rest[close..]).map(|at| close + at) else {
            break;
        };
        out.push_str(&rest[..close]);
        let inside = &rest[close..end];
        match split_dimensions(inside) {
            Some((url, width, height, title)) => {
                out.push_str(url);
                if !title.is_empty() {
                    out.push(' ');
                    out.push_str(title);
                }
                sizes.push(ImageDimensions {
                    url: url.trim_start_matches('<').trim_end_matches('>').to_owned(),
                    width,
                    height,
                });
            }
            None => out.push_str(inside),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Where the `)` that ends an image is in `rest`, which starts at its URL.
/// Parentheses inside the URL pair up, as in `Rust_(lang).png`.
fn image_end(rest: &str) -> Option<usize> {
    let mut in_url = true;
    let mut open = 0;
    for (at, c) in rest.char_indices() {
        match c {
            ')' if open == 0 => return Some(at),
            ')' => open -= 1,
            '(' if in_url => open += 1,
            c if c.is_whitespace() => {
                in_url = false;
                open = 0;
            }
            _ => {}
        }
    }
    None
}

/// `url =WxH "title"` as its URL, width, height and title.
fn split_dimensions(inside: &str) -> Option<(&str, Option<u32>, Option<u32>, &str)> {
    let inside = inside.trim();
    let space = inside.find(char::is_whitespace)?;
    let (url, rest) = inside.split_at(space);
    let rest = rest.trim_start().strip_prefix('=')?;
    let size_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let (size, title) = rest.split_at(size_end);
    let (width, height) = size.split_once('x').unwrap_or((size, ""));
    let number = |digits: &str| -> Option<Option<u32>> {
        if digits.is_empty() {
            Some(None)
        } else if digits.bytes().all(|byte| byte.is_ascii_digit()) {
            digits.parse().ok().filter(|value| *value > 0).map(Some)
        } else {
            None
        }
    };
    let (width, height) = (number(width)?, number(height)?);
    if width.is_none() && height.is_none() {
        return None;
    }
    Some((url, width, height, title.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hard_line_breaks(text: &str) -> String {
        crate::rewrite_source(text, false, &|_| false, &|_| None, &|_| None, &[])
    }

    #[test]
    fn soft_breaks_become_hard_breaks() {
        assert_eq!(hard_line_breaks("one\ntwo\nthree"), "one  \ntwo  \nthree");
        assert_eq!(hard_line_breaks("trailing \nspace"), "trailing   \nspace");
        assert_eq!(hard_line_breaks("> quoted\n> lines"), "> quoted  \n> lines");
        assert_eq!(hard_line_breaks("- item\n  more"), "- item  \n  more");
        assert_eq!(hard_line_breaks("crlf\r\nlines"), "crlf  \r\nlines");
        // A backslash here would end up in the link.
        assert_eq!(
            hard_line_breaks("https://example.com/a\nnext"),
            "https://example.com/a  \nnext"
        );
    }

    #[test]
    fn a_numbered_list_starts_on_its_first_line_from_any_number() {
        for (text, split) in [
            ("Steps:\n3. Open\n4. Save", "Steps:\n\n3. Open\n4. Save"),
            ("Steps:\n12. Open", "Steps:\n\n12. Open"),
            ("Steps:\r\n3. Open", "Steps:\r\n\n3. Open"),
            ("> Steps:\n> 3. Open", "> Steps:\n>\n> 3. Open"),
            ("- Steps:\n  3. Open", "- Steps:\n\n  3. Open"),
            (
                "Steps:\n3. Open\nmore\n4. Save",
                "Steps:\n\n3. Open\n\nmore\n\n4. Save",
            ),
        ] {
            assert_eq!(hard_line_breaks(text), split, "{text:?}");
        }
    }

    #[test]
    fn lines_mattermost_reads_as_text_stay_text() {
        for (text, read) in [
            ("Steps:\n3) Open", "Steps:  \n3\\) Open"),
            ("Steps:\n3.Open", "Steps:  \n3.Open"),
            ("Steps:\n3.", "Steps:  \n3\\."),
            ("Steps:\n1234567890. Open", "Steps:  \n1234567890. Open"),
            // Split off, it would be a code block.
            ("Steps:\n    3. Open", "Steps:  \n    3. Open"),
        ] {
            assert_eq!(hard_line_breaks(text), read, "{text:?}");
        }
    }

    #[test]
    fn breaks_that_are_not_soft_stay() {
        for text in [
            "one\n\ntwo",
            "hard  \nbreak",
            "```\ncode\nlines\n```",
            "    indented\n    code",
            "- one\n- two",
            "Steps:\n1. Open\n2. Save",
            "Steps:\n\n3. Open\n4. Save",
            "Steps:\n- milk\n- eggs",
            "Steps:\n```\ncode\n```",
            "# title\ntext",
            "![two\nlines](x.png)",
            "![diagram\n3. step](x.png)",
            "`code\nspan`",
        ] {
            assert_eq!(hard_line_breaks(text), text, "{text:?}");
        }
    }

    #[test]
    fn bold_with_spaces_inside_reads_as_mattermost_shows_it() {
        for (text, fixed) in [
            ("** spaced bold **", "**spaced bold**"),
            ("say **hi ** now", "say **hi** now"),
            ("say ** hi** now", "say **hi** now"),
            ("say**hi **now", "say**hi** now"),
            ("__ under __ line", "__under__ line"),
            ("say __ hi__ now", "say __hi__ now"),
            ("__ hi__ and __ bye __", "__hi__ and __bye__"),
            ("__ a snake__case name__", "__a snake__case name__"),
            (
                "**Release notes\n** 1. Faster search",
                "**Release notes**\n 1\\. Faster search",
            ),
            ("**Plan\n** - ship it", "**Plan**\n \\- ship it"),
            ("**Plan\n** # one", "**Plan**\n \\# one"),
            ("**Plan\n** later", "**Plan**\n later"),
            ("**Plan \n**\nnext", "**Plan**\nnext"),
            ("> ** quoted **", "> **quoted**"),
            ("| a |\n|---|\n| ** cell ** |", "| a |\n|---|\n| **cell** |"),
            ("**één **en", "**één** en"),
        ] {
            assert_eq!(mattermost_strong(text), fixed, "{text:?}");
        }
    }

    #[test]
    fn many_pairs_in_one_paragraph_each_read_bold() {
        for (text, fixed) in [
            ("** a ** b ** c **\n** d", "**a** b **c**\n** d"),
            ("x ** a **\n** b ** y **c", "x **a**\n**b** y **c"),
            ("__ a __ ** b ** __ c", "__a__ **b** __ c"),
        ] {
            assert_eq!(mattermost_strong(text), fixed, "{text:?}");
        }
    }

    #[test]
    fn bold_that_commonmark_reads_or_mattermost_skips_stays() {
        for text in [
            "**bold** and __bold__",
            "**open only",
            "** **",
            "snake__case __name",
            "snake__ case __name",
            "__ hi__there",
            "a\\** b **",
            "`** code **`",
            "```\n** code **\n```",
            "***both***",
            "[** link](x) **",
            "**Note:**text",
        ] {
            assert_eq!(mattermost_strong(text), text, "{text:?}");
        }
    }

    #[test]
    fn the_rewrite_makes_commonmark_see_bold() {
        let text = mattermost_strong("**Release notes\n** 1. Faster search");
        let events: Vec<_> = Parser::new_ext(&text, options()).collect();
        assert!(events.contains(&Event::Start(Tag::Strong)), "{events:?}");
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::Start(Tag::List(_)))),
            "{events:?}"
        );
    }

    #[test]
    fn a_fence_with_text_after_it_closes_an_unclosed_block() {
        assert_eq!(
            close_fences_with_trailing_text(
                "Fixed in\n```\ngit cherry-pick 1a2b3c\n``` #783\nmerged"
            ),
            "Fixed in\n```\ngit cherry-pick 1a2b3c\n```\n#783\nmerged"
        );
        assert_eq!(
            close_fences_with_trailing_text("~~~\na\n~~~ done"),
            "~~~\na\n~~~\ndone"
        );
    }

    /// Each block that never closes ends at its own first such line, and
    /// the text split off a line can open the next block.
    #[test]
    fn every_unclosed_block_is_closed_in_one_reading() {
        for (text, closed) in [
            (
                "```\n``` a\n``` b\n``` c\n``` d",
                "```\n```\na\n``` b\n```\nc\n``` d",
            ),
            (
                "```\n``` a\n```\n``` b\n``` c",
                "```\n``` a\n```\n``` b\n```\nc",
            ),
            (
                "````\n``` a\n```` b\n``` c\n",
                "````\n``` a\n````\nb\n``` c\n",
            ),
            ("```\n``` ~~~ a\n~~~ b\nc", "```\n```\n~~~ a\n~~~\nb\nc"),
            ("```\n  ```  \t a\r\n``` b", "```\n  ```\na\r\n``` b"),
            ("```\n``` ``` a\n``` b", "```\n```\n``` a\n```\nb"),
        ] {
            assert_eq!(close_fences_with_trailing_text(text), closed, "{text:?}");
        }
        let closes_later = "~~~\n~~~ a\n```\n``` b\n~~~~ c\n~~~";
        assert_eq!(close_fences_with_trailing_text(closes_later), closes_later);
    }

    #[test]
    fn fences_that_close_are_left_alone() {
        for text in [
            "```\na\n```",
            "```\n``` not a close\n```",
            "````\n``` shorter\n````",
            "```rust\nfn x() {}\n```\nafter",
            "```\nnever closed",
            "    ``` indented code\n    ``` more",
        ] {
            assert_eq!(close_fences_with_trailing_text(text), text, "{text:?}");
        }
    }

    #[test]
    fn image_sizes_come_out_of_the_source() {
        let (source, sizes) = image_dimensions(
            "![a](https://x.test/a.png =100x50) and ![b](https://x.test/b.png =64 \"Title\")\n![c](c.png =x20)",
        );
        assert_eq!(
            source,
            "![a](https://x.test/a.png) and ![b](https://x.test/b.png \"Title\")\n![c](c.png)"
        );
        let size = |url: &str, width, height| ImageDimensions {
            url: url.to_owned(),
            width,
            height,
        };
        assert_eq!(
            sizes,
            [
                size("https://x.test/a.png", Some(100), Some(50)),
                size("https://x.test/b.png", Some(64), None),
                size("c.png", None, Some(20)),
            ]
        );
        // Parentheses in the address, or in the title, are part of it.
        for (text, url, source) in [
            (
                "![a](https://x.test/Rust_(lang).png =100x50) (new)",
                "https://x.test/Rust_(lang).png",
                "![a](https://x.test/Rust_(lang).png) (new)",
            ),
            (
                "![a](a.png =100x50 \"one (two\") b",
                "a.png",
                "![a](a.png \"one (two\") b",
            ),
        ] {
            assert_eq!(
                image_dimensions(text),
                (source.to_owned(), vec![size(url, Some(100), Some(50))])
            );
        }
    }

    #[test]
    fn other_images_and_code_keep_their_text() {
        for text in [
            "![a](a.png)",
            "![a](a.png \"=100\")",
            "![a](a.png =big)",
            "```\n![a](a.png =10x10)\n```",
            "- one\n\n  - two\n\n    ```\n    ![a](a.png =10x10)\n    ```",
            "write `![a](a.png =10x10)` for a size",
            "so:\n\n    ![a](a.png =10x10)",
        ] {
            assert_eq!(
                image_dimensions(text),
                (text.to_owned(), Vec::new()),
                "{text:?}"
            );
        }
        let (_, sizes) = image_dimensions("````\n```\n````\n![a](a.png =10x10)");
        assert_eq!(sizes.len(), 1, "an image after the block is sized");
        let (text, sizes) = image_dimensions("`![a](a.png =1x1)` is ![b](b.png =2x2)");
        assert_eq!(text, "`![a](a.png =1x1)` is ![b](b.png)");
        assert_eq!(sizes.len(), 1, "an image after inline code is sized");
    }
}
