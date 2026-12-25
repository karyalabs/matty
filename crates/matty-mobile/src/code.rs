//! What each piece of code is, by the grammars the desktop colors code with.
//! They are regular expressions that run over text anyone can post, so what
//! takes too long stays plain (see the desktop's `code_colors.rs`).
#![allow(unsafe_code)]

use std::sync::LazyLock;

use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxSet};
use syntect::util::LinesWithEndings;

use crate::api::code::{CodeLook, CodePiece};

/// More than this stays plain.
const MAX_BYTES: usize = 200_000;

static GRAMMARS: LazyLock<SyntaxSet> = LazyLock::new(|| {
    // SAFETY: stores a number that later searches read; nothing has searched
    // before the grammars are there.
    unsafe { onig_sys::onig_set_retry_limit_in_search(200_000) };
    two_face::syntax::extra_newlines()
});

/// What a scope, or one inside it, makes of its text. The first that fits a
/// scope counts.
static LOOKS: LazyLock<Vec<(Scope, CodeLook)>> = LazyLock::new(|| {
    [
        ("comment", CodeLook::Comment),
        ("string", CodeLook::Text),
        ("meta.interpolation", CodeLook::Plain),
        ("constant", CodeLook::Value),
        ("keyword.operator.word", CodeLook::Keyword),
        ("keyword.operator.logical.python", CodeLook::Keyword),
        ("keyword.operator", CodeLook::Plain),
        ("keyword", CodeLook::Keyword),
        ("storage", CodeLook::Keyword),
        ("variable.language", CodeLook::Keyword),
        ("variable.function", CodeLook::Function),
        ("support.function", CodeLook::Function),
        ("support.type", CodeLook::Type),
        ("support.class", CodeLook::Type),
        ("entity.name.function", CodeLook::Function),
        ("entity.name.tag", CodeLook::Tag),
        ("entity.name", CodeLook::Type),
        ("entity.other.attribute-name", CodeLook::Value),
        ("markup.inserted", CodeLook::Tag),
        ("markup.deleted", CodeLook::Keyword),
        ("markup.heading", CodeLook::Function),
    ]
    .into_iter()
    .filter_map(|(scope, look)| Some((Scope::new(scope).ok()?, look)))
    .collect()
});

fn look(scopes: &ScopeStack) -> CodeLook {
    scopes
        .as_slice()
        .iter()
        .rev()
        .find_map(|scope| {
            let mut looks = LOOKS.iter();
            looks.find_map(|(of, look)| of.is_prefix_of(*scope).then_some(*look))
        })
        .unwrap_or(CodeLook::Plain)
}

/// `code` in pieces. None for a language without a grammar, and for what is
/// too long.
pub fn pieces(language: &str, code: &str) -> Option<Vec<CodePiece>> {
    let language = language.trim();
    if language.is_empty() || code.len() > MAX_BYTES {
        return None;
    }
    let grammar = GRAMMARS.find_syntax_by_token(language)?;
    let mut state = ParseState::new(grammar);
    let mut scopes = ScopeStack::new();
    let mut pieces: Vec<CodePiece> = Vec::new();
    let mut add = |text: &str, look: CodeLook| match pieces.last_mut() {
        _ if text.is_empty() => {}
        // Blank text goes with what is before it, as it has no color.
        Some(last) if last.look == look || text.trim().is_empty() => last.text.push_str(text),
        _ => pieces.push(CodePiece {
            text: text.to_owned(),
            look,
        }),
    };
    let mut read = 0;
    for line in LinesWithEndings::from(code) {
        let Ok(operations) = state.parse_line(line, &GRAMMARS) else {
            break;
        };
        let mut from = 0;
        for (at, operation) in operations {
            add(line.get(from..at).unwrap_or_default(), look(&scopes));
            from = at;
            if scopes.apply(&operation).is_err() {
                return None;
            }
        }
        add(line.get(from..).unwrap_or_default(), look(&scopes));
        read += line.len();
    }
    // What took too long.
    add(code.get(read..).unwrap_or_default(), CodeLook::Plain);
    Some(pieces)
}
