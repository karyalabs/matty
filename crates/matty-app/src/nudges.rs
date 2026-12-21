//! "Remind me if nobody replies" (#1525), as Gmail's nudges: on one of
//! their own messages the user asks to hear back if no one has answered
//! by a time. A reply from someone else in the thread, or in a direct or
//! group message any message from someone else, cancels it quietly.
//! Otherwise Matty notifies when the time comes and clicking opens the
//! message. Mattermost's own post reminders fire whatever happens, so this
//! is Matty's: a promise this computer keeps, in its settings.

use std::rc::Rc;
use std::sync::LazyLock;

use gpui_kit::{App, Global, SharedString};
use serde::{Deserialize, Serialize};

use crate::channel::{Post, PostStatus};
use crate::menu_commands;
use crate::settings::SettingsStore;
use crate::t;
use crate::ui::menu::MenuItem;

/// One message waiting for a reply.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Nudge {
    pub post_id: String,
    pub channel_id: String,
    /// The server and user it was armed for (the signed-in account's
    /// data key): it fires and cancels only while they are signed in.
    #[serde(default)]
    pub account: String,
    /// The thread a reply lands in: the post's root, or the post itself.
    pub thread: String,
    /// A direct or group message, where any message counts as a reply.
    pub direct: bool,
    /// The start of the message, for the notification.
    pub excerpt: String,
    pub armed_ms: i64,
    pub due_ms: i64,
    /// The people the message @mentions, by user id: only a reply from
    /// one of them answers it. Empty, anyone's does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub awaited: Vec<String>,
}

/// At most this many messages wait at once; the soonest due stay.
pub const MAX: usize = 50;

/// When a nudge comes due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    OneHour,
    ThreeHours,
    TomorrowMorning,
    /// 9:00 next Monday, a week on from a Monday (#1596).
    NextWeek,
}

impl After {
    pub const ALL: [Self; 4] = [
        Self::OneHour,
        Self::ThreeHours,
        Self::TomorrowMorning,
        Self::NextWeek,
    ];

    /// Its name in settings (#1625), which never changes.
    pub fn key(self) -> &'static str {
        match self {
            Self::OneHour => "1h",
            Self::ThreeHours => "3h",
            Self::TomorrowMorning => "tomorrow",
            Self::NextWeek => "monday",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|after| after.key() == key)
    }

    /// The choices on offer `now`: on a Sunday, Monday is tomorrow.
    pub fn offered(now: &jiff::Zoned) -> Vec<Self> {
        let sunday = now.weekday() == jiff::civil::Weekday::Sunday;
        Self::ALL
            .into_iter()
            .filter(|after| !(sunday && *after == Self::NextWeek))
            .collect()
    }

    pub fn label(self, now: &jiff::Zoned) -> SharedString {
        match self {
            Self::OneHour => t!("nudge-1-hour"),
            Self::ThreeHours => t!("nudge-3-hours"),
            Self::TomorrowMorning => t!("nudge-tomorrow"),
            // From a Monday it is a week on, and says so.
            Self::NextWeek if now.weekday() == jiff::civil::Weekday::Monday => {
                t!("nudge-next-monday")
            }
            Self::NextWeek => t!("nudge-monday"),
        }
    }

    /// When it comes due, from `now`: tomorrow is 9:00 on the user's clock.
    pub fn due_ms(self, now: &jiff::Zoned) -> i64 {
        let hours = |hours: i64| now.timestamp().as_millisecond() + hours * 3_600_000;
        let nine_on = |days: i64| {
            now.date()
                .checked_add(jiff::Span::new().days(days))
                .ok()
                .and_then(|day| day.at(9, 0, 0, 0).to_zoned(now.time_zone().clone()).ok())
                .map_or_else(|| hours(24 * days), |at| at.timestamp().as_millisecond())
        };
        match self {
            Self::OneHour => hours(1),
            Self::ThreeHours => hours(3),
            Self::TomorrowMorning => nine_on(1),
            // Monday is 1 to Sunday's 7; from Monday itself, a week on.
            Self::NextWeek => nine_on(8 - i64::from(now.weekday().to_monday_one_offset())),
        }
    }
}

/// When this run of Matty started: a nudge armed before it may have been
/// answered while Matty was closed, which it cannot have seen.
static STARTED_MS: LazyLock<i64> = LazyLock::new(|| jiff::Timestamp::now().as_millisecond());

/// Starts the clock [`STARTED_MS`] keeps.
pub fn started() {
    LazyLock::force(&STARTED_MS);
}

