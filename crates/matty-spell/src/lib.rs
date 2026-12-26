//! Spell checking for the composer (#224): which words of a draft to check,
//! and the platform's checker to check them with. macOS asks
//! `NSSpellChecker`, which follows the user's language settings; Linux
//! reads the Hunspell dictionary for the user's locale.
//!
//! A draft is Markdown, so code, links, mentions, channel links and emoji
//! shortcodes are never checked.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

#[cfg(target_os = "macos")]
mod macos;

const SPELL_CACHE_CAP: usize = 4096;

/// A spell checker: the platform's, or one built from a Hunspell
/// dictionary.
pub struct Speller {
    backend: Backend,
    /// Words the user chose to ignore this session, lowercased.
    ignored: HashSet<String>,
    /// Bounded cache for backend word lookups (never includes `ignored`).
    cache: RefCell<HashMap<String, bool>>,
    /// Corrections worked out ahead of the menu that shows them.
    corrections: RefCell<HashMap<String, Vec<String>>>,
}

/// Works out corrections away from the UI thread: a Hunspell dictionary
/// can take a third of a second for one word.
#[derive(Clone)]
pub struct Corrector(Arc<spellbook::Dictionary>);

impl Corrector {
    /// Every correction for `word`, best first.
    pub fn corrections(&self, word: &str) -> Vec<String> {
        let mut out = Vec::new();
        self.0.suggest(word, &mut out);
        out
    }
}

enum Backend {
    Hunspell(Corrector),
    #[cfg(target_os = "macos")]
    MacOs(macos::Checker),
}

impl Speller {
    /// The system's checker, or `None` where it has none: on Linux, when no
    /// Hunspell dictionary for the user's language is installed.
    pub fn system() -> Option<Self> {
        #[cfg(target_os = "macos")]
        {
            Some(Self::with(Backend::MacOs(macos::Checker)))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let languages = locale_languages(|name| std::env::var(name).ok());
            let (aff, dic) = find_dictionary(&languages, &dictionary_dirs())?;
            Self::from_hunspell(&aff, &dic)
        }
    }

    /// The checker for `language`, an installed Hunspell dictionary's
    /// name (`de_DE`), or the system's when it is not installed. macOS's
    /// checker follows the system's languages.
    pub fn for_language(language: &str) -> Option<Self> {
        #[cfg(not(target_os = "macos"))]
        if let Some((aff, dic)) = find_dictionary(&[language.to_owned()], &dictionary_dirs())
            && let Some(speller) = Self::from_hunspell(&aff, &dic)
        {
            return Some(speller);
        }
        #[cfg(target_os = "macos")]
        let _ = language;
        Self::system()
    }

    /// A checker for a Hunspell dictionary's `.aff` and `.dic` text, or
    /// `None` when they do not read as one.
    pub fn from_hunspell(aff: &str, dic: &str) -> Option<Self> {
        let dictionary = spellbook::Dictionary::new(aff, dic).ok()?;
        Some(Self::with(Backend::Hunspell(Corrector(Arc::new(
            dictionary,
        )))))
    }

    fn with(backend: Backend) -> Self {
        Self {
            backend,
            ignored: HashSet::new(),
            cache: RefCell::new(HashMap::new()),
            corrections: RefCell::new(HashMap::new()),
        }
    }

    fn is_ignored(&self, word: &str) -> bool {
        !self.ignored.is_empty() && self.ignored.contains(&word.to_lowercase())
    }

    fn check_backend(&self, word: &str) -> bool {
        if let Some(&cached) = self.cache.borrow().get(word) {
            return cached;
        }
        let ok = match &self.backend {
            Backend::Hunspell(Corrector(dictionary)) => dictionary.check(word),
            #[cfg(target_os = "macos")]
            Backend::MacOs(checker) => checker.check(word),
        };
        let mut cache = self.cache.borrow_mut();
        if cache.len() >= SPELL_CACHE_CAP {
            cache.clear();
        }
        cache.insert(word.to_owned(), ok);
        ok
    }

    /// Whether `word` is spelled right, or ignored.
    pub fn check(&self, word: &str) -> bool {
        if self.is_ignored(word) {
            return true;
        }
        self.check_backend(word)
    }

    /// The byte ranges of the misspelled words in a Markdown draft.
    pub fn misspelled(&self, text: &str) -> Vec<Range<usize>> {
        // One call to the system for all the new words, not one per word.
        #[cfg(target_os = "macos")]
        if let Backend::MacOs(checker) = &self.backend {
            if self.cache.borrow().len() >= SPELL_CACHE_CAP {
                self.cache.borrow_mut().clear();
            }
            let mut seen = HashSet::new();
            let uncached: Vec<&str> = words(text)
                .map(|range| &text[range])
                .filter(|word| !self.is_ignored(word) && !self.cache.borrow().contains_key(*word))
                .filter(|word| seen.insert(*word))
                .collect();
            let checked = checker.check_many(&uncached);
            let checked = uncached.into_iter().map(str::to_owned).zip(checked);
            self.cache.borrow_mut().extend(checked);
        }
        words(text)
            .filter(|range| !self.check(&text[range.clone()]))
            .collect()
    }

