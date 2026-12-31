//! Links to servers other than the one shown (#206): a page link from the
//! OS or a server's link in a message switches to its saved server first,
//! then opens there as one of its own would, its team shown first. A page
//! link to a server not saved offers the Add server card with its address
//! filled in. [`crate::server_links`] decides which server; this acts.

use gpui_kit::{Context, Window};

use super::{LinkOutcome, MainWindow};
use crate::server_links::{self, PageServer};

impl MainWindow {
    /// Opens the page at `path` on `host`, from a `matty://` or
    /// `mattermost://` link.
    pub(super) fn open_page(
        &mut self,
        host: &str,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> LinkOutcome {
        match self.page_server(host, path, cx) {
            PageServer::Shown(url) => self.go_to_link(&url, false, window, cx),
            PageServer::Saved { index, url } => match self.show_saved_server(index, window, cx) {
                true => self.go_to_link(&url, false, window, cx),
                false => self.saved_server_missing(cx),
            },
            PageServer::Unsaved { address } => {
                let offered = self.login.is_none();
                self.offer_server(address, window, cx);
                if offered && self.login.is_some() {
                    self.pending_page = Some(server_links::PendingPage::new(host, path));
                }
                LinkOutcome::Here
            }
        }
    }

    /// Opens the web address `url` of the page at `path` on `host`:
    /// as [`Self::open_page`] when `host` is the server shown or a saved
    /// one, and in the browser otherwise, since a page of any other site
    /// is not Matty's to show.
    pub(super) fn open_web_page(
        &mut self,
        host: &str,
        path: &str,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.page_server(host, path, cx) {
            PageServer::Shown(page) => {
                let outcome = self.go_to_link(&page, false, window, cx);
                super::link_line(url, outcome, "");
            }
            PageServer::Saved { index, url: page } => {
                if self.show_saved_server(index, window, cx) {
                    let outcome = self.go_to_link(&page, false, window, cx);
                    super::link_line(url, outcome, ", on a saved server");
                } else {
                    let outcome = self.saved_server_missing(cx);
                    super::link_line(url, outcome, ", on a saved server");
                }
            }
            PageServer::Unsaved { address: _ } => {
                // The browser's line says where the link went.
                crate::browser::open(url, cx);
            }
        }
    }
    /// A saved server a link goes to that could not be shown, because it
    /// asks for sign-in first: a notice says so, and the link does not
    /// open (#206, #2458).
    fn saved_server_missing(&mut self, cx: &mut Context<Self>) -> LinkOutcome {
        self.push_error(
            "That link is on a saved server you are signed out of. Sign in to it, then open the link again.",
            cx,
        );
        LinkOutcome::Dropped("a saved server that needs sign-in")
    }

    /// Where the page at `path` on `host` opens: the server shown, a
    /// saved one, or a server to add.
    fn page_server(&self, host: &str, path: &str, cx: &Context<Self>) -> PageServer {
        let shown = match &self.live {
            Some(live) => Some(live.server().to_owned()),
            None => crate::preview::enabled().then(|| super::PREVIEW_SERVER.to_owned()),
        };
        let saved = self.saved_addresses(cx);
        let saved: Vec<&str> = saved.iter().map(String::as_str).collect();
        server_links::page_server(host, path, shown.as_deref(), &saved)
    }
    /// A link in a message that the shown server does not own: when it is
    /// another saved server's post, channel or direct message, shows that
    /// server and opens it there. `false` when the link is not one, so it
    /// opens in the browser.
    pub(super) fn open_on_other_server(
        &mut self,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let saved = self.saved_addresses(cx);
        let saved: Vec<&str> = saved.iter().map(String::as_str).collect();
        let shown = crate::settings::get(cx).current_server();
        let Some(index) = server_links::message_link_server(url, shown, &saved) else {
            return false;
        };
        if self.show_saved_server(index, window, cx) {
            self.go_to_link(url, false, window, cx);
        }
        true
    }

    /// The saved servers' addresses, in the rail's order; none in the
    /// preview, whose servers have no address.
    fn saved_addresses(&self, cx: &Context<Self>) -> Vec<String> {
        if crate::preview::enabled() {
            return Vec::new();
        }
        let settings = crate::settings::get(cx);
        settings
            .servers
            .iter()
            .map(|server| server.server.clone())
            .collect()
    }

    /// Shows the `index`th saved server, as its rail button does. `false`
    /// when it could not be shown, as when it asks to sign in again first.
    fn show_saved_server(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.switch_server(index, window, cx);
        let shown = crate::settings::get(cx).current_server() == Some(index);
        if !shown || self.live.is_none() {
            tracing::info!(index, "a link's server could not be shown");
            return false;
        }
        true
    }

    /// The Add server card, its address filled in from a link to a server
    /// Matty has not saved; the person checks it and presses Continue. A
    /// sign-in already on screen is left alone.
    fn offer_server(&mut self, address: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.login.is_some() {
            tracing::info!(%address, "ignored a link to an unsaved server during sign-in");
            return;
        }
        tracing::info!(%address, "offering to add a linked server");
        self.add_server(None, window, cx);
        if let Some(login) = &self.login {
            login.update(cx, |login, cx| login.prefill_server(&address, window, cx));
        }
    }
}

impl MainWindow {
    /// The sidebar of a server just added from a link's Add server card
    /// came: the link opens there, a channel, post or thread, in place of
    /// the default channel (#206). Waits while the card is up or the
    /// server's teams are unknown.
    pub(super) fn open_pending_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = &self.live else {
            return;
        };
        if self.login.is_some() || live.team_names().is_empty() {
            return;
        }
        // A channel the web build's address names, on the server shown,
        // once the sidebar knows the user's channels: before that, a
        // channel they are in reads as one to join.
        let channels_known = self
            .sidebar
            .read(cx)
            .model()
            .categories
            .iter()
            .any(|category| !category.rows.is_empty());
        if self.web_path.is_some() && !channels_known {
            return;
        }
        if let Some(path) = self.web_path.take() {
            let url = format!("{}{path}", live.server().trim_end_matches('/'));
            self.go_to_link(&url, false, window, cx);
            return;
        }
        let Some(page) = self.pending_page.take() else {
            return;
        };
        // The line for it comes from the window once it acted.
        match page.url_on(live.server()) {
            Some(url) => {
                super::link_line(
                    &url,
                    self.go_to_link(&url, false, window, cx),
                    ", on a server just added",
                );
            }
            None => tracing::info!("dropped a link to a server other than the one added"),
        }
    }

    /// The link that came before the server's teams were known opens once
    /// they are, after the default channel, so it lands where the first
    /// frame shows (#2458). Waits while the Add server card is up.
    pub(super) fn open_pending_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = &self.live else {
            return;
        };
        if self.login.is_some() || live.team_names().is_empty() {
            return;
        }
        if let Some((url, external)) = self.pending_link.take() {
            let outcome = self.go_to_link(&url, external, window, cx);
            if !external {
                super::link_line(&url, outcome, "");
            }
        }
    }
}
