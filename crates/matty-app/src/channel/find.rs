//! Find in channel (Cmd/Ctrl+Alt+F) over the transcript (see
//! [`crate::find_bar`]). The server's search stays on Cmd/Ctrl+Shift+F for
//! the whole team and all history.

use gpui_kit::{Context, IntoElement, SharedString, Window};

use super::{ChannelView, PostKind};
use crate::find_bar::{self, FindBar, FindHost};

impl FindHost for ChannelView {
    fn find(&self) -> Option<&FindBar> {
        self.find.as_ref()
    }

    fn find_mut(&mut self) -> Option<&mut FindBar> {
        self.find.as_mut()
    }

    fn set_find(&mut self, find: Option<FindBar>) {
        self.find = find;
    }

    /// The matches among the loaded posts the reader can read.
    fn find_matches(&self, query: &str, options: find_bar::FindOptions) -> Vec<SharedString> {
        self.model.as_ref().map_or_else(Vec::new, |model| {
            find_bar::matching(
                model
                    .posts
                    .iter()
                    .filter(|post| {
                        !matches!(
                            post.kind,
                            PostKind::System { .. } | PostKind::Unsupported(_)
                        ) && post.burn != Some(super::Burn::Concealed)
                    })
                    .map(|post| (&post.id, post.body.as_ref())),
                query,
                options,
            )
        })
    }

    fn show_find_match(&mut self, cx: &mut Context<Self>) {
        let post = self.find.as_ref().and_then(|find| find.shown().cloned());
        let loaded = post.as_ref().is_some_and(|post| {
            self.model
                .as_ref()
                .is_some_and(|model| model.posts.iter().any(|loaded| &loaded.id == post))
        });
        match post {
            Some(post) if loaded => {
                self.jump_to(post, cx);
                // Tinted for as long as it is the match shown.
                self._permalink_task = None;
            }
            _ => self.permalink = None,
        }
        cx.notify();
    }

    fn find_post(&self, id: &str) -> Option<&super::Post> {
        self.model
            .as_ref()?
            .posts
            .iter()
            .find(|post| post.id.as_ref() == id)
    }

    /// Closes the find bar and goes back to the composer.
    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.take().is_some() {
            self.permalink = None;
            self.pending_jump = None;
            self.jump_asked = None;
            self.focus_composer(window, cx);
            cx.notify();
        }
    }
}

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
        find_bar::bar(self, "channel", cx)
    }
}