    /// Corrections for `word`, best first, at most `limit`.
    pub fn suggestions(&self, word: &str, limit: usize) -> Vec<String> {
        if let Some(known) = self.corrections.borrow().get(word) {
            return known.iter().take(limit).cloned().collect();
        }
        let mut out = match &self.backend {
            Backend::Hunspell(corrector) => corrector.corrections(word),
            #[cfg(target_os = "macos")]
            Backend::MacOs(checker) => checker.suggestions(word),
        };
        out.truncate(limit);
        out
    }

    /// What to work out `word`'s corrections with ahead of time, or `None`
    /// when they are known or the platform's checker is quick to ask.
    pub fn corrector_for(&self, word: &str) -> Option<Corrector> {
        match &self.backend {
            Backend::Hunspell(corrector) => {
                (!self.corrections.borrow().contains_key(word)).then(|| corrector.clone())
            }
            #[cfg(target_os = "macos")]
            Backend::MacOs(_) => None,
        }
    }

    /// Keeps `word`'s corrections for [`Self::suggestions`].
    pub fn remember_corrections(&self, word: String, corrections: Vec<String>) {
        let mut known = self.corrections.borrow_mut();
        if known.len() >= SPELL_CACHE_CAP {
            known.clear();
        }
        known.insert(word, corrections);
    }

    /// Stops flagging `word` until the app quits.
    pub fn ignore(&mut self, word: &str) {
        self.ignored.insert(word.to_lowercase());
    }
}

/// The byte ranges of the words in a Markdown draft that are worth
/// checking. Left out: code spans and fenced code, links and bare URLs,
/// `@mentions`, `~channel` links, `:emoji:` shortcodes, and words with
/// digits, inner capitals (`camelCase`) or one letter.
pub fn words(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let skipped = merge_spans(skipped_spans(text));
    let mut spans = Vec::new();
    let mut start: Option<usize> = None;
    let mut skip_idx = 0usize;
    let mut chars = text.char_indices().peekable();
    let mut push_if_valid = |range: Range<usize>| {
        while skip_idx < skipped.len() && skipped[skip_idx].end <= range.start {
            skip_idx += 1;
        }
        if skip_idx < skipped.len()
            && skipped[skip_idx].start <= range.start
            && range.end <= skipped[skip_idx].end
        {
            return;
        }
        let word = &text[range.clone()];
        let before = text[..range.start].chars().next_back();
        let after = text[range.end..].chars().next();
        if word.chars().count() > 1
            && !word.chars().any(|ch| ch.is_numeric())
            && !word.chars().skip(1).any(char::is_uppercase)
            && !matches!(before, Some('@' | '~' | ':' | '/' | '.' | '_' | '#'))
            && !matches!(after, Some(':' | '/' | '_' | '@'))
        {
            spans.push(range);
        }
    };
    while let Some((at, ch)) = chars.next() {
        let next = chars.peek().map(|&(_, next)| next);
        let apostrophe = matches!(ch, '\'' | '\u{2019}');
        let inside = ch.is_alphanumeric()
            // An apostrophe joins letters: don't, it's.
            || (apostrophe
                && start.is_some()
                && next.is_some_and(char::is_alphabetic));
        match (inside, start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                push_if_valid(from..at);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start {
        push_if_valid(from..text.len());
    }
    spans.into_iter()
}

fn merge_spans(mut spans: Vec<Range<usize>>) -> Vec<Range<usize>> {
    if spans.len() <= 1 {
        return spans;
    }
    spans.sort_unstable_by_key(|span| (span.start, span.end));
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(spans.len());
    for span in spans {
        if let Some(last) = merged.last_mut()
            && span.start <= last.end
        {
            last.end = last.end.max(span.end);
        } else {
            merged.push(span);
        }
    }
    merged
}

/// Code, link targets and URLs: spans whose words are never checked.
fn skipped_spans(text: &str) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    // Fenced code.
    let mut offset = 0;
    let mut fences = matty_markdown::Fences::new();
    for line in text.split_inclusive('\n') {
        if fences.code_line(line) {
            spans.push(offset..offset + line.len());
        }
        offset += line.len();
    }
    // Code spans, between matching runs of backticks.
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'`' {
            at += 1;
            continue;
        }
        let run = bytes[at..].iter().take_while(|&&b| b == b'`').count();
        let ticks = &text[at..at + run];
        match text[at + run..].find(ticks) {
            Some(close) => {
                spans.push(at..at + run + close + run);
                at += run + close + run;
            }
            None => at += run,
        }
    }
    // Link targets: the `(...)` after `](`.
    let mut from = 0;
    while let Some(found) = text[from..].find("](") {
        let start = from + found + 2;
        let end = text[start..]
            .find(')')
            .map_or(text.len(), |close| start + close);
        spans.push(start..end);
        from = end;
    }
    // Bare URLs, paths, mentions and channel links, up to the next space.
    let mut tok_start: Option<usize> = None;
    let mut check_token = |start: usize, end: usize| {
        let token = &text[start..end];
        // Mentions and channel links run to the end of the token, hyphens
        // and dots included (`~town-square`, `@ana.lee`).
        if token.contains("://")
            || token.starts_with("www.")
            // A link's target is skipped above; its text is still prose.
            || (token.contains('/') && !token.contains("]("))
            || token.starts_with(['@', '~'])
        {
            spans.push(start..end);
        }
    };
    for (at, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some(start) = tok_start.take() {
                check_token(start, at);
            }
        } else if tok_start.is_none() {
            tok_start = Some(at);
        }
    }
    if let Some(start) = tok_start {
        check_token(start, text.len());
    }
    spans
}

