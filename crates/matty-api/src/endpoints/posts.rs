//! Posts, threads and Collapsed Reply Threads (PLAN §6.3 "Posts", "Writes").

use std::collections::HashMap;

use reqwest::Method;
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    Client, Result,
    models::{
        ActionPress, ActionPressed, ChannelUnreadAt, DialogPress, Draft, Post, PostAcknowledgement,
        PostActionOption, PostList, Reaction, ScheduledPost, SubmitDialogRequest,
        SubmitDialogResponse, UserThread, UserThreads,
    },
};

/// Which page of `channels/{id}/posts` to fetch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PostsQuery {
    /// Posts older than this post id.
    pub before: Option<String>,
    /// Posts newer than this post id.
    pub after: Option<String>,
    /// Every post created, edited or deleted since this time (milliseconds
    /// since the epoch), including deleted ones; ignores paging.
    pub since: Option<i64>,
    /// Page number, from 0.
    pub page: u32,
    /// Posts per page; the server's maximum is 200.
    pub per_page: u32,
    /// Leave thread replies out (Collapsed Reply Threads).
    pub collapsed_threads: bool,
    /// Count each thread's replies. A query that keeps replies in otherwise
    /// says that every thread has none.
    pub reply_counts: bool,
}

impl PostsQuery {
    /// The newest `per_page` posts.
    pub fn latest(per_page: u32) -> Self {
        Self {
            per_page,
            ..Self::default()
        }
    }

    /// `per_page` posts older than `post_id`.
    pub fn before(post_id: impl Into<String>, per_page: u32) -> Self {
        Self {
            before: Some(post_id.into()),
            per_page,
            ..Self::default()
        }
    }

    /// `per_page` posts newer than `post_id`.
    pub fn after(post_id: impl Into<String>, per_page: u32) -> Self {
        Self {
            after: Some(post_id.into()),
            per_page,
            ..Self::default()
        }
    }

    /// Everything changed since `millis`, for catching up after a reconnect.
    pub fn since(millis: i64) -> Self {
        Self {
            since: Some(millis),
            ..Self::default()
        }
    }

    /// Sets [`PostsQuery::collapsed_threads`].
    pub fn collapsed_threads(mut self, collapsed: bool) -> Self {
        self.collapsed_threads = collapsed;
        self
    }

    /// Sets [`PostsQuery::reply_counts`].
    pub fn reply_counts(mut self) -> Self {
        self.reply_counts = true;
        self
    }

    fn params(&self) -> Vec<(&'static str, String)> {
        let mut params = Vec::new();
        if let Some(since) = self.since {
            params.push(("since", since.to_string()));
        } else {
            if let Some(before) = &self.before {
                params.push(("before", before.clone()));
            }
            if let Some(after) = &self.after {
                params.push(("after", after.clone()));
            }
            params.push(("page", self.page.to_string()));
            params.push(("per_page", self.per_page.max(1).to_string()));
        }
        if self.collapsed_threads {
            params.push(("collapsedThreads", "true".into()));
        }
        if self.reply_counts {
            params.push(("skipFetchThreads", "true".into()));
        }
        params
    }
}

/// Which way to page through a thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    /// Older replies.
    Up,
    /// Newer replies.
    #[default]
    Down,
}

/// Which part of `posts/{id}/thread` to fetch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadQuery {
    /// Start after this reply's create time.
    pub from_create_at: Option<i64>,
    /// Start after this reply (with `from_create_at`, to break ties).
    pub from_post: Option<String>,
    /// Which way from the start point.
    pub direction: Direction,
    /// Replies per page; 0 fetches the whole thread.
    pub per_page: u32,
}

impl ThreadQuery {
    /// The whole thread.
    pub fn all() -> Self {
        Self::default()
    }

    /// The newest `per_page` replies, with the root; page further back with
    /// [`ThreadQuery::from`] and [`Direction::Up`] while `has_next`.
    pub fn latest(per_page: u32) -> Self {
        Self {
            direction: Direction::Up,
            per_page,
            ..Self::default()
        }
    }

