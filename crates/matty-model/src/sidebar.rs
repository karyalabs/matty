//! What the sidebar and the team rail list: teams, sections and channels, with
//! what is unread in them.

use std::collections::HashSet;

use matty_api::models::{Channel, ChannelMember, User};

/// Which counts unread math reads (PLAN §6.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnreadMode {
    /// Collapsed Reply Threads on: replies count in threads, not channels,
    /// so channels use the `*_root` fields.
    CollapsedThreads,
    /// Collapsed Reply Threads off: every post counts, from the non-root fields.
    AllPosts,
}

/// A channel's unread state for the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unreads {
    /// Messages since the user last viewed the channel.
    pub messages: i64,
    /// Mentions of the user in them.
    pub mentions: i64,
    /// Mentions in urgent-priority posts.
    pub urgent_mentions: i64,
    /// In a muted channel, those of `mentions` that only `@channel`, `@all`
    /// or `@here` made, as far as its cached posts tell; 0 elsewhere. The
    /// sync engine fills it in, so the badge can leave them out.
    pub wide_mentions: i64,
}

impl Unreads {
    /// Whether the channel shows as unread.
    pub fn is_unread(&self) -> bool {
        self.messages > 0 || self.mentions > 0
    }
}

/// Unread math: total minus seen, and the member's mention count, from the
/// root fields under CRT or the non-root ones otherwise. Never negative,
/// since the two counts can arrive out of order.
pub fn unreads(channel: &Channel, member: &ChannelMember, mode: UnreadMode) -> Unreads {
    let (total, seen, mentions) = match mode {
        UnreadMode::CollapsedThreads => (
            channel.total_msg_count_root,
            member.msg_count_root,
            member.mention_count_root,
        ),
        UnreadMode::AllPosts => (
            channel.total_msg_count,
            member.msg_count,
            member.mention_count,
        ),
    };
    Unreads {
        messages: (total - seen).max(0),
        mentions: mentions.max(0),
        urgent_mentions: member.urgent_mention_count.max(0),
        wide_mentions: 0,
    }
}

/// A group message's name as the web app shows it: the other people,
/// comma-separated. The server names a group by every member's username, in
/// `usernames`; `name` says what the app calls someone, and one it hasn't
/// loaded yet stays a username. `me` is the user's own.
pub fn group_name(usernames: &str, me: &str, name: impl Fn(&str) -> Option<String>) -> String {
    let mut names: Vec<String> = usernames
        .split(',')
        .map(str::trim)
        .filter(|username| !username.is_empty() && *username != me)
        .map(|username| name(username).unwrap_or_else(|| username.to_owned()))
        .collect();
    if names.is_empty() {
        return usernames.to_owned();
    }
    names.sort_by_key(|name| name.to_lowercase());
    names.join(", ")
}

/// A channel row as the sidebar shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct SidebarChannel {
    /// Channel id.
    pub id: String,
    /// `O` public, `P` private, `D` direct, `G` group.
    pub kind: String,
    /// The URL handle, such as `town-square`, which search's `in:` takes.
    pub name: String,
    /// The channel's name for display; for a direct message, the other
    /// person's username (or the user's own for a self DM).
    pub display_name: String,
    /// For a direct message, the other person's id.
    pub dm_user_id: Option<String>,
    /// For a direct message, the other person's names as stored (id,
    /// username, first and last name, nickname), so the app can name the
    /// row in the user's name format (#156). `None` until the user is known.
    pub dm_user: Option<User>,
    /// Unread and mention counts in the requested mode.
    pub unreads: Unreads,
    /// Muted: the member's `mark_unread` is `mention`, or the category is muted.
    pub muted: bool,
    /// When the last post arrived.
    pub last_post_at: i64,
    /// When the channel last saw activity, as the web app's recency sort
    /// reads it: its newest post (newest root post with Collapsed Reply
    /// Threads on), or when it was made if that is later.
    pub active_at: i64,
    /// When the user last viewed the channel, from their membership: where
    /// the "New messages" line goes when it opens.
    pub last_viewed_at: i64,
    /// Shared with other servers (Shared Channels).
    pub shared: bool,
    /// What the channel is for, as its purpose says; the switcher finds
    /// it by these words (#1762). Empty when it has none.
    pub purpose: String,
}

impl SidebarChannel {
    /// What search's `in:` takes for it, as the server reads it: a channel's
    /// URL name, `@` and the person of a direct message, or `@` and everyone
    /// in a group message, `me` too, whom its name may leave out. `None` until
    /// its people are known.
    pub fn in_search(&self, me: &str) -> Option<String> {
        match self.kind.as_str() {
            "D" => Some(format!("@{}", self.dm_user.as_ref()?.username)),
            "G" => {
                let others = self.display_name.split(',').map(str::trim);
                let mut people: Vec<&str> = others.filter(|name| *name != me).collect();
                people.push(me);
                Some(format!("@{}", people.join(",")))
            }
            _ => Some(self.name.clone()),
        }
    }
}

/// A category and its channels, in sidebar order.
#[derive(Clone, Debug, PartialEq)]
pub struct SidebarSection {
    /// Category id.
    pub id: String,
    /// `favorites`, `channels`, `direct_messages` or `custom`.
    pub kind: String,
    /// Its title.
    pub display_name: String,
    /// `alpha`, `recent`, `manual` or empty (the server default).
    pub sorting: String,
    /// Collapsed in the sidebar.
    pub collapsed: bool,
    /// Muted as a whole.
    pub muted: bool,
    /// Channels in the category's order. Channels the user is not a member of
    /// or that were archived are left out.
    pub channels: Vec<SidebarChannel>,
}

/// The mentions in a server's `sections`, and whether anything unmuted is
/// unread, across its teams and direct messages. With `count_wide` off,
/// `@channel`, `@all` and `@here` in muted channels do not count.
pub fn total_unreads<'a>(
    sections: impl IntoIterator<Item = &'a SidebarSection>,
    count_wide: bool,
) -> (usize, bool) {
    let mut seen = HashSet::new();
    let mut mentions = 0;
    let mut unread = false;
    // Direct messages show in every team's sidebar; each counts once. A
    // channel in a muted category is muted itself.
    for channel in sections.into_iter().flat_map(|section| &section.channels) {
        if !seen.insert(channel.id.as_str()) {
            continue;
        }
        let wide = if count_wide {
            0
        } else {
            channel.unreads.wide_mentions
        };
        mentions += usize::try_from(channel.unreads.mentions - wide).unwrap_or(0);
        unread |= channel.unreads.messages > 0 && !channel.muted;
    }
    (mentions, unread || mentions > 0)
}

/// A team in the rail with its badge.
#[derive(Clone, Debug, PartialEq)]
pub struct TeamWithUnreads {
    /// Team id.
    pub id: String,
    /// URL name.
    pub name: String,
    /// Shown name.
    pub display_name: String,
    /// Some unmuted channel in the team is unread.
    pub has_unreads: bool,
    /// Mentions across the team's channels, muted ones included, and with
    /// Collapsed Reply Threads its followed threads, as the webapp counts
    /// them.
    pub mentions: i64,
    /// Of `mentions`, those in muted channels that only `@channel`, `@all`
    /// or `@here` made (see [`Unreads::wide_mentions`]).
    pub wide_mentions: i64,
    /// The team's `last_team_icon_update`: 0 when it has no icon, else the
    /// version of the icon to show on the rail (#89).
    pub icon: i64,
    /// Its membership follows linked LDAP/SAML groups, so only their
    /// members can be invited (#958).
    pub group_constrained: bool,
}
