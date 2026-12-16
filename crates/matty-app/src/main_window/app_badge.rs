//! The app icon's badge (#141) and the notifications behind it: the badge
//! goes to the dock, the taskbar and the tray icon, whose tooltip and the
//! log say what makes up its count, and a notification leaves the screen
//! once what it was about is read, wherever it was read.

use std::collections::{BTreeSet, HashMap};

use gpui_kit::Context;
use matty_notify::Badge;

use super::MainWindow;

/// A channel with Matty's notifications on screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Shown {
    /// The threads they were about, under Collapsed Reply Threads; empty
    /// for posts in the channel itself.
    roots: BTreeSet<String>,
    /// What they were about has been seen unread since. Until then a
    /// read channel is one whose new post the sidebar has not counted yet.
    waited: bool,
}

/// The channels in `shown` whose notifications should go: all of them when
/// the badge has just cleared, else those whose posts and threads were
/// unread and now are not. `waiting` says whether a channel, with the
/// threads notified in it, still waits; `None` when this window cannot
/// tell (another server's channel), which keeps its notifications until
/// the badge clears.
pub(super) fn to_withdraw(
    shown: &mut HashMap<String, Shown>,
    cleared: bool,
    waiting: impl Fn(&str, &BTreeSet<String>) -> Option<bool>,
) -> Vec<String> {
    if cleared {
        return shown.drain().map(|(channel, _)| channel).collect();
    }
    let mut read = Vec::new();
    shown.retain(
        |channel, notified| match waiting(channel, &notified.roots) {
            Some(true) => {
                notified.waited = true;
                true
            }
            Some(false) if notified.waited => {
                read.push(channel.clone());
                false
            }
            _ => true,
        },
    );
    read.sort();
    read
}

impl MainWindow {
    /// Updates the app icon badge (#141); signed out, the sidebar is
    /// loading and the badge clears.
    pub(super) fn update_badge(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx).get();
        let (count_wide, unread_dot) = (settings.badge_muted_channel_wide, settings.unread_badge);
        let rail = self.teams_model.read(cx);
        let sidebar = self.sidebar.read(cx).model();
        let badge = crate::badge::dock_badge(sidebar, rail.teams(), rail.current(), count_wide);
        let badge = crate::badge::with_servers(badge, rail.servers(), rail.current_server());
        let sources = crate::badge::sources(
            sidebar,
            rail.teams(),
            rail.current(),
            rail.servers(),
            rail.current_server(),
            count_wide,
        );
        let team = rail.current().and_then(|current| {
            rail.teams()
                .iter()
                .find(|team| team.id == *current)
                .map(|team| team.name.to_string())
        });
        let detail = crate::badge::detail(&sources, team.as_deref());
        self.withdraw_read(badge, cx);
        let badge = crate::badge::shown(badge, unread_dot);
        // The first badge always goes out, clearing what an earlier run
        // left on the dock.
        let changed = self.badge != Some(badge);
        if changed {
            tracing::info!(
                ?badge,
                sources = %crate::badge::log_line(&sources),
                "app icon badge"
            );
            self.badge = Some(badge);
            self.notifier.set_badge(badge);
            #[cfg(target_os = "windows")]
            if let Some(taskbar) = &self.taskbar_badge {
                taskbar.set(badge != Badge::Clear);
            }
        }
        if changed || self.badge_detail != detail {
            self.badge_detail.clone_from(&detail);
            crate::badge_tray(badge, detail, cx);
        }
        #[cfg(target_family = "wasm")]
        self.set_page_title(cx);
    }

    /// Notes a notification on screen, so it can go once read.
    pub(super) fn track_shown(&mut self, notification: &matty_notify::Notification) {
        if notification.channel_id.is_empty() {
            return;
        }
        let shown = self
            .shown_notifications
            .entry(notification.channel_id.clone())
            .or_default();
        let threads = self.collapsed_threads.is_some_and(|(_, on)| on);
        if threads && !notification.root_id.is_empty() {
            shown.roots.insert(notification.root_id.clone());
        }
    }

    /// Withdraws the notifications whose channel or thread became read,
    /// here or in another client, and all of them when `badge`, before the
    /// unread-dot setting, clears.
    fn withdraw_read(&mut self, badge: Badge, cx: &mut Context<Self>) {
        let cleared = badge == Badge::Clear && self.waiting_badge != Badge::Clear;
        self.waiting_badge = badge;
        let threads = self.threads.read(cx).model();
        let live = self.live.as_ref();
        let read = to_withdraw(&mut self.shown_notifications, cleared, |channel, roots| {
            let row = live?.row_on_any_team(channel).0?;
            let thread_waits = roots.iter().any(|root| {
                threads
                    .threads
                    .iter()
                    .find(|row| row.thread.root.id.as_ref() == root)
                    // A thread the list does not hold may still be unread.
                    .is_none_or(|row| row.summary.unread())
            });
            Some(row.unread || row.mentions > 0 || thread_waits)
        });
        for channel in read {
            self.notifier.withdraw(&channel);
        }
    }

    /// Clears the app icon's badge as Matty quits, so the dock does not
    /// keep a count for an app that is gone.
    pub(super) fn clear_badge_on_quit(
        &mut self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()>>> {
        self.badge = Some(Badge::Clear);
        self.notifier.clear_on_quit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(channels: &[&str]) -> HashMap<String, Shown> {
        channels
            .iter()
            .map(|channel| ((*channel).to_owned(), Shown::default()))
            .collect()
    }

    #[test]
    fn a_notification_goes_once_its_channel_is_read_elsewhere() {
        let mut notified = shown(&["a", "b"]);
        // Shown before the sidebar counted the post: nothing goes yet.
        assert!(to_withdraw(&mut notified, false, |_, _| Some(false)).is_empty());
        assert!(to_withdraw(&mut notified, false, |_, _| Some(true)).is_empty());
        // Another client read "a"; "b" waits on.
        let read = to_withdraw(&mut notified, false, |channel, _| Some(channel == "b"));
        assert_eq!(read, ["a"]);
        assert!(notified.contains_key("b") && !notified.contains_key("a"));
    }

    #[test]
    fn another_servers_notification_stays_until_the_badge_clears() {
        let mut notified = shown(&["elsewhere"]);
        assert!(to_withdraw(&mut notified, false, |_, _| None).is_empty());
        assert_eq!(to_withdraw(&mut notified, true, |_, _| None), ["elsewhere"]);
        assert!(notified.is_empty());
    }
}
