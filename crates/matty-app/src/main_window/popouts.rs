//! Channels and threads in windows of their own, from the main window
//! (#222): what opens one, and what the pop-outs ask of the main window.
//! The pop-outs themselves are [`crate::popout`].

use gpui_kit::{Context, Entity, Focusable as _, SharedString, Window};

use super::MainWindow;
use crate::popout::{Ask, Request, Requests, Target};
use crate::right_pane::{RightPaneContent, RightPaneView};

impl MainWindow {
    /// "Open in new window" on a sidebar row.
    pub(super) fn pop_out_channel(&mut self, id: SharedString, cx: &mut Context<Self>) {
        crate::popout::open(self.live.as_ref(), Target::Channel(id), cx);
    }

    /// The thread under `root` in a window of its own; `channel` is the
    /// thread's, else the open channel.
    pub(super) fn pop_out_thread(
        &mut self,
        root: SharedString,
        channel: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let Some(channel) = channel.or_else(|| self.shown_channel(cx)) else {
            return;
        };
        crate::popout::open(self.live.as_ref(), Target::Thread { root, channel }, cx);
    }

    /// "Open in new window" on a listing or search results: they move out
    /// of the right pane into a window of their own.
    pub(super) fn pop_out_listing(
        &mut self,
        listing: crate::right_pane::PoppedListing,
        cx: &mut Context<Self>,
    ) {
        use crate::right_pane::PoppedListing;
        let target = match listing {
            PoppedListing::Pinned => match self.shown_channel(cx) {
                Some(channel) => Target::Pinned(channel),
                None => return,
            },
            PoppedListing::Files => match self.shown_channel(cx) {
                Some(channel) => Target::Files(channel),
                None => return,
            },
            PoppedListing::Search => match self.right_pane.read(cx).content() {
                Some(RightPaneContent::Search(model)) => Target::Search(model.query.clone()),
                _ => return,
            },
            other => Target::Listing(other),
        };
        // The listing leaves the right pane once its window opened, and only
        // if the pane still shows it (#2166).
        let main = cx.entity().downgrade();
        crate::popout::open_then(self.live.as_ref(), target, cx, move |cx| {
            main.update(cx, |this, cx| {
                let shows = this.right_pane_open
                    && this
                        .right_pane
                        .read(cx)
                        .content()
                        .and_then(RightPaneContent::popped_listing)
                        == Some(listing);
                if shows {
                    this.leave_thread();
                    this.right_pane_open = false;
                    cx.notify();
                }
            })
            .ok();
        });
    }

    /// The thread pane's "Open in new window": the thread moves out of the
    /// right pane into its own window.
    pub(super) fn pop_out_pane_thread(
        &mut self,
        pane: &Entity<RightPaneView>,
        root: &SharedString,
        cx: &mut Context<Self>,
    ) {
        let channel = match pane.read(cx).content() {
            Some(RightPaneContent::Thread(thread)) => Some(thread.channel_id.clone()),
            // A listed message can be from any channel.
            _ => self
                .live
                .as_ref()
                .and_then(|live| live.post_channel(root))
                .map(Into::into),
        };
        let Some(channel) = channel.or_else(|| self.shown_channel(cx)) else {
            return;
        };
        let from_pane = *pane == self.right_pane;
        let main = cx.entity().downgrade();
        let moved = root.clone();
        let target = Target::Thread {
            root: root.clone(),
            channel,
        };
        // The thread leaves the right pane once its window opened, and only
        // if the pane still shows it (#2166).
        crate::popout::open_then(self.live.as_ref(), target, cx, move |cx| {
            if !from_pane {
                return;
            }
            main.update(cx, |this, cx| {
                let shows = this.right_pane_open
                    && matches!(
                        this.right_pane.read(cx).content(),
                        Some(RightPaneContent::Thread(thread)) if thread.root.id == moved
                    );
                if shows {
                    this.leave_thread();
                    this.right_pane_open = false;
                    cx.notify();
                }
            })
            .ok();
        });
    }

