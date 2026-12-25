//! Burn-on-read messages: a reader sees that there is one until they open it,
//! and then its words until its time runs out.

use flutter_rust_bridge::frb;
use matty_sync::Request;

use crate::session;

/// How long a burn-on-read message to a channel lasts once it is read, in
/// seconds. `None` where the server takes none.
#[frb(sync)]
pub fn burns_after(channel_id: String) -> Option<i32> {
    session::current()?.burns_after(&channel_id)
}

/// Shows the words of a burn-on-read message, which starts its countdown.
pub fn reveal_message(post_id: String) {
    session::send(Request::RevealPost { post_id });
}

/// Deletes a burn-on-read message now: for the reader, or for everyone when
/// the user wrote it.
pub fn burn_message(post_id: String) {
    session::send(Request::BurnPost { post_id });
}

/// Drops a burn-on-read message whose time ran out from this phone.
pub fn forget_message(post_id: String) {
    session::send(Request::ForgetPost { post_id });
}
