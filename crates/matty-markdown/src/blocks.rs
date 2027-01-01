//! Lines that Mattermost reads as other blocks than CommonMark does, written
//! so that CommonMark reads them as Mattermost. Its parser is older and
//! simpler: it ends a list at a line of text that isn't indented, nests a
//! list item at any indent, and wants text after a marker. People write for
//! what they see there.

use crate::fence::fence_of;

/// Rewrites the lines of `text` that start, hold or end a block.
pub(crate) fn mattermost_blocks(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut pass = Pass {
        closes: later_fences(&lines),
        lines: &lines,
        out: String::with_capacity(text.len() + 16),
        items: Vec::new(),
        quote: 0,
        fence: None,
        table: false,
        text: false,
    };
    let mut index = 0;
    while index < lines.len() {
        index = pass.line(index);
    }
    pass.out.pop();
    pass.out
}

/// A list item that is open: how far its list was indented past the text
/// around it, how wide its marker was written, and the column its text has in
/// the rewritten message.
#[derive(Clone, Copy)]
struct Item {
    base: usize,
    width: usize,
    column: usize,
}

/// An open code block: its fence, how far that was indented, and how far it
/// is now.
#[derive(Clone, Copy)]
struct Fence {
    mark: char,
    len: usize,
    was: usize,
    now: usize,
}

struct Pass<'a> {
    lines: &'a [&'a str],
    /// The longest fence that could close a block, backticks and tildes, on
    /// a line or after it.
    closes: Vec<[usize; 2]>,
    out: String,
    items: Vec<Item>,
    /// How many `>` the last line had.
    quote: usize,
    fence: Option<Fence>,
    table: bool,
    /// The last line was text that the next one could go on.
    text: bool,
}

fn later_fences(lines: &[&str]) -> Vec<[usize; 2]> {
    let mut closes = vec![[0; 2]; lines.len() + 1];
    for (index, line) in lines.iter().enumerate().rev() {
        closes[index] = closes[index + 1];
        if let Some((mark, len, after)) = fence_of(quoted(line).1, None)
            && after.trim().is_empty()
        {
            let longest = &mut closes[index][usize::from(mark == '~')];
            *longest = (*longest).max(len);
        }
    }
    closes
}

/// `line` in two: its quote markers and the rest.
fn quoted(line: &str) -> (&str, &str) {
    split_quote(line, usize::MAX)
}

/// `line` in two, after at most `depth` quote markers.
fn split_quote(line: &str, depth: usize) -> (&str, &str) {
    let mut at = 0;
    let mut markers = 0;
    while markers < depth
        && let Some(rest) = line[at..].trim_start_matches(' ').strip_prefix('>')
    {
        let indent = line.len() - rest.len() - at - 1;
        if indent > 3 {
            break;
        }
        at = line.len() - rest.strip_prefix(' ').unwrap_or(rest).len();
        markers += 1;
    }
    line.split_at(at)
}

/// How far `line` is indented, with a tab as four spaces, and the rest.
fn indent(line: &str) -> (usize, &str) {
    let rest = line.trim_start_matches([' ', '\t']);
    let columns = line[..line.len() - rest.len()]
        .chars()
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum();
    (columns, rest)
}

/// How many bytes the list marker takes that `line` starts with, and the
/// spaces after it. `1)` is not one in Mattermost.
fn marker(line: &str) -> Option<usize> {
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let marker = match line.as_bytes().get(digits)? {
        b'-' | b'*' | b'+' if digits == 0 => 1,
        b'.' if (1..=9).contains(&digits) => digits + 1,
        _ => return None,
    };
    let rest = &line[marker..];
    let spaces = rest.len() - rest.trim_start_matches(' ').len();
    if spaces == 0 || rest.trim().is_empty() || is_rule(line) {
        return None;
    }
    // More spaces than four indent code within the item.
    Some(marker + if spaces > 4 { 1 } else { spaces })
}

/// Whether `line` is a rule, such as `---` or `* * *`.
fn is_rule(line: &str) -> bool {
    let mark = line.chars().next().unwrap_or(' ');
    matches!(mark, '-' | '*' | '_')
        && line.chars().all(|c| c == mark || c.is_whitespace())
        && line.chars().filter(|&c| c == mark).count() >= 3
}

