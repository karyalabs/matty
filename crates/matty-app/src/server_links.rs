//! Which saved server a link belongs to (#206). A `matty://` or
//! `mattermost://` page link, or a server's own `https://` link in a
//! message, may name a server other than the one shown: the window shows
//! that server first, then opens the link there as it would its own. A page
//! link to a server Matty has not saved offers to add it.

use crate::deeplink::page_url;
pub use matty_model::deeplink::{PageServer, page_server};

/// The saved server, other than the one shown (`shown`, its index), whose
/// post, channel or direct message page `url` is: a link in a message that
/// the shown server does not own. `None` for anything else, which opens in
/// the browser as before.
pub fn message_link_server(url: &str, shown: Option<usize>, saved: &[&str]) -> Option<usize> {
    saved
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != shown)
        .find(|(_, server)| crate::links::opens_on(url, server))
        .map(|(index, _)| index)
}

/// A page link to a server Matty had not saved, kept while the person adds
/// that server on the Add server card: once they are signed in and its
/// teams are known, the link opens there instead of the default channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingPage {
    host: String,
    path: String,
}

impl PendingPage {
    pub fn new(host: &str, path: &str) -> Self {
        Self {
            host: host.to_owned(),
            path: path.to_owned(),
        }
    }

    /// The page a link pasted as the server address points to, past
    /// `server`, the installation's address the sign-in card made of it
    /// (#2172): `None` for an address with no page in it.
    pub fn pasted(typed: &str, server: &str) -> Option<Self> {
        let typed = typed.trim();
        let typed = if typed.contains("://") {
            typed.to_owned()
        } else {
            format!("https://{typed}")
        };
        let url = url::Url::parse(&typed).ok()?;
        let base = url::Url::parse(server).ok()?;
        let page = url.path().trim_end_matches('/');
        let root = base.path().trim_end_matches('/');
        if url.host_str() != base.host_str() || page.len() <= root.len() {
            return None;
        }
        let host = match url.port() {
            Some(port) => format!("{}:{port}", url.host_str()?),
            None => url.host_str()?.to_owned(),
        };
        Some(Self::new(&host, page))
    }

