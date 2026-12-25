//! The sidebar's sections (Mattermost calls them categories): what each may
//! hold, and how it orders its channels.

use matty_store::sidebar::SidebarSection;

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

    /// The server's name for it.
    pub fn server_name(self) -> &'static str {
        match self {
            Self::Alphabetical => "alpha",
            Self::Recent => "recent",
            Self::Manual => "manual",
        }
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
}
