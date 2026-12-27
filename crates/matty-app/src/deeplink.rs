//! Links the OS hands Matty: a `mattermost://` URL opened while Matty runs
//! or at launch, or the first command-line argument (PLAN §6.6, §6.7).
//!
//! Besides the SSO hand-off, a `matty://` or `mattermost://` link names a
//! page of a server, such as `mattermost://chat.example.com/team/pl/{post}`
//! or `matty://chat.example.com/team/channels/town-square`, and the window
//! opens it through [`crate::links::route`] like a link in a message (#84).
//! Anything else is logged and ignored, never an error the person sees.

pub use matty_model::deeplink::{DeepLink, page_url};

/// `link` with its query dropped, for the log: the query carries tokens.
pub fn redacted(link: &str) -> String {
    let link = link.trim();
    match link.split_once('?') {
        Some((head, _)) => format!("{head}?…"),
        None => link.to_string(),
    }
}

/// A new SSO `client_token`: 64 hex characters, `dev-` first in debug
/// builds so the server hands back to `mattermost-dev://` and dev builds
/// never take a release build's callback.
pub fn new_client_token() -> String {
    let mut bytes = [0u8; 32];
    if let Err(error) = getrandom::fill(&mut bytes) {
        // Not secret beyond the round trip, but it must not repeat.
        tracing::warn!(%error, "no system randomness for the SSO token; using the clock");
        let nanos = web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = (nanos >> ((i % 16) * 8)) as u8 ^ (i as u8).wrapping_mul(97);
        }
    }
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut token = if cfg!(debug_assertions) {
        format!("dev-{hex}")
    } else {
        hex
    };
    token.truncate(64);
    token
}

/// Where the browser starts `provider`'s sign-in on `server`.
pub fn sso_login_url(
    server: &str,
    provider: crate::login::SsoProvider,
    client_token: &str,
) -> String {
    use crate::login::SsoProvider;
    let server = server.trim_end_matches('/');
    let path = match provider {
        SsoProvider::GitLab => "oauth/gitlab/login",
        SsoProvider::Google => "oauth/google/login",
        SsoProvider::Office365 => "oauth/office365/login",
        SsoProvider::OpenId => "oauth/openid/login",
        SsoProvider::Saml => "login/sso/saml",
    };
    format!("{server}/{path}?desktop_token={client_token}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::login::SsoProvider;

    #[test]
    fn redacts_the_query_and_debug() {
        assert_eq!(
            redacted("mattermost://h/login/desktop?client_token=a&server_token=b"),
            "mattermost://h/login/desktop?…"
        );
        let link =
            DeepLink::parse("mattermost://h/login/desktop?client_token=secret&server_token=secret");
        assert!(matches!(link, Some(DeepLink::SsoCallback { .. })));
        assert!(!format!("{link:?}").contains("secret"));
    }

    #[test]
    fn client_tokens_are_64_characters_and_differ() {
        let first = new_client_token();
        let second = new_client_token();
        assert_eq!(first.len(), 64);
        assert_ne!(first, second);
        assert_eq!(first.starts_with("dev-"), cfg!(debug_assertions));
        let hex = first.strip_prefix("dev-").unwrap_or(&first);
        assert!(hex.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn login_urls_follow_the_server() {
        assert_eq!(
            sso_login_url("https://chat.example.com/", SsoProvider::GitLab, "t"),
            "https://chat.example.com/oauth/gitlab/login?desktop_token=t"
        );
        assert_eq!(
            sso_login_url("https://example.com/mm", SsoProvider::OpenId, "t"),
            "https://example.com/mm/oauth/openid/login?desktop_token=t"
        );
        assert_eq!(
            sso_login_url("https://chat.example.com", SsoProvider::Saml, "t"),
            "https://chat.example.com/login/sso/saml?desktop_token=t"
        );
        assert_eq!(
            sso_login_url("https://chat.example.com", SsoProvider::Office365, "t"),
            "https://chat.example.com/oauth/office365/login?desktop_token=t"
        );
        assert_eq!(
            sso_login_url("https://chat.example.com", SsoProvider::Google, "t"),
            "https://chat.example.com/oauth/google/login?desktop_token=t"
        );
    }
}
