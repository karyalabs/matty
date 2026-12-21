//! "Send when they're online" (#1641): in a direct message with someone
//! who is away or offline, the composer's send menu can hold the message
//! until they come online, so it lands when they will see it. Mattermost
//! has nothing like it, so held messages wait in this computer's
//! settings ([`Settings::held_for_online`](crate::settings::Settings)),
//! and go while Matty runs and sees the person come online.

use gpui_kit::{App, Entity, SharedString, Window};
use serde::{Deserialize, Serialize};

use crate::channel::ChannelView;
use crate::live::Live;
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

/// How text a composer let go of waits.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Keep {
    /// Until the direct message's other person comes online (#1641).
    Online,
    /// Until this time (ms), on a server that can't schedule (#1890).
    Until(i64),
    /// As a draft of its own (#1886).
    Aside,
}

/// Keeps `text`, which `view`'s composer has cleared, for `view`'s channel
/// on `account`, or sends it over `live` when who it waits for is online.
/// Text that can't be kept goes back into the composer. Returns what to
/// tell the user, if anything; `window` is the one `view` is in.
pub(crate) fn keep(
    view: &Entity<ChannelView>,
    text: &str,
    how: Keep,
    account: Option<String>,
    live: Option<&Live>,
    window: &mut Window,
    cx: &mut App,
) -> Option<SharedString> {
    let place = view.read(cx).model().map(|model| {
        let person = model.person.as_ref().map(|person| &person.user_id);
        (model.id.to_string(), person.map(ToString::to_string))
    });
    let (user_id, due_ms) = match (how, &place) {
        (Keep::Online, Some((_, person))) => (person.clone(), None),
        (Keep::Until(at), _) => (Some(String::new()), Some(at)),
        (Keep::Aside, _) => (Some(String::new()), None),
        (Keep::Online, None) => (None, None),
    };
    let (Some(account), Some((channel_id, _)), Some(user_id)) = (account, place, user_id) else {
        view.update(cx, |view, cx| view.put_back(text, window, cx));
        return Some(crate::t!("notice-text-not-kept"));
    };
    if matches!(how, Keep::Aside) {
        crate::drafts::put_aside(account, channel_id, text.to_string(), cx);
        return Some(crate::t!("drafts-aside-done"));
    }
    if matches!(how, Keep::Online)
        && let Some(live) = live
    {
        if live.presence_of(&user_id) == Some(crate::sidebar::Presence::Online) {
            live.send(send_command(&channel_id, text));
            return None;
        }
        live.send(matty_sync::Command::WatchUsers {
            ids: vec![user_id.clone()],
        });
    }
    let held = HeldMessage {
        account,
        channel_id,
        user_id,
        message: text.to_string(),
        held_ms: jiff::Timestamp::now().as_millisecond(),
        due_ms,
    };
    SettingsStore::global(cx).update(cx, |store, cx| {
        store.update(cx, |settings| add(&mut settings.held_for_online, held))
    });
    None
}

/// [`take`] from the settings, which are written only when something goes.
pub(crate) fn take_held(go: impl Fn(&HeldMessage) -> bool, cx: &mut App) -> Vec<HeldMessage> {
    let store = SettingsStore::global(cx);
    if !store.read(cx).get().held_for_online.iter().any(&go) {
        return Vec::new();
    }
    let mut taken = Vec::new();
    store.update(cx, |store, cx| {
        store.update(cx, |settings| {
            taken = take(&mut settings.held_for_online, &go)
        })
    });
    taken
}

/// Drops the newest message held in `channel_id`, which the composer took
/// back.
pub(crate) fn drop_newest(channel_id: &str, cx: &mut App) {
    SettingsStore::global(cx).update(cx, |store, cx| {
        store.update(cx, |settings| {
            let held = &mut settings.held_for_online;
            if let Some(newest) = held.iter().rposition(|held| held.channel_id == channel_id) {
                held.remove(newest);
            }
        })
    });
}

/// Sends plain `text` to `channel_id`, as the composer would.
pub(crate) fn send_command(channel_id: &str, text: &str) -> matty_sync::Command {
    matty_sync::Command::SendPost {
        pending_post_id: String::new(),
        channel_id: channel_id.to_string(),
        root_id: String::new(),
        message: text.to_string(),
        file_ids: Vec::new(),
        local_files: Vec::new(),
        props: crate::embeds::send_props(true),
        kind: String::new(),
        priority: None,
    }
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
