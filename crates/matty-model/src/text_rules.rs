//! What a server's admin sets about links and hashtags in messages, as the
//! parser takes it.

use matty_api::ServerCapabilities;
use matty_markdown::TextRules;

/// The rules `capabilities` ask for.
pub fn of(capabilities: &ServerCapabilities) -> TextRules {
    TextRules {
        min_hashtag: capabilities
            .min_hashtag
            .unwrap_or(TextRules::default().min_hashtag),
        schemes: capabilities.link_schemes.clone(),
    }
}
