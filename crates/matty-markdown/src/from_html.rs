//! Formatted text copied from a web page or a document, as Markdown to put
//! in a message: what the clipboard holds as HTML, read the way Mattermost's
//! own app does (its `turndown` rules), without a browser to read it.

use crate::{Inline, code_fence, escape_inline, parse};

/// HTML longer than this pastes as plain text.
const MAX_HTML: usize = 2 * 1024 * 1024;
/// Elements nested deeper than this read as their text.
const MAX_DEPTH: usize = 64;

/// What [`markdown_from_html`] made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pasted {
    /// The Markdown.
    pub markdown: String,
    /// Whether it needs lines of its own: a list, a table, a heading or
    /// more than one paragraph, and not a few words with a link in them.
    pub block: bool,
}

/// `html` as Markdown, or `None` when it has no formatting that Markdown
/// can write, so that plain text pastes as it is.
pub fn markdown_from_html(html: &str) -> Option<Pasted> {
    if html.len() > MAX_HTML {
        return None;
    }
    let mut writer = Writer {
        // Google Docs writes bold as a style of a span, and wraps it all in
        // a `<b>` that is not bold. Elsewhere a span's style is the page's
        // look, and no emphasis.
        styled_spans: html.contains("docs-internal-guid"),
        formatted: false,
    };
    let blocks = writer.blocks(&read(html).children);
    let markdown = join(&blocks);
    if !writer.formatted || markdown.is_empty() {
        return None;
    }
    let block = blocks.len() > 1 || blocks.iter().any(|block| block.kind != Kind::Text);
    Some(Pasted { markdown, block })
}

// What was written.

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A paragraph, or words outside of one.
    Text,
    /// One `<div>` of several, which stand as lines without a gap.
    Line,
    List,
    Other,
}

struct Written {
    text: String,
    kind: Kind,
}

/// `blocks` with an empty line between them, but for lines.
fn join(blocks: &[Written]) -> String {
    let mut out = String::new();
    for (at, block) in blocks.iter().enumerate() {
        if at > 0 {
            let lines = block.kind == Kind::Line && blocks[at - 1].kind == Kind::Line;
            out.push_str(if lines { "\n" } else { "\n\n" });
        }
        out.push_str(&block.text);
    }
    out
}

/// `text` with `first` before its first line and `rest` before the others.
fn indented(text: &str, first: &str, rest: &str) -> String {
    let mut out = String::with_capacity(text.len() + first.len());
    for (at, line) in text.lines().enumerate() {
        if at > 0 {
            out.push('\n');
        }
        let indent = if at == 0 { first } else { rest };
        out.push_str(if line.is_empty() {
            indent.trim_end()
        } else {
            indent
        });
        out.push_str(line);
    }
    out
}

struct Writer {
    styled_spans: bool,
    /// Whether anything was written that plain text has no way to say.
    formatted: bool,
}

impl Writer {
    fn blocks(&mut self, nodes: &[Node]) -> Vec<Written> {
        let mut out = Vec::new();
        let mut words = String::new();
        for node in nodes {
            if node.is_block() {
                flush(&mut words, &mut out);
                self.block(node, &mut out);
            } else {
                self.inline(node, &mut words);
            }
        }
        flush(&mut words, &mut out);
        out
    }

