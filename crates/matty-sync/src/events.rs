//! Applying WebSocket events to the store (#36, PLAN §6.4). Each event is
//! written inside the batch's transaction and marks what the views must
//! redraw. Events that name something the cache does not hold ask for a
//! fetch instead of guessing.

use std::sync::Arc;

use matty_api::models::{Post, Preference, Status};
use matty_api::ws::WsEvent;
use matty_store::sidebar::{self, NewPost};
use matty_store::{StoreError, outbox, posts, unsent};
use rusqlite::Connection;

use crate::change::{Arrived, ChangeSet, Reacted};
use crate::engine::{Dirty, cached_team_ids};

/// What an event needs from the server before the cache is right again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fetch {
    /// A channel and the user's membership of it.
    Channel(String),
    /// Only the user's membership of a channel: their read position and
    /// mention count as the server has them now.
    Membership(String),
    /// A team the user joined, with its channels and sidebar.
    Team(String),
    /// The user's roles in their teams.
    TeamRoles,
    /// A team's sidebar categories.
    Categories(String),
    /// The server's config and license.
    Capabilities,
    /// The user groups `@name` mentions and those the user is in.
    Groups,
    /// A channel's counts, after someone else joined or left it; only an
    /// open channel's are asked for.
    Stats(String),
    /// A muted channel's unread posts, to tell the user's own mentions in
    /// it from channel-wide ones; with Collapsed Reply Threads, roots only.
    UnreadPosts {
        channel_id: String,
        collapsed_threads: bool,
    },
}

/// Asks once for a channel's new counts after someone else joined or left
/// it, so an open channel's header shows the new member count.
fn stats_change(channel_id: String, fetches: &mut Vec<Fetch>) {
    let fetch = Fetch::Stats(channel_id);
    if !fetches.contains(&fetch) {
        fetches.push(fetch);
    }
}

/// What the engine remembers, while it runs, to weigh the server's answers
/// about a channel's membership against the events around them.
///
/// The server makes a post, then counts it and its mentions for each member,
/// and only later sends the post's event. So the store, which counts from
/// events, can be told of a mention the membership it fetched already had
/// (two mentions for one message), and a view taken while posts are on
/// their way reads posts whose events arrive after the view's (messages
/// that stay unread here). In both cases only the membership itself says
/// what is so, and it is asked for.
///
/// Nothing in the answer orders it against events: its `last_update_at` is
/// set to now by a mention and back to the newest post's time by a view. So
/// an answer counts only when nothing changed the channel's read state here
/// between the question and the answer. Otherwise it is asked again.
#[derive(Default)]
pub(crate) struct ReadAsks {
    /// How many times each channel's read state has changed here: a mention
    /// counted, a view, a post marked unread.
    changes: std::collections::HashMap<String, u64>,
    /// That number when the channel's membership was asked for, and when
    /// that was, until the answer comes: one question at a time.
    asked: std::collections::HashMap<String, (u64, web_time::Instant)>,
    /// When the server last told of a view of each channel, and when
    /// someone else's post last arrived in it.
    viewed: std::collections::HashMap<String, web_time::Instant>,
    posted: std::collections::HashMap<String, web_time::Instant>,
    /// How each channel's message count crosses with its posts' events.
    pub(crate) totals: crate::totals::Totals,
}

impl ReadAsks {
    /// The channel's read state changed here.
    pub(crate) fn changed(&mut self, channel_id: &str) {
        *self.changes.entry(channel_id.to_owned()).or_default() += 1;
    }

    /// Whether to ask for the membership of `channel_id` now, which it
    /// then notes. Not while an earlier question is out, unless its answer
    /// is so late that it was likely lost: that answer is weighed when it
    /// comes, and asked again if anything changed.
    pub(crate) fn asks_membership(&mut self, channel_id: &str) -> bool {
        if self
            .asked
            .get(channel_id)
            .is_some_and(|(_, at)| at.elapsed() < ANSWER_LOST)
        {
            return false;
        }
        let changes = self.changes.get(channel_id).copied().unwrap_or(0);
        self.asked
            .insert(channel_id.to_owned(), (changes, web_time::Instant::now()));
        true
    }

    /// The membership's answer came. Whether nothing changed the channel's
    /// read state since it was asked for.
    pub(crate) fn membership_settles(&mut self, channel_id: &str) -> bool {
        let changes = self.changes.get(channel_id).copied().unwrap_or(0);
        self.asked
            .remove(channel_id)
            .is_some_and(|(asked, _)| asked == changes)
    }

    /// The question got no answer: the next reason to ask may.
    pub(crate) fn unanswered(&mut self, channel_id: &str) {
        self.asked.remove(channel_id);
    }

    /// The user viewed the channel here. The view the server tells of next
    /// is then most likely this one, from after the posts that are here.
    pub(crate) fn viewed_here(&mut self, channel_id: &str) {
        self.changed(channel_id);
        self.posted.remove(channel_id);
    }

