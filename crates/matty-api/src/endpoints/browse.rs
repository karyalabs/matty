//! M1 features: search, saved and pinned posts, browsing and joining
//! channels, direct and group messages, reactions and autocomplete
//! (PLAN §6.3 "M1 feature endpoints").

use serde::Serialize;
use serde_json::{Value, json};

use super::paged;
use crate::{
    Client, Result,
    models::{
        Channel, ChannelMember, PostList, Reaction, SearchResults, Team, User, UserAutocomplete,
    },
};

/// Mattermost's channel name rules: 2 to 64 lowercase letters, digits,
/// dashes or underscores, derived from the display name.
pub fn channel_handle(name: &str) -> String {
    let mut handle = String::new();
    for c in name.trim().chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() || c == '_' {
            handle.push(c);
        } else if (c == ' ' || c == '-') && !handle.ends_with('-') && !handle.is_empty() {
            handle.push('-');
        }
    }
    while handle.contains("__") {
        handle = handle.replace("__", "_");
    }
    let mut handle = handle.trim_matches(['-', '_']).to_owned();
    handle.truncate(64);
    handle.trim_end_matches(['-', '_']).to_owned()
}

/// A channel to create, as `POST channels` takes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct NewChannel {
    /// The team it belongs to.
    pub team_id: String,
    /// The URL handle: lowercase letters, digits, `-` and `_`.
    pub name: String,
    /// The name people see.
    pub display_name: String,
    /// What the channel is for; may be empty.
    pub purpose: String,
    /// `O` public or `P` private.
    #[serde(rename = "type")]
    pub kind: String,
}

/// The fields of a channel to change, as `PUT channels/{id}/patch` takes
/// them; `None` leaves a field alone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ChannelPatch {
    /// The name people see.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// The handle in the channel's address, `…/channels/{name}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The header text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// What the channel is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// The banner across the channel (Enterprise Advanced).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub banner_info: Option<crate::models::ChannelBanner>,
}

/// The fields of the user's own profile to change, as `PUT users/{id}/patch`
/// takes them; `None` leaves a field alone.
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
pub struct ProfilePatch {
    /// Given name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_name: Option<String>,
    /// Family name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_name: Option<String>,
    /// Nickname.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nickname: Option<String>,
    /// Job title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
    /// Without `@`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// Email address; the server wants `password` with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// The user's current password, which the server checks before it
    /// changes the email address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// The whole `timezone` map: `useAutomaticTimezone`,
    /// `automaticTimezone` and `manualTimezone`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<Box<std::collections::HashMap<String, String>>>,
    /// The whole `props` map, which the server replaces as a unit: send it
    /// with every prop the user has, changed or not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub props: Option<Box<std::collections::HashMap<String, String>>>,
}

// By hand, so the password never reaches a log.
impl std::fmt::Debug for ProfilePatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProfilePatch")
            .field("first_name", &self.first_name)
            .field("last_name", &self.last_name)
            .field("nickname", &self.nickname)
            .field("position", &self.position)
            .field("username", &self.username)
            .field("email", &self.email)
            .field("password", &self.password.as_ref().map(|_| "…"))
            .field("timezone", &self.timezone)
            .field("props", &self.props)
            .finish()
    }
}

impl ProfilePatch {
    /// Whether the patch changes nothing.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A post search, as `POST teams/{id}/posts/search` takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SearchQuery {
    /// The search text, with Mattermost's modifiers (`from:`, `in:`,
    /// `before:`, quotes, `-exclude`, `*` suffixes).
    pub terms: String,
    /// Match any word instead of all of them.
    pub is_or_search: bool,
    /// The user's offset from UTC in seconds, for `on:`/`before:`/`after:`.
    pub time_zone_offset: i32,
    /// Page number, from 0.
    pub page: u32,
    /// Results per page.
    pub per_page: u32,
    /// Also search archived channels.
    pub include_deleted_channels: bool,
}