    fn block(&mut self, node: &Node, out: &mut Vec<Written>) {
        let mut push = |text: String, kind| {
            if !text.is_empty() {
                out.push(Written { text, kind });
            }
        };
        match node.tag.as_str() {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let text = self.line(&node.children);
                if !text.is_empty() {
                    self.formatted = true;
                    let level = usize::from(node.tag.as_bytes()[1] - b'0');
                    push(format!("{} {text}", "#".repeat(level)), Kind::Other);
                }
            }
            "hr" => {
                self.formatted = true;
                push("---".into(), Kind::Other);
            }
            "pre" => {
                let code = node.text();
                let code = code.trim_matches('\n');
                if !code.trim().is_empty() {
                    self.formatted = true;
                    push(fenced(code, node.language()), Kind::Other);
                }
            }
            "blockquote" => {
                let quote = join(&self.blocks(&node.children));
                if !quote.is_empty() {
                    self.formatted = true;
                    push(indented(&quote, "> ", "> "), Kind::Other);
                }
            }
            "ul" | "ol" => push(self.list(node), Kind::List),
            "table" => match self.table(node) {
                Some(table) => push(table, Kind::Other),
                // One that only lays a page or a mail out.
                None => out.extend(self.blocks(&node.children)),
            },
            // A card that is one link.
            "a" => {
                let label = self.line(&node.children);
                let mut link = String::new();
                self.link(node, &label, &mut link);
                push(link, Kind::Text);
            }
            // Mattermost's code block: a button and line numbers stand beside
            // the code.
            "div"
                if node.has_class("post-code")
                    && let Some(code) = node.shown_code() =>
            {
                self.formatted = true;
                push(fenced(code.trim_matches('\n'), None), Kind::Other);
            }
            "div" if !node.children.iter().any(Node::is_block) => {
                for mut line in self.blocks(&node.children) {
                    line.kind = Kind::Line;
                    out.push(line);
                }
            }
            _ => out.extend(self.blocks(&node.children)),
        }
    }

    fn list(&mut self, list: &Node) -> String {
        let mut number = (list.tag == "ol").then(|| {
            list.attribute("start")
                .and_then(|start| start.trim().parse::<u32>().ok())
                .unwrap_or(1)
        });
        let mut items: Vec<String> = Vec::new();
        let mut indent = String::new();
        for child in &list.children {
            // Google Docs and Word put a nested list beside its item.
            if matches!(child.tag.as_str(), "ul" | "ol") {
                let nested = self.list(child);
                match items.last_mut() {
                    Some(item) if !nested.is_empty() => {
                        item.push('\n');
                        item.push_str(&indented(&nested, &indent, &indent));
                    }
                    _ if !nested.is_empty() => items.push(nested),
                    _ => {}
                }
                continue;
            }
            let marker = match number.as_mut() {
                Some(number) => {
                    let marker = format!("{number}. ");
                    *number = number.saturating_add(1);
                    marker
                }
                None => "- ".to_string(),
            };
            let task = child.checkbox().map_or("", |checked| match checked {
                true => "[x] ",
                false => "[ ] ",
            });
            let mut text = String::new();
            let mut last = None;
            for block in self.blocks(std::slice::from_ref(child)) {
                if let Some(last) = last {
                    let gap = last == Kind::Text && block.kind == Kind::Text;
                    text.push_str(if gap { "\n\n" } else { "\n" });
                }
                text.push_str(&block.text);
                last = Some(block.kind);
            }
            if text.is_empty() {
                // Spaces between items, or an item with nothing in it.
                if let Some(number) = number.as_mut() {
                    *number = number.saturating_sub(1);
                }
                continue;
            }
            self.formatted = true;
            indent = " ".repeat(marker.len());
            items.push(indented(&text, &format!("{marker}{task}"), &indent));
        }
        items.join("\n")
    }

    /// `None` when the table is no table to a reader: one row or column, or
    /// tables, lists and headings in its cells.
    fn table(&mut self, table: &Node) -> Option<String> {
        let mut rows = Vec::new();
        table.rows(&mut rows);
        let columns = rows.iter().map(|row| row.cells().count()).max()?;
        let laid_out = rows.iter().flat_map(|row| row.cells()).any(|cell| {
            cell.has(&|node| {
                matches!(
                    node.tag.as_str(),
                    "table" | "ul" | "ol" | "h1" | "h2" | "h3" | "pre" | "blockquote"
                )
            })
        });
        // GitHub shows code as a table with a column of line numbers.
        if let Some(code) = table.code_rows(&rows) {
            self.formatted = true;
            return Some(fenced(&code, None));
        }
        if rows.len() < 2 || columns < 2 || laid_out {
            return None;
        }
        self.formatted = true;
        let mut lines = Vec::with_capacity(rows.len() + 1);
        for (at, row) in rows.iter().enumerate() {
            let mut cells: Vec<String> = row
                .cells()
                .map(|cell| self.line(&cell.children).replace('|', "\\|"))
                .collect();
            cells.resize(columns, String::new());
            lines.push(format!("| {} |", cells.join(" | ")));
            if at == 0 {
                lines.push(format!("|{}", " --- |".repeat(columns)));
            }
        }
        Some(lines.join("\n"))
    }

    /// `nodes` on one line, for a heading or a cell.
    fn line(&mut self, nodes: &[Node]) -> String {
        let blocks = self.blocks(nodes);
        let text: Vec<&str> = blocks
            .iter()
            .flat_map(|block| block.text.lines())
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        text.join(" ")
    }

    fn inline(&mut self, node: &Node, out: &mut String) {
        match node.tag.as_str() {
            "" => push_text(&node.words, out),
            "br" => {
                out.truncate(out.trim_end_matches(' ').len());
                out.push('\n');
            }
            "code" | "tt" => {
                let code = node.text();
                let code = code.trim();
                if code.is_empty() {
                    return;
                }
                self.formatted = true;
                if code.contains('\n') {
                    let gap = if out.is_empty() || out.ends_with('\n') {
                        ""
                    } else {
                        "\n"
                    };
                    out.push_str(&format!("{gap}{}\n", fenced(code, node.language())));
                } else {
                    out.push_str(&code_span(code));
                }
            }
            "a" if node.has_class("mention-link") => match node.attribute("data-channel-mention") {
                Some(channel) => out.push_str(&format!("~{channel}")),
                None => push_text(&node.text(), out),
            },
            "a" => {
                let mut label = String::new();
                for child in &node.children {
                    self.inline(child, &mut label);
                }
                self.link(node, &label, out);
            }
            "img" => self.image(node, out),
            // Mattermost shows a person's name, and writes the username.
            _ if let Some(username) = node.attribute("data-mention") => {
                out.push_str(&format!("@{username}"));
            }
            _ => {
                let mut inner = String::new();
                for child in &node.children {
                    self.inline(child, &mut inner);
                }
                let mut marks = Vec::new();
                match node.tag.as_str() {
                    "b" | "strong" if !node.styled("font-weight", &["normal", "400"]) => {
                        marks.push("**");
                    }
                    "i" | "em" if !node.styled("font-style", &["normal"]) => marks.push("*"),
                    "s" | "del" | "strike" => marks.push("~~"),
                    "span" if self.styled_spans => {
                        if node.styled("font-weight", &["bold", "600", "700", "800", "900"]) {
                            marks.push("**");
                        }
                        if node.styled("font-style", &["italic"]) {
                            marks.push("*");
                        }
                        if node.styled("text-decoration", &["line-through"]) {
                            marks.push("~~");
                        }
                    }
                    _ => {}
                }
                self.marked(&inner, &marks, out);
            }
        }
    }

    /// `text` between `marks`, with the spaces at its ends outside of them:
    /// `** a**` is not bold.
    fn marked(&mut self, text: &str, marks: &[&str], out: &mut String) {
        let words = text.trim();
        let marks: Vec<&str> = marks
            .iter()
            .filter(|mark| !(words.starts_with(**mark) && words.ends_with(**mark)))
            .copied()
            .collect();
        if words.is_empty() || marks.is_empty() {
            push_spaced(text, out);
            return;
        }
        self.formatted = true;
        let start = text.len() - text.trim_start().len();
        push_spaced(&text[..start], out);
        // Marks do not reach over a line break everywhere.
        for (at, line) in words.split('\n').enumerate() {
            if at > 0 {
                out.push('\n');
            }
            if !line.trim().is_empty() {
                out.push_str(&marks.concat());
                out.push_str(line.trim());
                out.extend(marks.iter().rev().copied());
            }
        }
        out.push_str(&text[start + words.len()..]);
    }

    /// `label`, which is what `node` shows, as a link to where it goes.
    fn link(&mut self, node: &Node, label: &str, out: &mut String) {
        let href = node.attribute("href").unwrap_or_default().trim();
        let scheme = href.split(':').next().unwrap_or_default();
        let opens = ["http", "https", "mailto"]
            .iter()
            .any(|known| scheme.eq_ignore_ascii_case(known));
        let text = label.split_whitespace().collect::<Vec<_>>().join(" ");
        // A part of the page, a script, or a picture of its own.
        if !opens || text.is_empty() || text.contains("![") {
            push_spaced(label, out);
            return;
        }
        self.formatted = true;
        let start = label.len() - label.trim_start().len();
        push_spaced(&label[..start], out);
        let plain = node.text();
        let plain = plain.trim();
        if plain == href || href.strip_prefix("mailto:") == Some(plain) {
            out.push_str(plain);
        } else {
            // Words alone may hold a bracket, a link's label may not.
            let text = if text.contains(['[', ']']) && !text.contains('\\') {
                text.replace('[', "\\[").replace(']', "\\]")
            } else {
                text
            };
            out.push_str(&format!("[{text}]({})", address(href)));
        }
        out.push_str(&label[start + label.trim().len()..]);
    }

    fn image(&mut self, node: &Node, out: &mut String) {
        let alt = node.attribute("alt").unwrap_or_default().trim();
        let source = node.attribute("src").unwrap_or_default().trim();
        // An emoji drawn as a picture, or a picture only the page can show.
        let symbol = !alt.is_empty() && alt.chars().count() <= 8 && !alt.is_ascii();
        if symbol || !(source.starts_with("https://") || source.starts_with("http://")) {
            push_text(alt, out);
            return;
        }
        self.formatted = true;
        let alt = alt.split_whitespace().collect::<Vec<_>>().join(" ");
        out.push_str(&format!("![{}]({})", escape_inline(&alt), address(source)));
    }
}

