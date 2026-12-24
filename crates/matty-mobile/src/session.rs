//! The open workspace: what the sync engine reported last, and the rows made
//! from it.
//!
//! Naming, unread and grouping rules here are small versions of the desktop
//! app's (`matty-app/src/live.rs`). They move to a crate both apps share; see
//! `docs/mobile.md`.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use matty_api::models::{Post, User};
use matty_store::posts::ThreadSummary;
use matty_store::sidebar::{SidebarChannel, SidebarSection};
use matty_sync::{ChangeSet, Command, Listing, Picture, SyncHandle};

use crate::api::rows::{
    ActivityKind, ActivityRow, ChannelKind, ChannelRow, ChannelSection, CoreEvent, ImageTile,
    Person, PostRow, ReactionChip, TeamTab,
};
use crate::text;

/// The demo workspace the web demo also opens.
const DEMO: &[u8] = include_bytes!("../../matty-web/demo/demo.sqlite");

/// Messages by one person this close together share one header.
const SAME_GROUP_MS: i64 = 5 * 60_000;

/// "Everything is read": no message is newer.
const ALL_READ: i64 = i64::MAX;

static SESSION: Mutex<Option<Arc<Session>>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The open workspace. Panics when there is none, which Dart sees as an
/// exception.
pub fn session() -> Arc<Session> {
    lock(&SESSION).clone().expect("open a workspace first")
}

/// Opens the demo workspace and calls `emit` with every change, until it
/// returns `false`.
pub fn open_demo(emit: impl FnMut(CoreEvent) -> bool + Send + 'static) -> Result<(), String> {
    let (sync, account) = matty_sync::spawn_demo(DEMO)
        .map_err(|error| error.to_string())?
        .ok_or("the demo workspace is not a demo snapshot")?;
    let me = Person {
        id: account.user_id,
        username: account.username,
        name: account.display_name,
    };
    open(sync, me, emit)
}

fn open(
    sync: SyncHandle,
    me: Person,
    mut emit: impl FnMut(CoreEvent) -> bool + Send + 'static,
) -> Result<(), String> {
    let changes = sync.subscribe();
    let session = Arc::new(Session {
        changes: changes.clone(),
        state: Mutex::new(State {
            sync: sync.clone(),
            me,
            team: String::new(),
            teams: Vec::new(),
            sidebars: HashMap::new(),
            users: HashMap::new(),
            posts: HashMap::new(),
            threads: HashMap::new(),
            read_until: HashMap::new(),
            mentions: Arc::default(),
            followed: Followed::default(),
            custom_emoji: HashMap::new(),
            saved: HashSet::new(),
            avatars_asked: HashSet::new(),
        }),
        sync,
    });
    std::thread::Builder::new()
        .name("matty-mobile".into())
        .spawn({
            let session = session.clone();
            move || {
                while let Ok(change) = changes.recv_blocking() {
                    // Changes come in bursts; draw once for each burst.
                    let mut burst = vec![change];
                    while let Ok(more) = changes.try_recv() {
                        burst.push(more);
                    }
                    let events = lock(&session.state).apply(burst);
                    for event in events {
                        if !emit(event) {
                            return;
                        }
                    }
                }
            }
        })
        .map_err(|error| error.to_string())?;
    session.send(Command::ShowCache);
    // Ends the thread of the workspace that was open, and with it its engine.
    if let Some(old) = lock(&SESSION).replace(session) {
        old.changes.close();
    }
    Ok(())
}

/// An open workspace.
pub struct Session {
    sync: SyncHandle,
    changes: async_channel::Receiver<ChangeSet>,
    state: Mutex<State>,
}

impl Session {
    /// Hands the sync engine something to do.
    pub fn send(&self, command: Command) {
        self.sync.send(command);
    }

    pub fn show_team(&self, team_id: String) {
        lock(&self.state).show_team(team_id);
        self.send(Command::ShowCache);
    }

