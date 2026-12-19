//! Fenced code blocks found line by line, the way CommonMark reads them,
//! for the passes that scan a message's lines rather than parse it: a
//! fence is three or more backticks or tildes, and only a fence of the same
//! character, at least as long, closes it. So a block opened with ````
//! holds ``` lines as code, as people write when their code has fences.
//!
//! A fence counts at any indent: one in a nested list item sits four or
//! more spaces in, past CommonMark's three for a top-level fence, and these
//! scans do not track list items. A fence-like line in an indented code
//! block reads as a fence too, as it always has here.

/// The fenced block a run of lines is in, if any.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fences {
    /// The open fence's character and length.
    open: Option<(char, usize)>,
}

impl Fences {
    /// Outside any fenced block, as a message starts.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads the next line (with or without its line ending), and says
    /// whether it is code: a fence, or a line inside a fenced block.
    pub fn code_line(&mut self, line: &str) -> bool {
        let fence = fence_of(line, None);
        match (self.open, fence) {
            (Some((mark, len)), Some((found, found_len, after)))
                if found == mark && found_len >= len && after.trim().is_empty() =>
            {
                self.open = None;
                true
            }
            (Some(_), _) => true,
            // A backtick fence's info string holds no backtick: ```a``` is
            // code inline, in a paragraph.
            (None, Some((mark, len, after))) if !(mark == '`' && after.contains('`')) => {
                self.open = Some((mark, len));
                true
            }
            (None, _) => false,
        }
    }

    /// Whether the lines read so far leave a fenced block open.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether `text` ends inside a fenced block it opens and never closes.
    pub fn open_at_end(text: &str) -> bool {
        let mut fences = Self::new();
        for line in text.lines() {
            fences.code_line(line);
        }
        fences.is_open()
    }
}

/// The fence `line` starts with: its character, its length and what
/// follows it, when the line has three or more backticks or tildes after
/// its indent, of at most `max_indent` spaces when given (CommonMark's
/// three for a top-level fence; four make an indented code block).
pub(crate) fn fence_of(line: &str, max_indent: Option<usize>) -> Option<(char, usize, &str)> {
    let line = line.trim_end_matches(['\n', '\r']);
    let indent = match max_indent {
        Some(max) => {
            let indent = line.len() - line.trim_start_matches(' ').len();
            if indent > max {
                return None;
            }
            indent
        }
        None => line.len() - line.trim_start_matches([' ', '\t']).len(),
    };
    let rest = &line[indent..];
    let mark = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let len = rest.len() - rest.trim_start_matches(mark).len();
    (len >= 3).then(|| (mark, len, &rest[len..]))
}

/// A backtick fence that wraps `text` as one code block whatever fences it
/// holds: one backtick longer than its longest run of backticks, and at
/// least three.
pub fn code_fence(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    "`".repeat((longest + 1).max(3))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code_lines(text: &str) -> Vec<bool> {
        let mut fences = Fences::new();
        text.lines().map(|line| fences.code_line(line)).collect()
    }

    #[test]
    fn a_long_fence_holds_shorter_ones() {
        assert_eq!(
            code_lines("````\n```\ninner\n```\n````\nafter"),
            [true, true, true, true, true, false]
        );
        assert_eq!(
            code_lines("~~~~\n~~~\n```\n~~~~~\nafter"),
            [true, true, true, true, false]
        );
    }

    #[test]
    fn only_a_fence_as_long_of_the_same_character_closes() {
        // ``` cannot close ````, so the block runs on, as in CommonMark.
        assert_eq!(code_lines("````\na\n```\nb"), [true, true, true, true]);
        assert!(Fences::open_at_end("````\na\n```\nb"));
        // A longer fence of the same character does.
        assert_eq!(
            code_lines("```\na\n~~~\nb\n````\nc"),
            [true, true, true, true, true, false]
        );
        // A closing fence has nothing after it.
        assert!(Fences::open_at_end("```\na\n``` more\n"));
    }

    #[test]
    fn what_is_not_a_fence() {
        assert_eq!(code_lines("```a``` inline\ntext"), [false, false]);
        assert_eq!(
            fence_of("    ```", Some(3)),
            None,
            "indented code at the top level"
        );
        assert_eq!(code_lines("``\nnot"), [false, false]);
        assert_eq!(
            code_lines("   ```rust\nfn a() {}\n   ```"),
            [true, true, true]
        );
    }

    /// A fence in a nested list item sits four or more spaces in, and the
    /// view reads it as code.
    #[test]
    fn a_fence_in_a_nested_list_is_code() {
        assert_eq!(
            code_lines("- a\n  - b\n    ```\n    code\n    ```\n- c"),
            [false, false, true, true, true, false]
        );
        assert!(Fences::open_at_end(
            "- a\n  - b\n    ````\n    ```\n    code"
        ));
        assert!(Fences::open_at_end("- a\n\t- b\n\t\t~~~\n"));
    }

    #[test]
    fn a_fence_for_any_code() {
        assert_eq!(code_fence("plain"), "```");
        assert_eq!(code_fence("```\nfenced\n```"), "````");
        assert_eq!(code_fence("a ````` run"), "``````");
    }
}