/// Whether Matty has run the whole time since `nudge` was armed, so a
/// reply would have cancelled it.
pub fn watched_throughout(nudge: &Nudge) -> bool {
    nudge.armed_ms >= *STARTED_MS
}

/// What the menu knows of the post a nudge is for.
pub struct Request {
    pub post: SharedString,
    /// Its root; empty for a root.
    pub root: SharedString,
    /// Its channel, when the view knows it; else the window looks it up.
    pub channel: SharedString,
    pub body: SharedString,
    pub due_ms: i64,
}

/// Arms a nudge.
pub type Arm = Rc<dyn Fn(Request, &mut App)>;

/// "Send, remind me if no reply" and its times (#1601), for a composer
/// whose `send` sends with a reminder due at the given time (ms).
pub fn send_menu_items(
    prefix: &str,
    heading: bool,
    send: impl Fn(i64, &mut gpui_kit::Window, &mut App) + Clone + 'static,
) -> Vec<MenuItem> {
    let now = crate::clock::now();
    let mut items = Vec::new();
    if heading {
        items.push(MenuItem::label(
            gpui_kit::ElementId::Name(format!("{prefix}.send-remind.heading").into()),
            t!("nudge-send-and-remind"),
        ));
    }
    items.extend(After::offered(&now).into_iter().map(|after| {
        let send = send.clone();
        MenuItem::new(
            gpui_kit::ElementId::Name(format!("{prefix}.send-remind.{after:?}").into()),
            after.label(&now),
        )
        .on_click(move |_, window, cx| send(after.due_ms(&crate::clock::now()), window, cx))
    }));
    items
}

/// A pending id for a message the user sends, as sync would make one.
pub fn pending_id(me: &str) -> String {
    format!("{me}:{}", jiff::Timestamp::now().as_millisecond())
}

/// Arms a reminder on a message about to go with the pending id
/// `pending` (#1601); the window moves it to the post's own id once the
/// server has it ([`rekey`]).
pub fn arm_pending(
    pending: &str,
    channel: &str,
    root: &str,
    body: &str,
    due_ms: i64,
    cx: &mut App,
) {
    if let Some(arm) = cx
        .try_global::<Nudges>()
        .and_then(|nudges| nudges.arm.clone())
    {
        let request = Request {
            post: pending.to_string().into(),
            root: root.to_string().into(),
            channel: channel.to_string().into(),
            body: body.to_string().into(),
            due_ms,
        };
        arm(request, cx);
    }
}

/// Moves a reminder armed on the pending id `pending` to `post_id`, the
/// post the server made of it. Says whether one moved.
pub fn rekey(nudges: &mut [Nudge], pending: &str, post_id: &str) -> bool {
    let mut moved = false;
    for nudge in nudges.iter_mut().filter(|nudge| nudge.post_id == pending) {
        if nudge.thread == nudge.post_id {
            nudge.thread = post_id.to_owned();
        }
        nudge.post_id = post_id.to_owned();
        moved = true;
    }
    moved
}

/// Whether the reminder is still on the pending id of a message that
/// never reached the server.
pub fn unsent(nudge: &Nudge) -> bool {
    nudge.post_id.contains(':')
}

/// How the signed-in window arms nudges; None while signed out.
#[derive(Clone, Default)]
pub struct Nudges {
    arm: Option<Arm>,
}

impl Global for Nudges {}

impl Nudges {
    pub fn new(arm: Arm) -> Self {
        Self { arm: Some(arm) }
    }
}

/// When the reminder waiting on this post is due, if one is.
pub fn due(post_id: &str, cx: &App) -> Option<i64> {
    let store = SettingsStore::try_global(cx)?;
    store
        .read(cx)
        .get()
        .nudges
        .iter()
        .find(|nudge| nudge.post_id == post_id)
        .map(|nudge| nudge.due_ms)
}

/// Whether `post_id` waits for a reply.
pub fn armed(post_id: &str, cx: &App) -> bool {
    SettingsStore::try_global(cx).is_some_and(|store| {
        store
            .read(cx)
            .get()
            .nudges
            .iter()
            .any(|nudge| nudge.post_id == post_id)
    })
}

/// Stops waiting for a reply to `post_id`.
pub fn cancel(post_id: &str, cx: &mut App) {
    let Some(store) = SettingsStore::try_global(cx) else {
        return;
    };
    if !armed(post_id, cx) {
        return;
    }
    let post_id = post_id.to_string();
    store.update(cx, |store, cx| {
        store.update(cx, |s| s.nudges.retain(|nudge| nudge.post_id != post_id))
    });
}

