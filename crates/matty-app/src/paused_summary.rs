//! "While notifications were paused" (#1509): when Do not disturb or quiet
//! hours end, one notification sums up what they held back and is still
//! unread, so nothing that would have notified slips by unseen. Slack sends
//! a similar catch-up when its notification schedule resumes.

use gpui_kit::SharedString;

/// What the tally keeps at most; a longer pause still sums up, counting
/// only these.
const MAX_HELD: usize = 500;

/// A message that would have notified had notifications not been paused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub channel_id: String,
    pub post_id: String,
    pub root_id: String,
    /// A direct or group message, not a mention.
    pub direct: bool,
    /// A reply that shows only in its thread, not in the channel.
    pub in_thread: bool,
}

/// What a pause held back, for the summary at its end.
#[derive(Debug, Default)]
pub struct Tally {
    /// Notifications were paused when last looked at.
    paused: bool,
    held: Vec<Held>,
}

/// The summary's counts and where clicking it goes.
#[derive(Debug, PartialEq, Eq)]
pub struct Summary {
    pub mentions: usize,
    pub direct: usize,
    pub channels: usize,
    /// The first message held, which clicking opens.
    pub first: Held,
}

impl Tally {
    /// Notes `held`, which pausing kept from notifying.
    pub fn hold(&mut self, held: Held) {
        // The pause may have begun since the last look.
        if !self.paused {
            self.held.clear();
            self.paused = true;
        }
        if self.held.len() < MAX_HELD && !self.held.iter().any(|old| old.post_id == held.post_id) {
            self.held.push(held);
        }
    }

    /// Notes whether notifications are paused now. When a pause just
    /// ended, returns what it held back that `unread` still says is
    /// unread, and starts over.
    pub fn look(&mut self, paused: bool, unread: impl Fn(&Held) -> bool) -> Option<Summary> {
        let ended = self.paused && !paused;
        if paused && !self.paused {
            self.held.clear();
        }
        self.paused = paused;
        if !ended {
            return None;
        }
        let held = std::mem::take(&mut self.held);
        summarize(held.into_iter().filter(|held| unread(held)).collect())
    }
}

fn summarize(held: Vec<Held>) -> Option<Summary> {
    let first = held.first()?.clone();
    let direct = held.iter().filter(|held| held.direct).count();
    let mut channels: Vec<&str> = held.iter().map(|held| held.channel_id.as_str()).collect();
    channels.sort_unstable();
    channels.dedup();
    Some(Summary {
        mentions: held.len() - direct,
        direct,
        channels: channels.len(),
        first,
    })
}

impl Summary {
    /// "4 mentions and 2 direct messages in 3 channels".
    pub fn body(&self) -> SharedString {
        let what = match (self.mentions, self.direct) {
            (0, direct) => crate::t!("paused-summary-direct", count = direct),
            (mentions, 0) => crate::t!("paused-summary-mentions", count = mentions),
            (mentions, direct) => {
                crate::t!("paused-summary-both", mentions = mentions, direct = direct)
            }
        };
        if self.channels > 1 {
            crate::t!(
                "paused-summary-in",
                what = what.to_string(),
                count = self.channels
            )
        } else {
            what
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(post: &str, channel: &str, direct: bool) -> Held {
        Held {
            channel_id: channel.into(),
            post_id: post.into(),
            root_id: String::new(),
            direct,
            in_thread: false,
        }
    }

    #[test]
    fn a_pause_sums_up_only_when_it_ends() {
        let mut tally = Tally::default();
        assert_eq!(tally.look(true, |_| true), None);
        tally.hold(held("a", "town", false));
        tally.hold(held("b", "town", false));
        tally.hold(held("b", "town", false));
        tally.hold(held("c", "dm", true));
        assert_eq!(tally.look(true, |_| true), None);
        let summary = tally.look(false, |_| true).unwrap();
        assert_eq!(
            (summary.mentions, summary.direct, summary.channels),
            (2, 1, 2)
        );
        assert_eq!(summary.first.post_id, "a");
        // It starts over.
        assert_eq!(tally.look(false, |_| true), None);
    }

    #[test]
    fn what_was_read_meanwhile_drops_out() {
        let mut tally = Tally::default();
        tally.look(true, |_| true);
        tally.hold(held("a", "town", false));
        tally.hold(held("c", "dm", true));
        let summary = tally.look(false, |held| held.channel_id == "dm").unwrap();
        assert_eq!(
            (summary.mentions, summary.direct, summary.channels),
            (0, 1, 1)
        );
        assert_eq!(summary.first.post_id, "c");
        tally.look(true, |_| true);
        tally.hold(held("d", "town", false));
        assert_eq!(tally.look(false, |_| false), None);
    }

    #[test]
    fn a_new_pause_forgets_the_last_one() {
        let mut tally = Tally::default();
        tally.hold(held("stale", "town", false));
        assert_eq!(tally.look(false, |_| false), None);
        tally.hold(held("a", "town", false));
        let summary = tally.look(false, |_| true).unwrap();
        assert_eq!(summary.mentions, 1);
    }
}
