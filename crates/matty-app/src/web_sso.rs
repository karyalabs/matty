//! Single sign-on in a browser, when this copy of Matty is hosted at the
//! Mattermost server's own address (docs/self-hosting.md).
//!
//! The desktop flow ends in a `mattermost://` link, which a page can't
//! receive. Here another tab goes to the server's sign-in, as the server's
//! own web app does, and the server leaves its session cookies in the
//! browser. This tab sees them arrive and signs in on that session
//! (`matty_api::browser_session`). At any other address the cookies are
//! out of reach, and the card says what it always did.

use crate::login::SsoProvider;

/// The page, beside the app, that says the sign-in is done.
const DONE: &str = "signed-in.html";

/// Whether `server` is at this page's own address.
pub(crate) fn hosted_at(server: &str) -> bool {
    let page = crate::site::origin();
    same_origin(server, page.as_deref())
}

fn same_origin(server: &str, page: Option<&str>) -> bool {
    let origin = |address: &str| url::Url::parse(address).ok().map(|url| url.origin());
    match (origin(server), page.and_then(origin)) {
        (Some(server), Some(page)) => server.is_tuple() && server == page,
        _ => false,
    }
}

/// Where a tab starts `provider`'s sign-in on `server`, for a page at
/// `path` there, ending on the page beside it that says so.
///
/// The server only sends a tab on to its own address, and how it wants
/// that written differs: SAML takes a path. OAuth, up to Mattermost 11.2
/// at least, takes only a whole address that starts with the Site URL,
/// and then ends on Mattermost's own page all the same; later versions
/// honor it. Either way the session is there when the tab is done, which
/// is all this tab waits for.
fn sign_in_url(server: &str, provider: SsoProvider, path: &str) -> String {
    let server = server.trim_end_matches('/');
    let (start, whole) = match provider {
        SsoProvider::GitLab => ("oauth/gitlab/login", true),
        SsoProvider::Google => ("oauth/google/login", true),
        SsoProvider::Office365 => ("oauth/office365/login", true),
        SsoProvider::OpenId => ("oauth/openid/login", true),
        SsoProvider::Saml => ("login/sso/saml", false),
    };
    let start = format!("{server}/{start}");
    // The folder of a path that could lead nowhere but here.
    let folder = path.rsplit_once('/').map(|(folder, _)| folder);
    let Some(folder) = folder.filter(|folder| {
        (folder.is_empty() || folder.starts_with('/'))
            && !folder.starts_with("//")
            && !folder.contains('\\')
    }) else {
        return start;
    };
    let mut back = format!("{folder}/{DONE}");
    if whole {
        back.insert_str(0, server);
    }
    let back: String = url::form_urlencoded::byte_serialize(back.as_bytes()).collect();
    format!("{start}?redirect_to={back}")
}

/// Where a tab starts `provider`'s sign-in on `server`, if the server is
/// at this page's address; `None` when it isn't.
#[cfg(target_family = "wasm")]
pub(crate) fn start(server: &str, provider: SsoProvider) -> Option<String> {
    if !hosted_at(server) {
        return None;
    }
    let path = web_sys::window()?.location().pathname().ok()?;
    Some(sign_in_url(server, provider, &path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_page_s_own_address_counts() {
        let page = Some("https://chat.example.com");
        assert!(same_origin("https://chat.example.com", page));
        assert!(same_origin("https://chat.example.com/", page));
        assert!(same_origin("https://chat.example.com:443/sub", page));
        for other in [
            "http://chat.example.com",
            "https://chat.example.com:8443",
            "https://example.com",
            "https://chat.example.com.evil.test",
            "not an address",
        ] {
            assert!(!same_origin(other, page), "{other}");
        }
        assert!(!same_origin("https://chat.example.com", None));
    }

    #[test]
    fn the_other_tab_ends_on_the_page_beside_the_app() {
        let server = "https://chat.example.com/";
        assert_eq!(
            sign_in_url(server, SsoProvider::GitLab, "/matty/app/"),
            "https://chat.example.com/oauth/gitlab/login\
             ?redirect_to=https%3A%2F%2Fchat.example.com%2Fmatty%2Fapp%2Fsigned-in.html"
        );
        assert_eq!(
            sign_in_url(server, SsoProvider::Saml, "/matty/index.html"),
            "https://chat.example.com/login/sso/saml?redirect_to=%2Fmatty%2Fsigned-in.html"
        );
        assert_eq!(
            sign_in_url(server, SsoProvider::Saml, "/"),
            "https://chat.example.com/login/sso/saml?redirect_to=%2Fsigned-in.html"
        );
    }

    #[test]
    fn a_path_that_could_lead_elsewhere_names_no_page() {
        for path in ["", "matty", "//evil.test/", "/\\evil.test/"] {
            assert_eq!(
                sign_in_url("https://chat.example.com", SsoProvider::OpenId, path),
                "https://chat.example.com/oauth/openid/login",
                "{path}"
            );
        }
    }
}
