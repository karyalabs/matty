//! Server calls the views' commands make. Each runs on its own task and
//! answers with a [`Loaded`] that the engine writes like any other result.

use std::sync::Arc;

use matty_api::models::{Draft, Reaction};
use matty_api::{ApiError, Client, PostPatch, SearchQuery};
use matty_store::unsent::Read;
use tokio::sync::mpsc::UnboundedSender;

use crate::load::Loaded;
use crate::{ChangeSet, Request};

/// Page size for the browse and people lists.
pub(crate) const PAGE: u32 = 200;
/// Browse lists at most this many pages of channels, people this many of
/// users; search covers the rest.
pub(crate) const BROWSE_PAGES: u32 = 5;
pub(crate) const PEOPLE_PAGES: u32 = 5;
/// How many people [`Command::FindPeople`](crate::Command::FindPeople) lists at
/// most. When it lists that many, there may be others.
pub const MOST_PEOPLE: usize = (PEOPLE_PAGES * PAGE) as usize;
/// Saved posts and recent mentions show this many, newest first.
pub const LISTING_PAGE: u32 = 60;

/// How many [`PAGE`]s of saved posts the Saved listing loads.
const SAVED_PAGES: u32 = 5;

/// The unread digest's channels at most, and each one's first unread
/// posts at most (#223).
pub(crate) const DIGEST_CHANNELS: usize = 30;
pub(crate) const DIGEST_POSTS: u32 = 5;

/// A server write a command asked for.
pub(crate) enum Write {
    Edit {
        post_id: String,
        message: String,
        file_ids: Option<Vec<String>>,
    },
    Delete {
        post_id: String,
    },
    View {
        channel_id: String,
        prev_channel_id: String,
        /// Up to where each was read, to keep when the server is not reached.
        seen: Vec<(String, i64)>,
    },
    /// Tells the server that a channel was read up to `seen` while it could
    /// not be reached. Messages have come since, which stay unread.
    ReadUpTo {
        channel_id: String,
        seen: i64,
        collapsed_threads: bool,
    },
    Unread {
        post_id: String,
        collapsed_threads: bool,
    },
    /// Marks a channel unread from its newest message, which the server
    /// names.
    UnreadChannel {
        channel_id: String,
        collapsed_threads: bool,
        /// From the first message after this time instead, when not 0.
        after_ms: i64,
    },
    /// Adds or removes the user's reaction; the store already shows the
    /// change, so a failure undoes it.
    React {
        reaction: Reaction,
        add: bool,
    },
    SaveDraft(Box<Draft>),
    DeleteDraft {
        channel_id: String,
        root_id: String,
        /// When it was cleared here.
        at: i64,
    },
    /// Reads, not writes, but likewise asked for by a view and answered
    /// once.
    Browse {
        team_id: String,
    },
    People {
        team_id: String,
        /// Everyone on the server, not just the team: the server lets
        /// anyone message anyone (`RestrictDirectMessage` = `any`).
        everyone: bool,
    },
    Search {
        /// Which search, to name in the answer.
        id: u64,
        team_id: String,
        /// The search as typed, which the results answer; `query` holds
        /// it tidied for the server (#2186).
        asked: String,
        query: Box<SearchQuery>,
        /// Every team the user is on, not just `team_id`.
        all_teams: bool,
        /// The channels the cache has: results from any other (an
        /// archived one, say) fetch theirs to be named.
        cached: Arc<std::collections::HashSet<String>>,
    },
    Listing(crate::Listing),
    DeletePreferences(Vec<matty_api::models::Preference>),
    /// Saves preferences already applied to the store.
    Preferences(Vec<matty_api::models::Preference>),
    /// Marks a thread read; the store already shows it read.
    ReadThread {
        team_id: String,
        thread_id: String,
        at: i64,
        /// Up to where it was read by the server's clock, to keep when the
        /// server is not reached: `at` can be this computer's time. `None`
        /// when this marks it unread, which is not kept.
        seen: Option<i64>,
    },
    /// Marks every followed thread in a team read.
    ReadAllThreads {
        team_id: String,
        /// Those unread until now, and up to where each was read, to keep when
        /// the server is not reached.
        seen: Vec<(String, i64)>,
    },
    /// A new custom sidebar category (#208).
    CreateCategory {
        team_id: String,
        category: Box<matty_api::models::SidebarCategory>,
    },
    /// Saves a renamed category, or one a channel moved into.
    UpdateCategory {
        team_id: String,
        category: Box<matty_api::models::SidebarCategory>,
    },
    /// Folds or opens a category, leaving the rest of it as the server has
    /// it by then.
    Fold {
        team_id: String,
        fold: matty_store::sidebar::Fold,
    },
    /// A team's categories in a new order.
    CategoryOrder {
        team_id: String,
        order: Vec<String>,
    },
    DeleteCategory {
        team_id: String,
        category_id: String,
    },
    /// Follows or unfollows a thread; the store already shows it.
    Follow {
        team_id: String,
        thread_id: String,
        follow: bool,
    },
    /// Finds what a link names, which the cache did not know.
    Resolve(crate::LinkQuery),
    /// Acknowledges a post, or takes it back (#220); the store already
    /// shows it, so a failure undoes it.
    Acknowledge {
        post_id: String,
        acknowledged: bool,
    },
    /// Creates a scheduled message, or changes one that has an id.
    Schedule(Box<matty_api::models::ScheduledPost>),
    /// Deletes a scheduled message: cancelled, or sent now.
    DeleteScheduled {
        id: String,
        /// The message was sent early, and an earlier try to delete this copy
        /// may have come through.
        again: bool,
    },
    Asked(Request),
}

