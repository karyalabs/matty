//! What Matty loads at connect time (PLAN §6.3 "Initial load", "Users").

use futures_util::future::join_all;
use serde_json::json;

use super::paged;
use crate::{
    Client, Fetched, Result,
    client::decode,
    lenient::Page,
    models::{
        Channel, ChannelMember, ChannelStats, Emoji, Group, GroupMembers, Preference,
        SidebarCategories, SidebarCategory, Status, Team, TeamMember, User,
    },
};

/// Page size for the paged helpers; the server's maximum is 200.
pub const PAGE_SIZE: usize = 200;

endpoints! {
    /// `GET users/me/teams`.
    my_teams() -> Vec<Team> = get("users/me/teams");

    /// `GET users/me/teams/members`.
    my_team_members() -> Vec<TeamMember> = get("users/me/teams/members");

    /// `GET users/me/teams/{team_id}/channels`, including DMs and group messages.
    my_channels(team_id: &str) -> Vec<Channel> = get("users/me/teams/{team_id}/channels");

    /// `GET users/{user_id}/teams/{team_id}/channels/members`: unread state
    /// for every channel the user is in.
    my_channel_members(user_id: &str, team_id: &str) -> Vec<ChannelMember>
        = get("users/{user_id}/teams/{team_id}/channels/members");

    /// `GET users/me/channels`: the user's channels in every team, DMs and
    /// group messages once.
    my_channels_everywhere() -> Vec<Channel> = get("users/me/channels");

    /// `GET users/me/teams/{team_id}/channels/categories`.
    sidebar_categories(team_id: &str) -> SidebarCategories
        = get("users/me/teams/{team_id}/channels/categories");

    /// `POST users/me/teams/{team_id}/channels/categories`: a new custom
    /// category, with any `channel_ids` moved into it.
    create_category(team_id: &str, category: &SidebarCategory) -> SidebarCategory
        = post("users/me/teams/{team_id}/channels/categories", category);

    /// `PUT users/me/teams/{team_id}/channels/categories/order`: the team's
    /// categories in this order; returns the order the server kept.
    set_category_order(team_id: &str, order: &[String]) -> Vec<String>
        = put("users/me/teams/{team_id}/channels/categories/order", order);

    /// `PUT users/me/teams/{team_id}/channels/categories`: saves
    /// `categories` whole. A channel listed in one leaves the category it
    /// was in.
    update_categories(team_id: &str, categories: &[SidebarCategory]) -> Vec<SidebarCategory>
        = put("users/me/teams/{team_id}/channels/categories", categories);

    /// `DELETE users/me/teams/{team_id}/channels/categories/{category_id}`;
    /// its channels go back to their default categories.
    delete_category(team_id: &str, category_id: &str) -> ()
        = delete_ok("users/me/teams/{team_id}/channels/categories/{category_id}");

    /// `GET users/me/preferences`.
    preferences() -> Vec<Preference> = get("users/me/preferences");

    /// `PUT users/{user_id}/preferences`.
    save_preferences(user_id: &str, preferences: &[Preference]) -> ()
        = put_ok("users/{user_id}/preferences", preferences);

    /// `POST users/{user_id}/preferences/delete`.
    delete_preferences(user_id: &str, preferences: &[Preference]) -> ()
        = post_ok("users/{user_id}/preferences/delete", preferences);

    /// `GET emoji?page=&per_page=`: one page of custom emoji.
    emoji_page(page: usize) -> Vec<Emoji> = get_query("emoji", &paged(page, PAGE_SIZE));

    /// `GET users/{user_id}/groups`: the groups the user is in.
    user_groups(user_id: &str) -> Vec<Group> = get("users/{user_id}/groups");

    /// `GET groups/{group_id}/members`: the first page of a group's people.
    group_members(group_id: &str) -> GroupMembers
        = get_query("groups/{group_id}/members", &paged(0, PAGE_SIZE));

    /// `POST groups`: a custom group `@name` mentions, with its first
    /// people (#1068).
    create_group(name: &str, display_name: &str, user_ids: &[String]) -> Group
        = post(
            "groups",
            &json!({
                "group": {
                    "name": name,
                    "display_name": display_name,
                    "source": "custom",
                    "allow_reference": true,
                },
                "user_ids": user_ids,
            })
        );

    /// `PUT groups/{group_id}/patch`: renames a custom group or changes its
    /// `@name`.
    patch_group(group_id: &str, name: &str, display_name: &str) -> Group
        = put("groups/{group_id}/patch", &json!({ "name": name, "display_name": display_name }));

    /// `POST groups/{group_id}/members`: adds people to a custom group.
    add_group_members(group_id: &str, user_ids: &[String]) -> ()
        = post_ok("groups/{group_id}/members", &json!({ "user_ids": user_ids }));

    /// `DELETE groups/{group_id}`: archives a custom group, so `@name` no
    /// longer mentions it.
    archive_group(group_id: &str) -> () = delete_ok("groups/{group_id}");

    /// `POST groups/{group_id}/restore`: brings an archived custom group
    /// back, so `@name` mentions it again.
    restore_group(group_id: &str) -> () = post_ok("groups/{group_id}/restore", &json!({}));

    /// `DELETE emoji/{emoji_id}`: removes a custom emoji, the user's own or,
    /// for admins, anyone's.
    delete_emoji(emoji_id: &str) -> () = delete_ok("emoji/{emoji_id}");

    /// `POST users/ids`.
    users_by_ids(ids: &[String]) -> Vec<User> = post("users/ids", ids);

    /// `POST users/usernames`.
    users_by_usernames(usernames: &[String]) -> Vec<User> = post("users/usernames", usernames);

    /// `POST users/group_channels`: the members of each group channel, by
    /// channel id.
    group_channel_members(channel_ids: &[String]) -> std::collections::HashMap<String, Vec<User>>
        = post("users/group_channels", channel_ids);

    /// `POST users/status/ids`.
    statuses(user_ids: &[String]) -> Vec<Status> = post("users/status/ids", user_ids);

    /// `PUT users/{user_id}/status/custom`: sets the user's custom status.
    set_custom_status(user_id: &str, status: &crate::models::CustomStatus) -> ()
        = put_ok("users/{user_id}/status/custom", status);

    /// `DELETE users/{user_id}/status/custom`: clears the custom status.
    clear_custom_status(user_id: &str) -> () = delete_ok("users/{user_id}/status/custom");

    /// `PUT users/{user_id}/patch` with the whole `notify_props` map: the
    /// server replaces the map, so it carries every key, changed or not.
    patch_notify_props(
        user_id: &str,
        notify_props: &std::collections::HashMap<String, String>
    ) -> User
        = put("users/{user_id}/patch", &json!({ "notify_props": notify_props }));

    /// `GET channels/{channel_id}`.
    channel(channel_id: &str) -> Channel = get("channels/{channel_id}");

    /// `GET channels/{channel_id}/members/me`: the user's own membership.
    my_channel_member(channel_id: &str) -> ChannelMember = get("channels/{channel_id}/members/me");

    /// `GET users/{user_id}/image`, conditional on the cached `etag`. Cache
    /// avatars by user id and `last_picture_update`.
    avatar(user_id: &str, etag: Option<&str>) -> Fetched = get_bytes("users/{user_id}/image", etag);
}