    pub fn open_channel(&self, channel_id: String) {
        {
            // The "New messages" line stays where it was when the channel
            // opened, although opening it marks it read.
            let mut state = lock(&self.state);
            let read_until = state
                .channel(&channel_id)
                .filter(|channel| channel.unreads.messages > 0)
                .map_or(ALL_READ, |channel| channel.last_viewed_at);
            state.read_until.insert(channel_id.clone(), read_until);
        }
        self.send(Command::OpenChannel {
            channel_id: channel_id.clone(),
        });
        self.send(Command::ViewChannel {
            channel_id,
            prev_channel_id: String::new(),
        });
    }

    pub fn close_channel(&self, channel_id: String) {
        lock(&self.state).posts.remove(&channel_id);
        self.send(Command::CloseChannel { channel_id });
    }

    pub fn open_thread(&self, root_id: String) {
        self.send(Command::OpenThread {
            root_id: root_id.clone(),
        });
        let state = lock(&self.state);
        let summary = state.followed.threads.iter().find(|t| t.id == root_id);
        if summary.is_some_and(|thread| thread.unread_replies > 0) {
            self.send(Command::ReadThread {
                team_id: state.team.clone(),
                root_id,
            });
        }
    }

    pub fn close_thread(&self, root_id: String) {
        lock(&self.state).threads.remove(&root_id);
        self.send(Command::CloseThread { root_id });
    }
}

/// The open team's followed threads, latest reply first.
#[derive(Default)]
struct Followed {
    threads: Arc<[ThreadSummary]>,
    /// Their first messages and newest replies, where the phone has them.
    roots: Arc<[Post]>,
    newest: Arc<[Post]>,
}

struct State {
    sync: SyncHandle,
    me: Person,
    team: String,
    teams: Vec<TeamTab>,
    /// Each team's sections by team id.
    sidebars: HashMap<String, Arc<[SidebarSection]>>,
    users: HashMap<String, User>,
    /// Open channels' messages by channel id.
    posts: HashMap<String, Arc<[Post]>>,
    /// Open threads' messages by their first message's id.
    threads: HashMap<String, Arc<[Post]>>,
    /// Where each open channel's "New messages" line goes.
    read_until: HashMap<String, i64>,
    /// The open team's messages that mention the user, newest first.
    mentions: Arc<[Post]>,
    followed: Followed,
    /// Custom emoji names by id.
    custom_emoji: HashMap<String, String>,
    /// Ids of the messages the user saved.
    saved: HashSet<String>,
    avatars_asked: HashSet<String>,
}

impl State {
    fn channel(&self, id: &str) -> Option<&SidebarChannel> {
        self.sidebars
            .values()
            .flat_map(|sections| sections.iter())
            .flat_map(|section| &section.channels)
            .find(|channel| channel.id == id)
    }

    /// Makes `team_id` the open team and asks for its Activity.
    fn show_team(&mut self, team_id: String) {
        if !self.team.is_empty() {
            self.sync.send(Command::CloseThreadList {
                team_id: std::mem::take(&mut self.team),
            });
        }
        self.mentions = Arc::default();
        self.followed = Followed::default();
        self.team = team_id;
        self.sync.send(Command::OpenThreadList {
            team_id: self.team.clone(),
        });
        self.ask_mentions();
    }

    fn ask_mentions(&self) {
        self.sync.send(Command::LoadListing(Listing::Mentions {
            team_id: self.team.clone(),
            terms: format!("@{}", self.me.username),
        }));
    }

