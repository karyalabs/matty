//! Sidebar data: typed upserts for teams, channels, members, categories,
//! users, preferences and emoji, and the snapshot queries the sidebar and
//! team rail render from.
//!
//! Every upsert is idempotent: writing the same row twice leaves one row with
//! the latest values. Callers group writes in a transaction; each function
//! takes a [`Connection`], which a `Transaction` derefs to.

use std::collections::HashMap;

use matty_api::models::{
    Channel, ChannelMember, ChannelUnreadAt, Emoji, Preference, SidebarCategories, SidebarCategory,
    Team, User,
};
use matty_model::sidebar::{SidebarChannel, SidebarSection, TeamWithUnreads, UnreadMode, unreads};
use rusqlite::{Connection, OptionalExtension as _, Row, params, params_from_iter};

use crate::{Result, json};

/// Inserts or replaces teams.
pub fn upsert_teams(conn: &Connection, teams: &[Team]) -> Result<()> {
    let mut statement = conn.prepare_cached(
        "INSERT INTO teams (id, name, display_name, kind, delete_at, data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (id) DO UPDATE SET
             name = excluded.name, display_name = excluded.display_name,
             kind = excluded.kind, delete_at = excluded.delete_at, data = excluded.data",
    )?;
    for team in teams {
        statement.execute(params![
            team.id,
            team.name,
            team.display_name,
            team.kind,
            team.delete_at,
            json(team)
        ])?;
    }
    Ok(())
}

/// Sets the team rail order (the `teams_order` preference); teams not listed
/// sort after these, by name.
pub fn set_team_order(conn: &Connection, team_ids: &[String]) -> Result<()> {
    conn.execute("UPDATE teams SET sort_order = NULL", [])?;
    let mut statement = conn.prepare_cached("UPDATE teams SET sort_order = ?2 WHERE id = ?1")?;
    for (position, id) in team_ids.iter().enumerate() {
        statement.execute(params![id, position as i64])?;
    }
    Ok(())
}

/// Removes a team the user left, with its channels, categories and
/// followed threads.
pub fn delete_team(conn: &Connection, team_id: &str) -> Result<()> {
    let in_team = "channel_id IN (SELECT id FROM channels WHERE team_id = ?1)";
    for gone in [
        &format!("threads WHERE {in_team}"),
        &format!("channel_members WHERE {in_team}"),
        "channels WHERE team_id = ?1",
        "categories WHERE team_id = ?1",
        "teams WHERE id = ?1",
    ] {
        conn.execute(&format!("DELETE FROM {gone}"), [team_id])?;
    }
    Ok(())
}

/// Inserts or replaces channels, but not with an older version: an answer the
/// server gave before a rename can arrive after it. True when one was a direct
/// or group message and now has a team, as a group message made a channel:
/// every team's sidebar listed it.
pub fn upsert_channels(conn: &Connection, channels: &[Channel]) -> Result<bool> {
    let mut left_messages = false;
    let mut statement = conn.prepare_cached(
        "INSERT INTO channels (id, team_id, kind, name, display_name, last_post_at,
             last_root_post_at, total_msg_count, total_msg_count_root, update_at, delete_at, data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
         ON CONFLICT (id) DO UPDATE SET
             team_id = excluded.team_id, kind = excluded.kind, name = excluded.name,
             display_name = excluded.display_name, last_post_at = excluded.last_post_at,
             last_root_post_at = excluded.last_root_post_at,
             total_msg_count = excluded.total_msg_count,
             total_msg_count_root = excluded.total_msg_count_root,
             update_at = excluded.update_at, delete_at = excluded.delete_at, data = excluded.data
         WHERE excluded.update_at >= channels.update_at",
    )?;
    for channel in channels {
        if !channel.team_id.is_empty() {
            left_messages |= conn
                .prepare_cached("SELECT 1 FROM channels WHERE id = ?1 AND team_id = ''")?
                .exists([&channel.id])?;
        }
        statement.execute(params![
            channel.id,
            channel.team_id,
            channel.kind,
            channel.name,
            channel.display_name,
            channel.last_post_at,
            channel.last_root_post_at,
            channel.total_msg_count,
            channel.total_msg_count_root,
            channel.update_at,
            channel.delete_at,
            json(channel)
        ])?;
        // A team's channel sits only in that team's categories, and never
        // under messages, where every team listed a group message made a
        // channel; the server says where it goes instead.
        if !channel.team_id.is_empty() {
            conn.prepare_cached(
                "DELETE FROM category_channels WHERE channel_id = ?1 AND category_id IN
                     (SELECT id FROM categories
                      WHERE team_id != ?2 OR kind = 'direct_messages')",
            )?
            .execute(params![channel.id, channel.team_id])?;
        }
    }
    Ok(left_messages)
}

/// Removes a channel the user left, their membership and the threads they
/// followed in it, as the web app drops them.
pub fn delete_channel(conn: &Connection, channel_id: &str) -> Result<()> {
    for table in ["threads", "channel_members", "category_channels"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE channel_id = ?1"),
            [channel_id],
        )?;
    }
    conn.execute("DELETE FROM channels WHERE id = ?1", [channel_id])?;
    Ok(())
}