    /// The server told of a view. Whether someone's post arrived just
    /// before, with no view from here since: the view may be from before
    /// the server counted that post's mention, which the view's event has
    /// just cleared.
    fn viewed(&mut self, channel_id: &str) -> bool {
        self.changed(channel_id);
        self.viewed
            .insert(channel_id.to_owned(), web_time::Instant::now());
        self.posted
            .get(channel_id)
            .is_some_and(|at| at.elapsed() < VIEW_OUTRUNS_POSTS)
    }

    /// Someone else's post arrived. Whether it is the first to follow a
    /// view closely: the view may have read it.
    fn posted(&mut self, channel_id: &str) -> bool {
        self.posted
            .insert(channel_id.to_owned(), web_time::Instant::now());
        self.viewed
            .remove(channel_id)
            .is_some_and(|at| at.elapsed() < VIEW_OUTRUNS_POSTS)
    }
}

/// How long a membership's answer may take before another question is
/// asked.
const ANSWER_LOST: std::time::Duration = std::time::Duration::from_secs(30);

/// How far apart a view's event and a post's event may be for the server to
/// have dealt with them in the other order. The server sends a post's event
/// well within a second of making it; a wider window would ask about most
/// messages of a conversation the user is reading.
const VIEW_OUTRUNS_POSTS: std::time::Duration = std::time::Duration::from_secs(2);

/// Adds a question for a channel's membership, unless one is out or queued.
fn ask_membership(asks: &mut ReadAsks, channel_id: &str, fetches: &mut Vec<Fetch>) {
    if asks.asks_membership(channel_id) {
        fetches.push(Fetch::Membership(channel_id.to_owned()));
    }
}

/// Forgets the kept reads of the threads `which` picks that the server has as
/// read further, up to `viewed_at`: told later, they would take that back.
fn read_elsewhere(
    conn: &Connection,
    viewed_at: i64,
    which: impl Fn(&str) -> Result<bool, StoreError>,
) -> Result<(), StoreError> {
    for (id, seen) in unsent::kept(conn, unsent::Read::Thread)? {
        if viewed_at > seen && which(&id)? {
            unsent::forget(conn, unsent::Read::Thread, &id)?;
        }
    }
    Ok(())
}

