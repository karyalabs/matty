//! The app icon's badge (#141) and the notifications behind it: the badge
//! goes to the dock, the taskbar and the tray icon, whose tooltip and the
//! log say what makes up its count, and a notification leaves the screen
//! once what it was about is read, wherever it was read.

use std::collections::{BTreeSet, HashMap};

use gpui_kit::Context;
use matty_notify::Badge;

use super::MainWindow;
use crate::window_host::WindowHost as _;

/// What is unread on one server, collected once per badge update: each
/// channel the sidebars hold, and the followed threads where the window
/// knows them (only on the server it shows).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Unread {
    /// Channel id to whether it has unread messages or mentions.
    pub(super) channels: HashMap<String, bool>,
    /// Thread root to whether it has unread replies.
    pub(super) threads: Option<HashMap<String, bool>>,
}

/// A channel with Matty's notifications on screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Shown {
    /// The threads they were about, under Collapsed Reply Threads; empty
    /// for posts in the channel itself.
    roots: BTreeSet<String>,
    /// What they were about has been seen unread since. Until then a
    /// read channel is one whose new post the sidebar has not counted yet.
    waited: bool,
}

/// The notifications on screen, by server (its data key) and channel.
#[derive(Debug, Default)]
pub(super) struct ShownNotifications {
    shown: HashMap<(String, String), Shown>,
}

impl ShownNotifications {
    /// Notes `notification`, just shown for the server `server`; `threads`
    /// is whether that server collapses reply threads.
    pub(super) fn shown(
        &mut self,
        server: &str,
        notification: &matty_notify::Notification,
        threads: bool,
    ) {
        if notification.channel_id.is_empty() {
            return;
        }
        let shown = self
            .shown
            .entry((server.to_owned(), notification.channel_id.clone()))
            .or_default();
        if threads && !notification.root_id.is_empty() {
            shown.roots.insert(notification.root_id.clone());
        }
    }

    /// The servers with notifications on screen.
    pub(super) fn servers(&self) -> BTreeSet<&str> {
        self.shown
            .keys()
            .map(|(server, _)| server.as_str())
            .collect()
    }

    /// The channels whose notifications should go: those whose posts and
    /// threads were seen unread and are now read, by `unread`. A channel or
    /// thread `unread` doesn't know about keeps its notifications: only a
    /// read the server confirmed takes them away, never a badge that drops
    /// for another reason (a setting, a mute).
    pub(super) fn read(&mut self, unread: &HashMap<String, Unread>) -> Vec<String> {
        let mut read = Vec::new();
        self.shown.retain(|(server, channel), notified| {
            let Some(waiting) = waits(unread.get(server), channel, &notified.roots) else {
                return true;
            };
            if waiting {
                notified.waited = true;
                true
            } else if notified.waited {
                read.push(channel.clone());
                false
            } else {
                true
            }
        });
        read.sort();
        read
    }
}

/// Whether `channel`, with the threads in `roots`, still has something
/// unread; `None` when `unread` cannot tell.
fn waits(unread: Option<&Unread>, channel: &str, roots: &BTreeSet<String>) -> Option<bool> {
    let unread = unread?;
    let channel_waits = *unread.channels.get(channel)?;
    let threads_wait = if roots.is_empty() {
        false
    } else {
        let threads = unread.threads.as_ref()?;
        // A thread the list does not hold may still be unread.
        roots
            .iter()
            .any(|root| threads.get(root).copied().unwrap_or(true))
    };
    Some(channel_waits || threads_wait)
}

