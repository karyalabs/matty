//! "Send when they're online" (#1641): in a direct message with someone
//! who is away or offline, the composer's send menu can hold the message
//! until they come online, so it lands when they will see it. Mattermost
//! has nothing like it, so held messages wait in this computer's
//! settings ([`Settings::held_for_online`](crate::settings::Settings)),
//! and go while Matty runs and sees the person come online.

use gpui_kit::{App, Entity, SharedString, Window};
use matty_api::models::PostPriority;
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
    /// The priority the user gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<PostPriority>,
}

/// At most this many messages wait at once.
pub const MAX: usize = 20;

/// Whether `more` messages would be too many to hold.
pub(crate) fn full(more: usize, cx: &App) -> bool {
    crate::settings::get(cx).held_for_online.len() + more > MAX
}

/// Takes the messages `go` picks out of `held`, oldest first.
pub fn take(held: &mut Vec<HeldMessage>, go: impl Fn(&HeldMessage) -> bool) -> Vec<HeldMessage> {
    let (taken, kept): (Vec<_>, Vec<_>) = held.drain(..).partition(|message| go(message));
    *held = kept;
    taken
}

/// How text a composer let go of waits.
#[derive(Clone, Debug)]
pub(crate) enum Keep {
    /// Until the direct message's other person comes online (#1641).
    Online(Option<PostPriority>),
    /// Until this time (ms), on a server that can't schedule (#1890).
    Until(i64, Option<PostPriority>),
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
    let aside = matches!(how, Keep::Aside);
    let online = matches!(how, Keep::Online(_));
    let (user_id, due_ms, priority) = match how {
        Keep::Online(priority) => {
            let person = place.as_ref().and_then(|(_, person)| person.clone());
            (person, None, priority)
        }
        Keep::Until(at, priority) => (Some(String::new()), Some(at), priority),
        Keep::Aside => (Some(String::new()), None, None),
    };
    let (Some(account), Some((channel_id, _)), Some(user_id)) = (account, place, user_id) else {
        view.update(cx, |view, cx| {
            view.put_back_held(text, priority.as_ref(), window, cx)
        });
        return Some(crate::t!("notice-text-not-kept"));
    };
    if aside {
        crate::drafts::put_aside(account, channel_id, text.to_string(), cx);
        return Some(crate::t!("drafts-aside-done"));
    }
    if online && let Some(live) = live {
        if live.presence_of(&user_id) == Some(crate::sidebar::Presence::Online) {
            live.send(send_with(&channel_id, text, priority));
            return None;
        }
        live.send(matty_sync::Command::WatchUsers {
            ids: vec![user_id.clone()],
        });
    }
    if full(1, cx) {
        view.update(cx, |view, cx| {
            view.put_back_held(text, priority.as_ref(), window, cx)
        });
        return Some(crate::t!("notice-too-many-held", max = MAX));
    }
    let held = HeldMessage {
        account,
        channel_id,
        user_id,
        message: text.to_string(),
        held_ms: jiff::Timestamp::now().as_millisecond(),
        due_ms,
        priority,
    };
    crate::settings::change(cx, |settings| settings.held_for_online.push(held));
    None
}

/// [`take`] from the settings, which are written only when something goes.
pub(crate) fn take_held(go: impl Fn(&HeldMessage) -> bool, cx: &mut App) -> Vec<HeldMessage> {
    let store = SettingsStore::global(cx);
    if !store.read(cx).get().held_for_online.iter().any(&go) {
        return Vec::new();
    }
    let mut taken = Vec::new();
    crate::settings::change(cx, |settings| {
        taken = take(&mut settings.held_for_online, &go)
    });
    taken
}

/// Drops the newest message held in `channel_id`, which the composer took
/// back, with its copies for other weeks: they were made with it.
pub(crate) fn drop_newest(channel_id: &str, cx: &mut App) {
    crate::settings::change(cx, |settings| {
        forget_newest(&mut settings.held_for_online, channel_id)
    });
}

fn forget_newest(held: &mut Vec<HeldMessage>, channel_id: &str) {
    let newest = held.iter().rfind(|held| held.channel_id == channel_id);
    if let Some(newest) = newest.cloned() {
        held.retain(|one| {
            *one != newest
                && (one.channel_id != newest.channel_id
                    || one.message != newest.message
                    || one.due_ms.is_none()
                    || newest.held_ms - one.held_ms > 1000)
        });
    }
}

/// Sends plain `text` to `channel_id`, as the composer would.
pub(crate) fn send_command(channel_id: &str, text: impl Into<String>) -> matty_sync::Command {
    send_with(channel_id, text, None)
}

/// [`send_command`] with a priority.
pub(crate) fn send_with(
    channel_id: &str,
    text: impl Into<String>,
    priority: Option<PostPriority>,
) -> matty_sync::Command {
    matty_sync::Command::SendPost {
        pending_post_id: String::new(),
        channel_id: channel_id.to_string(),
        root_id: String::new(),
        message: text.into(),
        file_ids: Vec::new(),
        local_files: Vec::new(),
        props: crate::embeds::send_props(true),
        kind: String::new(),
        priority: priority.map(Box::new),
    }
}

/// The messages waiting in `channel_id`, oldest first.
pub fn in_channel(channel_id: &str, cx: &App) -> Vec<HeldMessage> {
    crate::settings::get(cx)
        .held_for_online
        .iter()
        .filter(|message| message.channel_id == channel_id)
        .cloned()
        .collect()
}

/// The people messages wait for on `account`.
pub fn awaited(account: &str, cx: &App) -> Vec<String> {
    let mut people: Vec<String> = crate::settings::get(cx)
        .held_for_online
        .iter()
        .filter(|message| message.account == account && message.due_ms.is_none())
        .map(|message| message.user_id.clone())
        .collect();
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
            priority: None,
        }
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

    #[test]
    fn taking_back_a_weekly_message_takes_every_week() {
        let week = |at: i64, due: i64| HeldMessage {
            message: "standup".into(),
            due_ms: Some(due),
            ..held("town-square", "", at)
        };
        let earlier = week(10, 500);
        let mut messages = vec![
            earlier.clone(),
            held("dm-alan", "alan", 20),
            week(5000, 100),
            week(5001, 200),
            week(5002, 300),
        ];
        forget_newest(&mut messages, "town-square");
        assert_eq!(messages, vec![earlier, held("dm-alan", "alan", 20)]);
    }
}
