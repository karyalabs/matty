//! The messages waiting to send (#2158): the connection banner's count
//! opens a list of them, each with Jump, Edit and Discard, and says which
//! wait for the connection, which for their files and which failed. A
//! failed one keeps the banner open once the connection is back.

use crate::window_host::WindowHost as _;
use gpui_icons::LucideIcon;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};

use super::{ConnectionState, MainWindow};
use crate::style::{glyph, metrics, row};
use crate::t;
use crate::ui::menu::MenuItem;
use crate::ui::theme::UiTheme;

/// Where an unsent message stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    /// Waits for the connection.
    Waiting,
    /// Waits for its files to upload first.
    Uploading(usize),
    /// The server refused it, and why; it waits for Retry or Discard.
    Failed(Option<SharedString>),
}

impl Stage {
    pub(super) fn of(send: &matty_sync::Outgoing) -> Self {
        if let Some(error) = &send.last_error {
            Self::Failed(crate::offline::not_sent_reason(error))
        } else if !send.local_files.is_empty() {
            Self::Uploading(send.local_files.len())
        } else {
            Self::Waiting
        }
    }

    fn label(&self) -> SharedString {
        match self {
            Self::Waiting => t!("outbox-waiting"),
            Self::Uploading(count) => t!("outbox-uploading", count = *count),
            Self::Failed(reason) => crate::offline::not_sent(reason.as_ref()),
        }
    }
}

/// The line a send shows: its first line of text, or its files' count
/// when it has no text.
pub(super) fn summary(send: &matty_sync::Outgoing) -> SharedString {
    let first = send
        .message
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty());
    match first {
        Some(line) => line.to_string().into(),
        None => t!(
            "outbox-files",
            count = send.file_ids.len() + send.local_files.len()
        ),
    }
}

/// Whether the server refused a reply whose thread is gone: no retry can
/// send it and there is no thread to jump to.
fn thread_gone(send: &matty_sync::Outgoing) -> bool {
    send.root_gone && send.last_error.is_some()
}

/// Edit takes a message back into its channel's composer, which holds text
/// only: one with files, or a reply to a thread still there, is jumped to
/// instead.
pub(super) fn editable(send: &matty_sync::Outgoing) -> bool {
    (send.root_id.is_empty() || thread_gone(send))
        && send.file_ids.is_empty()
        && send.local_files.is_empty()
}

impl MainWindow {
    /// The new unsent messages from sync, oldest first.
    pub(super) fn set_outbox(&mut self, outbox: Vec<matty_sync::Outgoing>, cx: &mut Context<Self>) {
        // Without its connection's words, the banner closes without them too.
        if self.banner == ConnectionState::Online && self.failed_sends() > 0 {
            self.banner_last = ConnectionState::Online;
        }
        self.outbox = outbox;
        cx.notify();
    }

    /// How many sends the server refused; they wait for the user.
    pub(super) fn failed_sends(&self) -> usize {
        self.outbox
            .iter()
            .filter(|send| send.last_error.is_some())
            .count()
    }

    /// The conversation's name as the sidebar shows it, or "the channel".
    fn outbox_place(&self, channel: &str, cx: &App) -> SharedString {
        self.sidebar
            .read(cx)
            .model()
            .row(channel)
            .map_or_else(|| t!("outbox-unknown-place"), |row| row.name.clone())
    }

    /// Opens where the message waits: its channel at it, or its thread.
    fn outbox_jump(
        &mut self,
        send: &matty_sync::Outgoing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let channel: SharedString = send.channel_id.clone().into();
        if send.root_id.is_empty() {
            self.open_permalink(channel, send.pending_post_id.clone().into(), window, cx);
        } else {
            let root: SharedString = send.root_id.clone().into();
            if thread_gone(send) {
                self.open_channel(channel, window, cx);
            } else {
                self.open_permalink(channel, root.clone(), window, cx);
            }
            self.open_thread(root, cx);
        }
    }

    /// Takes the message out of the outbox and back into its channel's
    /// composer, after anything already drafted there.
    fn outbox_edit(
        &mut self,
        send: &matty_sync::Outgoing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.drop_from_outbox(send, cx) {
            self.put_back_unsent(send, window, cx);
        }
    }