    /// Takes in what the engine reported and returns what to draw again.
    /// To show something new, handle its `ChangeSet` here.
    fn apply(&mut self, burst: Vec<ChangeSet>) -> Vec<CoreEvent> {
        let mut events = Vec::new();
        let mut home = false;
        let mut activity = false;
        let mut names = false;
        let mut saved = false;
        let mut channels = HashSet::new();
        let mut threads = HashSet::new();
        for change in burst {
            match change {
                ChangeSet::Sidebar { team_id, sections } => {
                    self.sidebars.insert(team_id, sections);
                    home = true;
                }
                ChangeSet::Unreads { teams } => {
                    if let Some(first) = teams.first().filter(|_| self.team.is_empty()) {
                        self.show_team(first.id.clone());
                    }
                    self.teams = teams
                        .iter()
                        .map(|team| TeamTab {
                            id: team.id.clone(),
                            name: team.display_name.clone(),
                            unread: team.has_unreads,
                            mentions: team.mentions as i32,
                        })
                        .collect();
                    home = true;
                }
                ChangeSet::Users(users) => {
                    for user in users.iter() {
                        self.users.insert(user.id.clone(), user.clone());
                    }
                    names = true;
                }
                ChangeSet::CustomEmoji(emoji) => {
                    for emoji in emoji.iter() {
                        self.custom_emoji
                            .insert(emoji.id.clone(), emoji.name.clone());
                        self.sync.send(Command::LoadPicture {
                            picture: Picture::Emoji,
                            id: emoji.id.clone(),
                            version: Some(emoji.update_at),
                        });
                    }
                    names = true;
                }
                ChangeSet::Saved(ids) => {
                    self.saved = ids.iter().cloned().collect();
                    saved = true;
                }
                ChangeSet::Listing {
                    listing: Listing::Mentions { team_id, .. },
                    posts,
                } if team_id == self.team => {
                    self.mentions = posts;
                    activity = true;
                }
                ChangeSet::ThreadList {
                    team_id,
                    threads,
                    roots,
                    newest,
                    ..
                } if team_id == self.team => {
                    self.followed = Followed {
                        threads,
                        roots,
                        newest,
                    };
                    activity = true;
                }
                ChangeSet::Arrived(arrived)
                    if arrived.mentioned && arrived.post.user_id != self.me.id =>
                {
                    self.ask_mentions();
                }
                ChangeSet::Posts { channel_id, posts } => {
                    self.posts.insert(channel_id.clone(), posts);
                    channels.insert(channel_id);
                }
                ChangeSet::Thread { root_id, posts, .. } => {
                    self.threads.insert(root_id.clone(), posts);
                    threads.insert(root_id);
                }
                ChangeSet::Picture {
                    picture,
                    id,
                    image: Some((bytes, _)),
                    ..
                } => {
                    let bytes = bytes.to_vec();
                    match picture {
                        Picture::Avatar => events.push(CoreEvent::Avatar { user_id: id, bytes }),
                        Picture::Emoji => {
                            if let Some(name) = self.custom_emoji.get(&id).cloned() {
                                events.push(CoreEvent::CustomEmoji { name, bytes });
                            }
                        }
                        _ => {}
                    }
                }
                ChangeSet::Image { file_id, bytes, .. } => events.push(CoreEvent::Image {
                    file_id,
                    bytes: bytes.to_vec(),
                }),
                _ => {}
            }
        }
        if names {
            // A name or an emoji can be anywhere.
            home = true;
        }
        if names || saved {
            channels = self.posts.keys().cloned().collect();
            threads = self.threads.keys().cloned().collect();
        }
        if home {
            events.push(self.home());
        }
        // Reading a channel or learning a name changes these rows too.
        if home || activity {
            events.push(self.activity());
        }
        for id in channels {
            if let Some(posts) = self.posts.get(&id).cloned() {
                let read_until = self.read_until.get(&id).copied().unwrap_or(ALL_READ);
                let roots = posts.iter().filter(|post| post.root_id.is_empty());
                let posts = self.rows(roots, read_until);
                events.push(CoreEvent::Channel { id, posts });
            }
        }
        for root_id in threads {
            if let Some(posts) = self.threads.get(&root_id).cloned() {
                let posts = self.rows(posts.iter(), ALL_READ);
                events.push(CoreEvent::Thread { root_id, posts });
            }
        }
        events
    }

    fn ask_avatar(&mut self, user_id: &str) {
        if self.avatars_asked.insert(user_id.to_owned()) {
            self.sync.send(Command::LoadPicture {
                picture: Picture::Avatar,
                id: user_id.to_owned(),
                version: None,
            });
        }
    }

