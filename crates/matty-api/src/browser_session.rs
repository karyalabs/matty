//! The session of the browser itself: the cookies a Mattermost server sets
//! when someone signs in on its own web pages, which is where single
//! sign-on ends in a browser.
//!
//! When Matty is hosted at the server's own address, it can run on that
//! session. The session's token is in a cookie no page can read
//! (`MMAUTHTOKEN`, `HttpOnly`), so a client holds a [`token`] in its place
//! that names the user. The browser adds the cookie to requests to this
//! address; Matty adds the anti-forgery token from `MMCSRF`, which the
//! server wants with every request a cookie signs.
//!
//! The session is shared with Mattermost's own web app at this address:
//! signing out of either signs out both, and signing in there as someone
//! else replaces it. A client stops, as if signed out, as soon as the
//! `MMUSERID` cookie names anyone but its user.

/// What starts the stand-in for a token; the user's id follows.
const PREFIX: &str = "browser-session:";

/// The stand-in for a session token: the browser's own session, for
/// `user_id`. [`crate::Client::with_token`] takes it like any token.
pub fn token(user_id: &str) -> String {
    format!("{PREFIX}{user_id}")
}

/// The user a [`token`] is for, or `None` for a real token.
pub(crate) fn user_of(token: &str) -> Option<&str> {
    token.strip_prefix(PREFIX)
}

/// The value of the cookie `name` in a `document.cookie` string.
#[cfg(any(target_family = "wasm", test))]
fn cookie_in<'a>(cookies: &'a str, name: &str) -> Option<&'a str> {
    cookies
        .split(';')
        .filter_map(|pair| pair.trim_start().split_once('='))
        .find_map(|(key, value)| (key == name && !value.is_empty()).then_some(value))
}

#[cfg(target_family = "wasm")]
fn cookie(name: &str) -> Option<String> {
    use wasm_bindgen::JsCast as _;
    let document = web_sys::window()?.document()?;
    let cookies = document
        .unchecked_into::<web_sys::HtmlDocument>()
        .cookie()
        .ok()?;
    cookie_in(&cookies, name).map(str::to_owned)
}

/// The user the browser's session at this page's address is for, if the
/// server left one.
#[cfg(target_family = "wasm")]
pub fn user_here() -> Option<String> {
    cookie("MMUSERID")
}

/// What tells one session of the browser from the next at this page's
/// address: it changes whenever the server starts a session here. `None`
/// while there is none.
#[cfg(target_family = "wasm")]
pub fn mark() -> Option<String> {
    user_here()?;
    cookie("MMCSRF")
}

/// The anti-forgery token for a request as `user` to the server at `base`,
/// or `None` when there is no such session to run on: the server is not at
/// this page's address, or the browser's session is gone or is someone
/// else's.
#[cfg(target_family = "wasm")]
pub(crate) fn csrf_for(user: &str, base: &url::Url) -> Option<String> {
    let page = web_sys::window()?.location().origin().ok()?;
    let page = url::Url::parse(&page).ok()?.origin();
    if !page.is_tuple() || page != base.origin() || user_here().as_deref() != Some(user) {
        return None;
    }
    cookie("MMCSRF")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stand_in_names_its_user_and_a_real_token_none() {
        assert_eq!(user_of(&token("u1")), Some("u1"));
        assert_eq!(user_of("abcdefghijklmnopqrstuvwxyz"), None);
    }

    #[test]
    fn a_cookie_is_found_by_its_whole_name() {
        let cookies = "XMMUSERID=x; MMUSERID=u1;MMCSRF=c1; EMPTY=";
        assert_eq!(cookie_in(cookies, "MMUSERID"), Some("u1"));
        assert_eq!(cookie_in(cookies, "MMCSRF"), Some("c1"));
        assert_eq!(cookie_in(cookies, "EMPTY"), None);
        assert_eq!(cookie_in(cookies, "USERID"), None);
    }
}
