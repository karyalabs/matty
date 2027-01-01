//! Names being typed in a message box that gpuicn's composer doesn't see: its
//! triggers only open at the start of a word and end at a space. `(@ada` and
//! `@ada love` are found here, by the rule the phone app has too.

use std::ops::Range;

use gpui_kit::{App, Entity};
use matty_model::mentions::Word;

use crate::ui::composer::{ComposerState, active_trigger};

const TRIGGERS: [char; 4] = ['@', '~', ':', '/'];

/// What one message box has of them.
#[derive(Default)]
pub(crate) struct TypedNames {
    /// The name suggestions are open for, from its trigger to the caret.
    open: Option<Range<usize>>,
    /// Where the name starts whose suggestions the user closed.
    dismissed: Option<usize>,
    /// The text and caret last looked at.
    seen: Option<(gpui_kit::SharedString, Range<usize>)>,
}

impl TypedNames {
    /// For a `composer` opened with text in it, which nobody just typed.
    pub(crate) fn opened(composer: &Entity<ComposerState>, cx: &App) -> Self {
        let composer = composer.read(cx);
        Self {
            seen: Some((composer.value(cx), composer.selection(cx))),
            ..Self::default()
        }
    }

    /// The text or the caret in `composer` may have changed. Opens an empty
    /// list for a name it doesn't see, and returns what to fill it with;
    /// closes the list once the name is over.
    pub(crate) fn typed(
        &mut self,
        composer: &Entity<ComposerState>,
        cx: &mut App,
    ) -> Option<(char, String)> {
        let now = {
            let composer = composer.read(cx);
            (composer.value(cx), composer.selection(cx))
        };
        if self.seen.as_ref() == Some(&now) {
            return None;
        }
        let (text, caret) = self.seen.insert(now).clone();
        let word = word(&text, &caret);
        if self.dismissed.is_some() && word.as_ref().map(|(start, _)| *start) != self.dismissed {
            self.dismissed = None;
        }
        let word = word.filter(|(start, _)| {
            Some(*start) != self.dismissed && active_trigger(&text, caret.end, &TRIGGERS).is_none()
        });
        let Some((start, word)) = word else {
            // Not a slash command's list, which has the same place.
            if self.open.take().is_some() {
                composer.update(cx, |composer, cx| composer.close_suggestions(cx));
            }
            return None;
        };
        let range = start..caret.end;
        self.open = Some(range.clone());
        composer.update(cx, |composer, cx| composer.open_suggestions(range, [], cx));
        Some((word.trigger, word.query.to_owned()))
    }

    /// The composer closed its list: with Escape, while the name is still
    /// there, or since the name was over.
    pub(crate) fn closed(&mut self, composer: &Entity<ComposerState>, cx: &App) {
        self.open = None;
        let composer = composer.read(cx);
        let word = word(&composer.value(cx), &composer.selection(cx)).map(|(start, _)| start);
        self.dismissed = word;
    }
}

/// The name that ends at the caret, and where it starts.
fn word<'a>(text: &'a str, caret: &Range<usize>) -> Option<(usize, Word<'a>)> {
    let before = text.get(..caret.end).filter(|_| caret.is_empty())?;
    let word = Word::at_end(before)?;
    let start = before.len() - word.query.len() - word.trigger.len_utf8();
    Some((start, word))
}
