//! Find in channel (Cmd/Ctrl+Alt+F) over the transcript (see
//! [`crate::find_bar`]). The server's search stays on Cmd/Ctrl+Shift+F for
//! the whole team and all history.

use gpui_kit::{Context, IntoElement, Window};

use super::ChannelView;
use crate::find_bar;

impl ChannelView {
    /// Opens the find bar, or selects its text when it is open.
    pub(crate) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.is_some() {
            find_bar::open(self, window, cx);
        }
    }

    /// Finds again after posts arrive, change or go, keeping the match
    /// shown when it is still there, and its tint, without scrolling.
    pub(super) fn refresh_find(&mut self) {
        if self.find.is_some() {
            self.permalink = find_bar::refresh(self);
        }
    }

    /// The bar over the transcript, when open.
    pub(super) fn find_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        find_bar::bar(self, cx)
    }
}