/// The languages to look for, best first, from the POSIX locale variables:
/// `de_DE.UTF-8` gives `de_DE`, then `de`; English is the last resort.
pub fn locale_languages(var: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut languages = Vec::new();
    for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        let Some(value) = var(name).filter(|value| !value.is_empty()) else {
            continue;
        };
        let tag = value.split(['.', '@']).next().unwrap_or_default();
        if tag == "C" || tag == "POSIX" || tag.is_empty() {
            continue;
        }
        let tag = tag.replace('-', "_");
        let base = tag.split('_').next().unwrap_or_default().to_string();
        for candidate in [tag, base] {
            if !languages.contains(&candidate) {
                languages.push(candidate);
            }
        }
        break;
    }
    for fallback in ["en_US", "en"] {
        if !languages.iter().any(|language| language == fallback) {
            languages.push(fallback.to_string());
        }
    }
    languages
}

/// The Hunspell dictionaries installed, by name (`en_US`), sorted: what
/// Settings offers to check with. Empty on macOS, whose checker follows
/// the system's languages.
pub fn installed_languages() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        Vec::new()
    }
    #[cfg(not(target_os = "macos"))]
    {
        languages_in(&dictionary_dirs())
    }
}

/// The dictionaries in `dirs` with both an `.aff` and a `.dic` file.
pub fn languages_in(dirs: &[std::path::PathBuf]) -> Vec<String> {
    let mut languages: Vec<String> = dirs
        .iter()
        .flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "dic") && path.with_extension("aff").is_file()
        })
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
        .collect();
    languages.sort();
    languages.dedup();
    languages
}

/// Where Hunspell dictionaries live on Linux.
#[cfg(not(target_os = "macos"))]
fn dictionary_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".local/share"))
        })
        .map(|data| vec![data.join("hunspell")])
        .unwrap_or_default();
    dirs.extend(
        [
            "/usr/share/hunspell",
            "/usr/share/myspell/dicts",
            "/usr/share/myspell",
        ]
        .map(std::path::PathBuf::from),
    );
    dirs
}

/// The first dictionary for `languages` in `dirs`: its `.aff` and `.dic`
/// text. A bare language (`de`) also matches a regional one (`de_DE`).
pub fn find_dictionary(
    languages: &[String],
    dirs: &[std::path::PathBuf],
) -> Option<(String, String)> {
    let read = |path: std::path::PathBuf| -> Option<(String, String)> {
        let aff = std::fs::read(path.with_extension("aff")).ok()?;
        let dic = std::fs::read(path.with_extension("dic")).ok()?;
        let encoding = dictionary_encoding(&aff);
        let decode = |bytes: &[u8]| {
            encoding
                .decode_without_bom_handling_and_without_replacement(bytes)
                .map(std::borrow::Cow::into_owned)
        };
        let decoded = decode(&aff).zip(decode(&dic));
        if decoded.is_none() {
            tracing::warn!(path = %path.display(), "a dictionary is not in the encoding it names");
        }
        decoded
    };
    for language in languages {
        for dir in dirs {
            if let Some(found) = read(dir.join(language)) {
                return Some(found);
            }
            if !language.contains('_') {
                let mut regional: Vec<_> = std::fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| {
                        path.extension().is_some_and(|ext| ext == "dic")
                            && path
                                .file_stem()
                                .and_then(|stem| stem.to_str())
                                .is_some_and(|stem| stem.starts_with(&format!("{language}_")))
                    })
                    .collect();
                regional.sort();
                if let Some(found) = regional.into_iter().find_map(read) {
                    return Some(found);
                }
            }
        }
    }
    None
}

/// The encoding a dictionary's `.aff` file names in its `SET` line, UTF-8
/// without one, or with a name nobody knows.
fn dictionary_encoding(aff: &[u8]) -> &'static encoding_rs::Encoding {
    let Some(name) = aff
        .split(|&byte| byte == b'\n')
        .find_map(|line| line.strip_prefix(b"SET"))
        .filter(|name| name.first().is_some_and(u8::is_ascii_whitespace))
    else {
        return encoding_rs::UTF_8;
    };
    let name = name.trim_ascii();
    // Hunspell's name for the Windows encodings, such as microsoft-cp1251.
    encoding_rs::Encoding::for_label(name.strip_prefix(b"microsoft-").unwrap_or(name))
        .unwrap_or(encoding_rs::UTF_8)
}