/// Ends the paragraph `words`.
fn flush(words: &mut String, out: &mut Vec<Written>) {
    let text = std::mem::take(words);
    let text: Vec<&str> = text.trim().lines().collect();
    if text.iter().all(|line| line.trim().is_empty()) {
        return;
    }
    let text = text.join("\n");
    // Words that begin as a list, a quote or a heading does.
    let text = match text.as_bytes() {
        [b'#' | b'>' | b'-' | b'+', ..] if starts_block(&text) => format!("\\{text}"),
        _ => match text.split_once(['.', ')']) {
            Some((number, _))
                if !number.is_empty()
                    && number.bytes().all(|byte| byte.is_ascii_digit())
                    && starts_block(&text) =>
            {
                format!("{number}\\{}", &text[number.len()..])
            }
            _ => text,
        },
    };
    out.push(Written {
        text,
        kind: Kind::Text,
    });
}

fn starts_block(text: &str) -> bool {
    let line = text.lines().next().unwrap_or_default();
    !matches!(parse(line).blocks.first(), Some(crate::Block::Paragraph(_)))
}

/// Adds the words of `text`, each run of spaces as one. Characters that
/// Markdown would read are escaped where it would.
fn push_text(text: &str, out: &mut String) {
    let mut words = String::with_capacity(text.len());
    for character in text.chars() {
        let space = character.is_whitespace();
        if !space {
            words.push(character);
        } else if !words.ends_with(' ') {
            words.push(' ');
        }
    }
    let trimmed = words.trim();
    let literal = !trimmed.contains(['\\', '*', '_', '`', '[', ']', '~', '<', '&', '$'])
        || matches!(
            parse(trimmed).blocks.as_slice(),
            [crate::Block::Paragraph(read)]
                if matches!(read.as_slice(), [Inline::Text(read)] if read == trimmed)
        );
    if literal {
        push_spaced(&words, out);
    } else {
        push_spaced(&escape_inline(&words), out);
    }
}