    /// Puts an unsent message's text in its channel's composer.
    fn put_back_unsent(
        &mut self,
        send: &matty_sync::Outgoing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let channel: SharedString = send.channel_id.clone().into();
        cx.set_global(crate::channel::ChannelQuote(Some((
            channel.clone(),
            send.message.clone(),
        ))));
        self.open_channel(channel, window, cx);
        // A channel already on screen gets no new model to take it.
        self.channel
            .update(cx, |view, cx| view.take_private_reply(window, cx));
    }

    /// Drops the message from the outbox; whether there was a connection
    /// to sync to ask.
    fn drop_from_outbox(&mut self, send: &matty_sync::Outgoing, cx: &mut Context<Self>) -> bool {
        let Some(live) = &self.live else {
            return false;
        };
        live.send(matty_sync::Command::Discard {
            pending_post_id: send.pending_post_id.clone(),
        });
        // A reminder on it would wait on a message that never went.
        crate::nudges::cancel(&send.pending_post_id, cx);
        true
    }

    /// Discards the message, with Undo, which puts a text message back in
    /// its composer.
    fn outbox_discard(
        &mut self,
        send: &matty_sync::Outgoing,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.drop_from_outbox(send, cx) {
            return;
        }
        let mut notice = crate::ui::toast::Notice::new(t!("outbox-discarded"))
            .timeout(std::time::Duration::from_secs(6));
        if editable(send) {
            let send = send.clone();
            let undo = Self::pressed(cx, move |this, window, cx| {
                this.put_back_unsent(&send, window, cx)
            });
            notice = notice.action(t!("outbox-undo"), undo);
        }
        self.show_notice(
            format!("outbox-discarded.{}", send.pending_post_id),
            notice,
            cx,
        );
    }

    /// "2 messages waiting to send", "1 message not sent" or both in the
    /// connection banner: a link that opens the list, or plain words when
    /// there is no list to show.
    pub(super) fn outbox_link(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let failed = self.failed_sends();
        // Online, a send goes at once: beside a failed one, its count would
        // only flash by.
        let waiting = self.queued > 0 && (failed == 0 || self.banner != ConnectionState::Online);
        let waiting = waiting.then(|| t!("outbox-count", count = self.queued));
        let failed = (failed > 0).then(|| t!("outbox-count-failed", count = failed));
        let label = match (waiting, failed) {
            (Some(waiting), Some(failed)) => format!("{waiting} · {failed}").into(), // i18n-ignore: two counts
            (Some(label), None) | (None, Some(label)) => label,
            (None, None) => return None,
        };
        let theme = UiTheme::read(cx);
        if self.outbox.is_empty() {
            return Some(div().flex_shrink_0().child(label).into_any_element());
        }
        // The banner's own color: red while offline.
        let color = if self.banner == ConnectionState::Offline {
            theme.colors.destructive
        } else {
            theme.colors.foreground
        };
        Some(
            row(theme, 1.)
                .id("banner.outbox.open")
                .test_support()
                .role(gpui_kit::Role::Button)
                .aria_label(label.clone())
                .flex_shrink_0()
                .cursor_pointer()
                // On the words alone: the menu inside takes the text style.
                .child(div().underline().child(label))
                .child(glyph(
                    LucideIcon::ChevronDown,
                    metrics::ICON_TINY,
                    color,
                    theme,
                ))
                .on_click(
                    cx.listener(|this, event: &gpui_kit::ClickEvent, window, cx| {
                        this.open_outbox_menu(event.position(), window, cx)
                    }),
                )
                .child(crate::pointer_menu::host(
                    &self.outbox_menu,
                    self.outbox_title(),
                ))
                .into_any_element(),
        )
    }

    fn outbox_title(&self) -> SharedString {
        if self.queued == 0 {
            t!("outbox-title-failed")
        } else {
            t!("outbox-title")
        }
    }