    /// Cmd/Ctrl+Shift+O: what has focus. The thread, search results or
    /// listing when focus is in the right pane, the second channel when its
    /// split pane has focus, else the open channel (#2160).
    pub(super) fn open_in_new_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.right_pane.clone();
        if self.right_pane_open && pane.focus_handle(cx).contains_focused(window, cx) {
            let content = pane.read(cx).content();
            let root = match content {
                Some(RightPaneContent::Thread(thread)) => Some(thread.root.id.clone()),
                _ => None,
            };
            let listing = content.and_then(RightPaneContent::popped_listing);
            if let Some(root) = root {
                return self.pop_out_pane_thread(&pane, &root, cx);
            }
            if let Some(listing) = listing {
                return self.pop_out_listing(listing, cx);
            }
        }
        if self.threads_open || self.drafts_open {
            return;
        }
        if self.second_focused() {
            let second = self
                .shown_split()
                .map(|pane| pane.read(cx).channel_id().clone());
            if let Some(id) = second {
                return self.pop_out_channel(id, cx);
            }
        }
        if let Some(id) = self.shown_channel(cx) {
            self.pop_out_channel(id, cx);
        }
    }

    /// What a pop-out asks of the main window: going somewhere else in
    /// Matty brings this window forward there; the rest is done from here,
    /// and its toasts show in the pop-out.
    pub(super) fn popout_request(
        &mut self,
        _: &Entity<Requests>,
        request: &Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from = request.from.upgrade();
        // These are the same whichever server is shown.
        let anywhere = matches!(request.ask, Ask::Offline(_) | Ask::TextKept);
        let shown = self.live.as_ref().map(|live| live.server().to_owned());
        if !anywhere && shown.unwrap_or_default() != request.server {
            tracing::info!("a pop-out of a server not shown asked the main window");
            if let Some(from) = from.filter(|_| !request.ask.unasked()) {
                from.update(cx, |from, cx| from.say_other_server(cx));
            }
            return;
        }
        if request.ask.brings_forward() {
            cx.activate(true);
            window.activate_window();
            return self.answer_ask(request.ask.clone(), window, cx);
        }
        let toasts = from.map(|from| from.read(cx).toasts().clone());
        let own = toasts.map(|toasts| std::mem::replace(&mut self.toasts, toasts));
        self.answer_ask(request.ask.clone(), window, cx);
        if let Some(from) = request.from.upgrade() {
            from.read(cx).claim_refusals();
        }
        if let Some(own) = own {
            self.toasts = own;
        }
    }

    /// Does what a pop-out or split view's second pane asks of the main
    /// window.
    pub(super) fn answer_ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        match ask {
            Ask::Show { channel, post } => {
                self.open_channel(channel, window, cx);
                if let Some(post) = post {
                    self.jump_in_channel(post, window, cx);
                }
            }
            Ask::OpenLink(url) => self.open_message_link(url, window, cx),
            Ask::OpenDirect(user_id) => self.open_direct(user_id, window, cx),
            Ask::ReplyPrivately {
                user_id,
                post,
                quote,
            } => self.reply_privately(user_id, &post, &quote, window, cx),
            Ask::ContinueInChannel { channel, quote } => {
                self.continue_in_channel(channel, &quote, window, cx)
            }
            Ask::SaveMentionList { name, ids, partial } => {
                self.offer_mention_list(&name, &ids, partial, window, cx)
            }
            Ask::ViewProfile(profile) => self.show_listing(RightPaneContent::Profile(*profile), cx),
            Ask::Pinned(channel) => {
                self.open_channel(channel, window, cx);
                self.show_pinned(cx);
            }
            Ask::Info(channel) => {
                self.open_channel(channel, window, cx);
                self.show_channel_info(cx);
            }
            Ask::SearchIn(channel) => self.search_in(&channel, window, cx),
            Ask::SearchMineIn(channel) => self.search_mine(Some(&channel), window, cx),
            Ask::SearchMentionsIn(channel) => self.search_mentions(&channel, window, cx),
            Ask::ThreadsIn(channel) => self.threads_in(&channel, cx),
            Ask::SavedIn(channel) => self.show_saved_in(&channel, cx),
            Ask::SearchDay(channel, day) => self.search_day(&channel, &day, window, cx),
            Ask::Files(channel) => {
                self.open_channel(channel, window, cx);
                self.show_channel_files(cx);
            }
            Ask::Forward { channel, post } => {
                self.open_channel(channel, window, cx);
                let switcher = self.switcher.clone();
                window.on_next_frame(move |window, cx| {
                    switcher.update(cx, |switcher, cx| switcher.open_forward(post, window, cx));
                });
            }
            Ask::ForwardMany { channel, posts } => {
                self.open_channel(channel, window, cx);
                self.start_forward_many(&posts, window, cx);
            }
            Ask::MoveThread(post) => self.start_move_thread(post, window, cx),
            Ask::MoveMine(post) => self.start_move_mine(post, window, cx),
            Ask::MoveIntoThread { post, root } => self.move_into_thread(post, root, cx),
            Ask::Burn(request) => self.burn_request(&request, window, cx),
            Ask::Leave(channel) => self.leave_channel(channel, window, cx),
            Ask::Archive(channel) => self.archive_channel(channel, window, cx),
            Ask::Offline(action) => self.say_offline(action, cx),
            Ask::Slash(request) => self.slash(&request, window, cx),
            Ask::Channel { view, event } => self.channel_event(&view, &event, window, cx),
            Ask::Pane { pane, event } => self.pane_event(&pane, &event, window, cx),
            Ask::TextKept => self.text_kept(cx),
        }
    }
}