    /// `per_page` posts after `post` (created at `create_at`) in `direction`.
    pub fn from(
        post: impl Into<String>,
        create_at: i64,
        direction: Direction,
        per_page: u32,
    ) -> Self {
        Self {
            from_create_at: Some(create_at),
            from_post: Some(post.into()),
            direction,
            per_page,
        }
    }

    fn params(&self) -> Vec<(&'static str, String)> {
        let mut params = Vec::new();
        if self.per_page > 0 {
            params.push(("perPage", self.per_page.to_string()));
            params.push((
                "direction",
                match self.direction {
                    Direction::Up => "up",
                    Direction::Down => "down",
                }
                .into(),
            ));
            params.push(("fromCreateAt", self.from_create_at.unwrap_or(0).to_string()));
            if let Some(post) = &self.from_post {
                params.push(("fromPost", post.clone()));
            }
        }
        params
    }
}

/// Which of the user's threads to fetch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadsQuery {
    /// Threads changed since this time (milliseconds since the epoch).
    pub since: Option<i64>,
    /// Threads older than this thread id.
    pub before: Option<String>,
    /// Threads per page; 0 for the server's default (60).
    pub per_page: u32,
    /// Include threads whose root post was deleted.
    pub deleted: bool,
    /// Only threads with replies the user has not read.
    pub unread: bool,
}

impl ThreadsQuery {
    fn params(&self) -> Vec<(&'static str, String)> {
        [
            ("since", self.since.map(|since| since.to_string())),
            ("before", self.before.clone()),
            (
                "per_page",
                (self.per_page > 0).then(|| self.per_page.to_string()),
            ),
            ("deleted", self.deleted.then(|| "true".to_owned())),
            ("unread", self.unread.then(|| "true".to_owned())),
        ]
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?)))
        .collect()
    }
}

/// A post to create.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct NewPost {
    /// Channel.
    pub channel_id: String,
    /// Message text (Markdown).
    pub message: String,
    /// Thread root, for a reply.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub root_id: String,
    /// Uploaded file ids.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub file_ids: Vec<String>,
    /// Properties.
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub props: HashMap<String, Value>,
    /// The outbox's id for this post (PLAN §6.5), echoed in the response
    /// and the `posted` event. Mattermost clients use `{user_id}:{millis}`.
    pub pending_post_id: String,
    /// Message priority, sent as `metadata.priority` when set (#220).
    #[serde(
        rename = "metadata",
        skip_serializing_if = "Option::is_none",
        serialize_with = "priority_metadata"
    )]
    pub priority: Option<crate::models::PostPriority>,
    /// The post's type, such as `burn_on_read`; empty for a regular one.
    #[serde(rename = "type", skip_serializing_if = "String::is_empty")]
    pub kind: String,
}

/// Writes a priority as `{"priority": {...}}`, the post's `metadata`.
fn priority_metadata<S: serde::Serializer>(
    priority: &Option<crate::models::PostPriority>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap as _;
    let mut map = serializer.serialize_map(Some(1))?;
    map.serialize_entry("priority", priority)?;
    map.end()
}

impl NewPost {
    /// A root post.
    pub fn new(
        channel_id: impl Into<String>,
        message: impl Into<String>,
        pending_post_id: impl Into<String>,
    ) -> Self {
        Self {
            channel_id: channel_id.into(),
            message: message.into(),
            pending_post_id: pending_post_id.into(),
            ..Self::default()
        }
    }

    /// Makes this a reply in `root_id`'s thread.
    pub fn reply_to(mut self, root_id: impl Into<String>) -> Self {
        self.root_id = root_id.into();
        self
    }
}

/// Changes to a post; fields left `None` are unchanged.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PostPatch {
    /// New message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// New attached files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_ids: Option<Vec<String>>,
    /// New properties.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub props: Option<HashMap<String, Value>>,
}

