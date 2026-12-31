//! What the server takes for a channel's bookmarks.

/// The most bookmarks a channel holds, as the server allows.
pub const MAX_BOOKMARKS: usize = 50;

/// Mattermost's limit on a bookmark's name, in characters.
pub const MAX_BOOKMARK_NAME: usize = 64;

/// A bookmark's link as typed, made whole: `example.com` becomes
/// `https://example.com`. `None` when it is no web link.
pub fn bookmark_link(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let full = if text.contains("://") {
        text.to_owned()
    } else {
        format!("https://{text}")
    };
    let url = url::Url::parse(&full).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|h| !h.is_empty()))
        .then_some(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_made_whole_or_refused() {
        assert_eq!(
            bookmark_link("example.com/docs").as_deref(),
            Some("https://example.com/docs")
        );
        assert_eq!(
            bookmark_link(" http://a.example ").as_deref(),
            Some("http://a.example")
        );
        assert_eq!(bookmark_link("not a link"), None);
        assert_eq!(bookmark_link("ftp://example.com"), None);
        assert_eq!(bookmark_link(""), None);
    }
}
