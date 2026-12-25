//! What a text or code file reads as when Matty shows it itself (#1002), and
//! the name a file goes by (#1497). The desktop and the phone app share it.

/// Larger files open with the system instead.
pub const MAX_BYTES: u64 = 512 * 1024;
/// The preview stops here; the file itself keeps the rest.
pub const MAX_LINES: usize = 2000;

/// The fence language for a file previewed as text, or `None` when the
/// file is not text Matty previews.
pub fn language(path: &std::path::Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "txt" | "log" | "csv" | "tsv" | "ini" | "conf" | "cfg" | "env" | "diff" | "patch" => "",
        "md" | "markdown" => "markdown",
        "rs" => "rust",
        "py" => "python",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "tsx" => "typescript",
        "go" => "go",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => "cpp",
        "cs" => "cs",
        "rb" => "ruby",
        "php" => "php",
        "sh" | "bash" | "zsh" => "bash",
        "sql" => "sql",
        "json" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "xml" | "svg" | "plist" => "xml",
        "html" | "htm" => "html",
        "css" | "scss" => "css",
        "lua" => "lua",
        "dart" => "dart",
        _ => return None,
    })
}

/// Rows a spreadsheet preview shows (#1508): a table draws every cell, so
/// it stops well before [`MAX_LINES`].
const MAX_ROWS: usize = 200;
/// Columns a spreadsheet preview shows; the rest are left out.
pub const MAX_COLUMNS: usize = 20;
/// Characters a cell shows; a longer one ends in "…".
const MAX_CELL_CHARS: usize = 300;
/// The widest a column is laid out for, in characters; longer cells wrap.
const MAX_WIDTH_CHARS: usize = 40;
/// Cells a spreadsheet preview draws: every cell is a text view of its own,
/// and a few thousand make the dialog slow to scroll, so a wide table
/// shows fewer rows.
const MAX_CELLS: usize = 1500;

/// The cell separator for a spreadsheet file previewed as a table
/// (#1508): `,` for `.csv`, a tab for `.tsv`.
pub fn table_delimiter(path: &std::path::Path) -> Option<char> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "csv" => Some(','),
        "tsv" => Some('\t'),
        _ => None,
    }
}

/// The rows of a CSV or TSV text, as RFC 4180 reads them: a field in
/// double quotes may hold the separator, line breaks and `""` for a quote.
/// TSV has no quoting, so there a quote is only a character. Blank lines
/// are skipped. Stops after `limit` rows; the flag says whether there
/// were more.
fn read_rows(text: &str, delimiter: char, limit: usize) -> (Vec<Vec<String>>, bool) {
    const QUOTE: char = '\u{22}';
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                QUOTE if chars.peek() == Some(&QUOTE) => {
                    chars.next();
                    field.push(QUOTE);
                }
                QUOTE => quoted = false,
                _ => field.push(c),
            }
            continue;
        }
        match c {
            QUOTE if field.is_empty() && delimiter != '\t' => quoted = true,
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                let row = std::mem::take(&mut row);
                if row.len() == 1 && row[0].trim().is_empty() {
                    continue;
                }
                rows.push(row);
                if rows.len() > limit {
                    rows.truncate(limit);
                    return (rows, true);
                }
            }
            c if c == delimiter => row.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    let cut = rows.len() > limit;
    rows.truncate(limit);
    (rows, cut)
}

/// A spreadsheet file read for the preview (#1508).
#[derive(Debug)]
pub struct Table {
    /// The rows as a Markdown table, the first row its header.
    pub markdown: String,
    /// Rows shown under the header.
    pub rows: usize,
    /// There are more rows than it shows.
    pub rows_cut: bool,
    /// There are more columns than it shows.
    pub columns_cut: bool,
    /// The widest cell of each shown column, in characters, so the preview
    /// can scroll sideways instead of squeezing a wide table.
    pub widths: Vec<usize>,
}