/// Adds `text`, but not a second space.
fn push_spaced(text: &str, out: &mut String) {
    if out.ends_with([' ', '\n']) {
        out.push_str(text.trim_start_matches(' '));
    } else {
        out.push_str(text);
    }
}

fn code_span(code: &str) -> String {
    let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let ticks = "`".repeat(longest + 1);
    if longest > 0 {
        format!("{ticks} {code} {ticks}")
    } else {
        format!("{ticks}{code}{ticks}")
    }
}

fn fenced(code: &str, language: Option<&str>) -> String {
    let fence = code_fence(code);
    format!("{fence}{}\n{code}\n{fence}", language.unwrap_or_default())
}

/// `href` as a link's address takes it.
fn address(href: &str) -> String {
    href.replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
        .replace('<', "%3C")
        .replace('>', "%3E")
}

// What was read.

/// An element, or the words between elements, which have no tag.
#[derive(Default)]
struct Node {
    tag: String,
    attributes: Vec<(String, String)>,
    children: Vec<Node>,
    words: String,
    /// Whether it or something in it is a block, kept so that looking does
    /// not walk the tree again at every level.
    holds_block: bool,
}

/// Elements with no end.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "wbr",
];
/// Elements whose words nobody reads.
const HIDDEN: &[&str] = &[
    "head", "script", "style", "title", "template", "svg", "noscript", "button", "select",
    "textarea",
];
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "caption",
    "center",
    "dd",
    "details",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "html",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "ul",
];