    fn home(&mut self) -> CoreEvent {
        let me = self.me.id.clone();
        self.ask_avatar(&me);
        // Direct messages can be listed under the open team or under none.
        let mut listed = Vec::new();
        for team in [self.team.as_str(), ""] {
            listed.extend(
                self.sidebars
                    .get(team)
                    .into_iter()
                    .flat_map(|s| s.iter().cloned()),
            );
        }
        let mut seen = HashSet::new();
        listed.retain(|s| !s.channels.is_empty() && seen.insert(s.id.clone()));
        let mut messages: Vec<ChannelRow> = listed
            .iter()
            .flat_map(|section| &section.channels)
            .filter(|channel| matches!(channel.kind.as_str(), "D" | "G"))
            .map(|channel| self.channel_row(channel))
            .collect();
        messages.sort_by_key(|row| std::cmp::Reverse(row.last_post_at));
        let sections = listed
            .iter()
            .filter(|section| section.kind != "direct_messages")
            .map(|section| ChannelSection {
                id: section.id.clone(),
                title: section.display_name.clone(),
                channels: section
                    .channels
                    .iter()
                    .map(|c| self.channel_row(c))
                    .collect(),
            })
            .collect();
        CoreEvent::Home {
            me: self.me.clone(),
            teams: self.teams.clone(),
            team_id: self.team.clone(),
            sections,
            messages,
        }
    }

