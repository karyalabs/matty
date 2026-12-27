//! What someone's custom status shows, and until when.

use jiff::Timestamp;
use matty_api::models::CustomStatus;

/// The emoji of a status whose writer picked none.
pub const DEFAULT_EMOJI: &str = "speech_balloon";

/// A custom status to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown<'a> {
    /// Its emoji's name.
    pub emoji: &'a str,
    /// Its words, which may be none.
    pub text: &'a str,
    /// When it ends, in seconds; `None` for never.
    pub until: Option<i64>,
}

/// What `status` shows at `now`, or `None` when it is empty or has ended.
pub fn shown(status: &CustomStatus, now: Timestamp) -> Option<Shown<'_>> {
    if status.emoji.is_empty() && status.text.is_empty() {
        return None;
    }
    let ends = status.expires_at.parse::<Timestamp>().ok();
    // Mattermost's "never" is the zero time.
    let until = ends.map(Timestamp::as_second).filter(|&at| at > 0);
    if until.is_some_and(|until| until <= now.as_second()) {
        return None;
    }
    Some(Shown {
        emoji: match status.emoji.as_str() {
            "" => DEFAULT_EMOJI,
            name => name,
        },
        text: &status.text,
        until,
    })
}