    /// The unsent messages as a menu: each opens to Jump, Take back to
    /// edit and Discard, under where it is and what it waits for. A reply
    /// whose thread is gone has nowhere to jump to.
    fn open_outbox_menu(
        &mut self,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        let mut items = vec![MenuItem::label("outbox.title", self.outbox_title())];
        for (index, send) in self.outbox.iter().enumerate() {
            let stage = Stage::of(send);
            let item = |name: &str, label: SharedString, icon: LucideIcon| {
                MenuItem::new(SharedString::from(format!("outbox.{index}.{name}")), label)
                    .icon(icon)
            };
            let on = |run: fn(
                &mut MainWindow,
                &matty_sync::Outgoing,
                &mut Window,
                &mut Context<MainWindow>,
            )| {
                let (view, send) = (view.clone(), send.clone());
                move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                    view.update(cx, |this, cx| run(this, &send, window, cx))
                        .ok();
                }
            };
            let editable = editable(send);
            let mut actions = Vec::new();
            if !(editable && thread_gone(send)) {
                actions.push(
                    item("jump", t!("outbox-jump"), LucideIcon::CornerDownRight).on_click(on(
                        |this, send, window, cx| this.outbox_jump(send, window, cx),
                    )),
                );
            }
            if editable {
                actions.push(
                    item("edit", t!("outbox-edit"), LucideIcon::Pencil).on_click(on(
                        |this, send, window, cx| this.outbox_edit(send, window, cx),
                    )),
                );
            }
            actions.push(
                item("discard", t!("outbox-discard"), LucideIcon::Trash2)
                    .destructive()
                    .on_click(on(|this, send, window, cx| {
                        this.outbox_discard(send, window, cx)
                    })),
            );
            items.push(
                MenuItem::submenu(
                    SharedString::from(format!("outbox.{index}")),
                    summary(send),
                    actions,
                )
                .description(format!(
                    "{} · {}", // i18n-ignore: a place and a state
                    self.outbox_place(&send.channel_id, cx),
                    stage.label()
                )),
            );
        }
        crate::pointer_menu::open_at(&self.outbox_menu, "outbox", items, at, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::test::TestQueryExt as _;
    use gpui_kit::{Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
    use matty_sync::{ChangeSet, Outgoing};

    use super::*;
    use crate::main_window::switch_tests::{launch, posts};

    fn send(message: &str) -> matty_sync::Outgoing {
        matty_sync::Outgoing {
            pending_post_id: "me:1".into(),
            channel_id: "c".into(),
            message: message.into(),
            ..Default::default()
        }
    }

    #[test]
    fn each_send_says_what_it_waits_for() {
        assert_eq!(Stage::of(&send("hi")), Stage::Waiting);
        let mut files = send("");
        files.local_files = vec!["/tmp/a.png".into(), "/tmp/b.png".into()];
        assert_eq!(Stage::of(&files), Stage::Uploading(2));
        let mut failed = files.clone();
        failed.last_error = Some("This channel is archived.".into());
        assert_eq!(
            Stage::of(&failed).label(),
            "Not sent. This channel is archived.",
            "a failure outranks files and says why"
        );
    }

    #[test]
    fn a_send_reads_as_its_first_line_or_its_files() {
        assert_eq!(
            summary(&send("\n  Lunch at noon?\nsecond")).as_ref(),
            "Lunch at noon?"
        );
        let mut files = send(" ");
        files.file_ids = vec!["f1".into()];
        assert_eq!(summary(&files).as_ref(), "1 file");
    }

    #[test]
    fn only_a_channel_message_of_text_goes_back_to_the_composer() {
        assert!(editable(&send("hi")));
        let mut reply = send("hi");
        reply.root_id = "root".into();
        assert!(!editable(&reply));
        // Refused with its thread gone, it has only the channel left.
        reply.last_error = Some("Invalid RootId parameter.".into());
        assert!(!editable(&reply));
        reply.root_gone = true;
        assert!(editable(&reply));
        let mut files = send("hi");
        files.file_ids = vec!["f1".into()];
        assert!(!editable(&files));
    }

    /// The window online with `town` open, and `sends` as its outbox.
    struct Scene<'a> {
        view: Entity<MainWindow>,
        sender: async_channel::Sender<ChangeSet>,
        cx: &'a mut VisualTestContext,
    }

    impl<'a> Scene<'a> {
        fn new(cx: &'a mut TestAppContext, sends: Vec<Outgoing>) -> Self {
            let (view, sender, cx) = launch(cx);
            cx.simulate_resize(size(px(1200.), px(800.)));
            // The banner opens at once: its slide needs the frame clock.
            cx.update(|_, cx| crate::settings::change(cx, |s| s.reduce_motion = true));
            let mut scene = Self { view, sender, cx };
            scene.apply(ChangeSet::Connection(matty_sync::Connection::Loaded));
            scene.view.update_in(scene.cx, |this, window, cx| {
                this.show_channel("town".into(), window, cx);
            });
            scene.apply(posts("town"));
            scene.outbox(sends);
            scene
        }

        fn apply(&mut self, change: ChangeSet) {
            self.sender.try_send(change).unwrap();
            self.settle();
        }

        fn outbox(&mut self, sends: Vec<Outgoing>) {
            self.apply(ChangeSet::Outbox {
                channel_id: "town".into(),
                sends: sends.into(),
            });
        }

        /// Lets the banner slide and the menus open.
        fn settle(&mut self) {
            for _ in 0..3 {
                self.cx.run_until_parked();
                self.cx.update(|window, cx| window.draw(cx).clear(cx));
                self.cx.executor().advance_clock(Duration::from_millis(400));
            }
            self.cx.run_until_parked();
            self.cx.update(|window, cx| window.draw(cx).clear(cx));
        }

        fn drew(&mut self, label: &str) -> bool {
            self.cx.update(|window, _| {
                window
                    .elements()
                    .iter()
                    .any(|element| element.label() == Some(label))
            })
        }

        fn click(&mut self, label: &str) {
            let at = self.cx.update(|window, _| {
                window
                    .elements()
                    .into_iter()
                    .find(|element| element.label() == Some(label))
                    .unwrap_or_else(|| panic!("{label} did not draw"))
                    .bounds()
                    .center()
            });
            self.cx.simulate_mouse_move(at, None, Modifiers::none());
            self.cx.simulate_click(at, Modifiers::none());
            self.settle();
        }

        /// Opens the list from the banner, and its first message's actions.
        fn open_first(&mut self, link: &str) {
            self.click(link);
            self.cx.simulate_keystrokes("down right");
            self.settle();
        }

        fn composer(&mut self) -> String {
            self.view.update(self.cx, |this, cx| {
                let composer = this.channel.read(cx).composer_for_tests().clone();
                composer.read(cx).value(cx).to_string()
            })
        }
    }

    /// A reply the server refused, its thread deleted or not.
    fn refused(root_gone: bool) -> Outgoing {
        Outgoing {
            channel_id: "town".into(),
            root_id: "town-1".into(),
            last_error: Some("Invalid RootId parameter.".into()),
            root_gone,
            ..send("written offline")
        }
    }

    /// The thread its reply was for is gone, so nothing else on screen
    /// shows it: the banner does, online, and gives its text back.
    #[gpui_kit::test]
    fn a_reply_whose_thread_is_gone_goes_back_to_the_composer(cx: &mut TestAppContext) {
        let mut scene = Scene::new(cx, vec![refused(true)]);
        scene.open_first("1 message not sent");
        assert!(scene.drew("Discard"));
        assert!(!scene.drew("Jump to message"), "there is no thread");
        scene.click("Take back to edit");
        assert_eq!(scene.composer(), "written offline");
        scene.outbox(Vec::new());
        assert!(!scene.drew("1 message not sent"), "nothing is left to say");
    }

    #[gpui_kit::test]
    fn a_discarded_reply_comes_back_with_undo(cx: &mut TestAppContext) {
        let mut scene = Scene::new(cx, vec![refused(true)]);
        scene.open_first("1 message not sent");
        scene.click("Discard");
        scene.outbox(Vec::new());
        assert_eq!(scene.composer(), "");
        scene.click("Undo");
        assert_eq!(scene.composer(), "written offline");
    }

    #[gpui_kit::test]
    fn a_refused_reply_to_a_live_thread_is_jumped_to(cx: &mut TestAppContext) {
        let mut scene = Scene::new(cx, vec![refused(false)]);
        scene.open_first("1 message not sent");
        assert!(!scene.drew("Take back to edit"), "it belongs in its thread");
        assert!(scene.drew("Jump to message"));
    }

    /// Online, a send goes at once and needs no banner; a failed one waits
    /// for the user, and offline is counted beside those still to go.
    #[gpui_kit::test]
    fn the_banner_counts_failed_sends_apart(cx: &mut TestAppContext) {
        let waiting = Outgoing {
            pending_post_id: "me:2".into(),
            channel_id: "town".into(),
            ..send("later")
        };
        let mut scene = Scene::new(cx, vec![waiting.clone()]);
        assert!(!scene.drew("1 message waiting to send"));
        scene.outbox(vec![refused(false), waiting]);
        assert!(scene.drew("1 message not sent"));
        scene.view.update(scene.cx, |this, cx| {
            this.set_connection(ConnectionState::Offline, cx)
        });
        for _ in 0..10 {
            scene.settle();
        }
        assert!(scene.drew("1 message waiting to send · 1 message not sent"));
    }
}