impl Client {
    /// `GET users/{user_id}/channel_members`: unread state for every channel
    /// the user is in, in every team, with DMs and group messages once.
    /// `channels` is how many there are at least.
    pub async fn my_channel_members_everywhere(
        &self,
        user_id: &str,
        channels: usize,
    ) -> Result<Vec<ChannelMember>> {
        let path = format!("users/{user_id}/channel_members");
        collect_pages(channels / PAGE_SIZE + 1, |page| {
            self.counted_page_of(&path, &[], page as u32, PAGE_SIZE as u32)
        })
        .await
    }

    /// Every group `@name` can mention, with member counts, paging until
    /// the server returns a short page. Licensed servers only.
    pub async fn mentionable_groups(&self) -> Result<Vec<Group>> {
        collect_pages(1, |page| {
            self.counted_page_of(
                "groups",
                &[
                    ("filter_allow_reference", "true"),
                    ("include_member_count", "true"),
                    // Archived custom groups come too, for User groups'
                    // Archived tab (#1279); mentions skip them.
                    ("include_archived", "true"),
                ],
                page as u32,
                PAGE_SIZE as u32,
            )
        })
        .await
    }

    /// `DELETE groups/{group_id}/members`: takes people out of a custom
    /// group.
    pub async fn remove_group_members(&self, group_id: &str, user_ids: &[String]) -> Result<()> {
        let people = json!({ "user_ids": user_ids });
        self.delete_with::<_, serde_json::Value>(&format!("groups/{group_id}/members"), &people)
            .await
            .map(drop)
    }