/// Applies one event. `me` is the signed-in user's id, once known.
pub(crate) fn apply(
    conn: &Connection,
    event: WsEvent,
    me: Option<&str>,
    dirty: &mut Dirty,
    fetches: &mut Vec<Fetch>,
    asks: &mut ReadAsks,
) -> Result<(), StoreError> {
    let me_is = |user_id: &str| me == Some(user_id);
    match event {
        WsEvent::Posted(posted) => {
            let post = posted.post;
            let stored = posts::exists(conn, &post.id)?;
            if stored {
                // A duplicate, or `post_edited` got here first. But not when
                // the channel has no post this new: then only a page of its
                // posts brought this one, which no count has yet, unless
                // it was read or deleted since.
                let only_loaded = sidebar::channel(conn, &post.channel_id)?
                    .is_some_and(|channel| channel.last_post_at < post.create_at);
                let deleted = posts::post(conn, &post.id)?.is_some_and(|post| post.delete_at > 0);
                let read = match me {
                    Some(me) => sidebar::channel_member(conn, &post.channel_id, me)?
                        .is_some_and(|member| member.last_viewed_at >= post.create_at),
                    None => false,
                };
                if !(only_loaded || asks.totals.missed(&post)) || deleted {
                    return Ok(());
                }
                if read {
                    // In the channel's count all the same. Left out, the count
                    // of what the user read is ahead of it once the server
                    // tells it, and the next post looks read.
                    count_read(conn, &post, me, asks)?;
                    return touch_channel(conn, &post.channel_id, dirty);
                }
            }
            let mentions_me = me.is_some_and(|me| posted.mentions.iter().any(|id| id == me));
            // Before `new_post`, which takes a send of our own off the outbox.
            let sent_here = outbox::get(conn, &post.pending_post_id)?.is_some();
            if stored {
                count_new(conn, &post, me, mentions_me, fetches, asks)?;
                touch_channel(conn, &post.channel_id, dirty)?;
            } else {
                new_post(conn, &post, me, mentions_me, dirty, fetches, asks)?;
            }
            // A webhook or the server may post under the user's name too.
            let from_webhook = matty_model::authors::from_webhook(&post);
            let written = !from_webhook && !post.kind.starts_with("system_");
            if me.is_some_and(|me| post.user_id == me) && written && !sent_here && !stored {
                dirty
                    .direct
                    .push(ChangeSet::SentElsewhere(Arc::new(post.clone())));
            }
            // The user's own posts do not notify, except those an incoming
            // webhook posts under their name, as in the web app.
            if me.is_some_and(|me| post.user_id == me) && !from_webhook {
                dirty.direct.push(ChangeSet::Wrote {
                    channel_id: post.channel_id.clone(),
                });
            }
            if let Some(me) = me.filter(|me| post.user_id != *me || from_webhook) {
                let channel_props = own_channel_props(conn, &post.channel_id, me)?;
                let team_display_name = if posted.team_id.is_empty() {
                    String::new()
                } else {
                    sidebar::team_display_name(conn, &posted.team_id)?.unwrap_or_default()
                };
                dirty.direct.push(ChangeSet::Arrived(Arc::new(Arrived {
                    team_display_name,
                    team_id: posted.team_id.clone(),
                    followed: posted.followers.iter().any(|id| id == me),
                    post,
                    channel_type: posted.channel_type,
                    channel_display_name: posted.channel_display_name,
                    sender_name: posted.sender_name,
                    mentioned: mentions_me,
                    channel_props,
                    collapsed_threads: crate::engine::cached_crt(conn)?,
                })));
            }
        }
        // The server changes and removes an ephemeral post with the usual
        // events; it stays out of the store all the same.
        WsEvent::PostEdited(post) | WsEvent::PostDeleted(post) if is_ephemeral(&post) => {
            dirty.direct.push(ChangeSet::Ephemeral(Arc::from(post)));
        }
        WsEvent::PostEdited(post) => {
            touch_thread_list(conn, &post.id, &post.root_id, dirty)?;
            dirty
                .direct
                .push(ChangeSet::PostChanged(Arc::new((*post).clone())));
            let Some(stored) = posts::post(conn, &post.id)? else {
                // An old post the cache does not hold, edited or pinned.
                if sidebar::channel(conn, &post.channel_id)?
                    .is_some_and(|channel| post.create_at <= channel.last_post_at)
                {
                    return Ok(());
                }
                // The edit outran `posted`: count it now, so the late
                // `posted` is a no-op and nothing counts twice.
                return new_post(conn, &post, me, false, dirty, fetches, asks);
            };
            if stored.is_pinned != post.is_pinned {
                dirty.direct.push(ChangeSet::PinCount {
                    channel_id: post.channel_id.clone(),
                    delta: if post.is_pinned { 1 } else { -1 },
                });
            }
            posts::insert_posts(conn, std::slice::from_ref(&*post))?;
            touch_posts(&post, dirty);
            touch_thread_lists(conn, &post, dirty)?;
        }
        WsEvent::PostDeleted(post) => {
            touch_thread_list(conn, &post.id, &post.root_id, dirty)?;
            // Deleted elsewhere while its delete was held here: nothing
            // is left to send (#1542).
            if matty_store::outbox::release_delete(conn, &post.id)? {
                crate::engine::publish_held_deletes(conn, dirty)?;
            }
            // Gone before anyone heard of it: nothing to notify about.
            dirty.direct.retain(
                |change| !matches!(change, ChangeSet::Arrived(arrived) if arrived.post.id == post.id),
            );
            dirty.direct.push(ChangeSet::PostChanged(Arc::new(Post {
                delete_at: post.delete_at.max(1),
                ..(*post).clone()
            })));
            let stored = posts::post(conn, &post.id)?;
            posts::mark_deleted(conn, &post.id, post.delete_at)?;
            let Some(stored) = stored else {
                return Ok(());
            };
            if stored.is_pinned && stored.delete_at == 0 {
                dirty.direct.push(ChangeSet::PinCount {
                    channel_id: stored.channel_id.clone(),
                    delta: -1,
                });
            }
            if stored.root_id.is_empty() {
                // The server deleted its replies and thread with it.
                posts::mark_replies_deleted(conn, &post.id, post.delete_at)?;
                // An unsent reply to it learns that its thread is gone.
                dirty.outbox.insert(stored.channel_id.clone());
                dirty.unreads = true;
            } else if stored.delete_at == 0 {
                posts::add_replies(conn, &stored.root_id, -1)?;
                posts::last_reply_deleted(conn, &stored)?;
                touch_thread_list(conn, &stored.root_id, "", dirty)?;
            }
            touch_posts(&stored, dirty);
            touch_thread_lists(conn, &stored, dirty)?;
        }
        WsEvent::EphemeralMessage(post) => {
            dirty.direct.push(ChangeSet::Ephemeral(Arc::from(post)));
        }
        WsEvent::OpenDialog(mut request) => {
            if !crate::apps::is_app_dialog(&request.url) {
                crate::apps::keep_out(&mut request.dialog);
                dirty.direct.push(ChangeSet::OpenDialog(Arc::from(request)));
            }
        }
        WsEvent::PluginNotice(notice) => {
            if !notice.words().trim().is_empty() {
                dirty.direct.push(ChangeSet::PluginNotice(notice));
            }
        }
        WsEvent::ReactionAdded(reaction) => {
            dirty.direct.push(ChangeSet::ReactionChanged {
                reaction: Arc::new(reaction.clone()),
                added: true,
            });
            if let Some(post) = posts::post(conn, &reaction.post_id)? {
                // A repeat of a reaction already cached doesn't notify again.
                let added = posts::add_reaction(conn, &reaction)?;
                touch_posts(&post, dirty);
                if let Some(me) =
                    me.filter(|me| added && post.user_id == *me && reaction.user_id != *me)
                {
                    let channel_props = own_channel_props(conn, &post.channel_id, me)?;
                    dirty.direct.push(ChangeSet::Reacted(Arc::new(Reacted {
                        post,
                        reaction,
                        channel_props,
                    })));
                }
            }
        }
        WsEvent::ReactionRemoved(reaction) => {
            dirty.direct.push(ChangeSet::ReactionChanged {
                reaction: Arc::new(reaction.clone()),
                added: false,
            });
            if let Some(post) = posts::post(conn, &reaction.post_id)? {
                posts::remove_reaction(conn, &reaction)?;
                touch_posts(&post, dirty);
            }
        }
        WsEvent::PostUnread { channel_id, unread } => {
            if let Some(me) = me {
                asks.changed(&channel_id);
                sidebar::set_read_state(conn, &channel_id, me, &unread)?;
                touch_channel(conn, &channel_id, dirty)?;
                dirty.direct.push(ChangeSet::MarkedUnread {
                    channel_id,
                    last_viewed_at: unread.last_viewed_at,
                });
            }
        }
        WsEvent::ChannelViewed { channel_id } => {
            if let Some(me) = me {
                asks.changed(&channel_id);
                sidebar::mark_viewed(conn, &channel_id, me, 0, None)?;
                touch_channel(conn, &channel_id, dirty)?;
            }
        }
        WsEvent::MultipleChannelsViewed { channel_times } => {
            if let Some(me) = me {
                for (channel_id, viewed_at) in channel_times {
                    if asks.viewed(&channel_id) {
                        ask_membership(asks, &channel_id, fetches);
                    }
                    sidebar::mark_viewed(conn, &channel_id, me, viewed_at, Some(viewed_at))?;
                    touch_channel(conn, &channel_id, dirty)?;
                }
            }
        }
        WsEvent::ChannelCreated { channel_id, .. }
        | WsEvent::ChannelRestored { channel_id }
        | WsEvent::ChannelConverted { channel_id }
        | WsEvent::DirectAdded { channel_id, .. }
        | WsEvent::GroupAdded { channel_id, .. } => fetches.push(Fetch::Channel(channel_id)),
        WsEvent::ChannelUpdated(channel) => {
            let mut channel = *channel;
            asks.totals.complete(conn, &mut channel)?;
            if sidebar::upsert_channels(conn, std::slice::from_ref(&channel))? {
                dirty.all_teams = true;
            }
            touch_channel(conn, &channel.id, dirty)?;
            dirty.channels.insert(channel.id);
        }
        WsEvent::ChannelDeleted {
            channel_id,
            delete_at,
        } => {
            touch_channel(conn, &channel_id, dirty)?;
            sidebar::set_channel_deleted(conn, &channel_id, delete_at.max(1))?;
            dirty.channels.insert(channel_id);
            // Its threads leave the lists.
            dirty.thread_lists.insert(String::new());
        }
        WsEvent::ChannelMemberUpdated(member) => {
            if me_is(&member.user_id) {
                asks.changed(&member.channel_id);
                sidebar::upsert_channel_members(conn, std::slice::from_ref(&*member))?;
                touch_channel(conn, &member.channel_id, dirty)?;
                dirty.channels.insert(member.channel_id);
            }
        }
        WsEvent::UserAdded {
            user_id,
            channel_id,
            ..
        } => {
            if me_is(&user_id) {
                fetches.push(Fetch::Channel(channel_id));
            } else {
                stats_change(channel_id, fetches);
            }
        }
        WsEvent::UserRemoved {
            user_id,
            channel_id,
            remover_id,
        } => {
            if me_is(&user_id) {
                // Someone else took you out: the app says who (#958).
                if !remover_id.is_empty()
                    && !me_is(&remover_id)
                    && let Some(channel) = sidebar::channel(conn, &channel_id)?
                {
                    dirty.direct.push(ChangeSet::RemovedFromChannel {
                        channel_id: channel_id.clone(),
                        name: channel.display_name,
                        remover_id,
                    });
                } else if sidebar::channel(conn, &channel_id)?.is_some() {
                    // Left elsewhere: a window showing it moves on.
                    dirty.direct.push(ChangeSet::LeftChannel {
                        channel_id: channel_id.clone(),
                    });
                }
                touch_channel(conn, &channel_id, dirty)?;
                sidebar::delete_channel(conn, &channel_id)?;
                dirty.thread_lists.insert(String::new());
            } else {
                stats_change(channel_id, fetches);
            }
        }
        WsEvent::UserUpdated(user) => {
            // Their name and custom status show in the sidebar only where
            // they have a conversation. Asked first: a group message is
            // named by the username they had.
            dirty.all_teams |= sidebar::in_sidebar(conn, &user.id)?;
            sidebar::upsert_users(conn, std::slice::from_ref(&*user))?;
            // Display names in posts may change, and a new
            // `last_picture_update` means a new profile picture (#153).
            dirty.direct.push(ChangeSet::Users(Arc::from(vec![*user])));
        }
        WsEvent::StatusChange { user_id, status } => {
            dirty
                .direct
                .push(ChangeSet::Presence(Arc::from(vec![Status {
                    user_id,
                    status,
                    ..Status::default()
                }])));
        }
        WsEvent::PreferencesChanged(preferences) => {
            sidebar::upsert_preferences(conn, &preferences)?;
            dirty.preferences = true;
            dirty.all_teams |= preferences.iter().any(shows_conversation);
            favorites(conn, &preferences, fetches)?;
            order_teams(conn, &preferences, dirty)?;
        }
        WsEvent::PreferencesDeleted(preferences) => {
            sidebar::delete_preferences(conn, &preferences)?;
            dirty.preferences = true;
            dirty.all_teams |= preferences.iter().any(shows_conversation);
            favorites(conn, &preferences, fetches)?;
        }
        WsEvent::UpdateTeam(team) => {
            sidebar::upsert_teams(conn, std::slice::from_ref(&*team))?;
            dirty.unreads = true;
        }
        WsEvent::DeleteTeam(team) => {
            sidebar::delete_team(conn, &team.id)?;
            dirty.unreads = true;
        }
        WsEvent::AddedToTeam { team_id, user_id } => {
            if me_is(&user_id) {
                fetches.push(Fetch::Team(team_id));
            }
        }
        WsEvent::LeaveTeam { team_id, user_id } => {
            if me_is(&user_id) {
                sidebar::delete_team(conn, &team_id)?;
                dirty.unreads = true;
            }
        }
        WsEvent::SidebarCategoryCreated { team_id, .. }
        | WsEvent::SidebarCategoryDeleted { team_id, .. } => {
            // A deleted category's channels move to another one; only the
            // server knows where.
            fetches.push(Fetch::Categories(team_id));
        }
        WsEvent::SidebarCategoryUpdated(categories) => {
            for category in categories {
                match sidebar::category_sort_order(conn, &category.id)? {
                    Some(order) => {
                        sidebar::upsert_category(conn, &category.team_id, &category, order)?;
                        // Any change to a category names its fold too, so one
                        // the server lacks stays. One it has is over: what
                        // comes next is newer.
                        if let Some(fold) = sidebar::keep_fold(conn, &category.id)?
                            && fold.collapsed == category.collapsed
                        {
                            sidebar::forget_fold(conn, &fold)?;
                        }
                        dirty.teams.insert(category.team_id);
                    }
                    None => fetches.push(Fetch::Categories(category.team_id)),
                }
            }
        }
        WsEvent::SidebarCategoryOrderUpdated { team_id, order } => {
            sidebar::set_category_order(conn, &team_id, &order)?;
            dirty.teams.insert(team_id);
        }
        WsEvent::ThreadUpdated { thread, .. } => {
            let team_id = match sidebar::channel_team_id(conn, &thread.post.channel_id)? {
                Some(team_id) => team_id,
                None => posts::thread_team(conn, &thread.id)?.unwrap_or_default(),
            };
            posts::upsert_threads(conn, &team_id, std::slice::from_ref(&*thread))?;
            dirty.thread_lists.insert(team_id);
            read_elsewhere(conn, thread.last_viewed_at, |id| Ok(id == thread.id))?;
            dirty.threads.insert(thread.id.clone());
        }
        WsEvent::ThreadReadChanged(read) if read.thread_id.is_empty() => {
            // Another client's bulk read: the server sends no timestamp for
            // "Mark all as read".
            let viewed_at = if read.timestamp > 0 {
                read.timestamp
            } else {
                posts::now_ms()
            };
            if !read.channel_id.is_empty() {
                posts::mark_channel_threads_read(conn, &read.channel_id, viewed_at)?;
                read_elsewhere(conn, viewed_at, |id| {
                    Ok(posts::post(conn, id)?
                        .is_some_and(|root| root.channel_id == read.channel_id))
                })?;
                let team_id = sidebar::channel_team_id(conn, &read.channel_id)?.unwrap_or_default();
                dirty.thread_lists.insert(team_id);
            } else if !read.team_id.is_empty() {
                posts::mark_team_threads_read(conn, &read.team_id, viewed_at)?;
                read_elsewhere(conn, viewed_at, |id| {
                    let team_id = posts::thread_team(conn, id)?;
                    Ok(team_id.is_some_and(|team| team.is_empty() || team == read.team_id))
                })?;
                dirty.thread_lists.insert(read.team_id);
            }
        }
        WsEvent::ThreadReadChanged(read) => {
            posts::mark_thread_read(
                conn,
                &read.thread_id,
                read.timestamp,
                read.unread_replies,
                read.unread_mentions,
            )?;
            read_elsewhere(conn, read.timestamp, |id| Ok(id == read.thread_id))?;
            if let Some(team_id) = posts::thread_team(conn, &read.thread_id)? {
                dirty.thread_lists.insert(team_id);
            }
        }
        WsEvent::ThreadFollowChanged {
            thread_id,
            following,
            ..
        } => {
            posts::set_following(conn, &thread_id, following)?;
            if let Some(root) = posts::post(conn, &thread_id)? {
                dirty.channels.insert(root.channel_id);
            }
            dirty.threads.insert(thread_id.clone());
            if let Some(team_id) = posts::thread_team(conn, &thread_id)? {
                dirty.thread_lists.insert(team_id);
            }
        }
        WsEvent::EmojiAdded(emoji) => {
            sidebar::upsert_emoji(conn, std::slice::from_ref(&emoji))?;
            // Usable at once in messages, reactions and the picker (#209).
            dirty.emoji = true;
        }
        WsEvent::ConfigChanged(_) | WsEvent::LicenseChanged(_) => {
            fetches.push(Fetch::Capabilities);
        }
        WsEvent::GroupsChanged => {
            if !fetches.contains(&Fetch::Groups) {
                fetches.push(Fetch::Groups);
            }
        }
        WsEvent::DraftCreated(draft) | WsEvent::DraftUpdated(draft) => {
            if let Some(kept) = unsent::kept_draft(conn, &draft.channel_id, &draft.root_id)? {
                if !kept.is_older_than(&draft) {
                    // Changed here since: the server has yet to hear of it.
                    return Ok(());
                }
                unsent::forget_draft(conn, &draft.channel_id, &draft.root_id)?;
            }
            posts::upsert_draft(conn, &draft)?;
            let stored = posts::draft(conn, &draft.channel_id, &draft.root_id)?;
            dirty.direct.push(ChangeSet::Draft {
                channel_id: draft.channel_id,
                root_id: draft.root_id,
                draft: stored.map(Arc::new),
                saved_here: false,
            });
        }
        WsEvent::DraftDeleted(draft) => {
            if let Some(kept) = unsent::kept_draft(conn, &draft.channel_id, &draft.root_id)? {
                if !kept.is(&draft) {
                    // What was typed here since is not lost with it.
                    return Ok(());
                }
                unsent::forget_draft(conn, &draft.channel_id, &draft.root_id)?;
            }
            posts::delete_draft(conn, &draft.channel_id, &draft.root_id)?;
            dirty.direct.push(ChangeSet::Draft {
                channel_id: draft.channel_id,
                root_id: draft.root_id,
                draft: None,
                saved_here: false,
            });
        }
        WsEvent::PostAcknowledgementAdded(ack) => {
            crate::priority::acknowledge_locally(conn, &ack, true, dirty)?;
        }
        WsEvent::PostAcknowledgementRemoved(ack) => {
            crate::priority::acknowledge_locally(conn, &ack, false, dirty)?;
        }
        WsEvent::ScheduledPostCreated(post) | WsEvent::ScheduledPostUpdated(post) => dirty
            .scheduled
            .push(crate::priority::ScheduledChange::Upsert(Box::new(post))),
        WsEvent::ScheduledPostDeleted(post) => dirty
            .scheduled
            .push(crate::priority::ScheduledChange::Remove(post.id)),
        WsEvent::Typing {
            user_id,
            channel_id,
            parent_id,
        } => dirty.direct.push(ChangeSet::Typing {
            user_id,
            channel_id,
            parent_id,
        }),
        event @ (WsEvent::ChannelBookmarkCreated { .. }
        | WsEvent::ChannelBookmarkUpdated { .. }
        | WsEvent::ChannelBookmarkDeleted { .. }
        | WsEvent::ChannelBookmarkSorted { .. }) => crate::bookmarks::event(conn, event, dirty)?,
        WsEvent::Undecodable { raw, error } => {
            // Something changed that the cache cannot follow; #37 resyncs.
            tracing::warn!(event = %raw.event, %error, "could not decode an event");
            dirty.resync = true;
        }
        // What the user may do is asked for once, so a change must be told.
        WsEvent::RoleUpdated(role) => dirty.direct.push(ChangeSet::Roles(Arc::from(vec![*role]))),
        WsEvent::TeamRolesUpdated => {
            if !fetches.contains(&Fetch::TeamRoles) {
                fetches.push(Fetch::TeamRoles);
            }
        }
        WsEvent::UserRoleUpdated { user_id, roles } => {
            let mut users = sidebar::users(conn, &[user_id])?;
            for user in &mut users {
                user.roles.clone_from(&roles);
            }
            if !users.is_empty() {
                sidebar::upsert_users(conn, &users)?;
                dirty.direct.push(ChangeSet::Users(users.into()));
            }
        }
        // The membership names the roles the new scheme gives.
        WsEvent::ChannelSchemeUpdated { channel_id } => {
            if sidebar::channel(conn, &channel_id)?.is_some() {
                fetches.push(Fetch::Channel(channel_id));
            }
        }
        // The author holds the words already, and is told who read them.
        WsEvent::PostRevealed(post) => {
            if !me_is(&post.user_id) && posts::post(conn, &post.id)?.is_some() {
                return apply(conn, WsEvent::PostEdited(post), me, dirty, fetches, asks);
            }
        }
        WsEvent::PostBurned { post_id } => {
            if let Some(post) = posts::post(conn, &post_id)? {
                let gone = WsEvent::PostDeleted(Box::new(post));
                return apply(conn, gone, me, dirty, fetches, asks);
            }
        }
        // Not cached: new accounts load lazily.
        WsEvent::NewUser { .. } | WsEvent::Unknown(_) => {}
    }
    Ok(())
}

