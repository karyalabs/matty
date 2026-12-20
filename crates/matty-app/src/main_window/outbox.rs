//! The messages waiting to send (#2158): the connection banner's count
//! opens a list of them, each with Jump, Edit and Discard, and says which
//! wait for the connection, which for their files and which failed.

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::MainWindow;
use crate::style::{self, TypeStyleExt as _, metrics, scaled};
use crate::t;
use crate::ui::button::{Button, ButtonSize, ButtonVariant};
use crate::ui::theme::UiTheme;

/// Where an unsent message stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage {
    /// Waits for the connection.
    Waiting,
    /// Waits for its files to upload first.
    Uploading(usize),
    /// The server refused it; it waits for Retry or Discard.
    Failed,
}

impl Stage {
    pub(super) fn of(send: &matty_sync::Outgoing) -> Self {
        if send.last_error.is_some() {
            Self::Failed
        } else if !send.local_files.is_empty() {
            Self::Uploading(send.local_files.len())
        } else {
            Self::Waiting
        }
    }

    fn label(self) -> SharedString {
        match self {
            Self::Waiting => t!("outbox-waiting"),
            Self::Uploading(count) => t!("outbox-uploading", count = count),
            Self::Failed => t!("outbox-failed"),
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
        let theme = UiTheme::read(cx).clone();
        if self.outbox.is_empty() {
            return Some(div().flex_shrink_0().child(label).into_any_element());
        }
        let rows: Vec<(matty_sync::Outgoing, SharedString)> = self
            .outbox
            .iter()
            .map(|send| (send.clone(), self.outbox_place(&send.channel_id, cx)))
            .collect();
        let view = cx.weak_entity();
        // The banner's own color: red while offline.
        let color = if self.banner == super::ConnectionState::Offline {
            theme.colors.destructive
        } else {
            theme.colors.foreground
        };
        let trigger_theme = theme.clone();
        let trigger_label = label.clone();
        let popover = crate::ui::popover::popover("banner.outbox")
            .anchor(gpui_kit::Anchor::TopLeft)
            .offset(px(6.))
            .trigger_with(move |open, _, _| {
                let theme = trigger_theme;
                div()
                    .id("banner.outbox.open")
                    .flex()
                    .items_center()
                    .gap(theme.space(1.))
                    .cursor_pointer()
                    .underline()
                    .child(trigger_label)
                    .child(
                        lucide(if open {
                            LucideIcon::ChevronUp
                        } else {
                            LucideIcon::ChevronDown
                        })
                        .size(scaled(&theme, metrics::ICON_TINY))
                        .text_color(color),
                    )
                    .into_any_element()
            })
            .content(move |_, _, cx| {
                let popup = cx.entity().downgrade();
                let theme = UiTheme::read(cx).clone();
                let list = rows.into_iter().enumerate().map(|(index, (send, place))| {
                    let stage = Stage::of(&send);
                    let action = |name: &'static str,
                                  label: SharedString,
                                  icon: LucideIcon,
                                  run: fn(
                        &mut MainWindow,
                        &matty_sync::Outgoing,
                        &mut Window,
                        &mut Context<MainWindow>,
                    )| {
                        let (view, popup, send) = (view.clone(), popup.clone(), send.clone());
                        style::tipped(
                            SharedString::from(format!("banner.outbox.{index}.{name}.tip")),
                            label.clone(),
                            Button::new(SharedString::from(format!(
                                "banner.outbox.{index}.{name}"
                            )))
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::IconSm)
                            .aria_label(label)
                            .on_click(move |_, window, cx| {
                                popup.update(cx, |popup, cx| popup.dismiss(window, cx)).ok();
                                view.update(cx, |this, cx| run(this, &send, window, cx))
                                    .ok();
                            })
                            .child(
                                lucide(icon)
                                    .size(scaled(&theme, metrics::ICON_SMALL))
                                    .text_color(theme.colors.muted_foreground),
                            ),
                        )
                    };
                    let jump = action(
                        "jump",
                        t!("outbox-jump"),
                        LucideIcon::CornerDownRight,
                        |this, send, window, cx| this.outbox_jump(send, window, cx),
                    );
                    let edit = editable(&send).then(|| {
                        action(
                            "edit",
                            t!("outbox-edit"),
                            LucideIcon::Pencil,
                            |this, send, window, cx| this.outbox_edit(send, window, cx),
                        )
                    });
                    let discard = action(
                        "discard",
                        t!("outbox-discard"),
                        LucideIcon::Trash2,
                        |this, send, window, cx| this.outbox_discard(send, window, cx),
                    );
                    div()
                        .id(SharedString::from(format!("banner.outbox.{index}")))
                        .flex()
                        .items_center()
                        .gap(theme.space(2.))
                        .px(theme.space(2.))
                        .py(theme.space(1.5))
                        .rounded(theme.radius.md)
                        .hover(|row| row.bg(theme.colors.accent))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .truncate()
                                        .type_style(style::UI, &theme)
                                        .text_color(theme.colors.popover_foreground)
                                        .child(summary(&send)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(theme.space(1.))
                                        .min_w_0()
                                        .type_style(style::META, &theme)
                                        .text_color(theme.colors.muted_foreground)
                                        .child(div().min_w_0().truncate().child(place))
                                        .child("·") // i18n-ignore: a separator
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .when(stage == Stage::Failed, |state| {
                                                    state.text_color(theme.colors.destructive)
                                                })
                                                .child(stage.label()),
                                        ),
                                ),
                        )
                        .child(jump)
                        .children(edit)
                        .child(discard)
                });
                let title = t!("outbox-title");
                crate::ui::popover::popover_popup("banner.outbox.popup", title.clone(), cx)
                    .w(scaled(&theme, 380.))
                    .gap(theme.space(1.))
                    .child(
                        div()
                            .px(theme.space(2.))
                            .child(crate::ui::popover::popover_title(cx).child(title)),
                    )
                    .child(
                        div()
                            .id("banner.outbox.list")
                            .max_h(scaled(&theme, 320.))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .children(list),
                    )
            });
        Some(popover.flex_shrink_0().into_any_element())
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
        failed.last_error = Some("413".into());
        assert_eq!(
            Stage::of(&failed),
            Stage::Failed,
            "a failure outranks files"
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
