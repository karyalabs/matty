//! The messages waiting to send (#2158): the connection banner's count
//! opens a list of them, each with Jump, Edit and Discard, and says which
//! wait for the connection, which for their files and which failed.

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};

use super::MainWindow;
use crate::style::{metrics, scaled};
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

/// Edit takes a message back into its composer, which holds text only:
/// one with files, or a thread reply, is jumped to instead.
pub(super) fn editable(send: &matty_sync::Outgoing) -> bool {
    send.root_id.is_empty() && send.file_ids.is_empty() && send.local_files.is_empty()
}

impl MainWindow {
    /// The new unsent messages from sync, oldest first.
    pub(super) fn set_outbox(&mut self, outbox: Vec<matty_sync::Outgoing>, cx: &mut Context<Self>) {
        self.outbox = outbox;
        cx.notify();
    }

    /// The conversation's name as the sidebar shows it, or "the channel".
    fn outbox_place(&self, channel: &str, cx: &App) -> SharedString {
        self.sidebar
            .read(cx)
            .model()
            .categories
            .iter()
            .flat_map(|category| category.rows.iter())
            .find(|row| row.id.as_ref() == channel)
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
            self.open_permalink(channel, root.clone(), window, cx);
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
            let (view, send) = (cx.weak_entity(), send.clone());
            notice = notice.action(t!("outbox-undo"), move |window, cx| {
                view.update(cx, |this, cx| this.put_back_unsent(&send, window, cx))
                    .ok();
            });
        }
        self.toasts.update(cx, |toasts, cx| {
            toasts.push(
                format!("outbox-discarded.{}", send.pending_post_id),
                notice,
                cx,
            )
        });
    }

    /// "2 messages waiting to send" in the connection banner: a link that
    /// opens the list, or plain words when there is no list to show.
    pub(super) fn outbox_link(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.queued == 0 {
            return None;
        }
        let label = t!("outbox-count", count = self.queued);
        let theme = UiTheme::read(cx);
        if self.outbox.is_empty() {
            return Some(div().flex_shrink_0().child(label).into_any_element());
        }
        // The banner's own color: red while offline.
        let color = if self.banner == super::ConnectionState::Offline {
            theme.colors.destructive
        } else {
            theme.colors.foreground
        };
        Some(
            div()
                .id("banner.outbox.open")
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(theme.space(1.))
                .cursor_pointer()
                // On the words alone: the menu inside takes the text style.
                .child(div().underline().child(label))
                .child(
                    lucide(LucideIcon::ChevronDown)
                        .size(scaled(theme, metrics::ICON_TINY))
                        .text_color(color),
                )
                .on_click(
                    cx.listener(|this, event: &gpui_kit::ClickEvent, window, cx| {
                        this.open_outbox_menu(event.position(), window, cx)
                    }),
                )
                .child(crate::pointer_menu::host(
                    &self.outbox_menu,
                    t!("outbox-title"),
                ))
                .into_any_element(),
        )
    }

    /// The unsent messages as a menu: each opens to Jump, Take back to
    /// edit and Discard, under where it is and what it waits for.
    fn open_outbox_menu(
        &mut self,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        let mut items = vec![MenuItem::label("outbox.title", t!("outbox-title"))];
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
            let mut actions = vec![
                item("jump", t!("outbox-jump"), LucideIcon::CornerDownRight).on_click(on(
                    |this, send, window, cx| this.outbox_jump(send, window, cx),
                )),
            ];
            if editable(send) {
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
    use super::*;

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
        let mut files = send("hi");
        files.file_ids = vec!["f1".into()];
        assert!(!editable(&files));
    }
}
