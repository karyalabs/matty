//! Finding people and channels by what someone types. Dart has the lists, and
//! this says which of their rows fit.

use flutter_rust_bridge::frb;

use crate::session::session;

/// Someone who was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundPerson {
    /// Their user id.
    pub id: String,
    /// How well, the best being the lowest.
    pub rank: i32,
}

/// What can find a channel or a conversation.
#[derive(Clone, Debug, Default)]
pub struct ChannelNames {
    /// What the list calls it.
    pub name: String,
    /// Its own name, when the user gave it another.
    pub real_name: String,
    /// What it is for, where that can find it too, or empty.
    pub purpose: String,
    /// The other person in a direct message.
    pub user_id: Option<String>,
    /// It is a group message, whose name has everyone in it.
    pub group: bool,
}

/// A channel that was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoundChannel {
    /// Its place among those asked about.
    pub at: i32,
    /// How well, as in [`FoundPerson`].
    pub rank: i32,
}

/// Everyone in any list so far whom `typed` finds: by the name that shows,
/// username, first and last name or nickname.
#[frb(sync)]
pub fn people_named(typed: String) -> Vec<FoundPerson> {
    session().people_named(&typed)
}

/// Those of `channels` that `typed` finds, the best first and otherwise in
/// their order. A direct message is found by all the names of the person.
#[frb(sync)]
pub fn channels_named(typed: String, channels: Vec<ChannelNames>) -> Vec<FoundChannel> {
    session().channels_named(&typed, &channels)
}