/// Whether `line` is only what starts a block, with nothing to put in it.
fn is_bare_marker(line: &str) -> bool {
    let line = line.trim_end();
    matches!(line, "-" | "*" | "+" | "=" | ">")
        || (1..=6).contains(&line.len()) && line.bytes().all(|c| c == b'#')
        || line.strip_suffix(['.', ')']).is_some_and(|number| {
            (1..=9).contains(&number.len()) && number.bytes().all(|c| c.is_ascii_digit())
        })
}

/// Whether `line` is the row of dashes under the names of a table.
fn is_table_rule(line: &str) -> bool {
    line.contains('|')
        && line.contains('-')
        && line
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\r'))
}

impl Pass<'_> {
    fn push(&mut self, quote: &str, indent: usize, line: &str) {
        self.out.push_str(quote);
        self.out.extend(std::iter::repeat_n(' ', indent));
        self.out.push_str(line);
        self.out.push('\n');
    }

    /// Ends the block before, within the same quote.
    fn blank(&mut self, quote: &str) {
        self.push(quote.trim_end(), 0, "");
    }

    /// Writes line `index`, and returns the next one to read.
    fn line(&mut self, index: usize) -> usize {
        let line = self.lines[index];
        // Code may have a `>` of its own.
        let most = self.fence.map_or(usize::MAX, |_| self.quote);
        let (quote, body) = split_quote(line, most);
        let depth = quote.matches('>').count();
        if depth != self.quote {
            if self.table {
                self.blank("");
            }
            self.quote = depth;
            self.items.clear();
            (self.fence, self.table, self.text) = (None, false, false);
        }
        let (columns, rest) = indent(body);

        if let Some(fence) = self.fence {
            if fence_of(rest, None).is_some_and(|(mark, len, after)| {
                mark == fence.mark && len >= fence.len && after.trim().is_empty()
            }) {
                self.fence = None;
            }
            if fence.was == fence.now && fence.now < 4 && self.items.is_empty() {
                self.copy(line);
            } else {
                // The code moves along with its fence, and stays in its item.
                self.push(quote, fence.now + columns.saturating_sub(fence.was), rest);
            }
            return index + 1;
        }
        if rest.trim().is_empty() {
            let alone = |line: Option<&&str>| line.is_none_or(|line| quoted(line).0.is_empty());
            if depth > 0
                && self.items.is_empty()
                && alone(index.checked_sub(1).and_then(|at| self.lines.get(at)))
                && alone(self.lines.get(index + 1))
            {
                // A `>` with nothing quoted.
                self.out.push_str(&line.replace('>', "\\>"));
                self.out.push('\n');
            } else {
                self.copy(line);
            }
            (self.table, self.text) = (false, false);
            return index + 1;
        }

        // What the line belongs to: each open item takes its own width off
        // the indent, however little there is.
        let mut level = 0;
        let mut left = columns;
        let bullet = marker(rest);
        while left > 0
            && let Some(item) = self.items.get(level)
            && !(bullet.is_some() && left <= item.base)
        {
            left -= left.min(item.base + item.width);
            level += 1;
        }
        let column = level.checked_sub(1).map_or(0, |at| self.items[at].column);
        let listed = !self.items.is_empty();
        // As it is, CommonMark reads it there too.
        let fits = columns >= column && columns < column + 4;
        let at = if fits { columns } else { column };

        if let Some(width) = bullet.filter(|_| listed || columns < 4) {
            self.items.truncate(level);
            self.items.push(Item {
                base: left,
                width,
                column: at + width,
            });
            if self.table {
                self.blank(quote);
            }
            (self.table, self.text) = (false, true);
            let (bullet, content) = rest.split_at(width);
            if let Some((mark, len, after)) = fence_of(content, Some(0))
                && !(mark == '`' && after.contains('`'))
            {
                if self.closed(index, mark, len) {
                    let now = at + width;
                    self.fence = Some(Fence {
                        mark,
                        len,
                        was: if self.next_indent(index) < now {
                            0
                        } else {
                            now
                        },
                        now,
                    });
                } else {
                    // Never closed, so text, as in Mattermost.
                    self.push(quote, at, &format!("{bullet}{}", escape_fence(content)));
                    return index + 1;
                }
            }
            let inner = if is_bare_marker(content) {
                escape_last(content)
            } else {
                escape_start(content)
            };
            if inner == content && (fits || !listed) {
                self.copy(line);
            } else {
                self.push(quote, at, &format!("{bullet}{inner}"));
            }
            return index + 1;
        }

        let mut at = if listed { at } else { columns };
        if listed {
            if level == 0 {
                // Text that isn't indented is below the list, not more of
                // its last item.
                self.items.clear();
                if self.text {
                    self.blank(quote);
                }
                at = columns;
            } else if level < self.items.len() {
                self.items.truncate(level);
                if self.text {
                    self.blank(quote);
                }
            }
        } else if columns >= 4 {
            self.copy(line);
            return index + 1;
        }

        if let Some((mark, len, after)) = fence_of(rest, None)
            && !(mark == '`' && after.contains('`'))
        {
            return self.fence(index, quote, (columns, at), rest, (mark, len, after));
        }
        if self.table && !rest.contains('|') {
            self.blank(quote);
        }
        self.table = rest.contains('|') && (self.table || is_table_rule(rest));
        self.text = true;

        let neighbour =
            |at: Option<&&str>| at.is_some_and(|line| marker(indent(quoted(line).1).1).is_some());
        let before = index.checked_sub(1).and_then(|at| self.lines.get(at));
        let mut written = if is_bare_marker(rest)
            && !(neighbour(before) || neighbour(self.lines.get(index + 1)))
        {
            escape_last(rest)
        } else {
            escape_start(rest)
        };
        if self
            .lines
            .get(index + 1)
            .is_some_and(|next| !next.trim().is_empty())
            && (written.len() - written.trim_end_matches('\\').len()) % 2 == 1
        {
            // At the end of a line it is a backslash, not a line break.
            written.push('\\');
        }
        if at == columns && written == rest {
            self.copy(line);
        } else {
            self.push(quote, at, &written);
        }
        index + 1
    }

    fn copy(&mut self, line: &str) {
        self.out.push_str(line);
        self.out.push('\n');
    }

    /// How far the line after `index` is indented; 0 when there is none.
    fn next_indent(&self, index: usize) -> usize {
        self.lines.get(index + 1).map_or(0, |line| {
            let (columns, rest) = indent(quoted(line).1);
            if rest.trim().is_empty() { 0 } else { columns }
        })
    }

    /// Whether the code block that line `index` opens is closed later: in a
    /// list, before a line that is out of it again.
    fn closed(&self, index: usize, mark: char, len: usize) -> bool {
        let closes = self.closes[index + 1][usize::from(mark == '~')] >= len;
        if !closes || self.items.is_empty() || self.next_indent(index) == 0 {
            return closes;
        }
        // Code in a list is not that long, and a message could open a
        // block on each of its lines.
        for line in self.lines[index + 1..].iter().take(500) {
            let (columns, rest) = indent(quoted(line).1);
            match fence_of(rest, None) {
                Some((found, found_len, after))
                    if found == mark && found_len >= len && after.trim().is_empty() =>
                {
                    return true;
                }
                _ if columns == 0 && !rest.trim().is_empty() => return false,
                _ => {}
            }
        }
        false
    }

    /// Writes the code block that `rest` of line `index` opens.
    fn fence(
        &mut self,
        index: usize,
        quote: &str,
        (was, now): (usize, usize),
        rest: &str,
        (mark, len, after): (char, usize, &str),
    ) -> usize {
        self.text = false;
        self.table = false;
        if self.closed(index, mark, len) {
            self.fence = Some(Fence {
                mark,
                len,
                was,
                now,
            });
            self.push(quote, now, rest);
            return index + 1;
        }
        let fence: String = std::iter::repeat_n(mark, len).collect();
        let body = &self.lines[index + 1..];
        // ```` ```one ```` to ```` two``` ````: the code ends where its last
        // line does, and what stands beside the first fence is code too.
        let end = body
            .iter()
            .position(|line| line.contains(&fence))
            .filter(|&at| fence_of(quoted(body[at]).1, None).is_none());
        let empty = body.iter().all(|line| quoted(line).1.trim().is_empty());
        // Never closed. What follows is likely the code, and reads better as
        // that than as text, where Mattermost differs. But nothing says
        // where it ends within a list.
        if empty || end.is_none() && !self.items.is_empty() {
            self.text = true;
            self.push(quote, now, &escape_fence(rest));
            return index + 1;
        }
        let first = after.trim();
        let language =
            !first.contains(char::is_whitespace) && (end.is_none() || is_language(first));
        if language {
            self.push(quote, now, rest);
        } else {
            self.push(quote, now, &fence);
            self.push(quote, now, after.trim_end());
        }
        let Some(end) = end else {
            // Never closed: the rest of the message is code.
            self.fence = Some(Fence {
                mark,
                len,
                was,
                now,
            });
            return index + 1;
        };
        for line in &body[..end] {
            self.copy(line);
        }
        let last = quoted(body[end]).1;
        let (code, more) = last.split_once(&fence).unwrap_or((last, ""));
        self.push(quote, 0, code);
        self.push(quote, now, &fence);
        let more = more.trim_start_matches(mark).trim();
        if !more.is_empty() {
            self.text = true;
            self.push(quote, now, more);
        }
        index + end + 2
    }
}