/// What `me` chose to be notified about in a channel.
fn own_channel_props(
    conn: &Connection,
    channel_id: &str,
    me: &str,
) -> Result<std::collections::HashMap<String, String>, StoreError> {
    let member = sidebar::channel_member(conn, channel_id, me)?;
    Ok(member.map(|member| member.notify_props).unwrap_or_default())
}

/// Stores a post the cache has not seen and counts it in its channel and
/// thread. A post in a channel the cache does not hold fetches the channel.
fn new_post(
    conn: &Connection,
    post: &Post,
    me: Option<&str>,
    mentions_me: bool,
    dirty: &mut Dirty,
    fetches: &mut Vec<Fetch>,
    asks: &mut ReadAsks,
) -> Result<(), StoreError> {
    posts::insert_posts(conn, std::slice::from_ref(post))?;
    // Our own send, echoed before the REST response: it is delivered.
    if !post.pending_post_id.is_empty() && outbox::remove(conn, &post.pending_post_id)? {
        dirty.outbox.insert(post.channel_id.clone());
        dirty.direct.push(ChangeSet::Sent {
            pending_post_id: post.pending_post_id.clone(),
            post_id: post.id.clone(),
        });
    }
    let is_root = post.root_id.is_empty();
    if !is_root {
        posts::add_replies(conn, &post.root_id, 1)?;
        posts::note_reply(conn, &post.root_id, &post.user_id, post.create_at)?;
    }
    count_new(conn, post, me, mentions_me, fetches, asks)?;
    touch_channel(conn, &post.channel_id, dirty)?;
    touch_posts(post, dirty);
    Ok(())
}