/// Forgets `user_id`'s memberships of `team_id`'s channels that are not in
/// `members`, the server's full list: channels left, removed from or
/// deleted while Matty was away would stay in the sidebar otherwise.
/// Returns how many it forgot.
pub fn forget_other_memberships(
    conn: &Connection,
    team_id: &str,
    user_id: &str,
    members: &[ChannelMember],
) -> Result<usize> {
    let keep: std::collections::HashSet<&str> =
        members.iter().map(|m| m.channel_id.as_str()).collect();
    let cached: Vec<String> = conn
        .prepare_cached(
            "SELECT m.channel_id FROM channel_members m
             JOIN channels ch ON ch.id = m.channel_id
             WHERE m.user_id = ?1 AND ch.team_id = ?2",
        )?
        .query_map(params![user_id, team_id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut forgot = 0;
    let mut delete =
        conn.prepare_cached("DELETE FROM channel_members WHERE channel_id = ?1 AND user_id = ?2")?;
    for channel_id in cached.iter().filter(|id| !keep.contains(id.as_str())) {
        forgot += delete.execute(params![channel_id, user_id])?;
    }
    Ok(forgot)
}

/// Inserts or replaces channel memberships, keeping both the root and the
/// non-root counts. A scheme admin is stored with `channel_admin` in its
/// roles, so the store needs no column for the flag.
///
/// A membership from before a read the store already has (a team load or
/// channel fetch sent before another client read the channel, landing after
/// its `multiple_channels_viewed`) keeps the stored read state: it would
/// bring the read mentions back. One the server changed since, such as a
/// post marked unread elsewhere, has a newer `last_update_at` and wins.
pub fn upsert_channel_members(conn: &Connection, members: &[ChannelMember]) -> Result<()> {
    // Not older on both clocks: the server's state from after the stored one.
    // Or with more read than here: a view here has this computer's time, past
    // that of the post it did not know of, and the server's view of both has
    // the post's. But not when it has fewer mentions and a post came after
    // that view: the post can be a mention that the answer is from before.
    // Between two views the server's mentions only grow, so more of them
    // after the same view are newer, whatever its clock said of the change.
    let fresh = "(excluded.last_update_at = 0
                  OR excluded.last_update_at >= channel_members.last_update_at
                  OR excluded.last_viewed_at > channel_members.last_viewed_at
                  OR (excluded.last_viewed_at = channel_members.last_viewed_at
                      AND excluded.mention_count > channel_members.mention_count)
                  OR (excluded.msg_count > channel_members.msg_count
                      AND (excluded.mention_count >= channel_members.mention_count
                           OR excluded.last_viewed_at >= (SELECT last_post_at FROM channels
                                                          WHERE id = excluded.channel_id))))";
    let read_state = [
        "last_viewed_at",
        "msg_count",
        "mention_count",
        "msg_count_root",
        "mention_count_root",
        "urgent_mention_count",
        "last_update_at",
    ]
    .map(|column| format!("{column} = CASE WHEN {fresh} THEN excluded.{column} ELSE {column} END"))
    .join(", ");
    let mut statement = conn.prepare_cached(&format!(
        "INSERT INTO channel_members (channel_id, user_id, roles, last_viewed_at, msg_count,
             mention_count, msg_count_root, mention_count_root, urgent_mention_count,
             notify_props, last_update_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (channel_id, user_id) DO UPDATE SET
             roles = excluded.roles, notify_props = excluded.notify_props, {read_state}"
    ))?;
    for member in members {
        let admin = member.scheme_admin
            && !member
                .roles
                .split_whitespace()
                .any(|r| r == "channel_admin");
        let roles = if admin {
            format!("{} channel_admin", member.roles).trim().to_owned()
        } else {
            member.roles.clone()
        };
        statement.execute(params![
            member.channel_id,
            member.user_id,
            roles,
            member.last_viewed_at,
            member.msg_count,
            member.mention_count,
            member.msg_count_root,
            member.mention_count_root,
            member.urgent_mention_count,
            json(&member.notify_props),
            member.last_update_at
        ])?;
    }
    Ok(())
}

/// Replaces a team's categories and their channel order with `categories`,
/// as `users/me/teams/{team}/channels/categories` returns them.
pub fn replace_categories(
    conn: &Connection,
    team_id: &str,
    categories: &SidebarCategories,
) -> Result<()> {
    conn.execute("DELETE FROM categories WHERE team_id = ?1", [team_id])?;
    let position = |id: &str| {
        categories
            .order
            .iter()
            .position(|ordered| ordered == id)
            .unwrap_or(categories.order.len())
    };
    for (index, category) in categories.categories.iter().enumerate() {
        // Categories missing from `order` keep their response order, after the rest.
        let order = position(&category.id) * categories.categories.len() + index;
        upsert_category(conn, team_id, category, order as i64)?;
    }
    Ok(())
}

/// Inserts or replaces one category at `sort_order`, with its channel order.
pub fn upsert_category(
    conn: &Connection,
    team_id: &str,
    category: &SidebarCategory,
    sort_order: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO categories (id, team_id, kind, display_name, sorting, collapsed, muted, sort_order)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (id) DO UPDATE SET
             team_id = excluded.team_id, kind = excluded.kind,
             display_name = excluded.display_name, sorting = excluded.sorting,
             collapsed = excluded.collapsed, muted = excluded.muted,
             sort_order = excluded.sort_order",
        params![
            category.id,
            team_id,
            category.kind,
            category.display_name,
            category.sorting,
            category.collapsed,
            category.muted,
            sort_order
        ],
    )?;
    conn.execute(
        "DELETE FROM category_channels WHERE category_id = ?1",
        [&category.id],
    )?;
    let mut statement = conn.prepare_cached(
        "INSERT OR REPLACE INTO category_channels (category_id, channel_id, sort_order)
         VALUES (?1, ?2, ?3)",
    )?;
    for (position, channel_id) in category.channel_ids.iter().enumerate() {
        statement.execute(params![category.id, channel_id, position as i64])?;
    }
    Ok(())
}

/// Where a category folded or opened here is kept until the server has it: a
/// sync cursor, so it survives a quit without a schema change.
const FOLD_PREFIX: &str = "unsent_fold:";

/// A category folded or opened here that the server may not have yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fold {
    /// The category.
    pub category_id: String,
    /// Folded or open.
    pub collapsed: bool,
    /// When, which tells it from a later one that says the same.
    pub at: i64,
}

/// Folds or opens a category, and keeps that until [`forget_fold`].
pub fn fold_category(conn: &Connection, category_id: &str, collapsed: bool) -> Result<Fold> {
    let earlier = keep_fold(conn, category_id)?.map_or(0, |fold| fold.at);
    let fold = Fold {
        category_id: category_id.to_owned(),
        collapsed,
        at: crate::posts::now_ms().max(earlier + 1),
    };
    show_fold(conn, &fold)?;
    let value = format!("{} {}", u8::from(collapsed), fold.at);
    crate::posts::set_cursor(conn, &format!("{FOLD_PREFIX}{category_id}"), &value)?;
    Ok(fold)
}

fn show_fold(conn: &Connection, fold: &Fold) -> Result<()> {
    conn.prepare_cached("UPDATE categories SET collapsed = ?2 WHERE id = ?1")?
        .execute(params![fold.category_id, fold.collapsed])?;
    Ok(())
}