/// The names people write beside a fence most, to tell one from code that
/// starts there.
fn is_language(word: &str) -> bool {
    const NAMES: &[&str] = &[
        "bash",
        "c",
        "cpp",
        "cs",
        "csharp",
        "css",
        "dart",
        "diff",
        "go",
        "graphql",
        "html",
        "ini",
        "java",
        "javascript",
        "js",
        "json",
        "jsx",
        "kotlin",
        "log",
        "lua",
        "makefile",
        "markdown",
        "md",
        "php",
        "powershell",
        "ps1",
        "py",
        "python",
        "rb",
        "ruby",
        "rust",
        "scala",
        "sh",
        "shell",
        "sql",
        "swift",
        "text",
        "toml",
        "ts",
        "tsx",
        "typescript",
        "txt",
        "xml",
        "yaml",
        "yml",
        "zsh",
    ];
    word.is_empty() || NAMES.contains(&word.to_ascii_lowercase().as_str())
}

/// `line`, which starts with a fence, as the text it is.
fn escape_fence(line: &str) -> String {
    let marks = line.len() - line.trim_start_matches(['`', '~']).len();
    let mut out = String::with_capacity(line.len() + marks);
    for mark in line[..marks].chars() {
        out.extend(['\\', mark]);
    }
    out.push_str(&line[marks..]);
    out
}

/// `line`, a marker with nothing after it, with the marker as text.
fn escape_last(line: &str) -> String {
    let end = line.trim_end().len();
    format!("{}\\{}", &line[..end - 1], &line[end - 1..])
}

/// `line` with what CommonMark alone reads at its start as text: `1) one`,
/// `[note]: call`, which would not show at all, and the `#12` of `# #12`.
fn escape_start(line: &str) -> String {
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let rest = &line[digits..];
    if (1..=9).contains(&digits) && rest.starts_with(") ") {
        return format!("{}\\{rest}", &line[..digits]);
    }
    if digits == 0
        && rest.starts_with('[')
        && let Some((_, target)) = rest.split_once("]:")
        && !target.contains("](")
        && !target.contains("://")
        && !target.trim_start().starts_with('/')
    {
        return format!("\\{line}");
    }
    let hashes = line.len() - line.trim_start_matches('#').len();
    let title = line[hashes..].trim_start();
    if (1..=6).contains(&hashes)
        && title.len() < line.len() - hashes
        && title.starts_with('#')
        && !title
            .trim_start_matches('#')
            .starts_with(char::is_alphabetic)
    {
        return format!("{} \\{title}", &line[..hashes]);
    }
    line.to_owned()
}