    /// `POST emoji`: adds a custom emoji called `name` from an image file
    /// (#209). The server wants the image before the description.
    pub async fn create_emoji(
        &self,
        creator_id: &str,
        name: &str,
        bytes: Vec<u8>,
        file_name: String,
    ) -> Result<Emoji> {
        let emoji = json!({ "creator_id": creator_id, "name": name });
        let form = reqwest::multipart::Form::new()
            .part(
                "image",
                reqwest::multipart::Part::bytes(bytes).file_name(file_name),
            )
            .text("emoji", emoji.to_string());
        let response = self.send_multipart("emoji", form).await?;
        decode(response).await
    }

    /// Every custom emoji, paging until the server returns a short page.
    pub async fn all_emoji(&self) -> Result<Vec<Emoji>> {
        collect_pages(1, |page| async move {
            self.get_query("emoji", &paged(page, PAGE_SIZE)).await
        })
        .await
    }

    /// `PUT users/{user_id}/status`. `dnd_end_time` is seconds since the
    /// epoch for Do Not Disturb with a duration.
    pub async fn set_status(
        &self,
        user_id: &str,
        status: &str,
        dnd_end_time: Option<i64>,
    ) -> Result<Status> {
        let mut body = json!({ "user_id": user_id, "status": status });
        if let Some(end) = dnd_end_time {
            body["dnd_end_time"] = end.into();
        }
        self.put(&format!("users/{user_id}/status"), &body).await
    }

    /// `GET teams/{team_id}/channels/name/{name}`: a channel by its URL
    /// name, as channel links carry it. Archived channels count.
    pub async fn channel_by_name(&self, team_id: &str, name: &str) -> Result<Channel> {
        let name: String = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .collect();
        self.get_query(
            &format!("teams/{team_id}/channels/name/{name}"),
            &[("include_deleted", "true".to_owned())],
        )
        .await
    }

    /// `GET channels/{channel_id}/stats`, and for a channel of more than
    /// five people `channels/{channel_id}/timezones`, which the "Notify
    /// everyone?" question counts as the web app does.
    pub async fn channel_stats(&self, channel_id: &str) -> Result<ChannelStats> {
        let mut stats: ChannelStats = self.get(&format!("channels/{channel_id}/stats")).await?;
        if stats.member_count > 5 {
            // Without the zones the question just leaves them out.
            if let Ok(zones) = self
                .get::<Vec<String>>(&format!("channels/{channel_id}/timezones"))
                .await
            {
                stats.timezone_count = zones.len();
            }
        }
        Ok(stats)
    }
}

/// The most pages [`collect_pages`] asks for at once.
const PAGES_AT_ONCE: usize = 8;

/// The most pages [`collect_pages`] asks for in all: 100,000 of anything. A
/// server that answers every page full, such as one that does not read
/// `page`, would otherwise be asked forever and fill the memory.
const MAX_PAGES: usize = 500;

/// Returns everything on `page(0)`, `page(1)`, ... up to the first page on
/// which the server sent fewer than [`PAGE_SIZE`], or [`MAX_PAGES`]. `likely`
/// is how many there probably are. Most lists are one page. A longer one is
/// asked for one, two, four and then eight pages at a time, since each page
/// takes a round trip and nothing says how many there are.
async fn collect_pages<T, F, Fut>(likely: usize, mut page: F) -> Result<Vec<T>>
where
    F: FnMut(usize) -> Fut,
    Fut: std::future::Future<Output = Result<Page<T>>>,
{
    let mut all = Vec::new();
    let (mut next, mut count) = (0, likely.clamp(1, PAGES_AT_ONCE));
    loop {
        let pages = join_all((next..next + count).map(&mut page)).await;
        for answer in pages {
            let answer = answer?;
            all.extend(answer.items);
            if answer.sent < PAGE_SIZE {
                return Ok(all);
            }
        }
        next += count;
        if next >= MAX_PAGES {
            crate::lenient::tell(crate::lenient::Oddity::EndlessPages { pages: next });
            return Ok(all);
        }
        count = match likely.saturating_sub(next) {
            0 => count * 2,
            left => left,
        }
        .min(PAGES_AT_ONCE)
        .min(MAX_PAGES - next);
    }
}