impl Node {
    fn is_block(&self) -> bool {
        self.holds_block
    }

    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value.as_str())
    }

    /// Whether the element's own style sets `property` to one of `values`.
    fn styled(&self, property: &str, values: &[&str]) -> bool {
        self.attribute("style").is_some_and(|style| {
            style.split(';').any(|rule| {
                rule.split_once(':').is_some_and(|(name, value)| {
                    name.trim().eq_ignore_ascii_case(property)
                        && value
                            .split_whitespace()
                            .any(|value| values.contains(&value))
                })
            })
        })
    }

    fn has_class(&self, wanted: &str) -> bool {
        self.attribute("class")
            .is_some_and(|class| class.split_whitespace().any(|class| class == wanted))
    }

    /// The code in Mattermost's code block, which may draw each line as an
    /// element of its own.
    fn shown_code(&self) -> Option<String> {
        fn lines(node: &Node, out: &mut Vec<String>) {
            for child in &node.children {
                if child.has_class("post-code__line") {
                    out.push(child.text());
                } else {
                    lines(child, out);
                }
            }
        }
        let mut drawn = Vec::new();
        lines(self, &mut drawn);
        if !drawn.is_empty() {
            return Some(drawn.join("\n"));
        }
        self.first("code").map(Node::text)
    }

    fn first(&self, tag: &str) -> Option<&Node> {
        self.children.iter().find_map(|child| {
            if child.tag == tag {
                Some(child)
            } else {
                child.first(tag)
            }
        })
    }

    fn has(&self, wanted: &dyn Fn(&Node) -> bool) -> bool {
        self.children
            .iter()
            .any(|child| wanted(child) || child.has(wanted))
    }

    /// The words as they are, line breaks too.
    fn text(&self) -> String {
        fn add(node: &Node, out: &mut String) {
            if node.tag == "br" {
                out.push('\n');
            }
            out.push_str(&node.words.replace('\u{a0}', " "));
            for child in &node.children {
                // Some pages draw each line of code as a block.
                if child.tag == "div" && !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                add(child, out);
            }
        }
        let mut out = String::new();
        add(self, &mut out);
        out
    }

    /// The language that a page's highlighter names in a class.
    fn language(&self) -> Option<&str> {
        let own = self.attribute("class").and_then(|class| {
            class.split_whitespace().find_map(|class| {
                class
                    .strip_prefix("language-")
                    .or_else(|| class.strip_prefix("lang-"))
                    .or_else(|| class.strip_prefix("highlight-source-"))
            })
        });
        own.filter(|name| {
            !name.is_empty()
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"+-#_".contains(&byte))
        })
        .or_else(|| self.children.iter().find_map(Node::language))
    }

    /// Whether a list item begins with a box to tick, and its state.
    fn checkbox(&self) -> Option<bool> {
        for child in &self.children {
            if child.tag == "input" {
                return (child.attribute("type") == Some("checkbox"))
                    .then(|| child.attribute("checked").is_some());
            }
            if matches!(child.tag.as_str(), "ul" | "ol") {
                return None;
            }
            if let Some(checked) = child.checkbox() {
                return Some(checked);
            }
            if !child.words.trim().is_empty() {
                return None;
            }
        }
        None
    }

    fn rows<'a>(&'a self, out: &mut Vec<&'a Node>) {
        for child in &self.children {
            match child.tag.as_str() {
                "tr" if child.cells().next().is_some() => out.push(child),
                "thead" | "tbody" | "tfoot" => child.rows(out),
                _ => {}
            }
        }
    }

    fn cells(&self) -> impl Iterator<Item = &Node> {
        self.children
            .iter()
            .filter(|child| matches!(child.tag.as_str(), "td" | "th"))
    }

    /// The code of a table that GitHub lays a file or a change out in.
    fn code_rows(&self, rows: &[&Node]) -> Option<String> {
        let code = |class: &str| {
            class.split_whitespace().any(|class| {
                ["js-file-", "blob-", "diff-"]
                    .iter()
                    .any(|own| class.starts_with(own))
            })
        };
        if !self.attribute("class").is_some_and(code) {
            return None;
        }
        let lines: Vec<String> = rows
            .iter()
            .filter_map(|row| row.cells().last())
            .map(|cell| cell.text().trim_end().trim_start_matches('\n').to_string())
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }
}