endpoints! {
    /// `POST opengraph`: the server's Open Graph read of `url`, for a link
    /// preview while composing (#188). The server caches it.
    opengraph(url: &str) -> crate::models::OpenGraph = post("opengraph", &json!({ "url": url }));

    /// `GET channels/{channel_id}/posts`.
    channel_posts(channel_id: &str, query: &PostsQuery) -> PostList
        = get_query("channels/{channel_id}/posts", &query.params());

    /// `GET posts/{post_id}`.
    get_post(post_id: &str) -> Post = get("posts/{post_id}");

    /// `GET posts/{post_id}/thread`: the root and its replies, oldest first.
    post_thread(post_id: &str, query: &ThreadQuery) -> PostList
        = get_query("posts/{post_id}/thread", &query.params());

    /// `GET users/{user_id}/teams/{team_id}/threads`.
    user_threads(user_id: &str, team_id: &str, query: &ThreadsQuery) -> UserThreads
        = get_query("users/{user_id}/teams/{team_id}/threads", &query.params());

    /// `PUT users/{user_id}/teams/{team_id}/threads/{thread_id}/read/{millis}`:
    /// marks the thread read up to `millis`.
    mark_thread_read(user_id: &str, team_id: &str, thread_id: &str, millis: i64) -> UserThread
        = put("users/{user_id}/teams/{team_id}/threads/{thread_id}/read/{millis}", &json!({}));

    /// `PUT users/{user_id}/teams/{team_id}/threads/read`: marks every
    /// followed thread in the team read.
    mark_all_threads_read(user_id: &str, team_id: &str) -> ()
        = put_ok("users/{user_id}/teams/{team_id}/threads/read", &json!({}));

    /// `POST users/{user_id}/posts/{post_id}/reminder`: the system bot
    /// reminds the user of the post at `target_time`, in Unix seconds.
    set_post_reminder(user_id: &str, post_id: &str, target_time: i64) -> ()
        = post_ok(
            "users/{user_id}/posts/{post_id}/reminder",
            &json!({ "target_time": target_time })
        );

    /// `POST notifications/test`: the system bot sends the user a direct
    /// message that notifies on every device they are signed in on.
    send_test_notification() -> () = post_ok("notifications/test", &json!({}));

    /// `PUT users/{user_id}/teams/{team_id}/threads/{thread_id}/following`.
    follow_thread(user_id: &str, team_id: &str, thread_id: &str) -> ()
        = put_ok("users/{user_id}/teams/{team_id}/threads/{thread_id}/following", &json!({}));

    /// `DELETE users/{user_id}/teams/{team_id}/threads/{thread_id}/following`.
    unfollow_thread(user_id: &str, team_id: &str, thread_id: &str) -> ()
        = delete_ok("users/{user_id}/teams/{team_id}/threads/{thread_id}/following");

    /// `POST users/{user_id}/posts/{post_id}/ack`: acknowledges a post that
    /// asked for it (#220).
    acknowledge_post(user_id: &str, post_id: &str) -> PostAcknowledgement
        = post("users/{user_id}/posts/{post_id}/ack", &json!({}));

    /// `DELETE users/{user_id}/posts/{post_id}/ack`: takes an
    /// acknowledgement back, which the server allows for a few minutes.
    unacknowledge_post(user_id: &str, post_id: &str) -> ()
        = delete_ok("users/{user_id}/posts/{post_id}/ack");

    /// `POST posts/schedule`: sets a message to post at `scheduled_at`.
    schedule_post(post: &ScheduledPost) -> ScheduledPost = post("posts/schedule", post);

    /// `DELETE posts/schedule/{id}`.
    delete_scheduled_post(id: &str) -> () = delete_ok("posts/schedule/{id}");

    /// `POST posts`.
    create_post(post: &NewPost) -> Post = post("posts", post);

    /// `GET posts/{post_id}/edit_history`: the earlier versions of the
    /// viewer's own post, each with the message it had then.
    edit_history(post_id: &str) -> Vec<Post> = get("posts/{post_id}/edit_history");

    /// `PUT posts/{post_id}/patch`.
    patch_post(post_id: &str, patch: &PostPatch) -> Post = put("posts/{post_id}/patch", patch);

    /// `GET posts/{post_id}/reveal`: a burn-on-read post's words for the
    /// reader, with when it burns for them; starts their countdown.
    reveal_post(post_id: &str) -> Post = get("posts/{post_id}/reveal");

    /// `DELETE posts/{post_id}/burn`: burns a burn-on-read post now, for
    /// the reader, or for everyone when the author asks.
    burn_post(post_id: &str) -> () = delete_ok("posts/{post_id}/burn");

    /// `DELETE posts/{post_id}`.
    delete_post(post_id: &str) -> () = delete_ok("posts/{post_id}");

    /// `POST channels/members/me/view`: marks `channel_id` read, and
    /// `prev_channel_id` (the channel the user left, may be empty) too.
    view_channel(channel_id: &str, prev_channel_id: &str) -> ()
        = post_ok(
            "channels/members/me/view",
            &json!({
                "channel_id": channel_id,
                "prev_channel_id": prev_channel_id,
                "collapsed_threads_supported": true,
            })
        );

    /// `POST users/{user_id}/posts/{post_id}/set_unread`: marks the channel
    /// (or, with Collapsed Reply Threads, the thread) unread from `post_id`.
    set_post_unread(
        user_id: &str,
        post_id: &str,
        collapsed_threads_supported: bool
    ) -> ChannelUnreadAt
        = post(
            "users/{user_id}/posts/{post_id}/set_unread",
            &json!({ "collapsed_threads_supported": collapsed_threads_supported })
        );

    /// `POST reactions`: adds `emoji_name` from `user_id` to `post_id`.
    add_reaction(user_id: &str, post_id: &str, emoji_name: &str) -> Reaction
        = post(
            "reactions",
            &json!({ "user_id": user_id, "post_id": post_id, "emoji_name": emoji_name })
        );

    /// `DELETE users/{user_id}/posts/{post_id}/reactions/{emoji_name}`.
    remove_reaction(user_id: &str, post_id: &str, emoji_name: &str) -> ()
        = delete_ok("users/{user_id}/posts/{post_id}/reactions/{emoji_name}");

    /// `GET users/{user_id}/teams/{team_id}/drafts`. The server answers
    /// `null` for none.
    drafts(user_id: &str, team_id: &str) -> Vec<Draft>
        = get_list("users/{user_id}/teams/{team_id}/drafts");
}

