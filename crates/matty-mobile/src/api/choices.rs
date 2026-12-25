//! What the user puts aside, marks done and writes for themselves only. It
//! follows them to every Matty they use.

use flutter_rust_bridge::frb;

use crate::session::{self, session};

/// What can be put aside for a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aside {
    /// A thread, by its first message.
    Thread,
    /// A mention, by its message.
    Mention,
}

/// What a private note is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noted {
    /// A person.
    Person,
    /// A channel.
    Channel,
    /// A saved message.
    Saved,
}

/// Text the user keeps to send again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    /// What names it.
    pub slot: i64,
    /// The name the user gave it, or empty.
    pub name: String,
    /// That name, or how its text begins.
    pub title: String,
    /// What it says, with `{name}`, `{channel}` and `{date}` where those go.
    pub text: String,
    /// What it says with those filled in.
    pub filled: String,
}

/// Puts a thread or a mention aside until a moment in milliseconds since 1970,
/// or brings it back.
pub fn snooze(what: Aside, id: String, until: Option<i64>) {
    session().snooze(what, &id, until);
}

/// Keeps a thread at the top of the list, or no longer.
pub fn pin_thread(root_id: String, pin: bool) {
    session().pin_thread(&root_id, pin);
}

/// Takes a mention off Activity, or puts it back.
pub fn finish_mention(post_id: String, done: bool) {
    session().finish_mention(&post_id, done);
}

/// Marks a saved message as done, or as still to do.
pub fn finish_saved(post_id: String, done: bool) {
    session().finish_saved(&post_id, done);
}

/// The user's private note, or nothing.
#[frb(sync)]
pub fn note_on(what: Noted, id: String) -> String {
    session().note(what, &id)
}

/// Changes that note. Empty, there is none. False when the open account is not
/// the one with the key `account`.
#[frb(sync)]
pub fn set_note(account: String, what: Noted, id: String, note: String) -> bool {
    session::act_on(&account, |session| session.set_note(what, &id, &note))
}

/// The longest a note can be, in characters.
#[frb(sync)]
pub fn longest_note() -> u32 {
    matty_sync::choices::NOTE_MAX as u32
}

/// The user's saved replies, oldest first, for a message in a channel or a
/// thread there. `date` is today, as the phone writes it.
#[frb(sync)]
pub fn saved_replies(channel_id: String, root_id: String, date: String) -> Vec<Reply> {
    session().replies(&channel_id, &root_id, &date)
}

/// Keeps a reply of the account with the key `account`, a new one without
/// `slot`. Says why when it cannot.
#[frb(sync)]
pub fn save_reply(
    account: String,
    slot: Option<i64>,
    name: String,
    text: String,
) -> Option<String> {
    match session::session_of(&account) {
        Some(session) => session.save_reply(slot, &name, &text),
        None => Some("Another account is open now.".to_owned()),
    }
}

/// Deletes a reply. False when the open account is not the one with the key
/// `account`.
#[frb(sync)]
pub fn delete_reply(account: String, slot: i64) -> bool {
    session::act_on(&account, |session| session.delete_reply(slot))
}