/// Counts a post that the user has read already.
fn count_read(
    conn: &Connection,
    post: &Post,
    me: Option<&str>,
    asks: &mut ReadAsks,
) -> Result<(), StoreError> {
    let Some(me) = me else { return Ok(()) };
    let is_root = post.root_id.is_empty();
    asks.totals.counted(post);
    let arrived = asks
        .totals
        .arrived(&post.channel_id, post.create_at, is_root);
    let post_read = NewPost {
        create_at: post.create_at,
        is_root,
        by_me: true,
        uncounted: arrived || !matty_model::joins::counts_as_message(post),
        ..NewPost::default()
    };
    sidebar::count_post(conn, &post.channel_id, me, &post_read)?;
    Ok(())
}

/// Counts a new post in its channel and for the user.
fn count_new(
    conn: &Connection,
    post: &Post,
    me: Option<&str>,
    mentions_me: bool,
    fetches: &mut Vec<Fetch>,
    asks: &mut ReadAsks,
) -> Result<(), StoreError> {
    let is_root = post.root_id.is_empty();
    if let Some(me) = me {
        asks.totals.counted(post);
        // The server counts a mention before it sends the post's event. A
        // membership it changed at or after the post may hold the mention
        // already (seen as two mentions for one "added to the channel"
        // message, whose new channel was fetched in between). Which, only
        // the server can say, so it is counted here all the same, never to
        // lose one, and the membership is asked for again. Not the channel:
        // its totals would be ahead of posts whose events are still coming.
        let mine = post.user_id == me;
        if mentions_me && !mine {
            asks.changed(&post.channel_id);
            // A membership the server changed at or after the post may hold
            // the mention already. It is counted here all the same, never
            // to lose one, and the membership is asked for. Not the
            // channel: its totals would be ahead of posts whose events are
            // still coming.
            if sidebar::channel_member(conn, &post.channel_id, me)?
                .is_some_and(|member| member.last_update_at >= post.create_at)
            {
                ask_membership(asks, &post.channel_id, fetches);
            }
        }
        // An answer may have brought the count with this post in it.
        let uncounted = !matty_model::joins::counts_as_message(post)
            || asks
                .totals
                .arrived(&post.channel_id, post.create_at, is_root);
        let counted = sidebar::count_post(
            conn,
            &post.channel_id,
            me,
            &NewPost {
                create_at: post.create_at,
                is_root,
                by_me: post.user_id == me,
                sent_here: false,
                mentions_me,
                urgent: mentions_me
                    && post
                        .metadata
                        .priority
                        .as_ref()
                        .is_some_and(matty_api::models::PostPriority::is_urgent),
                uncounted,
            },
        )?;
        if !counted {
            fetches.push(Fetch::Channel(post.channel_id.clone()));
        } else if !mine && asks.posted(&post.channel_id) {
            // Counted as unread here all the same: a post from after the
            // view is, and the membership only says so again.
            ask_membership(asks, &post.channel_id, fetches);
        }
    }
    Ok(())
}

