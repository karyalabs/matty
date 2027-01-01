//! What an admin sets about the text of messages.

use std::sync::{Arc, LazyLock, PoisonError, RwLock};

/// A server's rules for what in a message becomes a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextRules {
    /// The shortest hashtag, in characters after the `#`
    /// (`MinimumHashtagLength`).
    pub min_hashtag: usize,
    /// More schemes whose addresses become links as they are typed, such as
    /// `zoommtg` (`CustomUrlSchemes`).
    pub schemes: Vec<String>,
}

impl Default for TextRules {
    /// Mattermost's own.
    fn default() -> Self {
        Self {
            min_hashtag: 3,
            schemes: Vec::new(),
        }
    }
}

// One for the process, as what parses text has no server at hand: that of
// the server on screen.
static RULES: LazyLock<RwLock<Arc<TextRules>>> = LazyLock::new(RwLock::default);

/// Parses by `rules` from now on.
pub fn set_text_rules(rules: TextRules) {
    *RULES.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(rules);
}

/// The rules in force.
pub fn text_rules() -> Arc<TextRules> {
    RULES.read().unwrap_or_else(PoisonError::into_inner).clone()
}
