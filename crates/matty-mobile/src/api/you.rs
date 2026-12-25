//! What the signed-in user can change about themselves. What changed arrives
//! in the next `CoreEvent::Home`.

use super::rows::{ClearAfter, Presence, Profile};
use crate::session::session;

/// Shows others whether the user is here. `Busy` can end by itself at
/// `busy_until`, in milliseconds since 1970.
pub fn set_presence(presence: Presence, busy_until: Option<i64>) {
    session().set_presence(presence, busy_until);
}

/// Sets the user's custom status. `emoji` is a Mattermost name, and `until`
/// the moment `clear` means, in milliseconds since 1970.
pub fn set_status(emoji: String, text: String, clear: ClearAfter, until: Option<i64>) {
    session().set_status(Some((emoji, text, clear, until)));
}

/// Takes the custom status off.
pub fn clear_status() {
    session().set_status(None);
}

/// Changes the user's name and title.
pub fn set_profile(profile: Profile) {
    session().set_profile(profile);
}

/// Sets the user's picture from an image file's `bytes` and `name`.
pub fn set_picture(bytes: Vec<u8>, name: String) {
    session().set_picture(Some((bytes, name)));
}

/// Goes back to the picture the server makes.
pub fn remove_picture() {
    session().set_picture(None);
}
