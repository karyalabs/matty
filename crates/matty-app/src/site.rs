//! What the people who host this copy of Matty on the web set up for it:
//! the `config.json` beside the page (docs/self-hosting.md), which
//! `index.html` downloads before the app starts. karyalabs.dev and the
//! desktop app have none.

use serde::Deserialize;

/// The host's `config.json`. Every entry may be left out.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct SiteConfig {
    /// The Mattermost server people sign in to here, such as
    /// `https://chat.example.com`: the sign-in card opens on it.
    pub server: Option<String>,
    /// Whether Matty may send the anonymous usage count
    /// (docs/usage-count.md) for the people who use this copy.
    pub usage_count: bool,
}

impl Default for SiteConfig {
    fn default() -> Self {
        Self {
            server: None,
            usage_count: true,
        }
    }
}

impl SiteConfig {
    /// Reads `config.json`. One that can't be read counts as asking for no
    /// usage count, since the host may have.
    #[cfg(any(target_family = "wasm", test))]
    pub fn parse(text: &str) -> Self {
        match serde_json::from_str::<Self>(text) {
            Ok(mut config) => {
                config.server = config.server.filter(|server| !server.trim().is_empty());
                config
            }
            Err(error) => {
                tracing::error!(%error, "config.json is not valid, so Matty ignores it");
                Self {
                    server: None,
                    usage_count: false,
                }
            }
        }
    }
}

static CONFIG: std::sync::OnceLock<SiteConfig> = std::sync::OnceLock::new();

/// Sets the host's configuration, before anything reads it.
#[cfg(target_family = "wasm")]
pub(crate) fn set(text: &str) {
    let _ = CONFIG.set(SiteConfig::parse(text));
}

/// The Mattermost server this copy is for, if its host named one.
pub(crate) fn server() -> Option<&'static str> {
    CONFIG.get()?.server.as_deref()
}

/// Whether the host leaves the usage count to each person's setting.
pub(crate) fn allows_usage_count() -> bool {
    CONFIG.get().is_none_or(|config| config.usage_count)
}

/// This page's origin (`https://chat.example.com`), for telling an admin
/// what to allow. `None` off the web.
pub(crate) fn origin() -> Option<String> {
    #[cfg(target_family = "wasm")]
    return web_sys::window()?.location().origin().ok();
    #[cfg(not(target_family = "wasm"))]
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_config_may_leave_anything_out() {
        assert_eq!(SiteConfig::parse("{}"), SiteConfig::default());
        let named = SiteConfig::parse(r#"{"server": "https://chat.example.com"}"#);
        assert_eq!(named.server.as_deref(), Some("https://chat.example.com"));
        assert!(named.usage_count);
        let off = SiteConfig::parse(r#"{"server": "", "usage_count": false}"#);
        assert_eq!(off.server, None);
        assert!(!off.usage_count);
    }

    #[test]
    fn a_config_with_a_mistake_never_turns_the_count_on() {
        for broken in ["", "<!doctype html>", r#"{"usage_count": "no"}"#] {
            assert!(!SiteConfig::parse(broken).usage_count, "{broken}");
        }
    }
}