    fn activity(&mut self) -> CoreEvent {
        let mut rows = Vec::new();
        let mut mentions = 0;
        let mut mentioned = HashSet::new();
        let followed = self.followed.threads.clone();
        for post in self.mentions.clone().iter() {
            if post.user_id == self.me.id || post.delete_at != 0 {
                continue;
            }
            let thread = followed.iter().find(|thread| thread.id == post.root_id);
            let Some(channel) = self.channel(&post.channel_id).cloned() else {
                continue;
            };
            let read_until = thread.map_or(channel.last_viewed_at, |t| t.last_viewed_at);
            let unread = post.create_at > read_until;
            mentions += i32::from(unread);
            mentioned.insert(post.id.clone());
            rows.push(self.activity_row(ActivityKind::Mention, post, &channel, unread));
        }
        let find = |posts: &Arc<[Post]>, is: &dyn Fn(&Post) -> bool| {
            posts.iter().find(|post| is(post)).cloned()
        };
        for thread in followed.iter() {
            let Some(channel) = self.channel(&thread.channel_id).cloned() else {
                continue;
            };
            let root = find(&self.followed.roots, &|post| post.id == thread.id);
            let newest = find(&self.followed.newest, &|post| {
                post.root_id == thread.id && post.create_at >= thread.last_reply_at
            });
            let started = root.as_ref().is_some_and(|r| r.user_id == self.me.id);
            let (kind, post) = match (newest, root) {
                (Some(reply), _) if started => (ActivityKind::ReplyToMe, reply),
                (Some(reply), _) => (ActivityKind::Reply, reply),
                (None, Some(root)) => (ActivityKind::Thread, root),
                (None, None) => continue,
            };
            // A reply that mentions the user is listed once, as a mention.
            if mentioned.contains(&post.id) {
                continue;
            }
            let mut row = self.activity_row(kind, &post, &channel, thread.unread_replies > 0);
            row.root_id = thread.id.clone();
            row.in_thread = true;
            row.at = thread.last_reply_at;
            rows.push(row);
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.at));
        CoreEvent::Activity { rows, mentions }
    }

    fn activity_row(
        &mut self,
        kind: ActivityKind,
        post: &Post,
        channel: &SidebarChannel,
        unread: bool,
    ) -> ActivityRow {
        self.ask_avatar(&post.user_id);
        let blocks = text::blocks(&post.message, &self.me.username, &|name| {
            self.is_custom_emoji(name)
        });
        let author = self.users.get(&post.user_id).cloned();
        let author = author.as_ref();
        let name = author.map_or_else(String::new, display_name);
        ActivityRow {
            kind,
            post_id: post.id.clone(),
            root_id: post.root_id.clone(),
            channel: self.channel_row(channel),
            user_id: post.user_id.clone(),
            first_name: match author.map(|user| user.first_name.trim()) {
                Some("") | None => name.clone(),
                Some(first) => first.to_owned(),
            },
            author: name,
            mine: post.user_id == self.me.id,
            at: post.create_at,
            unread,
            in_thread: !post.root_id.is_empty(),
            spans: text::one_line(blocks),
        }
    }

    fn channel_row(&mut self, channel: &SidebarChannel) -> ChannelRow {
        if let Some(user_id) = &channel.dm_user_id {
            self.ask_avatar(user_id);
        }
        ChannelRow {
            id: channel.id.clone(),
            kind: match channel.kind.as_str() {
                "D" => ChannelKind::Direct,
                "G" => ChannelKind::Group,
                "P" => ChannelKind::Private,
                _ => ChannelKind::Public,
            },
            name: match &channel.dm_user {
                Some(user) => display_name(user),
                None => channel.display_name.clone(),
            },
            unread: channel.unreads.messages > 0 && !channel.muted,
            mentions: channel.unreads.mentions as i32,
            muted: channel.muted,
            last_post_at: channel.last_post_at,
            user_id: channel.dm_user_id.clone(),
        }
    }

    fn rows<'a>(&mut self, posts: impl Iterator<Item = &'a Post>, read_until: i64) -> Vec<PostRow> {
        let mut rows: Vec<PostRow> = Vec::new();
        let mut line_placed = false;
        for post in posts.filter(|post| post.delete_at == 0) {
            self.ask_avatar(&post.user_id);
            let mine = post.user_id == self.me.id;
            let first_unread = !line_placed && !mine && post.create_at > read_until;
            line_placed |= first_unread;
            let system = post.kind.starts_with("system_");
            let continues = !first_unread
                && !system
                && rows.last().is_some_and(|above| {
                    !above.system
                        && above.user_id == post.user_id
                        && post.create_at - above.created_at < SAME_GROUP_MS
                });
            rows.push(PostRow {
                id: post.id.clone(),
                user_id: post.user_id.clone(),
                author: self
                    .users
                    .get(&post.user_id)
                    .map_or_else(String::new, display_name),
                mine,
                created_at: post.create_at,
                continues,
                first_unread,
                edited: post.edit_at != 0,
                sending: post.id == post.pending_post_id,
                system,
                saved: self.saved.contains(&post.id),
                source: post.message.clone(),
                blocks: text::blocks(&post.message, &self.me.username, &|name| {
                    self.is_custom_emoji(name)
                }),
                reactions: self.reactions(post),
                images: post
                    .metadata
                    .files
                    .iter()
                    .filter(|file| file.mime_type.starts_with("image/"))
                    .map(|file| ImageTile {
                        file_id: file.id.clone(),
                        name: file.name.clone(),
                        width: file.width as i32,
                        height: file.height as i32,
                    })
                    .collect(),
                has_more: post
                    .metadata
                    .files
                    .iter()
                    .any(|file| !file.mime_type.starts_with("image/"))
                    || post
                        .props
                        .get("attachments")
                        .and_then(|cards| cards.as_array())
                        .is_some_and(|cards| !cards.is_empty()),
                replies: post.reply_count as i32,
                last_reply_at: post.last_reply_at,
            });
        }
        rows
    }

    fn reactions(&self, post: &Post) -> Vec<ReactionChip> {
        let mut chips: Vec<ReactionChip> = Vec::new();
        for reaction in &post.metadata.reactions {
            let mine = reaction.user_id == self.me.id;
            match chips
                .iter_mut()
                .find(|chip| chip.name == reaction.emoji_name)
            {
                Some(chip) => {
                    chip.count += 1;
                    chip.mine |= mine;
                }
                None => chips.push(ReactionChip {
                    name: reaction.emoji_name.clone(),
                    emoji: text::emoji(&reaction.emoji_name)
                        .unwrap_or_default()
                        .to_owned(),
                    custom: self.is_custom_emoji(&reaction.emoji_name),
                    count: 1,
                    mine,
                }),
            }
        }
        chips
    }

    fn is_custom_emoji(&self, name: &str) -> bool {
        self.custom_emoji.values().any(|custom| custom == name)
    }
}

/// Full name, or the username of someone without one.
fn display_name(user: &User) -> String {
    let full = format!("{} {}", user.first_name, user.last_name);
    match full.trim() {
        "" => user.username.clone(),
        full => full.to_owned(),
    }
}