impl SearchQuery {
    /// The first page of 20 results for `terms`, matching all words.
    pub fn new(terms: impl Into<String>) -> Self {
        Self {
            terms: terms.into(),
            is_or_search: false,
            time_zone_offset: 0,
            page: 0,
            per_page: 20,
            include_deleted_channels: false,
        }
    }
}

endpoints! {
    /// `POST teams/{team_id}/posts/search`.
    search_posts(team_id: &str, query: &SearchQuery) -> SearchResults
        = post("teams/{team_id}/posts/search", query);

    /// `POST teams/{team_id}/files/search`: files whose name or content
    /// match, with the same modifiers as a post search (#207).
    search_files(team_id: &str, query: &SearchQuery) -> crate::models::FileInfoList
        = post("teams/{team_id}/files/search", query);

    /// `POST posts/search`: a search across every team the user is on,
    /// as the web app's All teams.
    search_posts_everywhere(query: &SearchQuery) -> SearchResults = post("posts/search", query);

    /// `POST files/search`: files in every team the user is on.
    search_files_everywhere(query: &SearchQuery) -> crate::models::FileInfoList
        = post("files/search", query);

    /// `GET users/{user_id}/posts/flagged`: saved posts, newest first,
    /// across all teams.
    saved_posts(user_id: &str, page: u32, per_page: u32) -> PostList
        = get_query("users/{user_id}/posts/flagged", &paged(page, per_page));

    /// `GET channels/{channel_id}/pinned`.
    pinned_posts(channel_id: &str) -> PostList = get("channels/{channel_id}/pinned");

    /// `POST posts/{post_id}/pin`.
    pin_post(post_id: &str) -> () = post_ok("posts/{post_id}/pin", &json!({}));

    /// `POST posts/{post_id}/move`: moves the post's thread, root and
    /// replies, to `channel_id` (Move Thread, licensed servers only).
    move_thread(post_id: &str, channel_id: &str) -> ()
        = post_ok("posts/{post_id}/move", &json!({ "channel_id": channel_id }));

    /// `GET content_flagging/flag/config`: the reasons to pick from, and
    /// whether a comment is required.
    flag_config() -> crate::models::FlagConfig = get("content_flagging/flag/config");

    /// `POST content_flagging/post/{post_id}/flag`: reports the post to
    /// the team's content reviewers (Quarantine for Review).
    flag_post(post_id: &str, reason: &str, comment: &str) -> ()
        = post_ok(
            "content_flagging/post/{post_id}/flag",
            &json!({ "reason": reason, "comment": comment })
        );

    /// `POST posts/{post_id}/unpin`.
    unpin_post(post_id: &str) -> () = post_ok("posts/{post_id}/unpin", &json!({}));

    /// `GET posts/{post_id}/reactions`. The server answers `null` for none.
    post_reactions(post_id: &str) -> Vec<Reaction> = get_list("posts/{post_id}/reactions");

    /// `GET teams/{team_id}/channels`: one page of the team's public
    /// channels, for browsing.
    public_channels(team_id: &str, page: u32, per_page: u32) -> Vec<Channel>
        = get_query("teams/{team_id}/channels", &paged(page, per_page));

    /// `POST channels/stats/member_count`: member counts by channel id.
    channel_member_counts(channel_ids: &[String]) -> std::collections::HashMap<String, i64>
        = post("channels/stats/member_count", channel_ids);

    /// `PUT users/{user_id}/patch`: changes the user's names, nickname,
    /// position or username, and returns the updated user.
    patch_profile(user_id: &str, patch: &ProfilePatch) -> crate::models::User
        = put("users/{user_id}/patch", patch);

    /// `PUT channels/{channel_id}/patch`: renames a channel or changes its
    /// header or purpose.
    patch_channel(channel_id: &str, patch: &ChannelPatch) -> Channel
        = put("channels/{channel_id}/patch", patch);

    /// `DELETE channels/{channel_id}`: archives the channel. Its posts stay
    /// on the server.
    archive_channel(channel_id: &str) -> () = delete_ok("channels/{channel_id}");

    /// `GET teams/{team_id}/channels/deleted`: the team's archived public
    /// channels, and the private ones the user is in.
    archived_channels(team_id: &str, page: u32, per_page: u32) -> Vec<Channel>
        = get_query("teams/{team_id}/channels/deleted", &paged(page, per_page));

    /// `POST channels/{channel_id}/restore`: unarchives the channel.
    restore_channel(channel_id: &str) -> Channel
        = post("channels/{channel_id}/restore", &json!({}));

    /// `GET channels/{channel_id}/common_teams`: the teams everyone in a
    /// group message is in, where it may become a channel.
    common_teams(channel_id: &str) -> Vec<Team> = get("channels/{channel_id}/common_teams");

    /// `POST channels/{channel_id}/convert_to_channel`: turns a group
    /// message into a private channel in `team_id`, named `name` (the URL
    /// handle) and `display_name`. Everyone in it stays, with its history.
    convert_group_to_channel(
        channel_id: &str,
        team_id: &str,
        name: &str,
        display_name: &str
    ) -> Channel
        = post(
            "channels/{channel_id}/convert_to_channel?team_id={team_id}",
            &json!({
                "channel_id": channel_id,
                "team_id": team_id,
                "name": name,
                "display_name": display_name,
            })
        );

    /// `PUT channels/{channel_id}/members/{user_id}/notify_props`: changes
    /// these of the user's notification properties for the channel.
    update_channel_notify_props(
        channel_id: &str,
        user_id: &str,
        props: &std::collections::HashMap<String, String>
    ) -> ()
        = put_ok("channels/{channel_id}/members/{user_id}/notify_props", props);

    /// `POST channels`: creates a public (`O`) or private (`P`) channel the
    /// user is then a member of.
    create_channel(channel: &NewChannel) -> Channel = post("channels", channel);

    /// `GET users?in_team=&active=true`: one page of a team's people, for
    /// starting a direct message.
    team_users(team_id: &str, page: u32, per_page: u32) -> Vec<User>
        = page_of("users", &[("in_team", team_id), ("active", "true")], page, per_page);

    /// `GET users?in_team=&team_roles=team_admin`: one page of a team's
    /// admins, for the Team Admin tag on profile cards.
    team_admin_users(team_id: &str, page: u32, per_page: u32) -> Vec<User>
        = page_of("users", &[("in_team", team_id), ("team_roles", "team_admin")], page, per_page);

    /// `GET users?active=true`: one page of everyone active on the server,
    /// for starting a direct message where any two people may talk.
    active_users(page: u32, per_page: u32) -> Vec<User>
        = page_of("users", &[("active", "true")], page, per_page);

    /// `POST teams/{team_id}/channels/search`: public channels whose name
    /// matches `term`.
    search_channels(team_id: &str, term: &str) -> Vec<Channel>
        = post("teams/{team_id}/channels/search", &json!({ "term": term }));

    /// `GET teams/{team_id}/channels/autocomplete`: channels for `~name`.
    autocomplete_channels(team_id: &str, name: &str) -> Vec<Channel>
        = get_query("teams/{team_id}/channels/autocomplete", &[("name", name.to_owned())]);

    /// `POST channels/{channel_id}/members`: joins a public channel, or adds
    /// someone to a channel.
    add_channel_member(channel_id: &str, user_id: &str) -> ChannelMember
        = post("channels/{channel_id}/members", &json!({ "user_id": user_id }));

    /// `DELETE channels/{channel_id}/members/{user_id}`: leaves a channel,
    /// or removes someone from it.
    remove_channel_member(channel_id: &str, user_id: &str) -> ()
        = delete_ok("channels/{channel_id}/members/{user_id}");

    /// `GET users?in_channel=`: one page of a channel's active members,
    /// its admins first (#208).
    channel_users(channel_id: &str, page: u32, per_page: u32) -> Vec<User>
        = page_of(
            "users",
            &[("in_channel", channel_id), ("active", "true"), ("sort", "admin")],
            page,
            per_page
        );

    /// `GET channels/{channel_id}/members`: one page of a channel's
    /// memberships, which carry each member's roles (#208).
    channel_members(channel_id: &str, page: u32, per_page: u32) -> Vec<ChannelMember>
        = get_query("channels/{channel_id}/members", &paged(page, per_page));

    /// `PUT channels/{channel_id}/members/{user_id}/schemeRoles`: makes a
    /// member a channel admin, or a plain member again (#208).
    set_channel_admin(channel_id: &str, user_id: &str, admin: bool) -> ()
        = put_ok(
            "channels/{channel_id}/members/{user_id}/schemeRoles",
            &json!({ "scheme_admin": admin, "scheme_user": true })
        );

    /// `POST channels/direct`: the direct message channel between two users,
    /// created if needed. Pass the same id twice for a self-DM.
    direct_channel(user_id: &str, other_id: &str) -> Channel
        = post("channels/direct", &[user_id, other_id]);

    /// `POST channels/group`: the group message channel of 3 to 8 users,
    /// including the caller, created if needed.
    group_channel(user_ids: &[String]) -> Channel = post("channels/group", user_ids);
}