impl Client {
    /// `GET users/{user_id}/channels/{channel_id}/posts/unread`: the posts
    /// around the user's first unread one, for opening a channel there.
    pub async fn posts_around_unread(
        &self,
        user_id: &str,
        channel_id: &str,
        limit_before: u32,
        limit_after: u32,
        collapsed_threads: bool,
    ) -> Result<PostList> {
        let mut query = vec![
            ("limit_before", limit_before.to_string()),
            ("limit_after", limit_after.to_string()),
        ];
        if collapsed_threads {
            query.push(("collapsedThreads", "true".into()));
        }
        self.get_query(
            &format!("users/{user_id}/channels/{channel_id}/posts/unread"),
            &query,
        )
        .await
    }

    /// `POST posts/{post_id}/actions/{action_id}`: presses an interactive
    /// message's button, or picks from its menu. The server passes the
    /// choice on to the integration.
    pub async fn do_post_action(
        &self,
        post_id: &str,
        action_id: &str,
        press: &ActionPress,
    ) -> Result<ActionPressed> {
        let mut body = serde_json::Map::new();
        if let Some(option) = &press.selected_option {
            body.insert("selected_option".into(), json!(option));
        }
        if !press.cookie.is_empty() {
            body.insert("cookie".into(), json!(press.cookie));
        }
        if let Some(query) = &press.query {
            body.insert("integration_format".into(), json!("mm_block"));
            if !query.is_empty() {
                body.insert("query".into(), json!(query));
            }
        }
        let answer: Option<ActionPressed> = self
            .post_maybe(
                &format!("posts/{post_id}/actions/{action_id}"),
                &Value::Object(body),
            )
            .await?;
        Ok(answer.unwrap_or_default())
    }