impl MainWindow {
    /// Updates the app icon badge (#141); signed out, the sidebar is
    /// loading and the badge clears.
    pub(super) fn update_badge(&mut self, cx: &mut Context<Self>) {
        let settings = crate::settings::get(cx);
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
        let team = rail.current_team().map(|team| team.name.to_string());
        let detail = crate::badge::detail(&sources, team.as_deref());
        self.withdraw_read(cx);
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

    /// Withdraws the notifications whose channel or thread became read,
    /// here or in another client, on the server shown or another one. The
    /// unread state is read once per update, from each server's sidebars.
    fn withdraw_read(&mut self, cx: &mut Context<Self>) {
        let servers = self.shown_notifications.servers();
        if servers.is_empty() {
            return;
        }
        let shown_key = self.account_key(cx);
        let mut unread = HashMap::new();
        for server in servers {
            let state = if shown_key.as_deref() == Some(server) {
                let Some(live) = &self.live else { continue };
                let threads = self.threads.read(cx).model();
                Unread {
                    channels: live.channel_unreads(),
                    threads: Some(
                        threads
                            .threads
                            .iter()
                            .map(|row| (row.thread.root.id.to_string(), row.summary.unread()))
                            .collect(),
                    ),
                }
            } else if let Some(watch) = self.watches.get(server) {
                Unread {
                    channels: watch.channel_unreads(),
                    threads: None,
                }
            } else {
                continue;
            };
            unread.insert(server.to_owned(), state);
        }
        for channel in self.shown_notifications.read(&unread) {
            self.notifier.withdraw(&channel);
        }
    }

    /// A message deleted, on any server, takes its notification with it, its
    /// repeats and its place in Recent notifications and the summaries.
    pub(super) fn take_back_deleted(&mut self, change: &matty_sync::ChangeSet) {
        let matty_sync::ChangeSet::PostChanged(post) = change else {
            return;
        };
        if post.delete_at == 0 {
            return;
        }
        self.persistent.stop(&post.id);
        self.paused.gone(&post.id);
        self.away.gone(&post.id);
        self.recent_notified
            .retain(|recent| recent.post_id != post.id);
        self.notifier.withdraw_post(&post.id);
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

    fn notification(channel: &str, root: &str) -> matty_notify::Notification {
        matty_notify::Notification {
            title: "Ada".into(),
            body: String::new(),
            image: None,
            channel_id: channel.into(),
            post_id: "p".into(),
            root_id: root.into(),
            mention: true,
            sound: None,
        }
    }

    fn server(channels: &[(&str, bool)], threads: Option<&[(&str, bool)]>) -> Unread {
        let map = |pairs: &[(&str, bool)]| {
            pairs
                .iter()
                .map(|(id, unread)| ((*id).to_owned(), *unread))
                .collect()
        };
        Unread {
            channels: map(channels),
            threads: threads.map(map),
        }
    }

    fn on(name: &str, state: Unread) -> HashMap<String, Unread> {
        HashMap::from([(name.to_owned(), state)])
    }

    #[test]
    fn a_notification_goes_once_its_channel_turns_from_unread_to_read() {
        let mut shown = ShownNotifications::default();
        shown.shown("here", &notification("a", ""), false);
        shown.shown("here", &notification("b", ""), false);
        // Shown before the sidebar counted the post: nothing goes yet.
        let read_both = on("here", server(&[("a", false), ("b", false)], Some(&[])));
        assert!(shown.read(&read_both).is_empty());
        let unread_both = on("here", server(&[("a", true), ("b", true)], Some(&[])));
        assert!(shown.read(&unread_both).is_empty());
        // Another client read "a"; "b" waits on.
        let a_read = on("here", server(&[("a", false), ("b", true)], Some(&[])));
        assert_eq!(shown.read(&a_read), ["a"]);
        assert_eq!(shown.read(&a_read), Vec::<String>::new());
    }

    /// Turning "Count @channel, @all and @here in muted channels" off can
    /// clear the badge with nothing read: the channel is still unread, so
    /// its notification stays.
    #[test]
    fn a_badge_that_clears_without_a_read_withdraws_nothing() {
        let mut shown = ShownNotifications::default();
        shown.shown("here", &notification("muted", ""), false);
        let unread = on("here", server(&[("muted", true)], Some(&[])));
        assert!(shown.read(&unread).is_empty());
        assert!(shown.read(&unread).is_empty());
        // And a channel the window cannot see keeps its notification.
        assert!(shown.read(&HashMap::new()).is_empty());
        assert!(shown.read(&on("here", server(&[], Some(&[])))).is_empty());
    }

    #[test]
    fn another_servers_notification_goes_when_that_server_reads_it() {
        let mut shown = ShownNotifications::default();
        shown.shown("acme", &notification("ops", ""), true);
        assert_eq!(shown.servers(), BTreeSet::from(["acme"]));
        assert!(
            shown
                .read(&on("acme", server(&[("ops", true)], None)))
                .is_empty()
        );
        // The server shown has a channel by the same id: not this one.
        assert!(
            shown
                .read(&on("here", server(&[("ops", false)], Some(&[]))))
                .is_empty()
        );
        assert_eq!(
            shown.read(&on("acme", server(&[("ops", false)], None))),
            ["ops"]
        );
    }

    #[test]
    fn a_thread_reply_goes_once_the_thread_is_read() {
        let mut shown = ShownNotifications::default();
        shown.shown("here", &notification("c", "root"), true);
        // Another server's thread state is unknown: it stays.
        assert!(
            shown
                .read(&on("here", server(&[("c", false)], None)))
                .is_empty()
        );
        let unread = on("here", server(&[("c", false)], Some(&[("root", true)])));
        assert!(shown.read(&unread).is_empty());
        let read = on("here", server(&[("c", false)], Some(&[("root", false)])));
        assert_eq!(shown.read(&read), ["c"]);
    }
}
