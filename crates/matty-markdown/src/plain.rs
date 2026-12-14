//! A plain-text rendering of a [`Document`], for "Copy text": the words
//! without the markup, one blank line between blocks.

use crate::{Block, Document, Inline, ListItem};

/// Renders `document` as plain text: formatting dropped, links reduced to
/// their labels, code kept as written, list items one per line.
pub fn to_plain(document: &Document) -> String {
    let mut out = String::new();
    for block in &document.blocks {
        block_plain(block, &mut out);
    }
    let trimmed = out.trim_end();
    out.truncate(trimmed.len());
    out
}

/// The document's tables as tab-separated rows, for pasting into a
/// spreadsheet: one line per row, a blank line between tables, tabs and
/// line breaks inside a cell turned into spaces. `None` without a table.
pub fn tables_tsv(document: &Document) -> Option<String> {
    let mut tables = Vec::new();
    collect_tables(&document.blocks, &mut tables);
    (!tables.is_empty()).then(|| tables.join("\n\n"))
}

/// The web addresses the message links to, in reading order and once
/// each: written links, bare URLs and emails' `mailto:`, not the app's own
/// mention and channel links. Links in code are not links.
pub fn web_links(document: &Document) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    each_link(&document.blocks, &mut |url, _| {
        let web = ["http://", "https://", "mailto:"]
            .iter()
            .any(|scheme| url.starts_with(scheme));
        if web && !out.iter().any(|seen| seen == url) {
            out.push(url.to_string());
        }
    });
    out
}

/// Each link's address with its label as plain text, in reading order,
/// for telling a label that names one site from a link to another.
pub fn link_labels(document: &Document) -> Vec<(String, String)> {
    let mut out = Vec::new();
    each_link(&document.blocks, &mut |url, children| {
        let mut label = String::new();
        inlines_plain(children, &mut label);
        out.push((url.to_string(), label));
    });
    out
}

/// Calls `found` with every link outside code, outer links first.
fn each_link(blocks: &[Block], found: &mut dyn FnMut(&str, &[Inline])) {
    fn inlines(items: &[Inline], found: &mut dyn FnMut(&str, &[Inline])) {
        for inline in items {
            match inline {
                Inline::Link { url, children, .. } => {
                    found(url, children);
                    inlines(children, found);
                }
                Inline::Emphasis(children)
                | Inline::Strong(children)
                | Inline::Strikethrough(children) => inlines(children, found),
                _ => {}
            }
        }
    }
    for block in blocks {
        match block {
            Block::Paragraph(content) | Block::Heading { content, .. } => inlines(content, found),
            Block::BlockQuote(children) => each_link(children, found),
            Block::List { items, .. } => {
                for item in items {
                    each_link(&item.blocks, found);
                }
            }
            Block::Table { header, rows, .. } => {
                for cell in header.iter().chain(rows.iter().flatten()) {
                    inlines(cell, found);
                }
            }
            Block::CodeBlock { .. } | Block::ThematicBreak => {}
        }
    }
}