/// A CSV or TSV text as a Markdown table (#1508); `None` when it does not
/// read as a table of at least two columns.
pub fn table(text: &str, delimiter: char) -> Option<Table> {
    // Excel's "CSV UTF-8" starts with a byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (mut rows, mut rows_cut) = read_rows(text, delimiter, MAX_ROWS + 1);
    let columns = rows.iter().map(Vec::len).max()?;
    if columns < 2 || rows.is_empty() {
        return None;
    }
    let shown = columns.min(MAX_COLUMNS);
    let row_limit = (MAX_CELLS / shown).min(MAX_ROWS) + 1;
    if rows.len() > row_limit {
        rows.truncate(row_limit);
        rows_cut = true;
    }
    let cell = |text: &str| {
        let mut out = String::with_capacity(text.len().min(MAX_CELL_CHARS * 2));
        let mut chars = text.trim().chars();
        for c in chars.by_ref().take(MAX_CELL_CHARS) {
            match c {
                '\n' | '\r' | '\t' => out.push(' '),
                '\\' | '|' | '*' | '_' | '`' | '[' | ']' | '<' | '>' | '#' | '~' | '!' | '&' => {
                    out.push('\\');
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        if chars.next().is_some() {
            out.push('…');
        }
        out.trim().to_string()
    };
    let line = |row: &[String]| {
        let cells: Vec<String> = (0..shown)
            .map(|at| row.get(at).map_or(String::new(), |text| cell(text)))
            .collect();
        format!("| {} |", cells.join(" | "))
    };
    let mut lines = vec![line(&rows[0]), format!("|{}", " --- |".repeat(shown))];
    lines.extend(rows[1..].iter().map(|row| line(row)));
    let widths = (0..shown)
        .map(|at| {
            rows.iter()
                .filter_map(|row| row.get(at))
                .map(|text| text.trim().chars().count().min(MAX_WIDTH_CHARS))
                .max()
                .unwrap_or(0)
        })
        .collect();
    Some(Table {
        markdown: lines.join("\n"),
        rows: rows.len() - 1,
        rows_cut,
        columns_cut: columns > MAX_COLUMNS,
        widths,
    })
}

/// JSON nested deeper than this stays as sent: each level indents every line
/// in it, so a small file of brackets alone would lay out to gigabytes.
const MAX_DEPTH: usize = 64;

/// `text` laid out with two-space indents when it is valid JSON (#1797);
/// `None` otherwise, or when it is laid out that way already. Keys keep
/// their order and numbers their spelling: only the space between tokens
/// changes.
pub fn pretty_json(text: &str) -> Option<String> {
    serde_json::from_str::<serde::de::IgnoredAny>(text).ok()?;
    let mut out = String::with_capacity(text.len() * 2);
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '{' | '[' => {
                // An empty object or array stays on one line.
                while chars.peek().is_some_and(|next| next.is_whitespace()) {
                    chars.next();
                }
                if chars.peek().is_some_and(|next| matches!(next, '}' | ']')) {
                    out.push(c);
                } else {
                    out.push(c);
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return None;
                    }
                    newline(&mut out, depth);
                }
            }
            '}' | ']' => {
                if !matches!(out.chars().last(), Some('{' | '[')) {
                    depth = depth.saturating_sub(1);
                    newline(&mut out, depth);
                }
                out.push(c);
            }
            ',' => {
                out.push(c);
                newline(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    (out.trim() != text.trim()).then_some(out)
}

/// The Markdown that shows `text` as one fenced block, with a fence longer
/// than any run of backticks in it, and whether it was cut short.
pub fn fenced(text: &str, language: &str) -> (String, bool) {
    let lines: Vec<&str> = text.lines().collect();
    let cut = lines.len() > MAX_LINES;
    let body = lines[..lines.len().min(MAX_LINES)].join("\n");
    let fence = matty_markdown::code_fence(&body);
    (format!("{fence}{language}\n{body}\n{fence}"), cut)
}

/// The new name for a file called `old` when the user typed `typed`:
/// trimmed, without path separators, always with the old extension. `None` when nothing changes or nothing is left.
pub fn renamed(old: &str, typed: &str) -> Option<String> {
    let typed: String = typed
        .trim()
        .chars()
        .map(|c| if matches!(c, '/' | '\\') { '_' } else { c })
        .collect();
    let typed = typed.trim_matches('.');
    if typed.is_empty() {
        return None;
    }
    let extension = std::path::Path::new(old)
        .extension()
        .and_then(|extension| extension.to_str());
    // The bytes stay what they were, so the extension does too.
    let name = match extension {
        Some(extension)
            if !typed
                .to_lowercase()
                .ends_with(&format!(".{}", extension.to_lowercase())) =>
        {
            format!("{typed}.{extension}")
        }
        _ => typed.to_string(),
    };
    (name != old).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_is_laid_out_keeping_its_order_and_strings() {
        assert_eq!(
            pretty_json(r#"{"b":1,"a":[1.50,{}],"s":"x, {y}: \"z\"","e":[]}"#).as_deref(),
            Some(
                "{\n  \"b\": 1,\n  \"a\": [\n    1.50,\n    {}\n  ],\n  \"s\": \"x, {y}: \\\"z\\\"\",\n  \"e\": []\n}"
            )
        );
        assert_eq!(pretty_json("{\"a\": 1"), None, "not JSON");
        assert_eq!(pretty_json("{\n  \"a\": 1\n}"), None, "already laid out");
        assert_eq!(pretty_json("3"), None);
        let deep = format!("{}{}", "[".repeat(200_000), "]".repeat(200_000));
        assert_eq!(pretty_json(&deep), None, "too deep");
    }

    #[test]
    fn code_files_have_a_language_and_others_none() {
        assert_eq!(language(std::path::Path::new("main.RS")), Some("rust"));
        assert_eq!(language(std::path::Path::new("notes.txt")), Some(""));
        assert_eq!(language(std::path::Path::new("photo.png")), None);
        assert_eq!(language(std::path::Path::new("Makefile")), None);
    }

    #[test]
    fn csv_reads_as_a_table_with_quotes_and_escapes() {
        let super::Table {
            markdown: table,
            rows_cut,
            columns_cut,
            widths,
            ..
        } = table(
            "name,note,qty\r\nAda,\"says \"\"hi\"\", ok\",2\nBob,a|b *c*\n",
            ',',
        )
        .unwrap();
        assert_eq!(
            table,
            "| name | note | qty |\n| --- | --- | --- |\n| Ada | says \"hi\", ok | 2 |\n| Bob | a\\|b \\*c\\* |  |"
        );
        assert!(!rows_cut && !columns_cut);
        assert_eq!(widths, [4, 13, 3]);
        let table = table_of("a\tb\n1\t2", '\t');
        assert_eq!(table, "| a | b |\n| --- | --- |\n| 1 | 2 |");
        assert!(super::table("just one column\nrow", ',').is_none());
        let long = "a,b\n".repeat(MAX_ROWS + 10);
        let long = super::table(&long, ',').unwrap();
        assert!(long.rows_cut && !long.columns_cut);
        assert_eq!(long.rows, MAX_ROWS);
        let wide = vec!["x"; MAX_COLUMNS + 5].join(",");
        let wide = super::table(&format!("{wide}\n{wide}"), ',').unwrap();
        assert!(!wide.rows_cut && wide.columns_cut);
        assert_eq!(wide.widths.len(), MAX_COLUMNS);
        let many = format!("{}\n", vec!["1"; MAX_COLUMNS].join(",")).repeat(MAX_ROWS);
        let many = super::table(&many, ',').unwrap();
        assert!(many.rows_cut);
        assert!((many.rows + 1) * MAX_COLUMNS <= MAX_CELLS + MAX_COLUMNS);
        let quoted_break = "a,b\n\"line one\nline two\",x\n";
        assert_eq!(
            table_of(quoted_break, ','),
            "| a | b |\n| --- | --- |\n| line one line two | x |"
        );
    }

    #[test]
    fn spreadsheet_quirks_read_sensibly() {
        // A byte order mark, a blank line and an unclosed quote in TSV.
        assert_eq!(
            table_of("\u{feff}\"a,b\",c\n\n1,2\n", ','),
            "| a,b | c |\n| --- | --- |\n| 1 | 2 |"
        );
        assert_eq!(
            table_of("a\tb\n\"x\ty & z\n", '\t'),
            "| a | b |\n| --- | --- |\n| \"x | y \\& z |"
        );
        let long = "x".repeat(MAX_CELL_CHARS + 10);
        let wide = super::table(&format!("a,b\n{long},1"), ',').unwrap();
        assert!(
            wide.markdown
                .contains(&format!("{}…", "x".repeat(MAX_CELL_CHARS)))
        );
        assert_eq!(wide.widths, [MAX_WIDTH_CHARS, 1]);
    }

    fn table_of(text: &str, delimiter: char) -> String {
        super::table(text, delimiter).unwrap().markdown
    }

    #[test]
    fn the_fence_outgrows_backticks_inside() {
        let (source, cut) = fenced("let a = ```b```;", "rust");
        assert!(source.starts_with("````rust\n"));
        assert!(source.ends_with("\n````"));
        assert!(!cut);
        let long = "x\n".repeat(MAX_LINES + 5);
        assert!(fenced(&long, "").1);
    }

    #[test]
    fn a_new_name_always_keeps_the_extension() {
        assert_eq!(
            renamed("image.png", " diagram "),
            Some("diagram.png".into())
        );
        assert_eq!(
            renamed("image.png", "diagram.jpg"),
            Some("diagram.jpg.png".into())
        );
        assert_eq!(
            renamed("image.png", "diagram.PNG"),
            Some("diagram.PNG".into())
        );
        assert_eq!(renamed("notes", "plan"), Some("plan".into()));
        assert_eq!(renamed("a.txt", "x/y"), Some("x_y.txt".into()));
        assert_eq!(renamed("image.png", "image.png"), None);
        assert_eq!(renamed("image.png", "image"), None);
        assert_eq!(renamed("image.png", "  "), None);
        assert_eq!(renamed("image.png", "..."), None);
    }
}