/// Reads `html` into one element that holds all of it. Browsers write what
/// they copy in full, and the rest is forgiven: an end without a start is
/// skipped, and what was left open ends with its parent.
fn read(html: &str) -> Node {
    let mut open: Vec<Node> = vec![Node::default()];
    let mut rest = html;
    // Elements too deep to keep that are open now.
    let mut deeper = 0usize;
    while !rest.is_empty() {
        let tag_at = rest.find('<').unwrap_or(rest.len());
        if tag_at > 0 {
            add_words(&mut open, &rest[..tag_at]);
            rest = &rest[tag_at..];
            continue;
        }
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let next = rest[1..].chars().next().unwrap_or(' ');
        if next == '!' || next == '?' {
            rest = rest.find('>').map_or("", |end| &rest[end + 1..]);
            continue;
        }
        if next != '/' && !next.is_ascii_alphabetic() {
            add_words(&mut open, "<");
            rest = &rest[1..];
            continue;
        }
        let (tag, attributes, closes, after) = read_tag(&rest[1..]);
        rest = after;
        if next == '/' {
            if deeper > 0 {
                deeper -= 1;
            } else if let Some(at) = open.iter().rposition(|node| node.tag == tag)
                && at > 0
            {
                close(&mut open, at);
            }
            continue;
        }
        if HIDDEN.contains(&tag.as_str()) {
            if !closes {
                rest = skip_element(rest, &tag);
            }
            continue;
        }
        if deeper == 0 {
            end_implied(&mut open, &tag);
        }
        let void = closes || VOID.contains(&tag.as_str());
        if open.len() > MAX_DEPTH {
            deeper += usize::from(!void);
            continue;
        }
        open.push(Node {
            holds_block: BLOCKS.contains(&tag.as_str()),
            tag,
            attributes,
            ..Node::default()
        });
        if void {
            let at = open.len() - 1;
            close(&mut open, at);
        }
    }
    close(&mut open, 1);
    open.pop().unwrap_or_default()
}

/// Ends the elements from `open[at]` on.
fn close(open: &mut Vec<Node>, at: usize) {
    while open.len() > at.max(1) {
        if let Some(node) = open.pop()
            && let Some(parent) = open.last_mut()
        {
            parent.holds_block |= node.holds_block;
            parent.children.push(node);
        }
    }
}

/// Ends the item, paragraph, row or cell that a new `tag` ends by coming.
fn end_implied(open: &mut Vec<Node>, tag: &str) {
    let (ends, within): (&[&str], &[&str]) = match tag {
        "li" => (&["li"], &["ul", "ol"]),
        "tr" => (&["tr"], &["table"]),
        "td" | "th" => (&["td", "th"], &["tr", "table"]),
        "dt" | "dd" => (&["dt", "dd"], &["dl"]),
        _ if BLOCKS.contains(&tag) => (&["p"], &["li", "td", "th", "div", "blockquote"]),
        _ => return,
    };
    let found = open
        .iter()
        .rposition(|node| ends.contains(&node.tag.as_str()) || within.contains(&node.tag.as_str()));
    if let Some(at) = found
        && ends.contains(&open[at].tag.as_str())
    {
        close(open, at);
    }
}