fn collect_tables(blocks: &[Block], tables: &mut Vec<String>) {
    for block in blocks {
        match block {
            Block::Table { header, rows, .. } => {
                let lines: Vec<String> = std::iter::once(header)
                    .chain(rows)
                    .map(|cells| {
                        cells
                            .iter()
                            .map(|cell| {
                                let mut text = String::new();
                                inlines_plain(cell, &mut text);
                                spreadsheet_safe(
                                    text.split(['\t', '\n', '\r'])
                                        .collect::<Vec<_>>()
                                        .join(" ")
                                        .trim(),
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\t")
                    })
                    .collect();
                tables.push(lines.join("\n"));
            }
            Block::BlockQuote(blocks) => collect_tables(blocks, tables),
            Block::List { items, .. } => {
                for item in items {
                    collect_tables(&item.blocks, tables);
                }
            }
            _ => {}
        }
    }
}

/// A cell a spreadsheet would run as a formula (`=`, `@`, or `+` and `-`
/// before something other than a number) with a `'` in front, so it pastes
/// as the text it is. Negative numbers stay numbers.
fn spreadsheet_safe(cell: &str) -> String {
    let mut chars = cell.chars();
    let formula = match chars.next() {
        Some('=' | '@') => true,
        Some('+' | '-') => !chars.next().is_some_and(|c| c.is_ascii_digit() || c == '.'),
        _ => false,
    };
    if formula {
        format!("'{cell}")
    } else {
        cell.to_string()
    }
}

fn block_plain(block: &Block, out: &mut String) {
    match block {
        Block::Paragraph(inlines)
        | Block::Heading {
            content: inlines, ..
        } => {
            inlines_plain(inlines, out);
            out.push_str("\n\n");
        }
        Block::CodeBlock { code, .. } => {
            out.push_str(code);
            if !code.ends_with('\n') {
                out.push('\n');
            }
            out.push('\n');
        }
        Block::BlockQuote(blocks) => {
            for block in blocks {
                block_plain(block, out);
            }
        }
        Block::List { start, items } => {
            for (index, item) in items.iter().enumerate() {
                match start {
                    Some(first) => {
                        out.push_str(&format!("{}. ", first + index as u64));
                    }
                    None => out.push_str("- "),
                }
                item_plain(item, out);
            }
            out.push('\n');
        }
        Block::Table { header, rows, .. } => {
            for cells in std::iter::once(header).chain(rows) {
                for (index, cell) in cells.iter().enumerate() {
                    if index > 0 {
                        out.push_str(" | ");
                    }
                    inlines_plain(cell, out);
                }
                out.push('\n');
            }
            out.push('\n');
        }
        Block::ThematicBreak => out.push_str("---\n\n"),
    }
}

fn item_plain(item: &ListItem, out: &mut String) {
    match item.checked {
        Some(true) => out.push_str("[x] "),
        Some(false) => out.push_str("[ ] "),
        None => {}
    }
    match item.blocks.as_slice() {
        [Block::Paragraph(inlines)] => {
            inlines_plain(inlines, out);
            out.push('\n');
        }
        blocks => {
            let mut inner = String::new();
            for block in blocks {
                block_plain(block, &mut inner);
            }
            out.push_str(inner.trim_end());
            out.push('\n');
        }
    }
}

fn inlines_plain(inlines: &[Inline], out: &mut String) {
    for inline in inlines {
        match inline {
            Inline::Text(text) | Inline::Code(text) | Inline::Math(text) => out.push_str(text),
            Inline::Emphasis(children)
            | Inline::Strong(children)
            | Inline::Strikethrough(children) => inlines_plain(children, out),
            Inline::Link { url, children, .. } => {
                if children.is_empty() {
                    out.push_str(url);
                } else {
                    inlines_plain(children, out);
                }
            }
            Inline::Image { url, alt, .. } => out.push_str(if alt.is_empty() { url } else { alt }),
            Inline::SoftBreak | Inline::HardBreak => out.push('\n'),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{tables_tsv, to_plain, web_links};
    use crate::parse;

    #[test]
    fn drops_markup_and_keeps_structure() {
        let text = "Hello **world**, see [the doc](https://x.test/d).\n\n- one\n- [x] two\n\n```rust\nlet a = 1;\n```\n\n> quoted *text*";
        assert_eq!(
            to_plain(&parse(text)),
            "Hello world, see the doc.\n\n- one\n- [x] two\n\nlet a = 1;\n\nquoted text"
        );
    }

    #[test]
    fn numbered_lists_count_from_their_start() {
        assert_eq!(to_plain(&parse("3. c\n4. d")), "3. c\n4. d");
    }

    #[test]
    fn tables_become_tab_separated_rows() {
        let text = "Intro\n\n| Name | **Score** |\n|---|--:|\n| Ada | 10 |\n| [Bob](https://x.test) | `7` |\n\n> | A |\n> |---|\n> | b |";
        assert_eq!(
            tables_tsv(&parse(text)).as_deref(),
            Some("Name\tScore\nAda\t10\nBob\t7\n\nA\nb")
        );
        assert_eq!(tables_tsv(&parse("no | table here")), None);
        assert_eq!(
            tables_tsv(&parse(
                "| A | B |\n|---|---|\n| =SUM(1) | -3 |\n| -x | @me |"
            ))
            .as_deref(),
            Some("A\tB\n'=SUM(1)\t-3\n'-x\t'@me")
        );
    }

    #[test]
    fn web_links_in_reading_order_without_code_or_mentions() {
        let document = parse(
            "See [the docs](https://example.com/docs) and https://example.org.\n\n\
             `https://in.code` @ada.lovelace\n\n> again https://example.com/docs",
        );
        assert_eq!(
            web_links(&document),
            ["https://example.com/docs", "https://example.org"]
        );
    }
}