/// Puts back the fold kept for a category, after the server's copy of it was
/// stored, and gives it.
pub fn keep_fold(conn: &Connection, category_id: &str) -> Result<Option<Fold>> {
    let value = crate::posts::cursor(conn, &format!("{FOLD_PREFIX}{category_id}"))?;
    let Some((collapsed, at)) = value.as_deref().and_then(|value| value.split_once(' ')) else {
        return Ok(None);
    };
    let fold = Fold {
        category_id: category_id.to_owned(),
        collapsed: collapsed == "1",
        at: at.parse().unwrap_or(0),
    };
    show_fold(conn, &fold)?;
    Ok(Some(fold))
}

/// The server has `fold`, or refused it: it is kept no longer, unless a later
/// one took its place.
pub fn forget_fold(conn: &Connection, fold: &Fold) -> Result<()> {
    conn.prepare_cached("DELETE FROM sync_cursors WHERE key = ?1 AND value = ?2")?
        .execute([
            format!("{FOLD_PREFIX}{}", fold.category_id),
            format!("{} {}", u8::from(fold.collapsed), fold.at),
        ])?;
    Ok(())
}

/// One stored category with its channels in order, as the server would
/// send it back; `None` when it is not stored.
pub fn category(conn: &Connection, category_id: &str) -> Result<Option<SidebarCategory>> {
    let row = conn
        .query_row(
            "SELECT team_id, kind, display_name, sorting, collapsed, muted
             FROM categories WHERE id = ?1",
            [category_id],
            |row| {
                Ok(SidebarCategory {
                    id: category_id.to_owned(),
                    team_id: row.get(0)?,
                    kind: row.get(1)?,
                    display_name: row.get(2)?,
                    sorting: row.get(3)?,
                    collapsed: row.get(4)?,
                    muted: row.get(5)?,
                    ..SidebarCategory::default()
                })
            },
        )
        .optional()?;
    let Some(mut category) = row else {
        return Ok(None);
    };
    let mut statement = conn.prepare_cached(
        "SELECT channel_id FROM category_channels WHERE category_id = ?1 ORDER BY sort_order",
    )?;
    category.channel_ids = statement
        .query_map([category_id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(category))
}

/// The categories, of every team, that list `channel_id`, each with its
/// channels in order.
pub fn categories_with_channel(
    conn: &Connection,
    channel_id: &str,
) -> Result<Vec<SidebarCategory>> {
    let mut statement =
        conn.prepare_cached("SELECT category_id FROM category_channels WHERE channel_id = ?1")?;
    let ids = statement
        .query_map([channel_id], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    let mut categories = Vec::new();
    for id in &ids {
        if let Some(category) = category(conn, id)? {
            categories.push(category);
        }
    }
    Ok(categories)
}

/// Removes a category; its channels go with it only from the category.
pub fn delete_category(conn: &Connection, category_id: &str) -> Result<()> {
    conn.execute("DELETE FROM categories WHERE id = ?1", [category_id])?;
    Ok(())
}

/// The stored users among `ids`, in no particular order; unknown ids are
/// left out.
pub fn users(conn: &Connection, ids: &[String]) -> Result<Vec<User>> {
    let mut statement = conn.prepare_cached("SELECT data FROM users WHERE id = ?1")?;
    let mut users = Vec::new();
    for id in ids {
        let data: Option<String> = statement.query_row([id], |row| row.get(0)).optional()?;
        if let Some(user) = data.and_then(|data| serde_json::from_str(&data).ok()) {
            users.push(user);
        }
    }
    Ok(users)
}

/// Inserts or replaces users.
pub fn upsert_users(conn: &Connection, users: &[User]) -> Result<()> {
    let mut statement = conn.prepare_cached(
        "INSERT INTO users (id, username, first_name, last_name, nickname, is_bot,
             last_picture_update, delete_at, data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (id) DO UPDATE SET
             username = excluded.username, first_name = excluded.first_name,
             last_name = excluded.last_name, nickname = excluded.nickname,
             is_bot = excluded.is_bot, last_picture_update = excluded.last_picture_update,
             delete_at = excluded.delete_at, data = excluded.data",
    )?;
    for user in users {
        statement.execute(params![
            user.id,
            user.username,
            user.first_name,
            user.last_name,
            user.nickname,
            user.is_bot,
            user.last_picture_update,
            user.delete_at,
            json(user)
        ])?;
    }
    Ok(())
}

/// Inserts or replaces preferences.
pub fn upsert_preferences(conn: &Connection, preferences: &[Preference]) -> Result<()> {
    let mut statement = conn.prepare_cached(
        "INSERT INTO preferences (category, name, value) VALUES (?1, ?2, ?3)
         ON CONFLICT (category, name) DO UPDATE SET value = excluded.value",
    )?;
    for preference in preferences {
        statement.execute(params![
            preference.category,
            preference.name,
            preference.value
        ])?;
    }
    Ok(())
}

/// Removes preferences (`preferences_deleted`).
pub fn delete_preferences(conn: &Connection, preferences: &[Preference]) -> Result<()> {
    let mut statement =
        conn.prepare_cached("DELETE FROM preferences WHERE category = ?1 AND name = ?2")?;
    for preference in preferences {
        statement.execute(params![preference.category, preference.name])?;
    }
    Ok(())
}

/// One preference's value, if set.
pub fn preference(conn: &Connection, category: &str, name: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT value FROM preferences WHERE category = ?1 AND name = ?2")?
        .query_row([category, name], |row| row.get(0))
        .optional()?)
}

/// Inserts or replaces custom emoji.
pub fn upsert_emoji(conn: &Connection, emoji: &[Emoji]) -> Result<()> {
    let mut statement = conn.prepare_cached(
        "INSERT INTO emoji (id, name, creator_id, update_at, delete_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (id) DO UPDATE SET
             name = excluded.name, creator_id = excluded.creator_id,
             update_at = excluded.update_at, delete_at = excluded.delete_at",
    )?;
    for one in emoji {
        statement.execute(params![
            one.id,
            one.name,
            one.creator_id,
            one.update_at,
            one.delete_at
        ])?;
    }
    Ok(())
}

/// The custom emoji not deleted, by name.
pub fn custom_emoji(conn: &Connection) -> Result<Vec<Emoji>> {
    let mut statement = conn.prepare_cached(
        "SELECT id, name, creator_id, update_at FROM emoji WHERE delete_at = 0 ORDER BY name",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(Emoji {
            id: row.get(0)?,
            name: row.get(1)?,
            creator_id: row.get(2)?,
            update_at: row.get(3)?,
            ..Emoji::default()
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Sidebar rows for the user `?2`, one per category and channel.
const ROWS: &str = "
    SELECT cat.id, cat.kind, cat.display_name, cat.sorting, cat.collapsed, cat.muted,
           ch.id, ch.kind, ch.name, ch.display_name, ch.last_post_at,
           ch.total_msg_count, ch.total_msg_count_root,
           m.msg_count, m.mention_count, m.msg_count_root, m.mention_count_root,
           m.urgent_mention_count, m.notify_props,
           u.username, u.first_name, u.last_name, u.nickname,
           ch.last_root_post_at, ch.data,
           coalesce(m.last_viewed_at, 0), coalesce(u.is_bot, 0), coalesce(u.delete_at, 0),
           p.value
    FROM categories cat
    LEFT JOIN category_channels cc ON cc.category_id = cat.id
    LEFT JOIN channels ch ON ch.id = cc.channel_id AND ch.delete_at = 0
    LEFT JOIN channel_members m ON m.channel_id = ch.id AND m.user_id = ?2
    LEFT JOIN users u ON ch.kind = 'D' AND instr(ch.name, '__') > 0 AND u.id = (
        CASE
            WHEN ch.name = ?2 || '__' || ?2 THEN ?2
            WHEN substr(ch.name, 1, length(?2) + 2) = ?2 || '__'
                THEN substr(ch.name, length(?2) + 3)
            ELSE substr(ch.name, 1, instr(ch.name, '__') - 1)
        END)
    LEFT JOIN preferences p ON
        (ch.kind = 'D' AND instr(ch.name, '__') > 0 AND p.category = 'direct_channel_show' AND p.name = (
            CASE
                WHEN ch.name = ?2 || '__' || ?2 THEN ?2
                WHEN substr(ch.name, 1, length(?2) + 2) = ?2 || '__'
                    THEN substr(ch.name, length(?2) + 3)
                ELSE substr(ch.name, 1, instr(ch.name, '__') - 1)
            END))
        OR (ch.kind = 'G' AND p.category = 'group_channel_show' AND p.name = ch.id)";

#[derive(Default, serde::Deserialize)]
struct ChannelMeta {
    create_at: Option<i64>,
    shared: Option<bool>,
    purpose: Option<String>,
}

/// The preference (category, name) that shows a direct or group
/// conversation in the sidebar; Mattermost hides one the user closed by
/// setting it to `false`. `None` for other channels.
pub fn show_preference(
    kind: &str,
    channel_id: &str,
    channel_name: &str,
    me: &str,
) -> Option<(&'static str, String)> {
    match kind {
        "D" => Some(("direct_channel_show", dm_partner(channel_name, me)?)),
        "G" => Some(("group_channel_show", channel_id.to_owned())),
        _ => None,
    }
}

/// Whether a preference of `category` shows or hides a direct or group
/// conversation, as [`show_preference`] names it.
pub fn shows_conversation(category: &str) -> bool {
    matches!(category, "direct_channel_show" | "group_channel_show")
}

/// The other person in a direct channel named `a__b`.
pub fn dm_partner(name: &str, me: &str) -> Option<String> {
    let (first, second) = name.split_once("__")?;
    Some(if first == me { second } else { first }.to_owned())
}

/// The team's sidebar: categories in order with their channels, unread and
/// mention counts computed for `mode`, muted flags and direct-message names.
pub fn sidebar_snapshot(
    conn: &Connection,
    team_id: &str,
    user_id: &str,
    mode: UnreadMode,
) -> Result<Vec<SidebarSection>> {
    Ok(sidebar_and_closed(conn, team_id, user_id, mode)?.0)
}

/// A team's sidebar, and the conversations it leaves out.
pub type SidebarAndClosed = (Vec<SidebarSection>, Vec<SidebarChannel>);

/// The team's sidebar as [`sidebar_snapshot`] gives it, and the direct and
/// group conversations it leaves out because the user closed them.
pub fn sidebar_and_closed(
    conn: &Connection,
    team_id: &str,
    user_id: &str,
    mode: UnreadMode,
) -> Result<SidebarAndClosed> {
    let mut statement = conn.prepare_cached(&format!(
        "{ROWS} WHERE cat.team_id = ?1 ORDER BY cat.sort_order, cat.id, cc.sort_order"
    ))?;
    let mut rows = statement.query(params![team_id, user_id])?;
    let mut sections: Vec<SidebarSection> = Vec::new();
    let mut closed = Vec::new();
    while let Some(row) = rows.next()? {
        let category_id: String = row.get(0)?;
        if sections.last().map(|s| &s.id) != Some(&category_id) {
            sections.push(SidebarSection {
                id: category_id,
                kind: row.get(1)?,
                display_name: row.get(2)?,
                sorting: row.get(3)?,
                collapsed: row.get(4)?,
                muted: row.get(5)?,
                channels: Vec::new(),
            });
        }
        let Some(section) = sections.last_mut() else {
            continue;
        };
        match sidebar_channel(row, user_id, mode)? {
            Some((channel, false)) => section.channels.push(channel),
            Some((channel, true)) => closed.push(channel),
            None => {}
        }
    }
    Ok((sections, closed))
}

/// One channel's row in every category that has it, by category id, and
/// whether the user closed it: what [`sidebar_and_closed`] reads for it in
/// each team.
pub(crate) fn channel_rows(
    conn: &Connection,
    channel_id: &str,
    user_id: &str,
    mode: UnreadMode,
) -> Result<HashMap<String, (SidebarChannel, bool)>> {
    // The categories by id, or SQLite looks for the channel in every one.
    let mut statement = conn.prepare_cached(&format!(
        "{ROWS} WHERE cc.channel_id = ?1
             AND cat.id IN (SELECT category_id FROM category_channels WHERE channel_id = ?1)"
    ))?;
    let mut rows = statement.query([channel_id, user_id])?;
    let mut found = HashMap::new();
    while let Some(row) = rows.next()? {
        if let Some(channel) = sidebar_channel(row, user_id, mode)? {
            found.insert(row.get(0)?, channel);
        }
    }
    Ok(found)
}

/// The channel in a row of [`ROWS`], and whether the sidebar leaves it out
/// because the user closed it; `None` when the user has no such channel.
fn sidebar_channel(
    row: &Row<'_>,
    user_id: &str,
    mode: UnreadMode,
) -> rusqlite::Result<Option<(SidebarChannel, bool)>> {
    let Some(channel_id) = row.get::<_, Option<String>>(6)? else {
        return Ok(None);
    };
    // Not a member (left, or not loaded yet): not in the sidebar.
    let Some(msg_count) = row.get::<_, Option<i64>>(13)? else {
        return Ok(None);
    };
    let kind: String = row.get(7)?;
    let name: String = row.get(8)?;
    let data: String = row.get(24)?;
    let meta: ChannelMeta = serde_json::from_str(&data).unwrap_or_default();
    let channel = Channel {
        total_msg_count: row.get(11)?,
        total_msg_count_root: row.get(12)?,
        ..Channel::default()
    };
    let notify_props: String = row.get(18)?;
    let member = ChannelMember {
        msg_count,
        mention_count: row.get(14)?,
        msg_count_root: row.get(15)?,
        mention_count_root: row.get(16)?,
        urgent_mention_count: row.get(17)?,
        notify_props: serde_json::from_str(&notify_props).unwrap_or_default(),
        ..ChannelMember::default()
    };
    let unreads = unreads(&channel, &member, mode);
    let category_muted: bool = row.get(5)?;
    let muted = category_muted || member.is_muted();
    // Closed by the user, until they open it again. As in Mattermost, it
    // shows while it is unread all the same.
    let shows_unread = unreads.mentions > 0 || (!muted && unreads.messages > 0);
    let hidden = row.get::<_, Option<String>>(28)?.as_deref() == Some("false") && !shows_unread;
    let dm_user_id = (kind == "D").then(|| dm_partner(&name, user_id)).flatten();
    let username = row.get::<_, Option<String>>(19)?;
    let dm_user = match (&dm_user_id, &username) {
        (Some(id), Some(username)) => Some(User {
            id: id.clone(),
            username: username.clone(),
            first_name: row.get(20)?,
            last_name: row.get(21)?,
            nickname: row.get(22)?,
            // The quick switcher tags a bot's direct message.
            is_bot: row.get(26)?,
            // A deactivated person's conversation hides once read.
            delete_at: row.get(27)?,
            ..User::default()
        }),
        _ => None,
    };
    let display_name = match username {
        Some(username) => username,
        None => row.get(9)?,
    };
    let last_post_at: i64 = row.get(10)?;
    let newest = match mode {
        UnreadMode::CollapsedThreads => row.get(23)?,
        UnreadMode::AllPosts => last_post_at,
    };
    let created = meta.create_at.unwrap_or(0);
    let channel = SidebarChannel {
        id: channel_id,
        muted,
        unreads,
        kind,
        name,
        display_name,
        dm_user_id,
        dm_user,
        last_post_at,
        active_at: newest.max(created),
        last_viewed_at: row.get(25)?,
        shared: meta.shared.unwrap_or(false),
        purpose: meta.purpose.unwrap_or_default(),
    };
    Ok(Some((channel, hidden)))
}

/// Every team the user is on, in rail order, with unread state from its
/// channels (direct messages belong to no team and are not counted).
pub fn teams_with_unreads(
    conn: &Connection,
    user_id: &str,
    mode: UnreadMode,
) -> Result<Vec<TeamWithUnreads>> {
    let counts = team_counts(conn, user_id, mode, None)?;
    teams_with_counts(conn, user_id, mode, counts.values())
}

/// What a channel adds to its team in the rail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TeamCount {
    team_id: String,
    /// It has unread messages and its membership does not mute it.
    unread: bool,
    mentions: i64,
}

/// What each of the user's team channels, or only `channel_id`, adds to its
/// team in the rail.
pub(crate) fn team_counts(
    conn: &Connection,
    user_id: &str,
    mode: UnreadMode,
    channel_id: Option<&str>,
) -> Result<HashMap<String, TeamCount>> {
    let only = channel_id.map_or("", |_| "AND ch.id = ?2");
    let mut channels = conn.prepare_cached(&format!(
        "SELECT ch.team_id, ch.total_msg_count, ch.total_msg_count_root,
                m.msg_count, m.mention_count, m.msg_count_root, m.mention_count_root,
                m.notify_props, ch.id
         FROM channels ch JOIN channel_members m ON m.channel_id = ch.id AND m.user_id = ?1
         WHERE ch.delete_at = 0 AND ch.team_id != '' {only}"
    ))?;
    let mut rows = channels.query(params_from_iter([user_id].into_iter().chain(channel_id)))?;
    let mut counts = HashMap::new();
    while let Some(row) = rows.next()? {
        let channel = Channel {
            total_msg_count: row.get(1)?,
            total_msg_count_root: row.get(2)?,
            ..Channel::default()
        };
        let notify_props: String = row.get(7)?;
        let member = ChannelMember {
            msg_count: row.get(3)?,
            mention_count: row.get(4)?,
            msg_count_root: row.get(5)?,
            mention_count_root: row.get(6)?,
            notify_props: serde_json::from_str(&notify_props).unwrap_or_default(),
            ..ChannelMember::default()
        };
        let unreads = unreads(&channel, &member, mode);
        let count = TeamCount {
            team_id: row.get(0)?,
            unread: unreads.messages > 0 && !member.is_muted(),
            mentions: unreads.mentions,
        };
        counts.insert(row.get(8)?, count);
    }
    Ok(counts)
}

/// Every team in rail order, with `counts` and its followed threads added up.
pub(crate) fn teams_with_counts<'a>(
    conn: &Connection,
    user_id: &str,
    mode: UnreadMode,
    counts: impl Iterator<Item = &'a TeamCount>,
) -> Result<Vec<TeamWithUnreads>> {
    let mut teams = conn.prepare_cached(
        "SELECT id, name, display_name, data FROM teams WHERE delete_at = 0
         ORDER BY sort_order IS NULL, sort_order, display_name COLLATE NOCASE, id",
    )?;
    let mut result: Vec<TeamWithUnreads> = teams
        .query_map([], |row| {
            let data: String = row.get(3)?;
            let (icon, group_constrained) = serde_json::from_str::<Team>(&data)
                .map(|team| (team.last_team_icon_update, team.group_constrained))
                .unwrap_or_default();
            Ok(TeamWithUnreads {
                id: row.get(0)?,
                name: row.get(1)?,
                display_name: row.get(2)?,
                has_unreads: false,
                mentions: 0,
                wide_mentions: 0,
                icon,
                group_constrained,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;

    for count in counts {
        if let Some(team) = result.iter_mut().find(|team| team.id == count.team_id) {
            team.mentions += count.mentions;
            team.has_unreads |= count.unread;
        }
    }
    // With Collapsed Reply Threads, replies count in followed threads, not
    // in channels: the webapp's team badge adds their mentions, and an
    // unread thread makes the team unread. Threads in direct messages
    // belong to no team, as on the server.
    if mode == UnreadMode::CollapsedThreads {
        for following in crate::posts::followed_kinds(conn)? {
            // CROSS JOIN keeps SQLite to this order: from the few unread
            // threads, not from every channel.
            let mut threads = conn.prepare_cached(&format!(
                "SELECT th.team_id, SUM(th.unread_mentions), MAX(th.unread_replies > 0)
                 FROM threads th
                 CROSS JOIN channels ch ON ch.id = th.channel_id AND ch.team_id = th.team_id
                 CROSS JOIN channel_members m ON m.channel_id = ch.id AND m.user_id = ?1
                 WHERE th.is_following = {following} AND th.delete_at = 0 AND ch.delete_at = 0
                   AND (th.unread_replies > 0 OR th.unread_mentions > 0)
                 GROUP BY th.team_id",
            ))?;
            let mut rows = threads.query([user_id])?;
            while let Some(row) = rows.next()? {
                let team_id: String = row.get(0)?;
                if let Some(team) = result.iter_mut().find(|team| team.id == team_id) {
                    team.mentions += row.get::<_, i64>(1)?;
                    team.has_unreads |= row.get::<_, bool>(2)?;
                }
            }
        }
    }
    Ok(result)
}

/// The unread channels of every team that the cache has no posts of, as the
/// user will likely open them: mentions and conversations first, then the one
/// with the newest post. Muted ones are left out.
pub fn unread_without_posts(
    conn: &Connection,
    user_id: &str,
    mode: UnreadMode,
) -> Result<Vec<String>> {
    let (mentions, unread) = match mode {
        UnreadMode::CollapsedThreads => (
            "m.mention_count_root",
            "ch.total_msg_count_root > m.msg_count_root",
        ),
        UnreadMode::AllPosts => ("m.mention_count", "ch.total_msg_count > m.msg_count"),
    };
    let mut statement = conn.prepare_cached(&format!(
        "SELECT ch.id
         FROM channels ch JOIN channel_members m ON m.channel_id = ch.id AND m.user_id = ?1
         WHERE ch.delete_at = 0 AND ({mentions} > 0 OR {unread})
           AND json_extract(m.notify_props, '$.mark_unread') IS NOT 'mention'
           AND NOT EXISTS (SELECT 1 FROM category_channels cc
                           JOIN categories cat ON cat.id = cc.category_id
                           WHERE cc.channel_id = ch.id AND cat.muted = 1)
           AND NOT EXISTS (SELECT 1 FROM posts WHERE posts.channel_id = ch.id)
         ORDER BY {mentions} > 0 DESC, ch.kind IN ('D', 'G') DESC, ch.last_post_at DESC"
    ))?;
    let channels = statement
        .query_map([user_id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(channels)
}

/// A muted channel with unread mentions, for telling the user's own
/// mentions from channel-wide ones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MutedMentions {
    /// Channel id.
    pub channel_id: String,
    /// Its team; empty for a direct or group message.
    pub team_id: String,
    /// Unread mentions, in the requested mode.
    pub mentions: i64,
    /// When the user last read it: the unread posts are newer.
    pub last_viewed_at: i64,
    /// The user's notification preferences in it.
    pub notify_props: HashMap<String, String>,
}

/// The channels the user muted, by their membership or their category,
/// that have unread mentions; only `channel_id`, when given.
pub(crate) fn muted_mentions(
    conn: &Connection,
    user_id: &str,
    mode: UnreadMode,
    channel_id: Option<&str>,
) -> Result<Vec<MutedMentions>> {
    let only = channel_id.map_or("", |_| "AND ch.id = ?2");
    let mentions = match mode {
        UnreadMode::CollapsedThreads => "m.mention_count_root",
        UnreadMode::AllPosts => "m.mention_count",
    };
    let mut statement = conn.prepare_cached(&format!(
        "SELECT ch.id, ch.team_id, {mentions}, m.last_viewed_at, m.notify_props
         FROM channels ch JOIN channel_members m ON m.channel_id = ch.id AND m.user_id = ?1
         WHERE ch.delete_at = 0 AND {mentions} > 0
           AND (json_extract(m.notify_props, '$.mark_unread') = 'mention'
                OR EXISTS (SELECT 1 FROM category_channels cc
                           JOIN categories cat ON cat.id = cc.category_id
                           WHERE cc.channel_id = ch.id AND cat.muted = 1)) {only}"
    ))?;
    let muted = statement
        .query_map(
            params_from_iter([user_id].into_iter().chain(channel_id)),
            |row| {
                let notify_props: String = row.get(4)?;
                Ok(MutedMentions {
                    channel_id: row.get(0)?,
                    team_id: row.get(1)?,
                    mentions: row.get(2)?,
                    last_viewed_at: row.get(3)?,
                    notify_props: serde_json::from_str(&notify_props).unwrap_or_default(),
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(muted)
}

/// A cached channel: what the server last sent, with the counts and dates
/// events have moved since.
pub fn channel(conn: &Connection, channel_id: &str) -> Result<Option<Channel>> {
    Ok(channels_where(conn, "id = ?1", [channel_id])?.pop())
}

fn channels_where(
    conn: &Connection,
    condition: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<Channel>> {
    let channels = conn
        .prepare_cached(&format!(
            "SELECT data, team_id, last_post_at, last_root_post_at, total_msg_count,
                    total_msg_count_root, delete_at, id
             FROM channels WHERE {condition}"
        ))?
        .query_map(params, |row| {
            let data: String = row.get(0)?;
            let mut channel: Channel = serde_json::from_str(&data).unwrap_or_default();
            channel.id = row.get(7)?;
            channel.team_id = row.get(1)?;
            channel.last_post_at = row.get(2)?;
            channel.last_root_post_at = row.get(3)?;
            channel.total_msg_count = row.get(4)?;
            channel.total_msg_count_root = row.get(5)?;
            channel.delete_at = row.get(6)?;
            Ok(channel)
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(channels)
}

/// Every cached channel's id.
pub fn channel_ids(conn: &Connection) -> Result<std::collections::HashSet<String>> {
    let ids = conn
        .prepare_cached("SELECT id FROM channels")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// A team's cached public channels, archived ones included, for browsing
/// without the server.
pub fn public_channels(conn: &Connection, team_id: &str) -> Result<Vec<Channel>> {
    channels_where(conn, "team_id = ?1 AND kind = 'O'", [team_id])
}

/// Every cached user, for finding people without the server.
pub fn all_users(conn: &Connection) -> Result<Vec<User>> {
    let data: Vec<String> = conn
        .prepare_cached("SELECT data FROM users")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(data
        .iter()
        .filter_map(|data| serde_json::from_str(data).ok())
        .collect())
}

/// A cached team's display name, for a notification's title.
pub fn team_display_name(conn: &Connection, team_id: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT display_name FROM teams WHERE id = ?1")?
        .query_row([team_id], |row| row.get(0))
        .optional()?)
}

/// A cached channel by its team and URL name, as channel links name it.
pub fn channel_by_name(conn: &Connection, team_id: &str, name: &str) -> Result<Option<Channel>> {
    let found = channels_where(conn, "team_id = ?1 AND name = ?2", [team_id, name])?;
    Ok(found.into_iter().next())
}

/// The ids of the cached channels with this handle, in one team or, for
/// `None`, in any.
pub fn channels_named(conn: &Connection, team_id: Option<&str>, name: &str) -> Result<Vec<String>> {
    let mut statement = conn.prepare_cached(
        "SELECT id FROM channels WHERE name = ?2 AND (?1 IS NULL OR team_id = ?1)",
    )?;
    let ids = statement.query_map((team_id, name), |row| row.get(0))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

/// A cached channel's team id (empty for direct and group messages).
pub fn channel_team_id(conn: &Connection, channel_id: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT team_id FROM channels WHERE id = ?1")?
        .query_row([channel_id], |row| row.get(0))
        .optional()?)
}

/// Whether a direct or group message in the sidebar is with this person, as
/// the cache knows them.
pub fn in_sidebar(conn: &Connection, user_id: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM channels
             WHERE (kind = 'D' AND instr(name, ?1) > 0)
                OR (kind = 'G' AND instr(display_name,
                        (SELECT username FROM users WHERE id = ?1)) > 0))",
        )?
        .query_row([user_id], |row| row.get(0))?)
}

/// A cached custom emoji's `update_at` timestamp.
pub fn emoji_update_at(conn: &Connection, emoji_id: &str) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT update_at FROM emoji WHERE id = ?1")?
        .query_row([emoji_id], |row| row.get(0))
        .optional()?)
}

/// A cached user's `last_picture_update` timestamp.
pub fn user_picture_update(conn: &Connection, user_id: &str) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT last_picture_update FROM users WHERE id = ?1")?
        .query_row([user_id], |row| row.get(0))
        .optional()?)
}

/// A cached user by username, ignoring case as Mattermost does.
pub fn user_by_username(conn: &Connection, username: &str) -> Result<Option<User>> {
    let data: Option<String> = conn
        .prepare_cached("SELECT data FROM users WHERE username = ?1 COLLATE NOCASE")?
        .query_row([username], |row| row.get(0))
        .optional()?;
    Ok(data.and_then(|data| serde_json::from_str(&data).ok()))
}

/// A user's cached membership of a channel.
pub fn channel_member(
    conn: &Connection,
    channel_id: &str,
    user_id: &str,
) -> Result<Option<ChannelMember>> {
    let member = conn
        .prepare_cached(
            "SELECT roles, last_viewed_at, msg_count, mention_count, msg_count_root,
                    mention_count_root, urgent_mention_count, notify_props, last_update_at
             FROM channel_members WHERE channel_id = ?1 AND user_id = ?2",
        )?
        .query_row([channel_id, user_id], |row| {
            let notify_props: String = row.get(7)?;
            Ok(ChannelMember {
                channel_id: channel_id.to_owned(),
                user_id: user_id.to_owned(),
                roles: row.get(0)?,
                last_viewed_at: row.get(1)?,
                msg_count: row.get(2)?,
                mention_count: row.get(3)?,
                msg_count_root: row.get(4)?,
                mention_count_root: row.get(5)?,
                urgent_mention_count: row.get(6)?,
                notify_props: serde_json::from_str(&notify_props).unwrap_or_default(),
                last_update_at: row.get(8)?,
                // Stored as `channel_admin` in `roles`.
                scheme_admin: false,
            })
        })
        .optional()?;
    Ok(member)
}

/// A new post, as the counts see it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NewPost {
    /// When it was created.
    pub create_at: i64,
    /// A root post rather than a reply.
    pub is_root: bool,
    /// The user wrote it, so it is read.
    pub by_me: bool,
    /// Sent from here, so the server has the channel read up to it. A post
    /// under the user's name can also be a webhook's, which reads nothing.
    pub sent_here: bool,
    /// It mentions the user (always true in a direct message).
    pub mentions_me: bool,
    /// It is an urgent-priority mention.
    pub urgent: bool,
    /// The server leaves it out of the channel's message counts: someone
    /// joined or left. Its time and its mention still count.
    pub uncounted: bool,
}

/// Counts a new post in its channel, as the server does: the channel's
/// totals and last post time, and the user's read count when they wrote it
/// or mention count when it mentions them. `false` when the channel is not
/// cached.
pub fn count_post(
    conn: &Connection,
    channel_id: &str,
    user_id: &str,
    post: &NewPost,
) -> Result<bool> {
    let root = i64::from(post.is_root);
    let counts = i64::from(!post.uncounted);
    let changed = conn
        .prepare_cached(
            "UPDATE channels SET
                 total_msg_count = total_msg_count + ?4,
                 total_msg_count_root = total_msg_count_root + ?2 * ?4,
                 last_post_at = MAX(last_post_at, ?3),
                 last_root_post_at = CASE WHEN ?2 = 1 THEN MAX(last_root_post_at, ?3)
                                          ELSE last_root_post_at END
             WHERE id = ?1",
        )?
        .execute(params![channel_id, root, post.create_at, counts])?;
    if changed == 0 {
        return Ok(false);
    }
    if post.by_me {
        conn.prepare_cached(
            // A membership viewed at the post's time or later, that came
            // before its event, has the post read already: it has read more
            // than the channel's count so far.
            "UPDATE channel_members SET
                 msg_count = CASE WHEN last_viewed_at < ?4 THEN msg_count + ?5
                     ELSE MAX(msg_count, MIN(msg_count + ?5,
                         (SELECT total_msg_count FROM channels WHERE id = ?1))) END,
                 msg_count_root = CASE WHEN last_viewed_at < ?4 THEN msg_count_root + ?3 * ?5
                     ELSE MAX(msg_count_root, MIN(msg_count_root + ?3 * ?5,
                         (SELECT total_msg_count_root FROM channels WHERE id = ?1))) END,
                 last_viewed_at = MAX(last_viewed_at, ?4),
                 last_update_at = MAX(last_update_at, ?6)
             WHERE channel_id = ?1 AND user_id = ?2",
        )?
        .execute(params![
            channel_id,
            user_id,
            root,
            post.create_at,
            counts,
            // A membership from before the send must not undo it.
            if post.sent_here { post.create_at } else { 0 }
        ])?;
    } else if post.mentions_me {
        conn.prepare_cached(
            // The server's change of the membership for this mention is
            // no older than the post, and a membership from before it must
            // not take the mention back (see `upsert_channel_members`).
            "UPDATE channel_members SET mention_count = mention_count + 1,
                 mention_count_root = mention_count_root + ?3,
                 urgent_mention_count = urgent_mention_count + ?4,
                 last_update_at = MAX(last_update_at, ?5)
             WHERE channel_id = ?1 AND user_id = ?2",
        )?
        .execute(params![
            channel_id,
            user_id,
            root,
            i64::from(post.urgent),
            post.create_at
        ])?;
    }
    Ok(true)
}

/// The user read the channel up to `viewed_at` (`channel_viewed`,
/// `multiple_channels_viewed`): everything in it counts as seen. `server_at`
/// is the server's time of the read, when it said; only a server time moves
/// `last_update_at`, which orders the server's memberships, so a fast local
/// clock cannot put a read after a later change made elsewhere.
pub fn mark_viewed(
    conn: &Connection,
    channel_id: &str,
    user_id: &str,
    viewed_at: i64,
    server_at: Option<i64>,
) -> Result<()> {
    conn.prepare_cached(
        "UPDATE channel_members SET
             msg_count = (SELECT total_msg_count FROM channels WHERE id = ?1),
             msg_count_root = (SELECT total_msg_count_root FROM channels WHERE id = ?1),
             mention_count = 0, mention_count_root = 0, urgent_mention_count = 0,
             last_viewed_at = MAX(last_viewed_at, ?3),
             last_update_at = MAX(last_update_at, ?4)
         WHERE channel_id = ?1 AND user_id = ?2
           AND EXISTS (SELECT 1 FROM channels WHERE id = ?1)",
    )?
    .execute(params![
        channel_id,
        user_id,
        viewed_at,
        server_at.unwrap_or(0)
    ])?;
    Ok(())
}

/// Sets the user's read state in a channel to the server's membership,
/// whatever the store has: the caller knows the answer is from after every
/// change the store has seen. [`upsert_channel_members`] would weigh it by
/// its times, which a view moves backwards.
pub fn set_read_state_from(conn: &Connection, member: &ChannelMember) -> Result<()> {
    conn.prepare_cached(
        "UPDATE channel_members SET last_viewed_at = ?3, msg_count = ?4, mention_count = ?5,
             msg_count_root = ?6, mention_count_root = ?7, urgent_mention_count = ?8,
             last_update_at = ?9
         WHERE channel_id = ?1 AND user_id = ?2",
    )?
    .execute(params![
        member.channel_id,
        member.user_id,
        member.last_viewed_at,
        member.msg_count,
        member.mention_count,
        member.msg_count_root,
        member.mention_count_root,
        member.urgent_mention_count,
        member.last_update_at
    ])?;
    Ok(())
}

/// Sets the user's read position in a channel to what the server says, after
/// marking a post unread. That takes back a read kept for the server.
pub fn set_read_state(
    conn: &Connection,
    channel_id: &str,
    user_id: &str,
    state: &ChannelUnreadAt,
) -> Result<()> {
    conn.prepare_cached(
        "UPDATE channel_members SET last_viewed_at = ?3, msg_count = ?4, msg_count_root = ?5,
             mention_count = ?6, mention_count_root = ?7, urgent_mention_count = ?8
         WHERE channel_id = ?1 AND user_id = ?2",
    )?
    .execute(params![
        channel_id,
        user_id,
        state.last_viewed_at,
        state.msg_count,
        state.msg_count_root,
        state.mention_count,
        state.mention_count_root,
        state.urgent_mention_count
    ])?;
    crate::unsent::forget(conn, crate::unsent::Read::Channel, channel_id)
}

/// Archives a channel (`channel_deleted`), or restores it with 0. Archived
/// channels leave the sidebar but keep their posts.
pub fn set_channel_deleted(conn: &Connection, channel_id: &str, delete_at: i64) -> Result<()> {
    conn.prepare_cached("UPDATE channels SET delete_at = ?2 WHERE id = ?1")?
        .execute(params![channel_id, delete_at])?;
    Ok(())
}

/// A category's place in its team's order, if cached.
pub fn category_sort_order(conn: &Connection, category_id: &str) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT sort_order FROM categories WHERE id = ?1")?
        .query_row([category_id], |row| row.get(0))
        .optional()?)
}

/// A team's category ids in sidebar order.
pub fn category_order(conn: &Connection, team_id: &str) -> Result<Vec<String>> {
    let mut statement =
        conn.prepare_cached("SELECT id FROM categories WHERE team_id = ?1 ORDER BY sort_order")?;
    let ids = statement
        .query_map([team_id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// Reorders a team's categories (`sidebar_category_order_updated`).
/// Categories not listed keep their relative order after the listed ones.
pub fn set_category_order(conn: &Connection, team_id: &str, order: &[String]) -> Result<()> {
    let listed = i64::try_from(order.len()).unwrap_or(i64::MAX);
    conn.prepare_cached("UPDATE categories SET sort_order = ?2 + sort_order WHERE team_id = ?1")?
        .execute(params![team_id, listed])?;
    let mut statement = conn
        .prepare_cached("UPDATE categories SET sort_order = ?3 WHERE id = ?1 AND team_id = ?2")?;
    for (position, id) in order.iter().enumerate() {
        statement.execute(params![id, team_id, position as i64])?;
    }
    Ok(())
}
