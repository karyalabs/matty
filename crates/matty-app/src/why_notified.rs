//! Why a message notified or didn't (#1875): as each post arrives, the
//! rule that decided is kept for the session, and the post's menu says it
//! in a sentence. Only posts that arrived while Matty ran have one.

use std::collections::VecDeque;
use std::rc::Rc;

use gpui_kit::{App, Global, SharedString};
use matty_notify::Why;

use crate::t;

/// How many recent posts keep their reason.
const KEPT: usize = 500;

/// The rule that decided whether a post notified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The notification rules every Mattermost app shares.
    Rules(Why),
    /// The user hid its author, or it holds a muted word (#1490, #1493).
    Hidden,
    /// The author is one of the user's VIPs (#1496).
    Vip,
    /// The user waited on the channel's next message (#1768).
    NextMessage,
    /// The user asked to hear when the channel's header changes (#2032).
    HeaderChange,
    /// The user asked to hear when someone joins the channel (#2036).
    Joined,
    /// The user muted the team for themself (#1855).
    MutedTeam,
    /// The user muted the thread (#1720).
    MutedThread,
    /// The user quieted its author in channels (#1740).
    QuietPerson,
    /// The channel notified a moment before and is spaced out (#1711).
    Spaced,
    /// The user was sharing their screen (#1813).
    Sharing,
    /// For a while only another channel notifies (#1898).
    NotifyOnly,
}

impl Reason {
    /// Whether a notification showed.
    pub fn notified(self) -> bool {
        match self {
            Reason::Rules(why) => why.notifies(),
            Reason::Vip | Reason::NextMessage | Reason::HeaderChange | Reason::Joined => true,
            _ => false,
        }
    }

    /// The menu item that asks.
    pub fn question(self) -> SharedString {
        if self.notified() {
            t!("why-notified")
        } else {
            t!("why-not-notified")
        }
    }

    /// The answer, in a sentence.
    pub fn answer(self) -> SharedString {
        match self {
            Reason::Rules(why) => match why {
                Why::Own => t!("why-own"),
                Why::System => t!("why-system"),
                Why::Silent => t!("why-silent"),
                Why::Muted => t!("why-muted"),
                Why::DoNotDisturb => t!("why-dnd"),
                Why::OnScreen => t!("why-on-screen"),
                Why::QuietBot => t!("why-quiet-bot"),
                Why::LevelNone => t!("why-level-none"),
                Why::ThreadQuiet => t!("why-thread-quiet"),
                Why::NotMentioned => t!("why-not-mentioned"),
                Why::Forced => t!("why-forced"),
                Why::Direct => t!("why-direct"),
                Why::Mentioned => t!("why-mentioned"),
                Why::FollowedThread => t!("why-followed-thread"),
                Why::AllActivity => t!("why-all-activity"),
            },
            Reason::Hidden => t!("why-hidden"),
            Reason::Vip => t!("why-vip"),
            Reason::NextMessage => t!("why-next-message"),
            Reason::HeaderChange => t!("why-header-change"),
            Reason::Joined => t!("why-joined"),
            Reason::MutedTeam => t!("why-muted-team"),
            Reason::MutedThread => t!("why-muted-thread"),
            Reason::QuietPerson => t!("why-quiet-person"),
            Reason::Spaced => t!("why-spaced"),
            Reason::Sharing => t!("why-sharing"),
            Reason::NotifyOnly => t!("why-notify-only"),
        }
    }
}

/// The reasons of the posts that arrived this session, newest last.
#[derive(Clone, Default)]
pub struct WhyNotified(Rc<VecDeque<(SharedString, Reason)>>);

impl Global for WhyNotified {}

/// Keeps why `post_id` notified or not; a later reason for it wins.
pub fn record(post_id: &str, reason: Reason, cx: &mut App) {
    let mut reasons = cx
        .try_global::<WhyNotified>()
        .map(|kept| (*kept.0).clone())
        .unwrap_or_default();
    reasons.retain(|(id, _)| id.as_ref() != post_id);
    if reasons.len() >= KEPT {
        reasons.pop_front();
    }
    reasons.push_back((SharedString::from(post_id.to_string()), reason));
    cx.set_global(WhyNotified(Rc::new(reasons)));
}

/// Why `post_id` notified or not, if it arrived this session.
pub fn reason(post_id: &str, cx: &App) -> Option<Reason> {
    cx.try_global::<WhyNotified>()?
        .0
        .iter()
        .rev()
        .find(|(id, _)| id.as_ref() == post_id)
        .map(|(_, reason)| *reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_say_whether_they_notified() {
        assert!(Reason::Vip.notified());
        assert!(Reason::NextMessage.notified());
        assert!(Reason::HeaderChange.notified());
        assert!(Reason::Rules(Why::Mentioned).notified());
        assert!(!Reason::Rules(Why::Muted).notified());
        assert!(!Reason::Spaced.notified());
        assert!(!Reason::Hidden.notified());
    }

    #[gpui_kit::test]
    fn keeps_the_latest_reason_per_post(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            assert_eq!(reason("a", cx), None);
            record("a", Reason::Rules(Why::Muted), cx);
            record("b", Reason::Vip, cx);
            record("a", Reason::Spaced, cx);
            assert_eq!(reason("a", cx), Some(Reason::Spaced));
            assert_eq!(reason("b", cx), Some(Reason::Vip));
        });
    }
}