/// A root edit or deletion need not come with a thread_updated event.
pub(crate) fn touch_thread_list(
    conn: &Connection,
    id: &str,
    root_id: &str,
    dirty: &mut Dirty,
) -> Result<(), StoreError> {
    if root_id.is_empty()
        && let Some(team) = posts::thread_team(conn, id)?
    {
        dirty.thread_lists.insert(team);
    }
    Ok(())
}

/// The post's channel window and, for a reply or a root, its thread.
pub(crate) fn touch_posts(post: &Post, dirty: &mut Dirty) {
    dirty.channels.insert(post.channel_id.clone());
    let root = if post.root_id.is_empty() {
        &post.id
    } else {
        &post.root_id
    };
    dirty.threads.insert(root.clone());
}

/// The Threads lists, when `post` starts a thread in them: its edit or
/// delete shows there too.
fn touch_thread_lists(conn: &Connection, post: &Post, dirty: &mut Dirty) -> Result<(), StoreError> {
    if post.root_id.is_empty() && posts::has_thread_root(conn, std::slice::from_ref(post))? {
        // Every open list: a direct message's thread is in each team's.
        dirty.thread_lists.insert(String::new());
    }
    Ok(())
}

/// Puts the teams in the order `preferences` gives, if they give one.
pub(crate) fn order_teams(
    conn: &Connection,
    preferences: &[Preference],
    dirty: &mut Dirty,
) -> Result<(), StoreError> {
    if let Some(order) = preferences.iter().find(|p| p.category == "teams_order") {
        let ids = order.value.split(',').filter(|id| !id.is_empty());
        let ids: Vec<String> = ids.map(str::to_owned).collect();
        sidebar::set_team_order(conn, &ids)?;
        dirty.unreads = true;
    }
    Ok(())
}