/// Whether a message from `author_id` in `channel_id`, in the thread
/// `root_id` (empty for none), answers `nudge`: from one of the people
/// it asked, when it asked anyone by name, as a bystander's "+1" is no
/// answer.
pub fn answers(nudge: &Nudge, channel_id: &str, root_id: &str, author_id: &str) -> bool {
    channel_id == nudge.channel_id
        && (root_id == nudge.thread || nudge.direct)
        && (nudge.awaited.is_empty() || nudge.awaited.iter().any(|id| id == author_id))
}

/// Adds `nudge`, replacing one for the same post, keeping at most [`MAX`].
pub fn add(nudges: &mut Vec<Nudge>, nudge: Nudge) {
    nudges.retain(|kept| kept.post_id != nudge.post_id);
    nudges.push(nudge);
    nudges.sort_by_key(|nudge| nudge.due_ms);
    nudges.truncate(MAX);
}

/// The user's default reminder time (#1625), tomorrow at 9:00 unless they
/// chose another; one not on offer `now` (Monday, on a Sunday) is tomorrow.
pub fn default_after(now: &jiff::Zoned, cx: &App) -> After {
    let chosen = SettingsStore::try_global(cx)
        .and_then(|store| After::from_key(&store.read(cx).get().nudge_default))
        .unwrap_or(After::TomorrowMorning);
    if After::offered(now).contains(&chosen) {
        chosen
    } else {
        After::TomorrowMorning
    }
}

/// The W message key (#1620): arms the default reply reminder (#1625) on
/// the user's own sent message, or cancels the one waiting.
/// Returns whether it armed one, or None where it does not apply.
pub fn toggle_default(post: &Post, channel: &SharedString, cx: &mut App) -> Option<bool> {
    if !post.mine || post.status != PostStatus::Sent {
        return None;
    }
    if armed(&post.id, cx) {
        cancel(&post.id, cx);
        return Some(false);
    }
    let arm = cx.try_global::<Nudges>()?.arm.clone()?;
    let now = crate::clock::now();
    arm(
        Request {
            post: post.id.clone(),
            root: post.root_id.clone(),
            channel: channel.clone(),
            body: post.body.clone(),
            due_ms: default_after(&now, cx).due_ms(&now),
        },
        cx,
    );
    Some(true)
}