impl Client {
    /// `GET content_flagging/team/{team_id}/status`: whether people may
    /// report messages in the team's channels for review.
    pub async fn content_flagging_on(&self, team_id: &str) -> Result<bool> {
        let status: Value = self
            .get(&format!("content_flagging/team/{team_id}/status"))
            .await?;
        Ok(status["enabled"].as_bool().unwrap_or(false))
    }

    /// `PUT channels/{channel_id}/privacy`: makes a public channel private
    /// (`private`) or a private one public.
    pub async fn set_channel_privacy(&self, channel_id: &str, private: bool) -> Result<Channel> {
        let privacy = if private { "P" } else { "O" };
        self.put(
            &format!("channels/{channel_id}/privacy"),
            &json!({ "privacy": privacy }),
        )
        .await
    }

    /// `GET users?not_in_team=`: one page of the active people not on a
    /// team, for Invite people (#962); for a group-synced team, only those
    /// in its groups (`group_constrained`).
    pub async fn users_not_in_team(
        &self,
        team_id: &str,
        group_constrained: bool,
        page: u32,
        per_page: u32,
    ) -> Result<Vec<User>> {
        let mut filters = vec![("not_in_team", team_id), ("active", "true")];
        if group_constrained {
            filters.push(("group_constrained", "true"));
        }
        self.page_of("users", &filters, page, per_page).await
    }

    /// `GET users?in_team=&not_in_channel=`: the team's people who are not
    /// in the channel; for a group-synced channel, only those in its
    /// groups (`group_constrained`).
    pub async fn users_not_in_channel(
        &self,
        team_id: &str,
        channel_id: &str,
        group_constrained: bool,
        page: u32,
        per_page: u32,
    ) -> Result<Vec<User>> {
        let mut filters = vec![
            ("in_team", team_id),
            ("not_in_channel", channel_id),
            ("active", "true"),
        ];
        if group_constrained {
            filters.push(("group_constrained", "true"));
        }
        self.page_of("users", &filters, page, per_page).await
    }

    /// `GET users/autocomplete`: users for `@name`, those in `channel_id`
    /// first when one is given.
    pub async fn autocomplete_users(
        &self,
        name: &str,
        team_id: Option<&str>,
        channel_id: Option<&str>,
    ) -> Result<UserAutocomplete> {
        let mut query = vec![("name", name.to_owned())];
        if let Some(team) = team_id {
            query.push(("in_team", team.to_owned()));
        }
        if let Some(channel) = channel_id {
            query.push(("in_channel", channel.to_owned()));
        }
        self.get_query("users/autocomplete", &query).await
    }
}
