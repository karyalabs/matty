//! A Join button on meeting links (#1706): a message with a Zoom, Google
//! Meet, Teams, Webex or Jitsi meeting link gets a clear "Join" button,
//! and the channel's latest is one palette command away. Mattermost needs
//! a server plugin per provider for this. Links are matched by host and
//! path shape, so an ordinary link to one of these sites gets no button.

use gpui_kit::SharedString;

use crate::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Zoom,
    Meet,
    Teams,
    Webex,
    Jitsi,
}

impl Provider {
    /// The service's own name, which is never translated.
    pub fn name(self) -> &'static str {
        match self {
            Provider::Zoom => "Zoom",        // i18n-ignore: a product name
            Provider::Meet => "Google Meet", // i18n-ignore: a product name
            Provider::Teams => "Teams",      // i18n-ignore: a product name
            Provider::Webex => "Webex",      // i18n-ignore: a product name
            Provider::Jitsi => "Jitsi",      // i18n-ignore: a product name
        }
    }

    /// "Join Zoom meeting".
    pub fn join_label(self) -> SharedString {
        t!("meeting-join", provider = self.name())
    }
}

/// The meeting `url` joins, if it is one.
pub fn provider(url: &str) -> Option<Provider> {
    let parsed = url::Url::parse(url).ok()?;
    if parsed.scheme() != "https" {
        return None;
    }
    let host = parsed.host_str()?.to_lowercase();
    let path = parsed.path();
    let under = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
    if under("zoom.us") || under("zoom.com") {
        return ["/j/", "/my/", "/w/", "/wc/join/"]
            .iter()
            .any(|start| path.starts_with(start) && path.len() > start.len())
            .then_some(Provider::Zoom);
    }
    if host == "meet.google.com" {
        // Meeting codes look like abc-defg-hij.
        let code = path.trim_start_matches('/');
        let parts: Vec<&str> = code.split('-').collect();
        let shaped = parts.len() == 3
            && parts
                .iter()
                .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_lowercase()));
        return shaped.then_some(Provider::Meet);
    }
    if host == "teams.microsoft.com" || host == "teams.live.com" {
        return (path.starts_with("/l/meetup-join/") || path.starts_with("/meet/"))
            .then_some(Provider::Teams);
    }
    if under("webex.com") {
        return (path.contains("/meet/") || path.contains("/j.php") || path.contains("/join/"))
            .then_some(Provider::Webex);
    }
    if host == "meet.jit.si" {
        let room = path.trim_matches('/');
        return (!room.is_empty() && !room.contains('/')).then_some(Provider::Jitsi);
    }
    None
}

fn might_have_meeting_link(body: &str) -> bool {
    let contains_ascii_ci = |needle: &[u8]| {
        body.as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle))
    };
    contains_ascii_ci(b"https://")
        && (contains_ascii_ci(b"zoom.")
            || contains_ascii_ci(b"meet.google.")
            || contains_ascii_ci(b"teams.")
            || contains_ascii_ci(b"webex.")
            || contains_ascii_ci(b"meet.jit.si"))
}

/// The first meeting link in a message's text, with what it joins.
pub fn in_message(body: &str) -> Option<(Provider, SharedString)> {
    if !might_have_meeting_link(body) {
        return None;
    }
    let document = matty_markdown::parse(body);
    matty_markdown::web_links(&document)
        .into_iter()
        .find_map(|url| Some((provider(&url)?, url.into())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meeting_links_are_known_by_host_and_path() {
        assert_eq!(
            provider("https://us02web.zoom.us/j/8123456789?pwd=x"),
            Some(Provider::Zoom)
        );
        assert_eq!(provider("https://zoom.us/pricing"), None);
        assert_eq!(
            provider("https://meet.google.com/abc-defg-hij"),
            Some(Provider::Meet)
        );
        assert_eq!(provider("https://meet.google.com/landing"), None);
        assert_eq!(
            provider("https://teams.microsoft.com/l/meetup-join/19%3ameeting_x/0"),
            Some(Provider::Teams)
        );
        assert_eq!(provider("https://teams.microsoft.com/l/channel/x"), None);
        assert_eq!(
            provider("https://acme.webex.com/meet/ada"),
            Some(Provider::Webex)
        );
        assert_eq!(
            provider("https://meet.jit.si/TeamStandup"),
            Some(Provider::Jitsi)
        );
        assert_eq!(provider("https://meet.jit.si/"), None);
        assert_eq!(provider("http://zoom.us/j/123"), None);
        assert_eq!(provider("https://notzoom.us/j/123"), None);
    }

    #[test]
    fn the_first_meeting_link_in_a_message_is_found() {
        let (found, url) = in_message(
            "Notes at https://example.com/doc, call at https://meet.google.com/abc-defg-hij",
        )
        .expect("a meeting");
        assert_eq!(found, Provider::Meet);
        assert_eq!(url.as_ref(), "https://meet.google.com/abc-defg-hij");
        assert!(in_message("`https://meet.jit.si/Code` in code").is_none());
    }
}
