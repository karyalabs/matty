//! A Join button on meeting links (#1706): a message with a meeting link gets
//! a clear "Join" button, and the channel's latest is one palette command
//! away. Mattermost needs a server plugin per provider for this. Which links
//! those are is [`matty_model::meetings`], shared with the phone app.

use gpui_kit::SharedString;

use crate::t;

pub use matty_model::meetings::{Provider, provider};

/// "Join Zoom meeting".
pub fn join_label(provider: Provider) -> SharedString {
    t!("meeting-join", provider = provider.name())
}

/// The first meeting link in a message's text, with what it joins.
pub fn in_message(body: &str) -> Option<(Provider, SharedString)> {
    let (provider, url) = matty_model::meetings::in_message(body)?;
    Some((provider, url.into()))
}
