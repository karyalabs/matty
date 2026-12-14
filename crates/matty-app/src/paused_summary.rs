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
    /// A direct or group message.
    pub direct: bool,
    /// It mentions the user; otherwise it notified for the channel's or
    /// thread's own settings.
    pub mention: bool,
    /// The server it came from, by its data key: only the shown one's
    /// unread state is known at the end.
    pub server: String,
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
    /// Neither a mention nor a direct message.
    pub other: usize,
    pub channels: usize,
    /// The first message held, which clicking opens.
    pub first: Held,
}

impl Tally {
    /// Notes `held`, which pausing kept from notifying.
    /// Forgets what was held in `channel`, which the user just read.
    pub fn read(&mut self, channel: &str) {
        // A collapsed thread's replies stay unread when its channel is.
        self.held
            .retain(|held| held.in_thread || held.channel_id != channel);
    }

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
    /// unread, and starts over. Its first message, which clicking opens,
    /// is the earliest from `server`, the shown one, when there is one.
    pub fn look(
        &mut self,
        paused: bool,
        server: &str,
        unread: impl Fn(&Held) -> bool,
    ) -> Option<Summary> {
        let ended = self.paused && !paused;
        if paused && !self.paused {
            self.held.clear();
        }
        self.paused = paused;
        if !ended {
            return None;
        }
        let held = std::mem::take(&mut self.held);
        let mut held: Vec<Held> = held.into_iter().filter(|held| unread(held)).collect();
        held.sort_by_key(|held| held.server != server);
        summarize(held)
    }
}

fn summarize(held: Vec<Held>) -> Option<Summary> {
    let first = held.first()?.clone();
    let direct = held.iter().filter(|held| held.direct).count();
    let mentions = held
        .iter()
        .filter(|held| !held.direct && held.mention)
        .count();
    let mut channels: Vec<&str> = held.iter().map(|held| held.channel_id.as_str()).collect();
    channels.sort_unstable();
    channels.dedup();
    Some(Summary {
        mentions,
        direct,
        other: held.len() - direct - mentions,
        channels: channels.len(),
        first,
    })
}

impl Summary {
    /// "4 mentions and 2 direct messages in 3 channels".
    pub fn body(&self) -> SharedString {
        let mut parts: Vec<String> = Vec::new();
        if self.mentions > 0 {
            parts.push(crate::t!("paused-summary-mentions", count = self.mentions).to_string());
        }
        if self.direct > 0 {
            parts.push(crate::t!("paused-summary-direct", count = self.direct).to_string());
        }
        if self.other > 0 {
            parts.push(crate::t!("paused-summary-other", count = self.other).to_string());
        }
        let what = match parts.as_slice() {
            [one] => one.clone().into(),
            [first, second] => crate::t!(
                "paused-summary-two",
                first = first.clone(),
                second = second.clone()
            ),
            [first, second, third] => crate::t!(
                "paused-summary-three",
                first = first.clone(),
                second = second.clone(),
                third = third.clone()
            ),
            _ => SharedString::default(),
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

/// A notification `arrival` just showed on `server`, for the summary
/// after the user was away (#1795).
pub(crate) fn shown(
    arrival: &crate::live::Arrival,
    notification: &matty_notify::Notification,
    server: &str,
) -> Held {
    use matty_notify::ChannelKind;
    Held {
        direct: matches!(
            arrival.event.channel_kind,
            ChannelKind::Direct | ChannelKind::Group
        ),
        mention: notification.mention,
        server: server.to_owned(),
        in_thread: arrival.collapsed_threads && !notification.root_id.is_empty(),
        channel_id: notification.channel_id.clone(),
        post_id: notification.post_id.clone(),
        root_id: notification.root_id.clone(),
    }
}

/// What pausing kept `arrival` from saying on `server`: something only
/// when notifications are paused, it does not get through anyway (as a
/// person on the Do not disturb list does), and it would notify otherwise.
pub(crate) fn held(
    arrival: &crate::live::Arrival,
    app: &matty_notify::AppState,
    server: &str,
) -> Option<Held> {
    use matty_notify::ChannelKind;
    if !app.dnd || arrival.decide(app.clone()).is_some() {
        return None;
    }
    let would = arrival.decide(matty_notify::AppState {
        dnd: false,
        ..app.clone()
    })?;
    Some(Held {
        direct: matches!(
            arrival.event.channel_kind,
            ChannelKind::Direct | ChannelKind::Group
        ),
        mention: would.mention,
        server: server.to_owned(),
        in_thread: arrival.collapsed_threads && !would.root_id.is_empty(),
        channel_id: would.channel_id,
        post_id: would.post_id,
        root_id: would.root_id,
    })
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
            mention: true,
            server: "dev".into(),
            in_thread: false,
        }
    }

    #[test]
    fn a_pause_sums_up_only_when_it_ends() {
        let mut tally = Tally::default();
        assert_eq!(tally.look(true, "dev", |_| true), None);
        tally.hold(held("a", "town", false));
        tally.hold(held("b", "town", false));
        tally.hold(held("b", "town", false));
        tally.hold(held("c", "dm", true));
        assert_eq!(tally.look(true, "dev", |_| true), None);
        let summary = tally.look(false, "dev", |_| true).unwrap();
        assert_eq!(
            (summary.mentions, summary.direct, summary.channels),
            (2, 1, 2)
        );
        assert_eq!(summary.first.post_id, "a");
        assert_eq!(summary.other, 0);
        // It starts over.
        assert_eq!(tally.look(false, "dev", |_| true), None);
    }

    #[test]
    fn what_was_read_meanwhile_drops_out() {
        let mut tally = Tally::default();
        tally.look(true, "dev", |_| true);
        tally.hold(held("a", "town", false));
        tally.hold(held("c", "dm", true));
        let summary = tally
            .look(false, "dev", |held| held.channel_id == "dm")
            .unwrap();
        assert_eq!(
            (summary.mentions, summary.direct, summary.channels),
            (0, 1, 1)
        );
        assert_eq!(summary.first.post_id, "c");
        tally.look(true, "dev", |_| true);
        tally.hold(held("d", "town", false));
        assert_eq!(tally.look(false, "dev", |_| false), None);
    }

    #[test]
    fn a_channel_read_in_the_window_drops_out_and_others_count_apart() {
        let mut tally = Tally::default();
        tally.hold(held("a", "town", false));
        tally.hold(Held {
            mention: false,
            ..held("b", "busy", false)
        });
        tally.hold(held("c", "dm", true));
        tally.read("town");
        let summary = tally.look(false, "dev", |_| true).unwrap();
        assert_eq!(
            (
                summary.mentions,
                summary.direct,
                summary.other,
                summary.channels
            ),
            (0, 1, 1, 2)
        );
    }

    #[test]
    fn a_new_pause_forgets_the_last_one() {
        let mut tally = Tally::default();
        tally.hold(held("stale", "town", false));
        assert_eq!(tally.look(false, "dev", |_| false), None);
        tally.hold(held("a", "town", false));
        let summary = tally.look(false, "dev", |_| true).unwrap();
        assert_eq!(summary.mentions, 1);
    }
}