    /// `POST actions/dialogs/submit`: sends an interactive dialog's values,
    /// or with `cancelled` set, that the user closed it. The integration's
    /// complaints come back in the answer; a server that answers with no
    /// body took it.
    pub async fn submit_dialog(
        &self,
        submission: &SubmitDialogRequest,
    ) -> Result<SubmitDialogResponse> {
        let answer = self
            .post_maybe::<_, Option<_>>("actions/dialogs/submit", submission)
            .await?;
        Ok(answer.flatten().unwrap_or_default())
    }

    /// `POST actions/dialogs/execute` (Mattermost 11.10): presses a button in a
    /// dialog. Answers the `trigger_id` of the dialog the integration opens
    /// over it.
    pub async fn press_dialog_button(&self, press: &DialogPress) -> Result<String> {
        #[derive(serde::Deserialize)]
        struct Answer {
            #[serde(default)]
            trigger_id: String,
        }
        let answer: Option<Answer> = self.post_maybe("actions/dialogs/execute", press).await?;
        Ok(answer.map(|answer| answer.trigger_id).unwrap_or_default())
    }

    /// `POST actions/dialogs/lookup` (Mattermost 11): a dynamic select's
    /// options for what the user typed. `submission.url` is the field's
    /// `data_source_url`, and its submission carries the form's values with
    /// `query` and `selected_field`. The options come back as `{text, value}`.
    pub async fn lookup_dialog(
        &self,
        submission: &SubmitDialogRequest,
    ) -> Result<Vec<PostActionOption>> {
        #[derive(serde::Deserialize)]
        struct Items {
            #[serde(default)]
            items: Option<Vec<PostActionOption>>,
        }
        let answer: Option<Items> = self
            .post_maybe("actions/dialogs/lookup", submission)
            .await?;
        Ok(answer.and_then(|answer| answer.items).unwrap_or_default())
    }

    /// `PUT posts/schedule/{id}`: changes a scheduled message.
    pub async fn update_scheduled_post(&self, post: &ScheduledPost) -> Result<ScheduledPost> {
        self.put(&format!("posts/schedule/{}", post.id), post).await
    }

    /// `GET posts/scheduled/team/{team_id}?includeDirectChannels=true`: the
    /// user's scheduled messages in a team and, with them, in direct and
    /// group messages. The server answers a map of lists by team id, with
    /// `directChannels` for the conversations.
    pub async fn scheduled_posts(
        &self,
        team_id: &str,
        direct_channels: bool,
    ) -> Result<Vec<ScheduledPost>> {
        let lists: HashMap<String, Option<Vec<ScheduledPost>>> = self
            .get_query(
                &format!("posts/scheduled/team/{team_id}"),
                &[("includeDirectChannels", direct_channels.to_string())],
            )
            .await?;
        Ok(lists.into_values().flatten().flatten().collect())
    }

    /// `POST drafts`: creates or replaces the draft for its channel and root.
    /// Only when the server allows synced drafts.
    pub async fn save_draft(&self, draft: &Draft) -> Result<Draft> {
        let url = self.api_url("drafts")?;
        self.json_at(
            Method::POST,
            url,
            &[],
            Some(draft),
            &self.connection_header(),
        )
        .await
    }

    /// `DELETE users/{user_id}/channels/{channel_id}/drafts[/{root_id}]`.
    pub async fn delete_draft(&self, user_id: &str, channel_id: &str, root_id: &str) -> Result<()> {
        let mut path = format!("users/{user_id}/channels/{channel_id}/drafts");
        if !root_id.is_empty() {
            path.push('/');
            path.push_str(root_id);
        }
        self.send_with(Method::DELETE, &path, &[], None, &self.connection_header())
            .await
            .map(|_| ())
    }
}
