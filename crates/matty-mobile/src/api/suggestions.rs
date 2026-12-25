//! What the app offers while the user types `@`, `~` or `:`, and what it asks
//! before a message that notifies many people.

use flutter_rust_bridge::frb;

use crate::api::rows::{Presence, SendPriority};
use crate::session::session;

/// Something to put in place of the word being typed, in a message or a search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// What goes into the message, such as `@ada`.
    pub value: String,
    /// What it is called.
    pub label: String,
    /// More about it, or empty.
    pub detail: String,
    /// What to draw next to it.
    pub mark: SuggestionMark,
}

/// What a suggestion is, for the picture next to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuggestionMark {
    /// A person.
    Person {
        /// Their id, for their picture.
        user_id: String,
        /// Whether they are online, when known.
        presence: Option<Presence>,
    },
    /// Several people.
    Group,
    /// A channel.
    Channel {
        /// Only those who were added see it.
        private: bool,
    },
    /// A day, for a search.
    Day,
    /// An emoji.
    Emoji {
        /// Its name.
        name: String,
        /// The character, or empty for one of the server's own.
        emoji: String,
    },
}

/// The suggestions for a word.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggested {
    /// The best first.
    pub rows: Vec<Suggestion>,
    /// The server was asked for more, which come as `CoreEvent::Suggestions`.
    pub waiting: bool,
}

/// The text of a box on both sides of the cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Halves {
    /// What comes before the cursor.
    pub before: String,
    /// What comes after it.
    pub after: String,
}

/// What to ask before a message goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// The question.
    pub title: String,
    /// What it means.
    pub text: String,
    /// The message can go when the user says yes. Otherwise this says what to
    /// change in it first.
    pub can_send: bool,
}

/// What goes with the word at the end of `before`, the text up to the cursor
/// in a box of a channel or of the thread `root_id` there.
#[frb(sync)]
pub fn suggestions_for(channel_id: String, root_id: String, before: String) -> Suggested {
    session().suggestions_for(channel_id, root_id, before)
}

/// Puts a suggestion's value in place of the word at the cursor.
#[frb(sync)]
pub fn complete(before: String, after: String, value: String) -> Halves {
    let (before, after) = matty_sync::mentions::complete(&before, &after, &value);
    Halves { before, after }
}

/// The question to ask before `text` is sent to a channel marked as `priority`
/// says, when it notifies many people or more than once.
#[frb(sync)]
pub fn ask_before_sending(
    channel_id: String,
    text: String,
    priority: Option<SendPriority>,
) -> Option<Question> {
    session().ask_before_sending(&channel_id, &text, priority)
}

/// How often, in minutes, an urgent message can notify until it is
/// acknowledged, when the user may send one that does.
#[frb(sync)]
pub fn notifies_every() -> Option<u32> {
    session().notifies_every()
}
