//! A word-level comparison of two versions of a message, for the edit
//! history's "Show changes" (#1524).

/// What a piece of the comparison is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// In both versions.
    Same,
    /// Only in the newer version.
    Added,
    /// Only in the older version.
    Removed,
}

/// Messages with more words than this on either side are not compared:
/// the comparison takes time and memory in the product of their lengths.
pub const DIFF_MAX_TOKENS: usize = 2000;

/// Words and the whitespace between them, as tokens of their own, so the
/// pieces put back together give the text exactly.
fn tokens(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut start = 0;
    let mut space = None;
    for (at, ch) in text.char_indices() {
        let is_space = ch.is_whitespace();
        if space.is_some_and(|was| was != is_space) {
            tokens.push(&text[start..at]);
            start = at;
        }
        space = Some(is_space);
    }
    if start < text.len() {
        tokens.push(&text[start..]);
    }
    tokens
}

/// How `new` differs from `old`, word by word: the pieces in reading
/// order, each with what happened to it, a removal before the addition
/// that replaced it. Neighbours of one kind are joined. None when either
/// text is too long to compare.
pub fn word_diff(old: &str, new: &str) -> Option<Vec<(Change, String)>> {
    let (old, new) = (tokens(old), tokens(new));
    if old.len() > DIFF_MAX_TOKENS || new.len() > DIFF_MAX_TOKENS {
        return None;
    }
    // Longest common subsequence lengths of every pair of suffixes.
    let width = new.len() + 1;
    let mut common = vec![0u32; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i * width + j] = if old[i] == new[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let mut pieces: Vec<(Change, String)> = Vec::new();
    let mut push = |change: Change, token: &str| match pieces.last_mut() {
        Some((last, text)) if *last == change => text.push_str(token),
        _ => pieces.push((change, token.to_string())),
    };
    let (mut i, mut j) = (0, 0);
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            push(Change::Same, old[i]);
            i += 1;
            j += 1;
        } else if j == new.len()
            || (i < old.len() && common[(i + 1) * width + j] >= common[i * width + j + 1])
        {
            push(Change::Removed, old[i]);
            i += 1;
        } else {
            push(Change::Added, new[j]);
            j += 1;
        }
    }
    Some(pieces)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(pieces: &[(Change, String)]) -> String {
        pieces
            .iter()
            .map(|(change, text)| match change {
                Change::Same => text.clone(),
                Change::Added => format!("{{+{text}+}}"),
                Change::Removed => format!("[-{text}-]"),
            })
            .collect()
    }

    #[test]
    fn changed_words_are_marked_in_place() {
        let pieces = word_diff(
            "Deploy at 5pm on Friday",
            "Deploy at 3pm on Friday, not later",
        )
        .unwrap();
        assert_eq!(
            show(&pieces),
            "Deploy at [-5pm-]{+3pm+} on [-Friday-]{+Friday, not later+}"
        );
        // Both sides read back exactly.
        let old: String = pieces
            .iter()
            .filter(|(change, _)| *change != Change::Added)
            .map(|(_, text)| text.as_str())
            .collect();
        assert_eq!(old, "Deploy at 5pm on Friday");
        assert_eq!(
            show(&word_diff("same\ntext", "same\ntext").unwrap()),
            "same\ntext"
        );
        assert_eq!(show(&word_diff("", "new").unwrap()), "{+new+}");
        assert_eq!(show(&word_diff("gone", "").unwrap()), "[-gone-]");
    }

    #[test]
    fn long_texts_are_not_compared() {
        let long = "word ".repeat(DIFF_MAX_TOKENS);
        assert!(word_diff(&long, "short").is_none());
    }
}
