//! Messages the server posts later.

/// Why the server could not post one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotPosted {
    /// Its channel is archived.
    ChannelArchived,
    /// Its channel is gone.
    ChannelRemoved,
    /// The account it was for or from is gone.
    UserDeleted,
    /// The user may not post in its channel.
    NoPermission,
    /// The user left its channel.
    NotMember,
    /// The thread it answers is gone.
    ThreadDeleted,
    /// The server failed.
    UnableToSend,
    /// The server does not take such a message.
    Invalid,
    /// A reason this version does not know.
    Unknown,
}

impl NotPosted {
    /// The reason the server calls `code`; `None` when nothing went wrong.
    pub fn of(code: &str) -> Option<Self> {
        Some(match code {
            "" => return None,
            "channel_archived" => Self::ChannelArchived,
            "channel_not_found" => Self::ChannelRemoved,
            "user_missing" | "user_deleted" => Self::UserDeleted,
            "no_channel_permission" => Self::NoPermission,
            "no_channel_member" => Self::NotMember,
            "thread_deleted" => Self::ThreadDeleted,
            "unable_to_send" => Self::UnableToSend,
            "invalid_post" => Self::Invalid,
            _ => Self::Unknown,
        })
    }
}
