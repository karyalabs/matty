//! What the user puts aside, marks done and writes for themselves only. It
//! follows them to every Matty they use.

use flutter_rust_bridge::frb;

use super::rows::{ColorTag, Disguise, PersonRow};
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

/// What brings a hidden channel back to Home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HideUntil {
    /// Someone mentions the user there.
    Mention,
    /// Anything new there.
    News,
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

/// A link the user keeps on a channel, which only they see.
#[derive(Clone, Debug)]
pub struct OwnLink {
    /// What it is called.
    pub name: String,
    /// Where it goes.
    pub url: String,
    /// The site of that.
    pub host: String,
    /// Its name is another site than it goes to.
    pub disguise: Option<Disguise>,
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

/// Gives a channel or a conversation a name only the user sees. Empty, it has
/// its real one again. False when the open account is not the one with the key
/// `account`.
#[frb(sync)]
pub fn name_channel(account: String, channel_id: String, name: String) -> bool {
    session::act_on(&account, |session| session.name_channel(&channel_id, &name))
}

/// The longest such name, in characters.
#[frb(sync)]
pub fn longest_own_name() -> u32 {
    matty_sync::choices::OWN_NAME_MAX as u32
}

/// The colors a channel can be marked with.
#[frb(sync)]
pub fn color_tags() -> Vec<ColorTag> {
    session::color_tags()
}

/// Marks a channel with the color called `tag`, or with none when that is
/// empty.
#[frb(sync)]
pub fn tag_channel(channel_id: String, tag: String) {
    session().tag_channel(&channel_id, &tag);
}

/// Hides a channel from Home until something happens there, or shows it again.
#[frb(sync)]
pub fn hide_channel(channel_id: String, until: Option<HideUntil>) {
    session().hide_channel(&channel_id, until);
}

/// The user's own links on a channel, oldest first.
#[frb(sync)]
pub fn channel_links(channel_id: String) -> Vec<OwnLink> {
    session().channel_links(&channel_id)
}

/// The web links in a message that the user does not keep on its channel yet.
#[frb(sync)]
pub fn new_links_in(post_id: String) -> Vec<OwnLink> {
    session().new_links_in(&post_id)
}

/// Keeps a link on a channel, named after its address when `name` is empty. The
/// oldest goes when there are ten. False when `url` is no web address, or the
/// open account is not the one with the key `account`.
#[frb(sync)]
pub fn keep_link(account: String, channel_id: String, name: String, url: String) -> bool {
    let Some(url) = matty_sync::bookmark_link(&url) else {
        return false;
    };
    session::act_on(&account, |session| {
        session.keep_link(&channel_id, &name, &url);
    })
}

/// Keeps a link from a message on that message's channel. False when the open
/// account is not the one with the key `account`.
#[frb(sync)]
pub fn keep_link_of(account: String, post_id: String, link: OwnLink) -> bool {
    session::act_on(&account, |session| session.keep_link_of(&post_id, &link))
}

/// No longer keeps a link on a channel.
#[frb(sync)]
pub fn forget_link(channel_id: String, url: String) {
    session().forget_link(&channel_id, &url);
}

/// Puts a channel's links back as they were. False when the open account is not
/// the one with the key `account`.
#[frb(sync)]
pub fn restore_links(account: String, channel_id: String, links: Vec<OwnLink>) -> bool {
    let links: Vec<_> = links
        .into_iter()
        .map(|link| (link.name, link.url))
        .collect();
    session::act_on(&account, |session| session.keep_links(&channel_id, &links))
}

/// Sets the day a saved message is to be done by, such as `2026-12-25`, or
/// none when that is empty.
pub fn set_due(post_id: String, day: String) {
    session().set_due(&post_id, &day);
}

/// The muted words and phrases.
#[frb(sync)]
pub fn muted_words() -> Vec<String> {
    session().muted_words()
}

/// Mutes one more word or phrase for the account with the key `account`. Says
/// why when it cannot.
#[frb(sync)]
pub fn mute_word(account: String, word: String) -> Option<String> {
    match session::session_of(&account) {
        Some(session) => session.mute_word(&word),
        None => Some("Another account is open now.".to_owned()),
    }
}

/// No longer mutes a word or phrase.
#[frb(sync)]
pub fn unmute_word(word: String) {
    session().unmute_word(&word);
}

/// The people whose messages the user hid.
#[frb(sync)]
pub fn hidden_people() -> Vec<PersonRow> {
    session().hidden_people()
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