fn add_words(open: &mut [Node], raw: &str) {
    let words = unescape(raw);
    let kept = open
        .iter()
        .any(|node| matches!(node.tag.as_str(), "pre" | "code" | "tt"));
    let Some(parent) = open.last_mut() else {
        return;
    };
    // The line breaks between the tags of a list or a table.
    let between = matches!(
        parent.tag.as_str(),
        "ul" | "ol" | "table" | "tbody" | "thead" | "tfoot" | "tr"
    );
    if between && !kept && words.trim().is_empty() {
        return;
    }
    parent.children.push(Node {
        words,
        ..Node::default()
    });
}

/// The tag that `text` starts with, after its `<`: its name, attributes,
/// whether it ends itself, and the text after it.
fn read_tag(text: &str) -> (String, Vec<(String, String)>, bool, &str) {
    let text = text.strip_prefix('/').unwrap_or(text);
    let name_end = text
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(text.len());
    let name = text[..name_end].to_ascii_lowercase();
    let mut rest = &text[name_end..];
    let mut attributes = Vec::new();
    let mut closes = false;
    loop {
        rest = rest.trim_start();
        let Some(first) = rest.chars().next() else {
            return (name, attributes, closes, "");
        };
        if first == '>' {
            return (name, attributes, closes, &rest[1..]);
        }
        if first == '/' {
            closes = rest[1..].starts_with('>');
            rest = &rest[1..];
            continue;
        }
        // At least one character, so that this always moves on.
        let end = rest
            .char_indices()
            .skip(1)
            .find(|(_, c)| c.is_whitespace() || matches!(c, '=' | '>' | '/'))
            .map_or(rest.len(), |(at, _)| at);
        let key = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''));
            if let Some(quote) = quote {
                let inner = &after[1..];
                let end = inner.find(quote).unwrap_or(inner.len());
                value = &inner[..end];
                rest = inner.get(end + 1..).unwrap_or_default();
            } else {
                let end = after
                    .find(|c: char| c.is_whitespace() || c == '>')
                    .unwrap_or(after.len());
                value = &after[..end];
                rest = &after[end..];
            }
        }
        if matches!(
            key.as_str(),
            "href"
                | "src"
                | "alt"
                | "style"
                | "class"
                | "start"
                | "type"
                | "checked"
                | "data-mention"
                | "data-channel-mention"
        ) {
            attributes.push((key, unescape(value)));
        }
    }
}

/// `rest` after the end of a hidden element that just began.
fn skip_element<'a>(rest: &'a str, tag: &str) -> &'a str {
    let mut from = 0;
    while let Some(found) = rest[from..].find("</") {
        let at = from + found + 2;
        let ends = rest
            .get(at..at + tag.len())
            .is_some_and(|name| name.eq_ignore_ascii_case(tag));
        if ends {
            return rest[at..].find('>').map_or("", |end| &rest[at + end + 1..]);
        }
        from = at;
    }
    ""
}

/// `text` with its character references read. Browsers write only a few of
/// them; the others here are common in what other programs copy.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // A reference's name is short: no need to look far for its end.
        let end = rest.bytes().take(10).position(|byte| byte == b';');
        let character = end.and_then(|end| {
            let name = &rest[1..end];
            if let Some(number) = name.strip_prefix('#') {
                let number = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => number.parse().ok()?,
                };
                return char::from_u32(number).filter(|c| *c != '\0');
            }
            Some(match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                "ndash" => '–',
                "mdash" => '—',
                "hellip" => '…',
                "lsquo" => '‘',
                "rsquo" => '’',
                "ldquo" => '“',
                "rdquo" => '”',
                "bull" => '•',
                "middot" => '·',
                "copy" => '©',
                "reg" => '®',
                "trade" => '™',
                _ => return None,
            })
        });
        match (character, end) {
            (Some(character), Some(end)) => {
                out.push(character);
                rest = &rest[end + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
