//! Recent notifications (#1635): the desktop notifications Matty showed
//! this session, newest first, each a click from its message, for the one
//! that vanished before it could be read. Kept in memory only, so nothing
//! about messages reaches the settings file, and forgotten on sign-out.

use std::collections::VecDeque;

use gpui_icons::LucideIcon;
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, Render, Styled as _, Subscription,
    Window,
};

use super::MainWindow;
use crate::style::{self, TypeStyleExt as _};
use crate::t;
use crate::ui::{
    command::{CommandEvent, CommandItem, CommandState, command_dialog_popup},
    dialog::{DialogHandle, dialog},
    theme::UiTheme,
};

/// How many the list keeps.
const KEPT: usize = 30;

/// One notification as it was shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    pub title: String,
    pub body: String,
    pub channel_id: String,
    pub post_id: String,
    pub root_id: String,
    /// When it was shown, in ms.
    pub at: i64,
}

/// Puts a message's notification first, keeping [`KEPT`]. One that names
/// no message ("Session expired") has nowhere to go and stays out.
pub fn remember(recent: &mut VecDeque<Recent>, notification: &matty_notify::Notification, at: i64) {
    if notification.channel_id.is_empty() || notification.post_id.is_empty() {
        return;
    }
    recent.retain(|seen| seen.post_id != notification.post_id);
    recent.push_front(Recent {
        title: notification.title.clone(),
        body: notification.body.clone(),
        channel_id: notification.channel_id.clone(),
        post_id: notification.post_id.clone(),
        root_id: notification.root_id.clone(),
        at,
    });
    recent.truncate(KEPT);
}

pub struct RecentDialog {
    handle: DialogHandle,
    command: Entity<CommandState>,
    recent: Vec<Recent>,
    focus_field: bool,
    _subscription: Subscription,
}

impl EventEmitter<matty_notify::Clicked> for RecentDialog {}

impl RecentDialog {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let handle = DialogHandle::new(false);
        let command = cx.new(|cx| {
            let mut state = CommandState::new(Vec::new(), window, cx);
            state.set_placeholder(t!("recent-notifications-placeholder"), window, cx);
            state
        });
        let close = handle.clone();
        let subscription = cx.subscribe_in(
            &command,
            window,
            move |this: &mut Self, _, event, window, cx| match event {
                CommandEvent::Confirm(post) => {
                    close.close(window, cx);
                    this.reset(window, cx);
                    if let Some(recent) =
                        this.recent.iter().find(|recent| *recent.post_id == **post)
                    {
                        cx.emit(matty_notify::Clicked {
                            channel_id: recent.channel_id.clone(),
                            post_id: recent.post_id.clone(),
                            root_id: recent.root_id.clone(),
                        });
                    }
                }
                CommandEvent::Cancel => {
                    close.close(window, cx);
                    this.reset(window, cx);
                }
                CommandEvent::Query(_) => {}
            },
        );
        Self {
            handle,
            command,
            recent: Vec::new(),
            focus_field: false,
            _subscription: subscription,
        }
    }

    /// Lists `recent`, with each text only when `show_text` (Settings >
    /// Notifications > Show message text) still allows it.
    pub fn open(
        &mut self,
        recent: Vec<Recent>,
        show_text: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = crate::clock::now();
        let items: Vec<CommandItem> = recent
            .iter()
            .map(|recent| {
                let ago = crate::threads::ago(recent.at, &now).unwrap_or_default();
                let description = if show_text && !recent.body.is_empty() {
                    format!("{ago} · {}", recent.body) // i18n-ignore
                } else {
                    ago.to_string()
                };
                CommandItem::new(recent.post_id.clone(), recent.title.clone())
                    .description(description)
                    .icon(LucideIcon::Bell)
            })
            .collect();
        self.recent = recent;
        self.command
            .update(cx, |state, cx| state.set_items(items, cx));
        self.handle.open(window, cx);
        self.focus_field = true;
        cx.notify();
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.command
            .update(cx, |state, cx| state.set_query("", window, cx));
    }
}

impl Render for RecentDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let popup = command_dialog_popup("recent-notifications.popup", &self.command, cx)
            .max_w(style::scaled(&theme, style::metrics::SWITCHER_MAX_WIDTH))
            .type_style(style::UI, &theme);
        let element = dialog("recent-notifications", &self.handle, popup, window, cx);
        if std::mem::take(&mut self.focus_field) && self.handle.is_open() {
            let field = gpui_kit::Focusable::focus_handle(self.command.read(cx), cx);
            window.focus(&field, cx);
        }
        element
    }
}

impl MainWindow {
    /// Opens Recent notifications, made on first use.
    pub(super) fn open_recent_notifications(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = match &self.recent_dialog {
            Some((dialog, _)) => dialog.clone(),
            None => {
                let dialog = cx.new(|cx| RecentDialog::new(window, cx));
                let subscription = cx.subscribe_in(
                    &dialog,
                    window,
                    |this: &mut Self, _, clicked: &matty_notify::Clicked, window, cx| {
                        this.open_notification(clicked.clone(), window, cx)
                    },
                );
                self.recent_dialog = Some((dialog.clone(), subscription));
                dialog
            }
        };
        let recent: Vec<Recent> = self.recent_notified.iter().cloned().collect();
        let show_text = self.settings.read(cx).get().notification_text;
        dialog.update(cx, |dialog, cx| dialog.open(recent, show_text, window, cx));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(post: &str) -> matty_notify::Notification {
        matty_notify::Notification {
            title: "#town-square".into(),
            body: format!("message {post}"),
            channel_id: "c".into(),
            post_id: post.into(),
            ..matty_notify::Notification::default()
        }
    }

    #[test]
    fn the_newest_are_kept_once_and_only_messages() {
        let mut recent = VecDeque::new();
        for post in 0..40 {
            remember(&mut recent, &shown(&post.to_string()), post);
        }
        remember(&mut recent, &shown("35"), 50);
        assert_eq!(recent.len(), KEPT);
        assert_eq!(recent[0].post_id, "35");
        assert_eq!(recent[0].at, 50);
        assert_eq!(recent[1].post_id, "39");
        assert_eq!(recent.iter().filter(|seen| seen.post_id == "35").count(), 1);
        remember(&mut recent, &matty_notify::Notification::default(), 60);
        assert_eq!(recent[0].post_id, "35", "session expired has no message");
    }
}
