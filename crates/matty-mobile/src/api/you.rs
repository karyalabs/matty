//! What the signed-in user can change about themselves. What changed arrives
//! in the next `CoreEvent::Home`, or as said here.

use super::rows::{ClearAfter, PasswordProblem, PasswordRules, Presence, Profile};
use crate::session::session;
use flutter_rust_bridge::frb;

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

/// What the server asks of a new password.
#[frb(sync)]
pub fn password_rules() -> PasswordRules {
    session().password_rules()
}

/// Why the password cannot be changed to `chosen`, typed again as `again`.
/// `None` also while there is nothing to compare yet.
#[frb(sync)]
pub fn password_problem(current: String, chosen: String, again: String) -> Option<PasswordProblem> {
    session().password_problem(&current, &chosen, &again)
}

/// Changes the user's password, which `CoreEvent::PasswordChanged` answers.
pub fn change_password(current: String, chosen: String) {
    session().change_password(current, chosen);
}

/// Asks where the user is signed in, which `CoreEvent::Devices` answers.
pub fn load_devices() {
    session().load_devices();
}

/// Signs the user out on a device, which `CoreEvent::Devices` answers. On this
/// one it ends as when the server ends the session.
pub fn sign_out_device(id: String) {
    session().sign_out_device(id);
}
