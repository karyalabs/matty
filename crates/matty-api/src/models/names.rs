//! How people's names read.

use serde::{Deserialize, Serialize};

use super::User;

/// How people's names read: Mattermost's "Teammate name display", the
/// account's `display_settings/name_format` (#156).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NameFormat {
    /// The username.
    Username,
    /// The nickname, else the full name, else the username.
    #[default]
    NicknameFullName,
    /// The full name, else the username.
    FullName,
}

impl NameFormat {
    /// The value Mattermost stores for a format, in `name_format` and
    /// `TeammateNameDisplay`.
    pub fn from_server(value: &str) -> Option<Self> {
        match value {
            "username" => Some(Self::Username),
            "full_name" => Some(Self::FullName),
            "nickname_full_name" => Some(Self::NicknameFullName),
            _ => None,
        }
    }
}

/// `user`'s name in `format`, as the web app's "Teammate name display":
/// a name that is not set falls back to the full name, then the username.
pub fn display_name_as(user: &User, format: NameFormat) -> String {
    let full = format!("{} {}", user.first_name.trim(), user.last_name.trim());
    let nickname = match format {
        NameFormat::NicknameFullName => user.nickname.trim(),
        NameFormat::Username | NameFormat::FullName => "",
    };
    let full = match format {
        NameFormat::Username => "",
        NameFormat::NicknameFullName | NameFormat::FullName => full.trim(),
    };
    [nickname, full]
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or(&user.username)
        .to_string()
}