impl Write {
    /// What the user asked, for [`CommandError::Server`](crate::CommandError::Server).
    pub(crate) fn action(&self) -> &'static str {
        match self {
            Self::Edit { .. } => "edit",
            Self::Delete { .. } => "delete",
            Self::View { .. } | Self::ReadUpTo { .. } => "view",
            Self::Unread { .. } | Self::UnreadChannel { .. } => "mark unread",
            Self::React { add: true, .. } => "add reaction",
            Self::React { add: false, .. } => "remove reaction",
            Self::SaveDraft(_) => "save draft",
            Self::DeleteDraft { .. } => "delete draft",
            Self::Browse { .. } => "browse channels",
            Self::People { .. } => "find people",
            Self::Search { .. } => "search",
            Self::Listing(crate::Listing::Saved) => "load saved messages",
            Self::Listing(crate::Listing::EditHistory { .. }) => "load edit history",
            Self::Listing(crate::Listing::Pinned { .. }) => "load pinned messages",
            Self::Listing(crate::Listing::Mentions { .. }) => "load recent mentions",
            Self::Listing(crate::Listing::Unreads { .. }) => "load unread messages",
            Self::DeletePreferences(preferences) if saved_post(preferences) => "unsave message",
            Self::DeletePreferences(_) => "delete preferences",
            Self::Preferences(preferences) if saved_post(preferences) => "save message",
            Self::Preferences(_) => "save preferences",
            Self::ReadThread { .. } => "mark thread read",
            Self::ReadAllThreads { .. } => "mark threads read",
            Self::CreateCategory { .. } => "create category",
            Self::UpdateCategory { .. } | Self::Fold { .. } => "change category",
            Self::CategoryOrder { .. } => "reorder categories",
            Self::DeleteCategory { .. } => "delete category",
            Self::Follow { follow: true, .. } => "follow thread",
            Self::Follow { follow: false, .. } => "unfollow thread",
            Self::Resolve(_) => "open link",
            Self::Acknowledge { acknowledged, .. } => crate::priority::ack_action(*acknowledged),
            Self::Schedule(post) if post.id.is_empty() => "schedule message",
            Self::Schedule(_) => "change scheduled message",
            Self::DeleteScheduled { .. } => "delete scheduled message",
            Self::Asked(request) => request.action(),
        }
    }

    /// What it changes on the server. Writes with the same answer go there one
    /// after another, since the last one made is the one that should stay:
    /// Save and Remove from Saved, or a draft and the end of it once the
    /// message is sent. `None` when nothing else changes the same.
    pub(crate) fn changes(&self) -> Option<String> {
        Some(match self {
            Self::Edit { post_id, .. } | Self::Delete { post_id } => format!("post {post_id}"),
            Self::View { .. }
            | Self::ReadUpTo { .. }
            | Self::Unread { .. }
            | Self::UnreadChannel { .. } => "read".into(),
            Self::React { reaction, .. } => {
                format!("reaction {} {}", reaction.post_id, reaction.emoji_name)
            }
            Self::SaveDraft(draft) => draft_key(&draft.channel_id, &draft.root_id),
            Self::DeleteDraft {
                channel_id,
                root_id,
                ..
            } => draft_key(channel_id, root_id),
            Self::Preferences(_) | Self::DeletePreferences(_) => "preferences".into(),
            Self::ReadThread { .. } | Self::ReadAllThreads { .. } | Self::Follow { .. } => {
                "threads".into()
            }
            Self::CreateCategory { .. }
            | Self::UpdateCategory { .. }
            | Self::Fold { .. }
            | Self::CategoryOrder { .. }
            | Self::DeleteCategory { .. } => "categories".into(),
            Self::Acknowledge { post_id, .. } => format!("acknowledgement {post_id}"),
            Self::Schedule(post) if post.id.is_empty() => return None,
            Self::Schedule(post) => format!("scheduled {}", post.id),
            Self::DeleteScheduled { id, .. } => format!("scheduled {id}"),
            Self::Asked(request) => return request.changes(),
            Self::Browse { .. }
            | Self::People { .. }
            | Self::Search { .. }
            | Self::Listing(_)
            | Self::Resolve(_) => return None,
        })
    }

    /// Whether the user is not told when the server could not be reached: what
    /// they asked for lasts, and goes with the next load.
    pub(crate) fn waits(&self) -> bool {
        matches!(self, Self::ReadAllThreads { seen, .. } if !seen.is_empty())
    }

    /// What this says the user read, up to where. It is kept for the next
    /// load when the server could not be reached.
    pub(crate) fn reads(&self) -> Vec<(Read, String, i64)> {
        match self {
            Self::View { seen, .. } => seen
                .iter()
                .map(|(channel_id, seen)| (Read::Channel, channel_id.clone(), *seen))
                .collect(),
            Self::ReadUpTo {
                channel_id, seen, ..
            } => vec![(Read::Channel, channel_id.clone(), *seen)],
            Self::ReadThread {
                thread_id,
                seen: Some(seen),
                ..
            } => vec![(Read::Thread, thread_id.clone(), *seen)],
            Self::ReadAllThreads { seen, .. } => seen
                .iter()
                .map(|(thread_id, seen)| (Read::Thread, thread_id.clone(), *seen))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The draft this tells the server about: its channel, root post and when
    /// it was changed.
    fn draft(&self) -> Option<(String, String, i64)> {
        match self {
            Self::SaveDraft(draft) => Some((
                draft.channel_id.clone(),
                draft.root_id.clone(),
                draft.update_at,
            )),
            Self::DeleteDraft {
                channel_id,
                root_id,
                at,
            } => Some((channel_id.clone(), root_id.clone(), *at)),
            _ => None,
        }
    }

    /// The post, channel or user it was about.
    pub(crate) fn target(&self, user_id: &str) -> String {
        match self {
            Self::Edit { post_id, .. }
            | Self::Delete { post_id }
            | Self::Unread { post_id, .. } => post_id.clone(),
            Self::React { reaction, .. } => reaction.post_id.clone(),
            Self::View { channel_id, .. }
            | Self::ReadUpTo { channel_id, .. }
            | Self::UnreadChannel { channel_id, .. }
            | Self::DeleteDraft { channel_id, .. } => channel_id.clone(),
            Self::SaveDraft(draft) => draft.channel_id.clone(),
            Self::Listing(crate::Listing::Saved | crate::Listing::Unreads { .. }) => {
                user_id.to_owned()
            }
            Self::Listing(crate::Listing::Pinned { channel_id }) => channel_id.clone(),
            Self::Listing(crate::Listing::EditHistory { post_id }) => post_id.clone(),
            Self::Listing(crate::Listing::Mentions { team_id, .. })
            | Self::Browse { team_id }
            | Self::People { team_id, .. }
            | Self::Search { team_id, .. }
            | Self::ReadAllThreads { team_id, .. } => team_id.clone(),
            Self::CreateCategory { category, .. } | Self::UpdateCategory { category, .. } => {
                category.display_name.clone()
            }
            Self::DeleteCategory { category_id, .. } => category_id.clone(),
            Self::Fold { fold, .. } => fold.category_id.clone(),
            Self::CategoryOrder { team_id, .. } => team_id.clone(),
            Self::ReadThread { thread_id, .. } | Self::Follow { thread_id, .. } => {
                thread_id.clone()
            }
            Self::Acknowledge { post_id, .. } => post_id.clone(),
            Self::Schedule(post) => post.channel_id.clone(),
            Self::DeleteScheduled { id, .. } => id.clone(),
            Self::Resolve(query) => match query {
                crate::LinkQuery::Post { post_id } => post_id.clone(),
                crate::LinkQuery::Channel { name, .. } => name.clone(),
                crate::LinkQuery::User { username } => username.clone(),
            },
            Self::Preferences(preferences) | Self::DeletePreferences(preferences) => preferences
                .iter()
                .map(|preference| preference.name.as_str())
                .collect::<Vec<_>>()
                .join(","),
            Self::Asked(request) => request.target(user_id),
        }
    }
}

/// Whether `preferences` are one post's Save or Remove from Saved, which the
/// user hears about, rather than a setting synced in the background.
pub(crate) fn saved_post(preferences: &[matty_api::models::Preference]) -> bool {
    matches!(preferences, [one] if one.category == crate::engine::SAVED_CATEGORY)
}

/// What a change to preferences came to. One that did not reach the server, or
/// met it busy, goes again later, except Save, which the user is told about and does again.
fn later(
    outcome: Result<(), ApiError>,
    preferences: Vec<matty_api::models::Preference>,
    removed: bool,
    results: &UnboundedSender<Loaded>,
) -> Result<Option<Loaded>, ApiError> {
    if saved_post(&preferences) {
        return outcome.map(|()| None);
    }
    match outcome {
        // After a sign-out they go with the next sign-in.
        Err(error) if !refused(&error) => {
            tracing::warn!(%error, "preferences wait for the server");
            Ok(Some(Loaded::PreferencesUnsent {
                preferences,
                removed,
            }))
        }
        outcome => {
            let _ = results.send(Loaded::PreferencesSent {
                preferences,
                removed,
                refused: outcome.is_err(),
            });
            outcome.map(|()| None)
        }
    }
}

/// What a write to a draft changes ([`Write::changes`]).
pub(crate) fn draft_key(channel_id: &str, root_id: &str) -> String {
    format!("draft {channel_id} {root_id}")
}

/// The server call that keeps a draft in sync: none unless the server allows
/// synced drafts, and a delete for an empty one.
pub(crate) fn draft_write(synced: bool, draft: Draft) -> Option<Write> {
    if !synced {
        return None;
    }
    Some(if draft.message.is_empty() && draft.file_ids.is_empty() {
        Write::DeleteDraft {
            channel_id: draft.channel_id,
            root_id: draft.root_id,
            at: draft.update_at,
        }
    } else {
        Write::SaveDraft(Box::new(draft))
    })
}

pub(crate) async fn run(
    client: Client,
    user_id: String,
    write: Write,
    results: UnboundedSender<Loaded>,
) {
    let action = write.action();
    let target = write.target(&user_id);
    let reads = write.reads();
    let draft = write.draft();
    // When the server saved a draft, by its clock.
    let mut saved_at = 0;
    let waits = write.waits();
    let outcome: Result<Option<Loaded>, ApiError> = async {
        Ok(match write {
            Write::Edit {
                post_id,
                message,
                file_ids,
            } => {
                let patch = PostPatch {
                    message: Some(message),
                    file_ids,
                    ..PostPatch::default()
                };
                Some(Loaded::Edited(Box::new(
                    client.patch_post(&post_id, &patch).await?,
                )))
            }
            Write::ReadThread {
                team_id,
                thread_id,
                at,
                ..
            } => {
                let thread = client
                    .mark_thread_read(&user_id, &team_id, &thread_id, at)
                    .await?;
                Some(Loaded::Threads {
                    team_id,
                    threads: vec![thread],
                    asked: usize::MAX,
                    total: None,
                })
            }
            Write::ReadAllThreads { team_id, .. } => {
                client.mark_all_threads_read(&user_id, &team_id).await?;
                None
            }
            Write::Resolve(query) => {
                let answer = match resolve(&client, &query).await {
                    Ok(answer) => Some(answer),
                    // Gone, or not the user's to see: the app says so.
                    Err(ApiError::Server {
                        status: 403 | 404, ..
                    }) => None,
                    Err(error) => return Err(error),
                };
                Some(Loaded::change(ChangeSet::LinkResolved { query, answer }))
            }
            Write::Follow {
                team_id,
                thread_id,
                follow,
            } => {
                if follow {
                    client.follow_thread(&user_id, &team_id, &thread_id).await?;
                } else {
                    client
                        .unfollow_thread(&user_id, &team_id, &thread_id)
                        .await?;
                }
                None
            }
            Write::Acknowledge {
                post_id,
                acknowledged,
            } => {
                let ack = matty_api::models::PostAcknowledgement {
                    user_id: user_id.clone(),
                    post_id,
                    acknowledged_at: 0,
                };
                let result = if acknowledged {
                    client.acknowledge_post(&user_id, &ack.post_id).await
                } else {
                    client
                        .unacknowledge_post(&user_id, &ack.post_id)
                        .await
                        .map(|()| ack.clone())
                };
                Some(match result {
                    Ok(ack) => Loaded::Acknowledged { ack, acknowledged },
                    Err(error) => Loaded::AckFailed {
                        ack,
                        acknowledged,
                        error: told(action, &error),
                    },
                })
            }
            Write::Schedule(mut post) => {
                post.user_id.clone_from(&user_id);
                let saved = if post.id.is_empty() {
                    client.schedule_post(&post).await?
                } else {
                    client.update_scheduled_post(&post).await?
                };
                Some(Loaded::Scheduled(crate::priority::ScheduledChange::Upsert(
                    Box::new(saved),
                )))
            }
            Write::DeleteScheduled { id, again } => {
                if let Err(error) = client.delete_scheduled_post(&id).await
                    && !(again && is_not_scheduled(&client, &id).await?)
                {
                    return Err(error);
                }
                Some(Loaded::Scheduled(crate::priority::ScheduledChange::Remove(
                    id,
                )))
            }
            Write::Delete { post_id } => {
                client.delete_post(&post_id).await?;
                Some(Loaded::Deleted { post_id })
            }
            Write::View {
                channel_id,
                prev_channel_id,
                ..
            } => {
                client.view_channel(&channel_id, &prev_channel_id).await?;
                None
            }
            Write::ReadUpTo {
                channel_id,
                seen,
                collapsed_threads,
            } => {
                let first = first_after(&client, &channel_id, seen, collapsed_threads).await?;
                // Read further since, here or on another device: that stays.
                let member = client.my_channel_member(&channel_id).await?;
                if member.last_viewed_at > seen {
                    return Ok(None);
                }
                match first {
                    Some(post_id) => {
                        let unread = client
                            .set_post_unread(&user_id, &post_id, collapsed_threads)
                            .await?;
                        Some(Loaded::Unread(Box::new(unread)))
                    }
                    None => {
                        client.view_channel(&channel_id, "").await?;
                        None
                    }
                }
            }
            Write::Unread {
                post_id,
                collapsed_threads,
            } => {
                let unread = client
                    .set_post_unread(&user_id, &post_id, collapsed_threads)
                    .await?;
                Some(Loaded::Unread(Box::new(unread)))
            }
            Write::UnreadChannel {
                channel_id,
                collapsed_threads,
                after_ms,
            } => {
                let first = if after_ms > 0 {
                    first_after(&client, &channel_id, after_ms, collapsed_threads).await?
                } else {
                    None
                };
                let post_id = match first {
                    Some(post_id) => post_id,
                    None => {
                        let mut query = matty_api::PostsQuery::latest(30);
                        query.collapsed_threads = collapsed_threads;
                        let page = client.channel_posts(&channel_id, &query).await?;
                        let Some(post_id) = page.order.iter().find(|id| {
                            let post = page.posts.get(*id);
                            post.is_some_and(|post| counts(post, collapsed_threads))
                        }) else {
                            return Ok(None);
                        };
                        post_id.clone()
                    }
                };
                let post_id = &post_id;
                let unread = client
                    .set_post_unread(&user_id, post_id, collapsed_threads)
                    .await?;
                Some(Loaded::Unread(Box::new(unread)))
            }
            Write::React { reaction, add } => {
                let result = if add {
                    client
                        .add_reaction(&reaction.user_id, &reaction.post_id, &reaction.emoji_name)
                        .await
                        .map(|_| ())
                } else {
                    client
                        .remove_reaction(&reaction.user_id, &reaction.post_id, &reaction.emoji_name)
                        .await
                };
                if let Err(error) = result {
                    Some(Loaded::ReactFailed {
                        reaction: Box::new(reaction),
                        added: add,
                        error: told(action, &error),
                    })
                } else {
                    None
                }
            }
            Write::SaveDraft(draft) => {
                saved_at = client.save_draft(&draft).await?.update_at;
                None
            }
            Write::DeleteDraft {
                channel_id,
                root_id,
                ..
            } => {
                client.delete_draft(&user_id, &channel_id, &root_id).await?;
                None
            }
            Write::Browse { team_id } => {
                let public = pages(BROWSE_PAGES, |page| {
                    client.public_channels(&team_id, page, PAGE)
                });
                // Archived channels follow, marked by `delete_at`. A server
                // that hides them from users refuses the call, which leaves
                // the rest of the list.
                let archived = async {
                    let mut channels = Vec::new();
                    for page in 0..BROWSE_PAGES {
                        let archived = client.archived_channels(&team_id, page, PAGE);
                        let (batch, left_out) = matty_api::lenient::counted(archived).await;
                        let batch = match batch {
                            Ok(batch) => batch,
                            Err(error) => {
                                tracing::info!("no archived channels to browse: {error}");
                                break;
                            }
                        };
                        let last = batch.len() + left_out < PAGE as usize;
                        channels.extend(batch);
                        if last {
                            break;
                        }
                    }
                    channels
                };
                let (public, archived, mine) =
                    futures_util::future::join3(public, archived, client.my_channels(&team_id))
                        .await;
                let mut channels = public?;
                channels.extend(archived);
                // The private channels the user is in, for the Private
                // filter (#1010); public ones are listed above already.
                channels.extend(
                    mine?
                        .into_iter()
                        .filter(|channel| channel.kind == "P" && channel.delete_at == 0),
                );
                // The server refuses the whole count when one channel in it
                // is archived and the user isn't in it, and a list without
                // counts beats no list.
                let ids: Vec<String> = channels
                    .iter()
                    .filter(|channel| channel.delete_at == 0)
                    .map(|channel| channel.id.clone())
                    .collect();
                let members = if ids.is_empty() {
                    std::collections::HashMap::new()
                } else {
                    client
                        .channel_member_counts(&ids)
                        .await
                        .unwrap_or_else(|error| {
                            tracing::warn!(%error, "could not count channel members to browse");
                            std::collections::HashMap::new()
                        })
                };
                Some(Loaded::change(ChangeSet::Directory {
                    team_id,
                    channels: channels.into(),
                    members: Arc::new(members),
                }))
            }
            Write::People { team_id, everyone } => {
                let users = if everyone {
                    pages(PEOPLE_PAGES, |page| client.active_users(page, PAGE)).await?
                } else {
                    pages(PEOPLE_PAGES, |page| client.team_users(&team_id, page, PAGE)).await?
                };
                Some(Loaded::people(users, |users| ChangeSet::People {
                    team_id,
                    users,
                }))
            }
            Write::Search {
                id,
                team_id,
                asked,
                query,
                all_teams,
                cached,
            } => {
                use futures_util::StreamExt as _;

                let posts_fut = async {
                    if all_teams {
                        client.search_posts_everywhere(&query).await
                    } else {
                        client.search_posts(&team_id, &query).await
                    }
                };
                // The first page also finds files (#207); a server that
                // cannot search them still answers with its posts.
                let files_fut = async {
                    if query.page == 0 {
                        let found = if all_teams {
                            client.search_files_everywhere(&query).await
                        } else {
                            client.search_files(&team_id, &query).await
                        };
                        match found {
                            Ok(found) => found
                                .ordered()
                                .filter(|file| file.delete_at == 0)
                                .cloned()
                                .collect(),
                            Err(error) => {
                                tracing::warn!(%error, "file search failed");
                                Vec::new()
                            }
                        }
                    } else {
                        Vec::new()
                    }
                };
                let (results, files) = tokio::join!(posts_fut, files_fut);
                let results = match results {
                    Ok(results) => results,
                    Err(error) => {
                        let error = told(action, &error);
                        return Ok(Some(Loaded::SearchFailed { id, error }));
                    }
                };
                let posts: Vec<_> = results.list.ordered().cloned().collect();
                let missing: std::collections::HashSet<_> = posts
                    .iter()
                    .map(|post| &post.channel_id)
                    .filter(|id| !cached.contains(*id))
                    .cloned()
                    .collect();
                let mut channels: Vec<matty_api::models::Channel> = Vec::new();
                let mut fetched = futures_util::stream::iter(missing.into_iter().map(|id| {
                    let client = client.clone();
                    async move { client.channel(&id).await }
                }))
                .buffer_unordered(6);
                while let Some(outcome) = fetched.next().await {
                    match outcome {
                        Ok(channel) => channels.push(channel),
                        Err(error) => tracing::warn!(%error, "result's channel failed"),
                    }
                }
                Some(Loaded::Search {
                    id,
                    channels,
                    more: posts.len() >= query.per_page as usize,
                    posts,
                    terms: asked,
                    page: query.page,
                    files,
                })
            }
            Write::CreateCategory { team_id, category } => {
                client.create_category(&team_id, &category).await?;
                categories(&client, team_id).await?
            }
            Write::UpdateCategory { team_id, category } => {
                client
                    .update_categories(&team_id, std::slice::from_ref(&*category))
                    .await?;
                categories(&client, team_id).await?
            }
            Write::Fold { team_id, fold } => {
                match save_fold(&client, &user_id, team_id, &fold).await {
                    Ok(categories) => Some(Loaded::Folded {
                        fold,
                        categories: Some(Box::new(categories)),
                    }),
                    // Refused for good, it is not tried again.
                    Err(error) if refused(&error) => {
                        let _ = results.send(Loaded::Folded {
                            fold,
                            categories: None,
                        });
                        return Err(error);
                    }
                    // It lasts and goes with the next load: nothing to say.
                    Err(error) => {
                        tracing::debug!(%error, "a fold waits for the next load");
                        None
                    }
                }
            }
            Write::CategoryOrder { team_id, order } => {
                client.set_category_order(&team_id, &order).await?;
                categories(&client, team_id).await?
            }
            Write::DeleteCategory {
                team_id,
                category_id,
            } => {
                client.delete_category(&team_id, &category_id).await?;
                categories(&client, team_id).await?
            }
            Write::Preferences(preferences) => {
                let saved = client.save_preferences(&user_id, &preferences).await;
                match saved {
                    // What waited goes together, and one the server does not
                    // take is no reason to lose the rest.
                    Err(error) if refused(&error) && preferences.len() > 1 => {
                        let mut refusal = None;
                        for one in preferences {
                            let one = vec![one];
                            let saved = client.save_preferences(&user_id, &one).await;
                            match later(saved, one, false, &results) {
                                Ok(Some(unsent)) => drop(results.send(unsent)),
                                Ok(None) => {}
                                Err(error) => refusal = Some(error),
                            }
                        }
                        match refusal {
                            Some(error) => return Err(error),
                            None => None,
                        }
                    }
                    saved => later(saved, preferences, false, &results)?,
                }
            }
            Write::DeletePreferences(preferences) => {
                let removed = client.delete_preferences(&user_id, &preferences).await;
                later(removed, preferences, true, &results)?
            }
            Write::Listing(listing) => {
                let found: Result<_, ApiError> = async {
                    let list = match &listing {
                        crate::Listing::Saved => {
                            let (client, user_id) = (&client, &user_id);
                            let mut posts = pages(SAVED_PAGES, |page| async move {
                                let list = client.saved_posts(user_id, page, PAGE).await?;
                                Ok(list.ordered().cloned().collect())
                            })
                            .await?;
                            posts.sort_by_key(|post: &matty_api::models::Post| {
                                std::cmp::Reverse(post.create_at)
                            });
                            return Ok(posts);
                        }
                        crate::Listing::Pinned { channel_id } => {
                            client.pinned_posts(channel_id).await?
                        }
                        crate::Listing::EditHistory { post_id } => {
                            let versions = client.edit_history(post_id).await?;
                            let current = client.get_post(post_id).await?;
                            // The server lists the versions newest first.
                            return Ok(std::iter::once(current).chain(versions).collect());
                        }
                        crate::Listing::Mentions {
                            team_id,
                            terms,
                            page,
                        } => {
                            let mut query = SearchQuery::new(terms.clone());
                            query.is_or_search = true;
                            query.page = *page;
                            query.per_page = LISTING_PAGE;
                            let found = if team_id.is_empty() {
                                client.search_posts_everywhere(&query).await
                            } else {
                                client.search_posts(team_id, &query).await
                            };
                            found?.list
                        }
                        crate::Listing::Unreads {
                            channel_ids,
                            collapsed_threads,
                        } => {
                            use futures_util::StreamExt as _;

                            // In the digest's order: each channel's first few
                            // unread posts, oldest first.
                            let collapsed = *collapsed_threads;
                            let ids: Vec<String> =
                                channel_ids.iter().take(DIGEST_CHANNELS).cloned().collect();
                            let mut fetched =
                                futures_util::stream::iter(ids.into_iter().map(|channel_id| {
                                    let client = client.clone();
                                    let user_id = user_id.clone();
                                    async move {
                                        client
                                            .posts_around_unread(
                                                &user_id,
                                                &channel_id,
                                                0,
                                                DIGEST_POSTS,
                                                collapsed,
                                            )
                                            .await
                                    }
                                }))
                                .buffered(6);
                            let mut posts = Vec::new();
                            while let Some(result) = fetched.next().await {
                                let mut found: Vec<_> = result?.ordered().cloned().collect();
                                found.sort_by_key(|post| post.create_at);
                                posts.extend(found.into_iter().take(DIGEST_POSTS as usize));
                            }
                            return Ok(posts);
                        }
                    };
                    let mut posts: Vec<_> = list.ordered().cloned().collect();
                    posts.sort_by_key(|post| std::cmp::Reverse(post.create_at));
                    Ok(posts)
                }
                .await;
                Some(match found {
                    Ok(posts) => Loaded::Listing { listing, posts },
                    // Unreachable: the cache answers what it can.
                    Err(error) if unreachable(&error) && !listing.is_later_page() => {
                        Loaded::ListingOffline(listing)
                    }
                    Err(error) => return Err(error),
                })
            }
            Write::Asked(request) => request.run(&client, &user_id, &results).await?,
        })
    }
    .await;
    if let Some((channel_id, root_id, at)) = draft {
        let _ = results.send(Loaded::DraftTold {
            channel_id,
            root_id,
            at,
            // One the server refuses for good is not told again either.
            done: outcome.as_ref().err().is_none_or(refused),
            saved_at,
        });
    }
    let message = match outcome {
        Ok(Some(message)) => message,
        Ok(None) => return,
        Err(error) => {
            let later = !refused(&error);
            let error = told(action, &error);
            if later && !reads.is_empty() {
                let _ = results.send(Loaded::ReadUnsent(reads));
            }
            if later && waits {
                return;
            }
            Loaded::WriteFailed {
                action,
                target,
                error,
            }
        }
    };
    let _ = results.send(message);
}

/// Whether a post counts as unread. System messages such as joins do not,
/// nor do replies with collapsed threads.
fn counts(post: &matty_api::models::Post, collapsed_threads: bool) -> bool {
    !post.kind.starts_with("system_")
        && post.delete_at == 0
        && (!collapsed_threads || post.root_id.is_empty())
}

/// The first post in a channel after a time that counts as unread.
async fn first_after(
    client: &Client,
    channel_id: &str,
    after_ms: i64,
    collapsed_threads: bool,
) -> Result<Option<String>, ApiError> {
    let query = matty_api::PostsQuery::since(after_ms).collapsed_threads(collapsed_threads);
    let page = client.channel_posts(channel_id, &query).await?;
    Ok(page
        .posts
        .into_values()
        .filter(|post| post.create_at > after_ms && counts(post, collapsed_threads))
        .min_by_key(|post| post.create_at)
        .map(|post| post.id))
}

/// Whether the server no longer has the scheduled message `id`.
async fn is_not_scheduled(client: &Client, id: &str) -> Result<bool, ApiError> {
    let (teams, whole) = crate::load::whole(client.my_teams()).await?;
    if !whole {
        return Ok(false);
    }
    for (index, team) in teams.iter().enumerate() {
        let asked = client.scheduled_posts(&team.id, index == 0);
        let (posts, whole) = crate::load::whole(asked).await?;
        // One that did not decode may be it.
        if !whole || posts.iter().any(|post| post.id == id) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A paged list, up to `limit` pages of [`PAGE`]. A full first page asks for
/// the rest together, so a long list takes two round trips, not one a page.
pub(crate) async fn pages<T, F>(limit: u32, fetch: impl Fn(u32) -> F) -> Result<Vec<T>, ApiError>
where
    F: Future<Output = Result<Vec<T>, ApiError>>,
{
    use futures_util::StreamExt as _;

    // A page is the last by what the server sent: an element that did not
    // decode was sent all the same.
    let counted = |page| matty_api::lenient::counted(fetch(page));
    let (first, left_out) = counted(0).await;
    let mut all = first?;
    if all.len() + left_out < PAGE as usize {
        return Ok(all);
    }
    // In order, so whatever comes back for a page after the last is dropped.
    let mut rest = futures_util::stream::iter((1..limit).map(counted)).buffered(4);
    while let Some((batch, left_out)) = rest.next().await {
        let batch = batch?;
        let last = batch.len() + left_out < PAGE as usize;
        all.extend(batch);
        if last {
            break;
        }
    }
    Ok(all)
}

/// Why the server refused `action`, in words for the user (the whole error
/// goes to the log), or `None` when it could not be reached: the app says
/// the user is offline (#163).
pub(crate) fn told(action: &str, error: &ApiError) -> Option<String> {
    tracing::warn!(%error, action, "the server did not do what was asked");
    (!unreachable(error)).then(|| error.user_reason())
}

/// Whether the server refused for good: neither down, busy nor waiting for
/// the user to sign in again.
fn refused(error: &ApiError) -> bool {
    matches!(error, ApiError::Server { status, .. }
        if (400..500).contains(status) && !matches!(status, 401 | 408 | 429))
}

/// Whether the network is down or the request timed out.
fn unreachable(error: &ApiError) -> bool {
    matches!(error, ApiError::Network(_) | ApiError::Timeout)
}

/// A team's categories after a change to them, so the sidebar shows the
/// server's result without waiting for the socket.
async fn categories(client: &Client, team_id: String) -> Result<Option<Loaded>, ApiError> {
    let (categories, whole) = crate::load::whole(client.sidebar_categories(&team_id)).await?;
    Ok(Some(Loaded::Categories {
        team_id,
        categories,
        whole,
    }))
}

/// Saves a fold on top of the category as the server has it now, unless it
/// has the fold already, and gives the team's categories with it.
async fn save_fold(
    client: &Client,
    user_id: &str,
    team_id: String,
    fold: &matty_store::sidebar::Fold,
) -> Result<Loaded, ApiError> {
    let (mut categories, whole) = crate::load::whole(client.sidebar_categories(&team_id)).await?;
    let mut all = categories.categories.iter_mut();
    // Sent back without a channel that did not decode, the category would
    // lose it on the server.
    if whole
        && let Some(category) = all.find(|category| category.id == fold.category_id)
        && category.collapsed != fold.collapsed
    {
        category.collapsed = fold.collapsed;
        user_id.clone_into(&mut category.user_id);
        client
            .update_categories(&team_id, std::slice::from_ref(category))
            .await?;
    }
    Ok(Loaded::Categories {
        team_id,
        categories,
        whole,
    })
}

/// Asks the server what a link names.
async fn resolve(client: &Client, query: &crate::LinkQuery) -> Result<crate::LinkAnswer, ApiError> {
    use crate::{LinkAnswer, LinkQuery};
    Ok(match query {
        LinkQuery::Post { post_id } => {
            let post = client.get_post(post_id).await?;
            LinkAnswer::Post {
                channel: Arc::new(client.channel(&post.channel_id).await?),
                root_id: post.root_id,
            }
        }
        LinkQuery::Channel { team_id, name } => {
            LinkAnswer::Channel(Arc::new(client.channel_by_name(team_id, name).await?))
        }
        LinkQuery::User { username } => {
            let users = client
                .users_by_usernames(std::slice::from_ref(username))
                .await?;
            let user = users.into_iter().next().ok_or(ApiError::Server {
                status: 404,
                id: "store.sql_user.missing".into(),
                message: "no such user".into(),
                request_id: None,
            })?;
            LinkAnswer::User(Arc::new(user))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Page 0 is full with one element that does not decode; page 1 ends it.
    #[tokio::test]
    async fn an_odd_element_on_a_full_page_does_not_end_the_list_there() {
        let page = |page: u32| async move {
            let mut sent: Vec<serde_json::Value> = match page {
                0 => (0..PAGE).map(serde_json::Value::from).collect(),
                1 => vec![7.into()],
                _ => Vec::new(),
            };
            if page == 0 {
                sent[17] = "odd".into();
            }
            matty_api::lenient::from_value::<Vec<u32>>(&sent.into())
                .map_err(|error| ApiError::Decode(error.to_string()))
        };
        let all = pages(5, page).await.unwrap_or_default();
        assert_eq!(all.len(), PAGE as usize - 1 + 1);
        assert_eq!(all.last(), Some(&7));
    }

    /// A try to delete the copy of a message sent early may come through
    /// without an answer, and the next one is refused then. Only the list says
    /// whether the server still sends it.
    #[tokio::test]
    async fn a_scheduled_copy_that_is_gone_counts_as_deleted() {
        use serde_json::json;
        use wiremock::{Mock, MockServer, ResponseTemplate, matchers::method, matchers::path};

        for (listed, gone) in [(json!({}), true), (json!({"t1": [{"id": "s1"}]}), false)] {
            let server = MockServer::start().await;
            let answers = [
                (
                    "DELETE",
                    "posts/schedule/s1",
                    500,
                    json!({"message": "No."}),
                ),
                ("GET", "users/me/teams", 200, json!([{"id": "t1"}])),
                ("GET", "posts/scheduled/team/t1", 200, listed),
            ];
            for (verb, at, status, body) in answers {
                Mock::given(method(verb))
                    .and(path(format!("/api/v4/{at}")))
                    .respond_with(ResponseTemplate::new(status).set_body_json(body))
                    .mount(&server)
                    .await;
            }
            for again in [false, true] {
                let client = Client::new(server.uri()).unwrap().with_token("t");
                let (results, mut loaded) = tokio::sync::mpsc::unbounded_channel();
                let id = "s1".to_owned();
                run(
                    client,
                    "me".into(),
                    Write::DeleteScheduled { id, again },
                    results,
                )
                .await;
                let removed = matches!(loaded.recv().await, Some(Loaded::Scheduled(_)));
                assert_eq!(removed, again && gone);
            }
        }
    }

    fn draft(message: &str) -> Draft {
        Draft {
            channel_id: "c1".into(),
            root_id: "r1".into(),
            message: message.into(),
            ..Draft::default()
        }
    }

    #[test]
    fn drafts_stay_local_unless_the_server_syncs_them() {
        assert!(draft_write(false, draft("hi")).is_none());
        assert!(draft_write(false, draft("")).is_none());
        assert!(matches!(
            draft_write(true, draft("hi")),
            Some(Write::SaveDraft(saved)) if saved.message == "hi"
        ));
        assert!(matches!(
            draft_write(true, draft("")),
            Some(Write::DeleteDraft { channel_id, root_id, .. }) if channel_id == "c1" && root_id == "r1"
        ));
        let with_file = Draft {
            file_ids: vec!["f1".into()],
            ..draft("")
        };
        assert!(matches!(
            draft_write(true, with_file),
            Some(Write::SaveDraft(_))
        ));
    }
}