/// The post menu's entry: "Remind me if no reply" and when, on the user's
/// own sent message, or a way to cancel one waiting.
pub fn menu_item(prefix: &str, post: &Post, channel: &SharedString, cx: &App) -> Option<MenuItem> {
    if !post.mine || post.status != PostStatus::Sent {
        return None;
    }
    if armed(&post.id, cx) {
        let id = post.id.clone();
        return Some(
            menu_commands::act(
                format!("{prefix}.nudge.cancel"),
                t!("nudge-cancel"),
                move |_, _, cx| cancel(&id, cx),
            )
            .icon(gpui_icons::LucideIcon::BellOff),
        );
    }
    let arm = cx.try_global::<Nudges>()?.arm.clone()?;
    let now = crate::clock::now();
    let menu = t!("nudge-menu");
    let items = After::offered(&now).into_iter().map(|after| {
        let (arm, id, root, body, channel) = (
            arm.clone(),
            post.id.clone(),
            post.root_id.clone(),
            post.body.clone(),
            channel.clone(),
        );
        menu_commands::act_in(
            &menu,
            format!("{prefix}.nudge.{after:?}"),
            after.label(&now),
            move |_, _, cx| {
                let request = Request {
                    post: id.clone(),
                    root: root.clone(),
                    channel: channel.clone(),
                    body: body.clone(),
                    due_ms: after.due_ms(&crate::clock::now()),
                };
                arm(request, cx)
            },
        )
    });
    Some(
        MenuItem::submenu(
            gpui_kit::ElementId::Name(format!("{prefix}.nudge").into()),
            menu.clone(),
            items,
        )
        .icon(gpui_icons::LucideIcon::BellRing),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reminder_times_keep_their_names() {
        for after in After::ALL {
            assert_eq!(After::from_key(after.key()), Some(after));
        }
        assert_eq!(After::from_key("later"), None);
    }

    fn nudge(post: &str, thread: &str, direct: bool, due_ms: i64) -> Nudge {
        Nudge {
            post_id: post.into(),
            channel_id: "c".into(),
            account: String::new(),
            thread: thread.into(),
            direct,
            excerpt: String::new(),
            armed_ms: 0,
            due_ms,
            awaited: Vec::new(),
        }
    }

    #[test]
    fn only_a_reply_in_the_thread_answers_except_in_direct_messages() {
        let channel = nudge("p", "p", false, 0);
        assert!(answers(&channel, "c", "p", "u"));
        assert!(
            !answers(&channel, "c", "", "u"),
            "a new message in the channel"
        );
        assert!(!answers(&channel, "c", "other", "u"));
        assert!(!answers(&channel, "elsewhere", "p", "u"));
        let reply = nudge("r", "p", false, 0);
        assert!(
            answers(&reply, "c", "p", "u"),
            "a later reply in its thread"
        );
        let direct = nudge("d", "d", true, 0);
        assert!(answers(&direct, "c", "", "u"));
        assert!(!answers(&direct, "elsewhere", "", "u"));
    }

    #[test]
    fn a_message_asking_people_by_name_waits_for_one_of_them() {
        let mut asked = nudge("p", "p", false, 0);
        asked.awaited = vec!["ada".into(), "grace".into()];
        assert!(!answers(&asked, "c", "p", "ken"), "a bystander's +1");
        assert!(answers(&asked, "c", "p", "grace"));
    }

    #[test]
    fn a_reminder_on_a_pending_message_moves_to_its_post() {
        let mut nudges = vec![nudge("me:1", "me:1", false, 5), nudge("p0", "p0", false, 5)];
        assert!(unsent(&nudges[0]));
        assert!(!rekey(&mut nudges, "me:2", "p8"));
        assert!(rekey(&mut nudges, "me:1", "p9"));
        assert_eq!(
            (nudges[0].post_id.as_str(), nudges[0].thread.as_str()),
            ("p9", "p9")
        );
        assert!(!unsent(&nudges[0]));
        assert_eq!(nudges[1].post_id, "p0");
    }

    #[test]
    fn next_week_is_the_coming_monday_at_nine() {
        let zone = jiff::tz::TimeZone::UTC;
        let at = |date: jiff::civil::Date| date.at(15, 0, 0, 0).to_zoned(zone.clone()).unwrap();
        let nine = |date: jiff::civil::Date| {
            date.at(9, 0, 0, 0)
                .to_zoned(zone.clone())
                .unwrap()
                .timestamp()
                .as_millisecond()
        };
        // 2026-12-09 is a Wednesday; a Monday goes a full week on.
        let wednesday = jiff::civil::date(2026, 12, 9);
        let monday = jiff::civil::date(2026, 12, 14);
        assert_eq!(After::NextWeek.due_ms(&at(wednesday)), nine(monday));
        assert_eq!(
            After::NextWeek.due_ms(&at(monday)),
            nine(jiff::civil::date(2026, 12, 21))
        );
        let sunday = jiff::civil::date(2026, 12, 13);
        assert!(!After::offered(&at(sunday)).contains(&After::NextWeek));
        assert!(After::offered(&at(monday)).contains(&After::NextWeek));
        assert_eq!(
            After::TomorrowMorning.due_ms(&at(wednesday)),
            nine(jiff::civil::date(2026, 12, 10))
        );
    }

    #[test]
    fn adding_replaces_and_keeps_the_soonest() {
        let mut nudges = Vec::new();
        add(&mut nudges, nudge("a", "a", false, 5));
        add(&mut nudges, nudge("a", "a", false, 9));
        assert_eq!(nudges.len(), 1);
        assert_eq!(nudges[0].due_ms, 9);
        for at in 0..MAX as i64 + 5 {
            add(&mut nudges, nudge(&format!("p{at}"), "x", false, 100 - at));
        }
        assert_eq!(nudges.len(), MAX);
        assert!(
            nudges
                .windows(2)
                .all(|pair| pair[0].due_ms <= pair[1].due_ms)
        );
    }

    #[test]
    fn tomorrow_is_nine_on_the_users_clock() {
        let now: jiff::Zoned = "2026-12-09T22:30[Asia/Kolkata]".parse().unwrap();
        let due = jiff::Timestamp::from_millisecond(After::TomorrowMorning.due_ms(&now))
            .unwrap()
            .to_zoned(now.time_zone().clone());
        assert_eq!(due.to_string(), "2026-12-10T09:00:00+05:30[Asia/Kolkata]");
        assert_eq!(
            After::OneHour.due_ms(&now) - now.timestamp().as_millisecond(),
            3_600_000
        );
    }
}
