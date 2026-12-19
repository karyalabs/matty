//! `NSSpellChecker`, which checks in the languages the user set in System
//! Settings and learns the words they taught it.

use objc2_app_kit::NSSpellChecker;
use objc2_foundation::{NSRange, NSString};

pub(crate) struct Checker {
    /// A document tag of Matty's own, so words ignored here stay here.
    tag: isize,
}

impl Checker {
    pub(crate) fn new() -> Self {
        Self {
            tag: NSSpellChecker::uniqueSpellDocumentTag(),
        }
    }

    pub(crate) fn check(&self, word: &str) -> bool {
        let checker = NSSpellChecker::sharedSpellChecker();
        let word = NSString::from_str(word);
        // `NSNotFound` (as a location past the end) means nothing is wrong.
        let range = checker.checkSpellingOfString_startingAt(&word, 0);
        range.length == 0
    }

    /// Checks a batch of unique words in one joined `NSString` using
    /// `checkSpellingOfString_startingAt`, returning a `Vec<bool>` where
    /// `true` means spelled right.
    pub(crate) fn check_many(&self, words: &[&str]) -> Vec<bool> {
        let mut ok = vec![true; words.len()];
        if words.is_empty() {
            return ok;
        }
        let mut joined = String::new();
        let mut spans = Vec::with_capacity(words.len());
        let mut utf16_offset = 0usize;
        for (i, word) in words.iter().enumerate() {
            if i > 0 {
                joined.push('\n');
                utf16_offset += 1;
            }
            let len = word.encode_utf16().count();
            spans.push((utf16_offset, utf16_offset + len));
            joined.push_str(word);
            utf16_offset += len;
        }
        let checker = NSSpellChecker::sharedSpellChecker();
        let string = NSString::from_str(&joined);
        let total = utf16_offset;
        let mut offset = 0usize;
        let mut cursor = 0usize;
        while offset < total {
            let range = checker.checkSpellingOfString_startingAt(&string, offset as isize);
            if range.length == 0 || range.location < offset || range.location >= total {
                break;
            }
            let end = range.location.saturating_add(range.length);
            while cursor < spans.len() && spans[cursor].1 <= range.location {
                cursor += 1;
            }
            let mut idx = cursor;
            while idx < spans.len() && spans[idx].0 < end {
                ok[idx] = false;
                idx += 1;
            }
            offset = end.max(offset + 1);
        }
        ok
    }

    pub(crate) fn suggestions(&self, word: &str) -> Vec<String> {
        let checker = NSSpellChecker::sharedSpellChecker();
        let string = NSString::from_str(word);
        let range = NSRange::new(0, string.length());
        checker
            .guessesForWordRange_inString_language_inSpellDocumentWithTag(
                range, &string, None, self.tag,
            )
            .map(|guesses| guesses.iter().map(|guess| guess.to_string()).collect())
            .unwrap_or_default()
    }
}
