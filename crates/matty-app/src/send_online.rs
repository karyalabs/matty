//! "Send when they're online" (#1641): in a direct message with someone
//! who is away or offline, the composer's send menu can hold the message
//! until they come online, so it lands when they will see it. Mattermost
//! has nothing like it, so held messages wait in this computer's
//! settings ([`Settings::held_for_online`](crate::settings::Settings)),
//! and go while Matty runs and sees the person come online.

use gpui_kit::App;
use serde::{Deserialize, Serialize};

use crate::settings::SettingsStore;

/// One message waiting for its reader to come online.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeldMessage {
    /// The server and user it was written as (the account's data key).
    pub account: String,
    pub channel_id: String,
    /// The person it waits for.
    pub user_id: String,
    pub message: String,
    pub held_ms: i64,
    /// Sends at this time (ms) instead of when someone comes online, on a
    /// server that can't schedule (#1890); `user_id` is empty then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_ms: Option<i64>,
}

/// At most this many messages wait at once; the oldest go first.
pub const MAX: usize = 20;

/// Adds `message`, keeping at most [`MAX`].
pub fn add(held: &mut Vec<HeldMessage>, message: HeldMessage) {
    held.push(message);
    let over = held.len().saturating_sub(MAX);
    held.drain(..over);
}

/// Takes the messages `go` picks out of `held`, oldest first.
pub fn take(held: &mut Vec<HeldMessage>, go: impl Fn(&HeldMessage) -> bool) -> Vec<HeldMessage> {
    let (taken, kept): (Vec<_>, Vec<_>) = held.drain(..).partition(|message| go(message));
    *held = kept;
    taken
}

/// The messages waiting in `channel_id`, oldest first.
pub fn in_channel(channel_id: &str, cx: &App) -> Vec<HeldMessage> {
    SettingsStore::try_global(cx)
        .map(|store| {
            store
                .read(cx)
                .get()
                .held_for_online
                .iter()
                .filter(|message| message.channel_id == channel_id)
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// The people messages wait for on `account`.
pub fn awaited(account: &str, cx: &App) -> Vec<String> {
    let mut people: Vec<String> = SettingsStore::try_global(cx)
        .map(|store| {
            store
                .read(cx)
                .get()
                .held_for_online
                .iter()
                .filter(|message| message.account == account && message.due_ms.is_none())
                .map(|message| message.user_id.clone())
                .collect()
        })
        .unwrap_or_default();
    people.sort();
    people.dedup();
    people
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(channel: &str, user: &str, at: i64) -> HeldMessage {
        HeldMessage {
            account: "server|me".into(),
            channel_id: channel.into(),
            user_id: user.into(),
            message: format!("hello {at}"),
            held_ms: at,
            due_ms: None,
        }
    }

    #[test]
    fn the_oldest_message_goes_when_too_many_wait() {
        let mut messages = Vec::new();
        for at in 0..=MAX as i64 {
            add(&mut messages, held("dm", "grace", at));
        }
        assert_eq!(messages.len(), MAX);
        assert_eq!(messages[0].held_ms, 1);
    }

    #[test]
    fn coming_online_takes_only_that_persons_messages() {
        let mut messages = vec![
            held("dm-grace", "grace", 1),
            held("dm-alan", "alan", 2),
            held("dm-grace", "grace", 3),
        ];
        let taken = take(&mut messages, |message| message.user_id == "grace");
        assert_eq!(
            taken.iter().map(|m| m.held_ms).collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(messages, vec![held("dm-alan", "alan", 2)]);
    }
}
