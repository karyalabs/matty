//! The sidebar's sections (Mattermost calls them categories): what each may
//! hold, and how it orders its channels.

use std::cmp::Reverse;

use crate::sidebar::SidebarSection;
use icu_normalizer::DecomposingNormalizerBorrowed;

/// Mattermost's limit on a section's name.
pub const MAX_NAME: usize = 22;

/// A section's kind, which says which channels it may hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CategoryKind {
    /// The user's favorites, of any kind.
    Favorites,
    /// Public and private channels only.
    #[default]
    Channels,
    /// Direct and group messages only.
    Direct,
    /// Made by the user; holds anything.
    Custom,
    /// Unread channels gathered at the top (#966): made by Matty, not the
    /// server, so nothing moves into, out of or around it.
    Unreads,
}

impl CategoryKind {
    /// The kind for the server's `type`.
    pub fn from_server(kind: &str) -> Self {
        match kind {
            "favorites" => Self::Favorites,
            "direct_messages" => Self::Direct,
            "custom" => Self::Custom,
            _ => Self::Channels,
        }
    }

    /// Whether a channel may move into a section of this kind. `direct` says
    /// that it is a direct or group message.
    pub fn takes(self, direct: bool) -> bool {
        match self {
            Self::Favorites | Self::Custom => true,
            Self::Channels => !direct,
            Self::Direct => direct,
            Self::Unreads => false,
        }
    }
}

/// The id of the section of unread channels, which no section of the server
/// has.
pub const UNREADS_ID: &str = "matty-unreads";

/// How a section orders its channels, as its Sort menu picks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sorting {
    /// By name.
    Alphabetical,
    /// By recent activity, newest first.
    Recent,
    /// As the user placed them.
    #[default]
    Manual,
}

impl Sorting {
    /// How `section` is sorted. The server's default (an empty `sorting`)
    /// reads as the web app reads it: newest first for direct messages, A to Z
    /// for every other section.
    pub fn of(section: &SidebarSection) -> Self {
        match section.sorting.as_str() {
            "" if section.kind == "direct_messages" => Self::Recent,
            "" | "alpha" => Self::Alphabetical,
            "recent" => Self::Recent,
            _ => Self::Manual,
        }
    }

    /// Puts a section's `channels` in this order: by recent activity, newest
    /// first; by the name each shows; or as the user placed them.
    pub fn arrange<T>(
        self,
        channels: &mut [T],
        active_at: impl Fn(&T) -> i64,
        name: impl Fn(&T) -> String,
    ) {
        match self {
            Self::Recent => channels.sort_by_key(|channel| Reverse(active_at(channel))),
            Self::Alphabetical => {
                channels.sort_by_cached_key(|channel| NameOrder::of(&name(channel)));
            }
            Self::Manual => {}
        }
    }

    /// The server's name for it.
    pub fn server_name(self) -> &'static str {
        match self {
            Self::Alphabetical => "alpha",
            Self::Recent => "recent",
            Self::Manual => "manual",
        }
    }
}

/// Where a name goes in an alphabetical list. As in the web app, "Launch 8"
/// comes before "Launch 24", "Über" is among the U's, and signs and emoji come
/// before digits and letters.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NameOrder {
    parts: Vec<Part>,
    /// Tells apart names that differ only in accents.
    name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Sign(char),
    /// A number without its leading zeros. The longer one is the larger.
    Number(usize, String),
    Letter(char),
}

impl NameOrder {
    /// The place of `name`.
    pub fn of(name: &str) -> Self {
        let name = name.to_lowercase();
        let plain = DecomposingNormalizerBorrowed::new_nfd().normalize(&name);
        let mut parts = Vec::new();
        let mut rest = plain.as_ref();
        while let Some(first) = rest.chars().next() {
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let (part, after) = rest.split_at(digits.max(first.len_utf8()));
            rest = after;
            if digits > 0 {
                let number = part.trim_start_matches('0');
                parts.push(Part::Number(number.len(), number.to_owned()));
            } else if first.is_alphanumeric() {
                parts.push(Part::Letter(first));
            } else if !('\u{300}'..='\u{36f}').contains(&first) {
                parts.push(Part::Sign(first));
            }
        }
        Self { parts, name }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_take_the_channels_mattermost_lets_them() {
        assert!(CategoryKind::Channels.takes(false));
        assert!(!CategoryKind::Channels.takes(true));
        assert!(CategoryKind::Direct.takes(true));
        assert!(!CategoryKind::Direct.takes(false));
        for any in [CategoryKind::Favorites, CategoryKind::Custom] {
            assert!(any.takes(false) && any.takes(true));
        }
        assert!(!CategoryKind::Unreads.takes(false));
    }

    #[test]
    fn a_section_without_a_sorting_has_the_web_apps_own() {
        let sorting = |kind: &str, sorting: &str| {
            Sorting::of(&SidebarSection {
                id: String::new(),
                kind: kind.into(),
                display_name: String::new(),
                sorting: sorting.into(),
                collapsed: false,
                muted: false,
                channels: Vec::new(),
            })
        };
        assert_eq!(sorting("direct_messages", ""), Sorting::Recent);
        assert_eq!(sorting("custom", ""), Sorting::Alphabetical);
        for kept in [Sorting::Alphabetical, Sorting::Recent, Sorting::Manual] {
            assert_eq!(sorting("direct_messages", kept.server_name()), kept);
        }
    }

    #[test]
    fn names_are_ordered_as_in_the_web_app() {
        let ordered = [
            "🚀 Launch",
            "2 days",
            "10 days",
            "Launch",
            "launch 8",
            "Launch 09",
            "Launch 24",
            "Launch party",
            "Uber",
            "Über",
            "Über uns",
            "Unit",
            "Zebra",
            "日本",
        ];
        let mut names = ordered;
        names.reverse();
        names.sort_by_cached_key(|name| NameOrder::of(name));
        assert_eq!(names, ordered);
    }
}