    /// The page's address on `server`, the one just signed in to; `None`
    /// when the person added another server than the link's, so the link
    /// is dropped rather than opened somewhere it does not belong.
    pub fn url_on(&self, server: &str) -> Option<String> {
        page_url(&self.host, &self.path, server)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deeplink::DeepLink;

    const SHOWN: &str = "https://chat.example.com";
    const SAVED: [&str; 3] = [
        "https://chat.example.com",
        "https://acme.example.org",
        "http://intranet.example.net:8065/mm",
    ];

    fn open(link: &str) -> PageServer {
        match DeepLink::parse(link) {
            Some(DeepLink::Page { host, path }) => page_server(&host, &path, Some(SHOWN), &SAVED),
            other => panic!("{link} is not a page link: {other:?}"),
        }
    }

    #[test]
    fn links_to_the_shown_server_open_there() {
        assert_eq!(
            open("mattermost://chat.example.com/team/pl/abc"),
            PageServer::Shown("https://chat.example.com/team/pl/abc".into())
        );
        assert_eq!(
            open("matty://CHAT.example.com/team/channels/town-square"),
            PageServer::Shown("https://chat.example.com/team/channels/town-square".into())
        );
    }

    #[test]
    fn links_to_another_saved_server_switch_to_it() {
        assert_eq!(
            open("mattermost://acme.example.org/sales/pl/xyz"),
            PageServer::Saved {
                index: 1,
                url: "https://acme.example.org/sales/pl/xyz".into(),
            }
        );
        // A server under a subpath, with or without it in the link.
        assert_eq!(
            open("matty://intranet.example.net:8065/mm/eng/channels/ops"),
            PageServer::Saved {
                index: 2,
                url: "http://intranet.example.net:8065/mm/eng/channels/ops".into(),
            }
        );
        assert_eq!(
            open("mattermost://intranet.example.net:8065/eng/pl/abc"),
            PageServer::Saved {
                index: 2,
                url: "http://intranet.example.net:8065/mm/eng/pl/abc".into(),
            }
        );
    }

    #[test]
    fn links_to_unsaved_servers_offer_to_add_them() {
        assert_eq!(
            open("mattermost://new.example.com/team/pl/abc"),
            PageServer::Unsaved {
                address: "new.example.com".into()
            }
        );
        // Another port is another server.
        assert_eq!(
            open("matty://acme.example.org:8443/team/pl/abc"),
            PageServer::Unsaved {
                address: "acme.example.org:8443".into()
            }
        );
        // Nothing shown and nothing saved: still an offer, not a guess.
        assert_eq!(
            page_server("chat.example.com", "/t/pl/a", None, &[]),
            PageServer::Unsaved {
                address: "chat.example.com".into()
            }
        );
    }

    #[test]
    fn the_subpath_picks_between_servers_on_one_host() {
        let saved = ["https://example.com/a", "https://example.com/b"];
        assert_eq!(
            page_server("example.com", "/b/team/pl/p", Some(saved[0]), &saved),
            PageServer::Saved {
                index: 1,
                url: "https://example.com/b/team/pl/p".into(),
            }
        );
        // No subpath in the link: the shown server keeps it.
        assert_eq!(
            page_server("example.com", "/team/pl/p", Some(saved[0]), &saved),
            PageServer::Shown("https://example.com/a/team/pl/p".into())
        );
    }

    #[test]
    fn a_saved_server_without_a_shown_one_switches() {
        assert_eq!(
            page_server("acme.example.org", "/t/pl/p", None, &SAVED),
            PageServer::Saved {
                index: 1,
                url: "https://acme.example.org/t/pl/p".into(),
            }
        );
    }

    #[test]
    fn message_links_find_their_saved_server() {
        let shown = Some(0);
        assert_eq!(
            message_link_server("https://acme.example.org/sales/pl/xyz", shown, &SAVED),
            Some(1)
        );
        assert_eq!(
            message_link_server(
                "https://acme.example.org/sales/channels/leads",
                shown,
                &SAVED
            ),
            Some(1)
        );
        assert_eq!(
            message_link_server(
                "http://intranet.example.net:8065/mm/eng/messages/@ana",
                shown,
                &SAVED
            ),
            Some(2)
        );
        // The shown server's own links are `links::route`'s.
        assert_eq!(
            message_link_server("https://chat.example.com/team/pl/abc", shown, &SAVED),
            None
        );
        // Other pages of a saved server, and other sites, open in the browser.
        for url in [
            "https://acme.example.org/sales/threads/abc",
            "https://acme.example.org/admin_console",
            "http://acme.example.org/sales/pl/xyz",
            "https://intranet.example.net:8065/mm/eng/pl/abc",
            "https://example.com/team/pl/abc",
        ] {
            assert_eq!(message_link_server(url, shown, &SAVED), None, "{url}");
        }
    }

    /// #2172: a channel or message link pasted as the server address is
    /// kept for after sign-in; a bare address keeps nothing.
    #[test]
    fn a_pasted_page_link_is_kept() {
        let server = "https://chat.example.com";
        let page = PendingPage::pasted("chat.example.com/eng/channels/town-square", server)
            .expect("a page");
        assert_eq!(
            page.url_on(server).as_deref(),
            Some("https://chat.example.com/eng/channels/town-square")
        );
        assert_eq!(
            PendingPage::pasted("https://chat.example.com/", server),
            None
        );
        assert_eq!(PendingPage::pasted("chat.example.com", server), None);
        let sub = "http://intranet.example.net:8065/mm";
        let page = PendingPage::pasted("http://intranet.example.net:8065/mm/eng/pl/abc", sub)
            .expect("a page under the subpath");
        assert!(
            page.url_on(sub)
                .is_some_and(|url| url.ends_with("/mm/eng/pl/abc"))
        );
    }

    #[test]
    fn a_pending_page_opens_on_the_server_it_names() {
        let page = match DeepLink::parse("mattermost://new.example.com:8065/eng/pl/abc") {
            Some(DeepLink::Page { host, path }) => PendingPage::new(&host, &path),
            other => panic!("not a page link: {other:?}"),
        };
        assert_eq!(
            page.url_on("http://new.example.com:8065"),
            Some("http://new.example.com:8065/eng/pl/abc".into())
        );
        assert_eq!(
            page.url_on("http://NEW.example.com:8065/mm/"),
            Some("http://new.example.com:8065/mm/eng/pl/abc".into())
        );
        let channel = PendingPage::new("new.example.com", "/eng/channels/town-square");
        assert_eq!(
            channel.url_on("https://new.example.com"),
            Some("https://new.example.com/eng/channels/town-square".into())
        );
        // The person typed another server, or another port of it.
        assert_eq!(page.url_on("https://chat.example.com"), None);
        assert_eq!(page.url_on("https://new.example.com"), None);
    }
}