/// The sidebar the channel is in and the team rail. Direct and group
/// messages show in every team's sidebar.
pub(crate) fn touch_channel(
    conn: &Connection,
    channel_id: &str,
    dirty: &mut Dirty,
) -> Result<(), StoreError> {
    dirty.unreads = true;
    match sidebar::channel_team_id(conn, channel_id)? {
        Some(team_id) if !team_id.is_empty() => {
            dirty.teams.insert(team_id);
        }
        _ => dirty.all_teams = true,
    }
    Ok(())
}

/// Whether a preference shows or hides a direct or group conversation.
fn shows_conversation(preference: &matty_api::models::Preference) -> bool {
    sidebar::shows_conversation(&preference.category)
}

/// Asks for the categories of the teams where a favorite changed: the server
/// moved the channel, and its event for that names no category.
fn favorites(
    conn: &Connection,
    preferences: &[matty_api::models::Preference],
    fetches: &mut Vec<Fetch>,
) -> Result<(), StoreError> {
    for favorite in preferences
        .iter()
        .filter(|p| p.category == "favorite_channel")
    {
        // A direct or group message is a favorite in every team.
        let teams = match sidebar::channel_team_id(conn, &favorite.name)? {
            Some(team_id) if !team_id.is_empty() => vec![team_id],
            _ => cached_team_ids(conn)?,
        };
        for fetch in teams.into_iter().map(Fetch::Categories) {
            if !fetches.contains(&fetch) {
                fetches.push(fetch);
            }
        }
    }
    Ok(())
}

/// Whether `post` is one only this user sees, which is never stored.
fn is_ephemeral(post: &matty_api::models::Post) -> bool {
    post.kind == "system_ephemeral"
}
