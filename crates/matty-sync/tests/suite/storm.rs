//! The engine against a server that behaves like Mattermost and a network that
//! does not behave: answers cross events, requests and sockets drop, and the
//! app is killed. Whatever happens, once it is quiet the cache holds what the
//! server does, and each message the user wrote is there once, in order.
//!
//! `STORMS=200 STORM_FROM=1000 cargo test -p matty-sync --test suite storm::`
//! runs more of them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt as _, StreamExt as _};
use matty_api::Client;
use matty_store::{Store, posts, sidebar};
use matty_sync::{ChangeSet, Command, Connection, SyncHandle};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use crate::common::{ME, fixture};

const CHANNELS: [&str; 4] = ["c0", "c1", "c2", "dm"];

/// Numbers that look random and come again with the same seed.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % sides
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.roll(100) < percent
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.roll(from.len() as u64) as usize]
    }
}

#[derive(Clone, Default)]
struct Posted {
    id: String,
    channel: String,
    root: String,
    user: String,
    message: String,
    kind: String,
    pending: String,
    create_at: i64,
    update_at: i64,
    edit_at: i64,
    delete_at: i64,
    mentions_me: bool,
}

#[derive(Clone, Default)]
struct Counts {
    total: i64,
    total_root: i64,
    last_post_at: i64,
    last_root_post_at: i64,
    // The user's membership.
    msg: i64,
    msg_root: i64,
    mentions: i64,
    mentions_root: i64,
    viewed_at: i64,
    updated_at: i64,
}

/// One WebSocket connection, and every event the server made since it began.
struct Socket {
    id: String,
    /// How many events it had when it dropped.
    dropped_at: usize,
    events: Vec<Value>,
    live: Option<mpsc::UnboundedSender<Value>>,
}

struct Server {
    dice: Dice,
    collapsed: bool,
    clock: i64,
    posts: Vec<Posted>,
    channels: BTreeMap<String, Counts>,
    drafts: BTreeMap<(String, String), Value>,
    /// Followed threads: when each was last read.
    threads: BTreeMap<String, i64>,
    socket: Option<Socket>,
    sockets: usize,
    /// Who may ask: a killed app's requests go nowhere.
    token: String,
    /// The network is down.
    down: bool,
    /// In percent, how often something goes wrong with a request.
    trouble: u64,
    /// How long an answer may take, in milliseconds.
    slow: u64,
    /// The server remembers what was sent under which pending id.
    sent: HashMap<String, String>,
    log: Vec<String>,
    born: Instant,
}

type World = Arc<Mutex<Server>>;

fn lock(world: &World) -> MutexGuard<'_, Server> {
    world.lock().unwrap_or_else(|error| error.into_inner())
}

fn wall() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

impl Server {
    fn now(&mut self) -> i64 {
        self.clock = (self.clock + 1).max(wall());
        self.clock
    }

    fn note(&mut self, what: String) {
        let at = self.born.elapsed().as_millis();
        self.log.push(format!("{at:>6} {what}"));
    }

    fn emit(&mut self, event: &str, data: Value, channel: &str) {
        let Some(socket) = &mut self.socket else {
            return;
        };
        let value = json!({"event": event, "data": data, "seq": socket.events.len() + 1,
            "broadcast": {"channel_id": channel, "team_id": "", "user_id": ""}});
        socket.events.push(value.clone());
        let heard = socket
            .live
            .as_ref()
            .is_some_and(|live| live.send(value).is_ok());
        let line = format!(
            "event {event} {channel} {} heard={heard}",
            brief(&data.to_string())
        );
        self.note(line);
    }

    fn replies(&self, root: &str) -> Vec<&Posted> {
        let all = self.posts.iter();
        all.filter(|p| p.root == root && p.delete_at == 0).collect()
    }

    fn json(&self, post: &Posted) -> Value {
        let root = if post.root.is_empty() {
            &post.id
        } else {
            &post.root
        };
        let replies = self.replies(root);
        json!({
            "id": post.id, "channel_id": post.channel, "root_id": post.root,
            "user_id": post.user, "message": post.message, "type": post.kind,
            "create_at": post.create_at, "update_at": post.update_at,
            "edit_at": post.edit_at, "delete_at": post.delete_at,
            "reply_count": replies.len(),
            "last_reply_at": replies.iter().map(|p| p.create_at).max().unwrap_or(0),
            "metadata": {}, "props": {},
        })
    }

    fn list(&self, order: &[&Posted], all: &[&Posted]) -> Value {
        let mut list: BTreeMap<String, Value> = BTreeMap::new();
        for post in order.iter().chain(all) {
            list.insert(post.id.clone(), self.json(post));
            if let Some(root) = self.posts.iter().find(|p| p.id == post.root)
                && root.delete_at == 0
            {
                list.insert(root.id.clone(), self.json(root));
            }
        }
        let ids: Vec<&str> = order.iter().map(|p| p.id.as_str()).collect();
        json!({"order": ids, "posts": list})
    }

    /// A channel's posts that are not deleted, oldest first.
    fn visible(&self, channel: &str, roots: bool) -> Vec<&Posted> {
        let mut found: Vec<&Posted> = self
            .posts
            .iter()
            .filter(|p| p.channel == channel && p.delete_at == 0)
            .filter(|p| !roots || p.root.is_empty())
            .collect();
        found.sort_by_key(|p| p.create_at);
        found
    }

    /// `visible[from..to]` as a page, newest first.
    fn page(&self, visible: &[&Posted], from: usize, to: usize) -> Value {
        let order: Vec<&Posted> = visible[from..to].iter().rev().copied().collect();
        let mut page = self.list(&order, &[]);
        let id = |at: Option<usize>| {
            at.and_then(|at| visible.get(at))
                .map_or("", |p| p.id.as_str())
        };
        page["prev_post_id"] = id(from.checked_sub(1)).into();
        page["next_post_id"] = id(Some(to)).into();
        page
    }

    fn channel(&self, id: &str) -> Value {
        let c = &self.channels[id];
        let dm = id == "dm";
        json!({"id": id, "team_id": if dm { "" } else { "t1" }, "type": if dm { "D" } else { "O" },
            "name": if dm { "me__u2" } else { id }, "display_name": id, "create_at": 1, "update_at": 1,
            "total_msg_count": c.total, "total_msg_count_root": c.total_root,
            "last_post_at": c.last_post_at, "last_root_post_at": c.last_root_post_at})
    }

    fn member(&self, id: &str) -> Value {
        let c = &self.channels[id];
        json!({"channel_id": id, "user_id": ME, "roles": "channel_user",
            "msg_count": c.msg, "msg_count_root": c.msg_root, "mention_count": c.mentions,
            "mention_count_root": c.mentions_root, "last_viewed_at": c.viewed_at,
            "last_update_at": c.updated_at, "notify_props": {"mark_unread": "all"}})
    }

    fn thread(&self, root: &str) -> Value {
        let post = self.posts.iter().find(|p| p.id == root).unwrap();
        let replies = self.replies(root);
        let viewed = self.threads.get(root).copied().unwrap_or(0);
        let unread = replies.iter().filter(|p| p.create_at > viewed);
        json!({"id": root, "reply_count": replies.len(),
            "last_reply_at": replies.iter().map(|p| p.create_at).max().unwrap_or(0),
            "last_viewed_at": viewed, "participants": [], "post": self.json(post),
            "unread_replies": unread.clone().count(),
            "unread_mentions": unread.filter(|p| p.mentions_me).count(),
            "delete_at": post.delete_at})
    }

    /// Reads channels, as the server does, and returns the event's data.
    fn view(&mut self, channels: &[&str]) -> Value {
        let mut times = serde_json::Map::new();
        for id in channels {
            let c = self.channels.get_mut(*id).unwrap();
            c.msg = c.msg.max(c.total);
            c.msg_root = c.msg_root.max(c.total_root);
            (c.mentions, c.mentions_root) = (0, 0);
            c.viewed_at = c.viewed_at.max(c.last_post_at);
            c.updated_at = c.viewed_at;
            times.insert((*id).into(), c.last_post_at.into());
        }
        json!({"channel_times": times})
    }
}

fn brief(text: &str) -> String {
    text.chars().take(150).collect()
}

async fn pause(world: &World, most: u64) {
    let wait = lock(world).dice.roll(most + 1);
    if wait > 0 {
        tokio::time::sleep(Duration::from_millis(wait)).await;
    }
}

/// Sends an event a little later than what it tells of, as the server does.
fn emit_later(world: &World, most: u64, event: &'static str, data: Value, channel: &str) {
    let (world, channel) = (world.clone(), channel.to_owned());
    tokio::spawn(async move {
        pause(&world, most).await;
        lock(&world).emit(event, data, &channel);
    });
}

/// Someone posts. The post and the channel's count come first, then the
/// mention, then the event.
async fn create(world: &World, new: Posted) -> Posted {
    let (post, lag) = {
        let mut server = lock(world);
        let at = server.now();
        let post = Posted {
            id: format!("p{at}"),
            create_at: at,
            update_at: at,
            ..new
        };
        if !post.pending.is_empty() {
            server.sent.insert(post.pending.clone(), post.id.clone());
        }
        let counts = server.channels.get_mut(&post.channel).unwrap();
        let root = i64::from(post.root.is_empty());
        if post.kind != "system_join_channel" {
            counts.total += 1;
            counts.total_root += root;
        }
        counts.last_post_at = at;
        if root == 1 {
            counts.last_root_post_at = at;
        }
        if let Some(root) = server.posts.iter_mut().find(|p| p.id == post.root) {
            root.update_at = at;
        }
        server.posts.push(post.clone());
        server.note(format!(
            "post {} {} by {} root={} mention={} {}",
            post.id, post.channel, post.user, post.root, post.mentions_me, post.message
        ));
        let lag = if server.dice.chance(20) { 40 } else { 4 };
        (post, lag)
    };
    pause(world, lag / 4).await;
    if post.mentions_me {
        let mut server = lock(world);
        let at = server.now();
        let counts = server.channels.get_mut(&post.channel).unwrap();
        counts.mentions += 1;
        counts.mentions_root += i64::from(post.root.is_empty());
        counts.updated_at = at;
    }
    let (mut data, thread) = {
        let mut server = lock(world);
        let mut value = server.json(&post);
        value["pending_post_id"] = post.pending.clone().into();
        let data = json!({"post": value.to_string(), "channel_type": "O", "team_id": "t1",
            "sender_name": post.user, "channel_display_name": post.channel});
        let mut thread = None;
        if server.collapsed && !post.root.is_empty() {
            if post.user == ME {
                server.threads.insert(post.root.clone(), post.create_at);
            } else if post.mentions_me {
                server.threads.entry(post.root.clone()).or_insert(0);
            }
            if server.threads.contains_key(&post.root) {
                thread = Some(json!({"thread": server.thread(&post.root).to_string()}));
            }
        }
        (data, thread)
    };
    if post.mentions_me {
        data["mentions"] = json!([ME]).to_string().into();
    }
    emit_later(world, lag, "posted", data, &post.channel);
    if let Some(thread) = thread {
        emit_later(world, lag, "thread_updated", thread, "");
    }
    post
}

fn change(world: &World, id: &str, message: Option<&str>) {
    let mut server = lock(world);
    let at = server.now();
    let mut told = Vec::new();
    for post in &mut server.posts {
        let reply = post.root == id && message.is_none();
        if (post.id != id && !reply) || post.delete_at > 0 {
            continue;
        }
        post.update_at = at;
        match message {
            Some(message) => {
                post.message = message.into();
                post.edit_at = at;
            }
            None => post.delete_at = at,
        }
        if post.id == id {
            told.push(post.clone());
        }
    }
    // A reply's root goes with it, for its count.
    for gone in told.iter().filter(|_| message.is_none()) {
        if let Some(root) = server.posts.iter_mut().find(|p| p.id == gone.root) {
            root.update_at = at;
        }
    }
    for post in told {
        let event = if message.is_some() {
            "post_edited"
        } else {
            "post_deleted"
        };
        server.note(format!("{event} {id} {message:?}"));
        let data = json!({"post": server.json(&post).to_string()});
        emit_later(world, 10, event, data, &post.channel);
        let followed = server.collapsed && server.threads.contains_key(&post.root);
        if message.is_none() && followed && !server.replies(&post.root).is_empty() {
            let thread = json!({"thread": server.thread(&post.root).to_string()});
            emit_later(world, 20, "thread_updated", thread, "");
        }
    }
}

/// Whether the cache has the channel.
fn knows(path: &Path, channel: &str) -> bool {
    let store = Store::open(path).unwrap();
    sidebar::channel(store.conn(), channel).unwrap().is_some()
}

/// Everything the engine asks of a server.
async fn answer(
    world: &World,
    method: &str,
    path: &str,
    query: &HashMap<String, String>,
    body: &Value,
) -> (u16, Value) {
    let parts: Vec<&str> = path.split('/').collect();
    let text = |key: &str| body[key].as_str().unwrap_or_default().to_owned();
    let yes = |key: &str| query.get(key).is_some_and(|v| v == "true");
    let number = |key: &str, or: usize| query.get(key).map_or(or, |v| v.parse().unwrap());
    match (method, parts.as_slice()) {
        ("GET", ["users", "me"]) => (200, json!({"id": ME, "username": "me"})),
        ("GET", ["config", "client"]) => {
            let mut config: Value = fixture("config_client");
            let collapsed = lock(world).collapsed;
            config["CollapsedThreads"] = if collapsed { "always_on" } else { "disabled" }.into();
            config["AllowSyncedDrafts"] = "true".into();
            (200, config)
        }
        ("GET", ["license", "client"]) => (200, fixture("license_client")),
        ("GET", ["users", "me", "teams"]) => (
            200,
            json!([{"id": "t1", "name": "one", "display_name": "One", "type": "O"}]),
        ),
        ("GET", ["users", _, "teams", "t1", "channels"]) => {
            let server = lock(world);
            (200, CHANNELS.map(|id| server.channel(id)).to_vec().into())
        }
        ("GET", ["users", _, "teams", "t1", "channels", "members"]) => {
            let server = lock(world);
            (200, CHANNELS.map(|id| server.member(id)).to_vec().into())
        }
        ("GET", ["users", _, "teams", "t1", "channels", "categories"]) => (
            200,
            json!({"categories": [{"id": "cat", "team_id": "t1", "type": "channels",
                "display_name": "Channels", "channel_ids": CHANNELS}], "order": ["cat"]}),
        ),
        ("GET", ["channels", id]) => (200, lock(world).channel(id)),
        ("GET", ["channels", id, "members", _]) => (200, lock(world).member(id)),
        ("GET", ["channels", id, "stats"]) => (200, json!({"channel_id": id, "member_count": 3})),
        ("GET", ["users", _, "channels", id, "posts", "unread"]) => {
            let server = lock(world);
            let visible = server.visible(id, yes("collapsedThreads"));
            let viewed = server.channels[*id].viewed_at;
            let first = visible.iter().position(|p| p.create_at > viewed);
            let first = first.unwrap_or(visible.len());
            let from = first.saturating_sub(number("limit_before", 60));
            let to = (first + number("limit_after", 60)).min(visible.len());
            (200, server.page(&visible, from, to))
        }
        ("GET", ["channels", id, "posts"]) => {
            let server = lock(world);
            if let Some(since) = query.get("since") {
                let since: i64 = since.parse().unwrap();
                let mut changed: Vec<&Posted> = server
                    .posts
                    .iter()
                    .filter(|p| p.channel == *id && p.update_at > since)
                    .collect();
                changed.sort_by_key(|p| std::cmp::Reverse(p.create_at));
                return (200, server.list(&changed, &[]));
            }
            let visible = server.visible(id, yes("collapsedThreads"));
            let size = number("per_page", 60);
            let skip = number("page", 0) * size;
            let at = |key: &str| {
                let id = query.get(key)?;
                let post = server.posts.iter().find(|p| p.id == *id)?;
                Some(post.create_at)
            };
            let (from, to) = if let Some(after) = at("after") {
                let from = visible.iter().filter(|p| p.create_at <= after).count() + skip;
                (from.min(visible.len()), (from + size).min(visible.len()))
            } else {
                let end = match at("before") {
                    Some(before) => visible.iter().filter(|p| p.create_at < before).count(),
                    None => visible.len(),
                };
                let to = end.saturating_sub(skip);
                (to.saturating_sub(size), to)
            };
            (200, server.page(&visible, from, to))
        }
        ("GET", ["posts", id]) => {
            let server = lock(world);
            match server
                .posts
                .iter()
                .find(|p| p.id == *id && p.delete_at == 0)
            {
                Some(post) => (200, server.json(post)),
                None => (404, json!({"id": "gone", "message": "gone"})),
            }
        }
        ("GET", ["posts", id, "thread"]) => {
            let server = lock(world);
            let Some(root) = server
                .posts
                .iter()
                .find(|p| p.id == *id && p.delete_at == 0)
            else {
                return (404, json!({"id": "gone", "message": "gone"}));
            };
            let mut all = server.replies(id);
            all.insert(0, root);
            let mut list = server.list(&all, &[]);
            list["has_next"] = false.into();
            (200, list)
        }
        ("GET", ["users", _, "teams", "t1", "threads"]) => {
            let server = lock(world);
            let mut threads: Vec<Value> = server.threads.keys().map(|r| server.thread(r)).collect();
            threads.sort_by_key(|t| std::cmp::Reverse(t["last_reply_at"].as_i64()));
            threads.retain(|t| yes("deleted") || t["delete_at"] == 0);
            threads.retain(|t| t["reply_count"] != 0);
            let total = threads.len();
            if yes("unread") {
                threads.retain(|t| t["unread_replies"] != 0);
            }
            if let Some(since) = query.get("since") {
                let since: i64 = since.parse().unwrap();
                let moved = |t: &Value| {
                    let at = |key: &str| t[key].as_i64().unwrap();
                    at("last_reply_at")
                        .max(at("last_viewed_at"))
                        .max(at("delete_at"))
                };
                threads.retain(|t| moved(t) >= since);
            }
            if let Some(before) = query.get("before") {
                let at = threads.iter().position(|t| t["id"] == before.as_str());
                threads.drain(..at.map_or(0, |at| at + 1));
            }
            threads.truncate(number("per_page", 60));
            if yes("deleted") {
                // As the real one: deleted replies count as unread then.
                for thread in &mut threads {
                    let root = thread["id"].as_str().unwrap().to_owned();
                    let viewed = thread["last_viewed_at"].as_i64().unwrap();
                    let unread =
                        (server.posts.iter()).filter(|p| p.root == root && p.create_at > viewed);
                    thread["unread_replies"] = unread.count().into();
                }
            }
            (200, json!({"total": total, "threads": threads}))
        }
        ("PUT", ["users", _, "teams", "t1", "threads", root, "read", at]) => {
            let mut server = lock(world);
            server.threads.insert((*root).into(), at.parse().unwrap());
            let thread = server.thread(root);
            let data = json!({"thread_id": root, "timestamp": at.parse::<i64>().unwrap(),
                "channel_id": thread["post"]["channel_id"],
                "unread_replies": thread["unread_replies"],
                "unread_mentions": thread["unread_mentions"]});
            drop(server);
            emit_later(world, 5, "thread_read_changed", data, "");
            (200, thread)
        }
        ("POST", ["posts"]) => {
            let pending = text("pending_post_id");
            let made = {
                let server = lock(world);
                let id = server.sent.get(&pending);
                id.and_then(|id| server.posts.iter().find(|p| p.id == *id).cloned())
            };
            let (post, fresh) = match made {
                Some(post) => (post, false),
                None => {
                    let new = Posted {
                        channel: text("channel_id"),
                        root: text("root_id"),
                        user: ME.into(),
                        message: text("message"),
                        pending: pending.clone(),
                        ..Posted::default()
                    };
                    if !new.root.is_empty() {
                        let server = lock(world);
                        let root = server.posts.iter().find(|p| p.id == new.root);
                        if root.is_none_or(|root| root.delete_at > 0) {
                            return (
                                400,
                                json!({"id": "api.post.create_post.root_id.app_error",
                                "message": "gone", "status_code": 400}),
                            );
                        }
                    }
                    (create(world, new).await, true)
                }
            };
            let collapsed = lock(world).collapsed;
            if fresh && !(collapsed && !post.root.is_empty()) {
                let times = lock(world).view(&[&post.channel]);
                emit_later(world, 5, "multiple_channels_viewed", times, "");
            }
            let mut value = lock(world).json(&post);
            value["pending_post_id"] = pending.into();
            (201, value)
        }
        ("PUT", ["posts", id, "patch"]) => {
            change(world, id, body["message"].as_str());
            let server = lock(world);
            let post = server.posts.iter().find(|p| p.id == *id).unwrap();
            (200, server.json(post))
        }
        ("DELETE", ["posts", id]) => {
            change(world, id, None);
            (200, json!({"status": "OK"}))
        }
        ("POST", ["channels", "members", _, "view"]) => {
            let viewed = [text("channel_id"), text("prev_channel_id")];
            let viewed: Vec<&str> = viewed.iter().map(String::as_str).collect();
            let viewed: Vec<&str> = viewed.into_iter().filter(|id| !id.is_empty()).collect();
            let mut server = lock(world);
            server.note(format!("view {viewed:?}"));
            let times = server.view(&viewed);
            drop(server);
            emit_later(world, 10, "multiple_channels_viewed", times.clone(), "");
            (
                200,
                json!({"status": "OK", "last_viewed_at_times": times["channel_times"]}),
            )
        }
        ("POST", ["users", _, "posts", id, "set_unread"]) => {
            let mut server = lock(world);
            let post = server.posts.iter().find(|p| p.id == *id).unwrap().clone();
            let later: Vec<&Posted> = server
                .visible(&post.channel, false)
                .into_iter()
                .filter(|p| p.create_at >= post.create_at)
                .collect();
            let count = |roots: bool, mentions: bool| {
                let counted = later.iter().filter(|p| {
                    (!roots || p.root.is_empty())
                        && (!mentions || p.mentions_me)
                        && (mentions || p.kind != "system_join_channel")
                });
                counted.count() as i64
            };
            let (all, roots) = (count(false, false), count(true, false));
            let (mentions, mention_roots) = (count(false, true), count(true, true));
            let at = server.now();
            server.note(format!("set_unread {id}"));
            let counts = server.channels.get_mut(&post.channel).unwrap();
            counts.msg = counts.total - all;
            counts.msg_root = counts.total_root - roots;
            (counts.mentions, counts.mentions_root) = (mentions, mention_roots);
            counts.viewed_at = post.create_at - 1;
            counts.updated_at = at;
            let data = json!({"team_id": "t1", "user_id": ME, "channel_id": post.channel,
                "msg_count": counts.msg, "msg_count_root": counts.msg_root,
                "mention_count": counts.mentions, "mention_count_root": counts.mentions_root,
                "last_viewed_at": counts.viewed_at});
            drop(server);
            emit_later(world, 10, "post_unread", data.clone(), &post.channel);
            (200, data)
        }
        ("POST", ["drafts"]) => {
            let mut server = lock(world);
            let at = server.now();
            let mut draft = body.clone();
            draft["update_at"] = at.into();
            draft["user_id"] = ME.into();
            let key = (text("channel_id"), text("root_id"));
            server.drafts.insert(key, draft.clone());
            drop(server);
            let data = json!({"draft": draft.to_string()});
            emit_later(world, 5, "draft_updated", data, "");
            (201, draft)
        }
        ("DELETE", ["users", _, "channels", id, "drafts", root @ ..]) => {
            let root = root.first().copied().unwrap_or_default();
            let key = ((*id).to_owned(), root.to_owned());
            let gone = lock(world).drafts.remove(&key);
            if let Some(draft) = gone {
                let data = json!({"draft": draft.to_string()});
                emit_later(world, 5, "draft_deleted", data, "");
            }
            (200, json!({"status": "OK"}))
        }
        ("GET", ["users", _, "teams", "t1", "drafts"]) => {
            let drafts: Vec<Value> = lock(world).drafts.values().cloned().collect();
            (200, drafts.into())
        }
        ("POST", ["users", "ids"]) => {
            let ids = body.as_array().unwrap().iter();
            (
                200,
                ids.map(|id| json!({"id": id, "username": id})).collect(),
            )
        }
        ("GET", ["users", "me", "preferences"] | ["emoji"] | ["channels", _, "bookmarks"])
        | ("POST", _) => (200, json!([])),
        ("PUT", _) => (200, json!({"status": "OK"})),
        _ => (
            404,
            json!({"id": "no", "message": path, "status_code": 404}),
        ),
    }
}

/// Serves one connection: a request, or the socket.
async fn serve(world: World, mut stream: TcpStream) {
    let mut seen = Vec::new();
    let head = loop {
        let mut piece = [0; 4096];
        let Ok(length) = stream.peek(&mut piece).await else {
            return;
        };
        if length == 0 {
            return;
        }
        if seen.is_empty() && piece[..length].starts_with(b"GET /api/v4/websocket") {
            let text = String::from_utf8_lossy(&piece[..length]).into_owned();
            return socket(world, stream, &text).await;
        }
        let length = stream.read(&mut piece).await.unwrap_or(0);
        seen.extend_from_slice(&piece[..length]);
        if let Some(at) = seen.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
    };
    let text = String::from_utf8_lossy(&seen[..head]).into_owned();
    let lower = text.to_lowercase();
    let length: usize = lower
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "))
        .map_or(0, |length| length.trim().parse().unwrap());
    while seen.len() < head + 4 + length {
        let mut piece = [0; 4096];
        match stream.read(&mut piece).await {
            Ok(length) if length > 0 => seen.extend_from_slice(&piece[..length]),
            _ => return,
        }
    }
    let body: Value = serde_json::from_slice(&seen[head + 4..]).unwrap_or(Value::Null);
    let mut first = text.lines().next().unwrap_or_default().split(' ');
    let method = first.next().unwrap_or_default().to_owned();
    let target = first.next().unwrap_or_default();
    let target = target.strip_prefix("/api/v4/").unwrap_or(target);
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query: HashMap<String, String> = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
    let slow = lock(&world).slow;
    pause(&world, slow / 2).await;
    let fate = {
        let mut server = lock(&world);
        let token = format!("authorization: bearer {}", server.token);
        if server.down || !lower.contains(&token) {
            server.note(format!("{method} {target} goes nowhere"));
            return;
        }
        let trouble = server.trouble;
        let fate = server.dice.chance(trouble).then(|| server.dice.roll(4));
        if matches!(fate, Some(0 | 1)) {
            server.note(format!(
                "{method} {target} fate={fate:?} {}",
                brief(&body.to_string())
            ));
        }
        fate
    };
    match fate {
        // Lost on the way there.
        Some(0) => return,
        Some(1) => {
            let busy = json!({"id": "busy", "message": "busy", "status_code": 503});
            return respond(stream, 503, &busy).await;
        }
        _ => {}
    }
    let (status, value) = answer(&world, &method, path, &query, &body).await;
    lock(&world).note(format!("{method} {target} {status} fate={fate:?}"));
    pause(&world, slow).await;
    // Lost on the way back.
    if fate == Some(2) || lock(&world).down {
        return;
    }
    respond(stream, status, &value).await;
}

async fn respond(mut stream: TcpStream, status: u16, value: &Value) {
    let body = value.to_string();
    let text = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(text.as_bytes()).await;
    let _ = stream.shutdown().await;
}

async fn socket(world: World, stream: TcpStream, head: &str) {
    {
        let server = lock(&world);
        let token = format!("bearer {}", server.token);
        if server.down || !head.to_lowercase().contains(&token) {
            return;
        }
    }
    let resume = head.split_once("connection_id=").and_then(|(_, rest)| {
        let id = rest.split(['&', ' ']).next()?.to_owned();
        let (_, next) = head.split_once("sequence_number=")?;
        let next: usize = next
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()?;
        Some((id, next))
    });
    let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await else {
        return;
    };
    let (sender, mut events) = mpsc::unbounded_channel();
    let (first, id) = {
        let mut server = lock(&world);
        let (keeps, loses) = (server.dice.chance(50), server.dice.chance(50));
        let mut first = Vec::new();
        match (&mut server.socket, resume) {
            (Some(known), Some((id, next))) if keeps && known.id == id => {
                // Mattermost may lose what came while it was away, and count on
                // as if there was nothing.
                if loses {
                    known.events.truncate(known.dropped_at.max(next - 1));
                }
                first.extend(known.events.iter().skip(next.saturating_sub(1)).cloned());
                known.live = Some(sender);
            }
            _ => {
                server.sockets += 1;
                let id = format!("socket{}", server.sockets);
                first.push(json!({"event": "hello", "seq": 0, "data": {"connection_id": id}}));
                server.socket = Some(Socket {
                    id,
                    dropped_at: 0,
                    events: Vec::new(),
                    live: Some(sender),
                });
            }
        }
        let id = server.socket.as_ref().unwrap().id.clone();
        server.note(format!("socket {id} up, {} waiting", first.len()));
        (first, id)
    };
    for event in first {
        let _ = socket.send(Message::text(event.to_string())).await;
    }
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Some(event) => if socket.send(Message::text(event.to_string())).await.is_err() {
                    break;
                },
                None => break,
            },
            message = socket.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    let asked: Value = serde_json::from_str(&text).unwrap_or_default();
                    let reply = json!({"status": "OK", "seq_reply": asked["seq"],
                        "data": {"text": "pong"}});
                    let _ = socket.send(Message::text(reply.to_string())).await;
                }
                Some(Ok(_)) => {}
                _ => break,
            },
        }
    }
    let mut server = lock(&world);
    server.note(format!("socket {id} down"));
    if let Some(socket) = server.socket.as_mut().filter(|socket| socket.id == id) {
        socket.dropped_at = socket.events.len();
    }
}

/// What the app was told.
#[derive(Default)]
struct Screen {
    shown: HashMap<String, Vec<(String, String)>>,
    arrived: HashMap<String, usize>,
    loaded: bool,
}

struct App {
    sync: SyncHandle,
    screen: Arc<Mutex<Screen>>,
}

fn launch(world: &World, path: &Path, url: &str, token: &str) -> App {
    let sync = matty_sync::spawn(Store::open(path).unwrap()).unwrap();
    let screen = Arc::new(Mutex::new(Screen::default()));
    let (changes, seen) = (sync.subscribe(), screen.clone());
    let world = world.clone();
    tokio::spawn(async move {
        while let Ok(change) = changes.recv().await {
            let mut screen = seen.lock().unwrap();
            match change {
                ChangeSet::Posts { channel_id, posts } => {
                    let posts = posts.iter().map(|p| (p.id.clone(), p.message.clone()));
                    screen.shown.insert(channel_id, posts.collect());
                }
                ChangeSet::Arrived(arrived) => {
                    *screen.arrived.entry(arrived.post.id.clone()).or_default() += 1;
                }
                ChangeSet::Connection(connection) => {
                    screen.loaded |= matches!(connection, Connection::Loaded);
                    drop(screen);
                    lock(&world).note(format!("the app says {connection:?}"));
                }
                _ => {}
            }
        }
    });
    sync.send(Command::Connect {
        client: Client::new(url).unwrap().with_token(token),
    });
    App { sync, screen }
}

/// What differs between the server and the cache, in the counts alone or in
/// everything.
fn differences(world: &World, path: &Path) -> Vec<String> {
    let store = Store::open(path).unwrap();
    let conn = store.conn();
    let server = lock(world);
    let mut found = Vec::new();
    for id in CHANNELS {
        let s = &server.channels[id];
        let (Some(channel), Some(member)) = (
            sidebar::channel(conn, id).unwrap(),
            sidebar::channel_member(conn, id, ME).unwrap(),
        ) else {
            found.push(format!("{id} is missing"));
            continue;
        };
        let (there, here) = if server.collapsed {
            (
                (s.total_root - s.msg_root, s.mentions_root),
                (
                    channel.total_msg_count_root - member.msg_count_root,
                    member.mention_count_root,
                ),
            )
        } else {
            (
                (s.total - s.msg, s.mentions),
                (
                    channel.total_msg_count - member.msg_count,
                    member.mention_count,
                ),
            )
        };
        if there != here {
            found.push(format!(
                "{id} unread and mentions: {there:?}, here {here:?}"
            ));
        }
    }
    let waiting: i64 = conn
        .query_row("SELECT COUNT(*) FROM outbox", [], |row| row.get(0))
        .unwrap();
    if waiting > 0 {
        found.push(format!("{waiting} messages wait to be sent"));
    }
    if server.collapsed {
        for root in server.threads.keys() {
            let thread = server.thread(root);
            if thread["delete_at"] != 0 || thread["reply_count"] == 0 {
                continue;
            }
            let here: Option<(i64, i64)> = conn
                .query_row(
                    "SELECT unread_replies, unread_mentions FROM threads WHERE id = ?1",
                    [root],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .ok();
            let there = (
                thread["unread_replies"].as_i64().unwrap(),
                thread["unread_mentions"].as_i64().unwrap(),
            );
            // No answer says that a missed delete took a mention with it, when
            // other unread replies are left.
            let mentions_gone = server
                .posts
                .iter()
                .any(|p| p.root == *root && p.mentions_me && p.delete_at > 0);
            let right = here.is_some_and(|here| {
                here.0 == there.0
                    && (here.1 == there.1 || mentions_gone && (there.1..=there.0).contains(&here.1))
            });
            if !right {
                found.push(format!("thread {root}: {there:?}, here {here:?}"));
            }
        }
    }
    found
}

/// Waits until `check` finds nothing, and returns what it still finds.
async fn settle(within: u64, check: impl Fn() -> Vec<String>) -> Vec<String> {
    let started = Instant::now();
    loop {
        let found = check();
        if found.is_empty() || started.elapsed() > Duration::from_secs(within) {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

async fn storm(seed: u64) -> Result<(), String> {
    let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    for _ in 0..8 {
        dice.roll(2);
    }
    let world: World = Arc::new(Mutex::new(Server {
        dice: Dice(seed.wrapping_mul(0xbf58_476d_1ce4_e5b9) | 1),
        collapsed: dice.chance(50),
        clock: 0,
        posts: Vec::new(),
        channels: CHANNELS.map(|id| (id.to_owned(), Counts::default())).into(),
        drafts: BTreeMap::new(),
        threads: BTreeMap::new(),
        socket: None,
        sockets: 0,
        token: "t0".into(),
        down: false,
        trouble: [0, 5, 20][dice.roll(3) as usize],
        slow: [2, 30, 150][dice.roll(3) as usize],
        sent: HashMap::new(),
        log: Vec::new(),
        born: Instant::now(),
    }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let accepting = world.clone();
    let accept = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve(accepting.clone(), stream));
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let mut runs = 0;
    let mut path = dir.path().join("0.sqlite");
    // Some history, which the first load finds.
    for n in 0..dice.roll(90) {
        let channel = dice.pick(&CHANNELS);
        create(&world, someone(&mut dice, channel, format!("old {n}"))).await;
    }
    let mut app = launch(&world, &path, &url, "t0");
    // Nobody writes before the first load of a new account has ended.
    // The app waits up to a minute between its tries, so after some bad luck
    // the faults stop until it has.
    let (asked, trouble) = (Instant::now(), lock(&world).trouble);
    while !app.screen.lock().unwrap().loaded {
        tokio::time::sleep(Duration::from_millis(10)).await;
        if asked.elapsed() > Duration::from_secs(5) && lock(&world).trouble > 0 {
            lock(&world).trouble = 0;
            app.sync.send(Command::Reconnect);
        }
    }
    lock(&world).trouble = trouble;
    let mut open = "";
    let mut written: Vec<(String, String, Instant)> = Vec::new();
    let mut lost = Vec::new();
    let mut drafts: BTreeMap<String, (String, Instant)> = BTreeMap::new();
    let steps = 40 + dice.roll(120);
    for step in 0..steps {
        let channel = dice.pick(&CHANNELS);
        match dice.roll(100) {
            0..30 => {
                for n in 0..1 + dice.roll(4) {
                    let mut new = someone(&mut dice, channel, format!("new {step}.{n}"));
                    if dice.chance(25) {
                        let server = lock(&world);
                        let roots = server.visible(channel, true);
                        if let Some(root) = roots.iter().rev().nth(dice.roll(4) as usize) {
                            new.root = root.id.clone();
                            new.kind.clear();
                        }
                    }
                    let world = world.clone();
                    tokio::spawn(async move { create(&world, new).await });
                }
            }
            30..42 => {
                // The user goes to a channel, and reads it.
                let prev = std::mem::replace(&mut open, channel);
                if !prev.is_empty() {
                    app.sync.send(Command::CloseChannel {
                        channel_id: prev.into(),
                    });
                }
                app.sync.send(Command::OpenChannel {
                    channel_id: channel.into(),
                });
                app.sync.send(Command::ViewChannel {
                    channel_id: channel.into(),
                    prev_channel_id: if prev == channel { "" } else { prev }.into(),
                });
                lock(&world).note(format!("user opens {channel}"));
            }
            42..58 => {
                for n in 0..1 + dice.roll(3) {
                    let message = format!("mine {step}.{n}");
                    app.sync.send(Command::SendPost {
                        pending_post_id: String::new(),
                        channel_id: channel.into(),
                        root_id: String::new(),
                        message: message.clone(),
                        file_ids: Vec::new(),
                        local_files: Vec::new(),
                        props: HashMap::new(),
                        priority: None,
                        kind: String::new(),
                    });
                    lock(&world).note(format!("user writes {message} in {channel}"));
                    written.push((channel.into(), message, Instant::now()));
                }
            }
            58..66 => {
                let posts: Vec<String> = {
                    let server = lock(&world);
                    let others = server.visible(channel, false);
                    let others = others.iter().filter(|p| p.user != ME);
                    others.rev().take(20).map(|p| p.id.clone()).collect()
                };
                if !posts.is_empty() {
                    let id = &posts[dice.roll(posts.len() as u64) as usize];
                    let text = format!("edited {step}");
                    change(&world, id, dice.chance(60).then_some(text.as_str()));
                }
            }
            66..70 => {
                // The user reads on another device.
                let times = lock(&world).view(&[channel]);
                lock(&world).note(format!("read elsewhere {channel}"));
                emit_later(&world, 20, "multiple_channels_viewed", times, "");
            }
            70..73 => {
                let post = {
                    let server = lock(&world);
                    let posts = server.visible(channel, true);
                    posts
                        .iter()
                        .rev()
                        .nth(dice.roll(5) as usize)
                        .map(|p| p.id.clone())
                };
                if let Some(post_id) = post {
                    lock(&world).note(format!("user marks {post_id} unread"));
                    app.sync.send(Command::MarkUnread { post_id });
                }
            }
            // A channel the cache does not have shows no field to type in.
            73..79 if knows(&path, channel) => {
                let message = format!("draft {step}");
                app.sync.send(Command::SaveDraft {
                    channel_id: channel.into(),
                    root_id: String::new(),
                    message: message.clone(),
                    file_ids: Vec::new(),
                });
                lock(&world).note(format!("user types {message} in {channel}"));
                drafts.insert(channel.into(), (message, Instant::now()));
            }
            79..85 => {
                let mut server = lock(&world);
                server.note("the socket drops".into());
                if let Some(socket) = &mut server.socket {
                    socket.live = None;
                }
            }
            85..89 => {
                {
                    let mut server = lock(&world);
                    server.note("the network goes".into());
                    server.down = true;
                    if let Some(socket) = &mut server.socket {
                        socket.live = None;
                    }
                }
                let (world, wait) = (world.clone(), 50 + dice.roll(900));
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                    let mut server = lock(&world);
                    server.note("the network is back".into());
                    server.down = false;
                });
            }
            89..91 => {
                app.sync.send(Command::Reconnect);
            }
            91..94 => {
                // Killed: what is in the database then is all that is left.
                runs += 1;
                let token = format!("t{runs}");
                {
                    let mut server = lock(&world);
                    server.token = token.clone();
                    if let Some(socket) = &mut server.socket {
                        socket.live = None;
                    }
                    server.note(format!("the app is killed, run {runs} starts"));
                }
                // The copy can take a while on a busy machine.
                let killed = Instant::now();
                let next = dir.path().join(format!("{runs}.sqlite"));
                let conn = rusqlite::Connection::open(&path).unwrap();
                conn.busy_timeout(Duration::from_secs(10)).unwrap();
                conn.execute("VACUUM INTO ?1", [next.to_str().unwrap()])
                    .unwrap();
                lost.extend(repeated(&app));
                let store = Store::open(&next).unwrap();
                let kept: HashSet<String> = store
                    .conn()
                    .prepare("SELECT message FROM outbox")
                    .unwrap()
                    .query_map([], |row| row.get(0))
                    .unwrap()
                    .collect::<Result<_, _>>()
                    .unwrap();
                let there: HashSet<String> = {
                    let server = lock(&world);
                    server.posts.iter().map(|p| p.message.clone()).collect()
                };
                // A word typed in the moment before may be gone.
                let just_now = Duration::from_secs(1);
                written.retain(|(_, text, at)| {
                    let safe = kept.contains(text) || there.contains(text);
                    if !safe && killed.duration_since(*at) > just_now {
                        lost.push(format!("{text} was lost when the app was killed"));
                    }
                    safe
                });
                drafts.retain(|channel, (text, at)| {
                    let here = posts::draft(store.conn(), channel, "").unwrap();
                    let safe = here.is_some_and(|d| d.message == *text);
                    if !safe && killed.duration_since(*at) > just_now {
                        lost.push(format!("{text} was lost when the app was killed"));
                    }
                    safe
                });
                drop(store);
                path = next;
                app = launch(&world, &path, &url, &token);
                if dice.chance(70) && !open.is_empty() {
                    app.sync.send(Command::OpenChannel {
                        channel_id: open.into(),
                    });
                } else {
                    open = "";
                }
            }
            94..96 => {
                // The server restarts, and forgets what it was sent.
                let mut server = lock(&world);
                server.note("the server restarts".into());
                server.sent.clear();
                server.socket = None;
            }
            _ => {
                // The user writes on another device.
                let new = Posted {
                    channel: channel.into(),
                    user: ME.into(),
                    message: format!("elsewhere {step}"),
                    ..Posted::default()
                };
                let world = world.clone();
                tokio::spawn(async move {
                    let post = create(&world, new).await;
                    let times = lock(&world).view(&[&post.channel]);
                    emit_later(&world, 5, "multiple_channels_viewed", times, "");
                });
            }
        }
        let wait = if dice.chance(60) { 0 } else { dice.roll(160) };
        tokio::time::sleep(Duration::from_millis(wait)).await;
    }
    tokio::time::sleep(Duration::from_millis(1000)).await;
    {
        let mut server = lock(&world);
        server.note("calm".into());
        (server.down, server.trouble, server.slow) = (false, 0, 5);
    }
    app.sync.send(Command::Reconnect);
    let mut wrong = settle(45, || differences(&world, &path)).await;
    wrong.extend(lost);
    wrong.extend(repeated(&app));
    // Every channel shows the server's latest posts.
    for channel in CHANNELS {
        app.sync.send(Command::OpenChannel {
            channel_id: channel.into(),
        });
        let check = || {
            let server = lock(&world);
            let there: Vec<(String, String)> = server
                .visible(channel, server.collapsed)
                .iter()
                .map(|p| (p.id.clone(), p.message.clone()))
                .collect();
            let screen = app.screen.lock().unwrap();
            let here = screen.shown.get(channel).cloned().unwrap_or_default();
            let reach = here.len().min(there.len());
            if here.len() >= there.len().min(50) && there[there.len() - reach..] == here[..] {
                return Vec::new();
            }
            let missing: Vec<_> = there.iter().filter(|p| !here.contains(p)).collect();
            let extra: Vec<_> = here.iter().filter(|p| !there.contains(p)).collect();
            vec![format!(
                "{channel} shows {} of {}: without {missing:?}, with {extra:?}",
                here.len(),
                there.len()
            )]
        };
        wrong.extend(settle(20, check).await);
        app.sync.send(Command::CloseChannel {
            channel_id: channel.into(),
        });
    }
    wrong.extend(settle(20, || differences(&world, &path)).await);
    // The next message of someone else shows as unread, whatever came before.
    for channel in CHANNELS {
        create(&world, someone(&mut dice, channel, "last".into())).await;
    }
    wrong.extend(settle(20, || differences(&world, &path)).await);
    // What the user wrote is there once, in order.
    {
        let server = lock(&world);
        for channel in CHANNELS {
            let mine = written.iter().filter(|(c, ..)| c == channel);
            let mine: Vec<&str> = mine.map(|(_, text, _)| text.as_str()).collect();
            let there = server.posts.iter().filter(|p| p.channel == channel);
            let there: Vec<&str> = there
                .map(|p| p.message.as_str())
                .filter(|text| text.starts_with("mine"))
                .collect();
            if mine != there {
                wrong.push(format!("{channel}: wrote {mine:?}, there {there:?}"));
            }
        }
    }
    let typed = || {
        let store = Store::open(&path).unwrap();
        let server = lock(&world);
        let mut found = Vec::new();
        for (channel, (text, _)) in &drafts {
            let here = posts::draft(store.conn(), channel, "").unwrap();
            let here = here.map(|draft| draft.message);
            let there = server.drafts.get(&(channel.clone(), String::new()));
            let there = there.and_then(|draft| draft["message"].as_str());
            if here.as_deref() != Some(text) || there != Some(text) {
                found.push(format!(
                    "{channel}: typed {text}, here {here:?}, there {there:?}, kept {:?}",
                    matty_store::unsent::kept_drafts(store.conn())
                ));
            }
        }
        found
    };
    wrong.extend(settle(20, typed).await);
    accept.abort();
    if wrong.is_empty() {
        return Ok(());
    }
    wrong.push(format!("path {}", path.display()));
    let server = lock(&world);
    let about = format!(
        "storm {seed}, collapsed {}:\n{}\n",
        server.collapsed,
        wrong.join("\n")
    );
    if let Ok(dir) = std::env::var("STORM_LOGS") {
        let log = format!("{about}\n{}", server.log.join("\n"));
        std::fs::write(Path::new(&dir).join(format!("{seed}.log")), log).unwrap();
    }
    Err(about)
}

/// Posts the app was told of twice, which would notify twice.
fn repeated(app: &App) -> Vec<String> {
    let screen = app.screen.lock().unwrap();
    let twice = screen.arrived.iter().filter(|(_, times)| **times > 1);
    twice
        .map(|(id, times)| format!("{id} arrived {times} times"))
        .collect()
}

fn someone(dice: &mut Dice, channel: &str, message: String) -> Posted {
    let joins = channel != "dm" && dice.chance(6);
    Posted {
        channel: channel.into(),
        user: if channel == "dm" {
            "u2"
        } else {
            dice.pick(&["u2", "u3"])
        }
        .into(),
        message,
        mentions_me: channel == "dm" || (!joins && dice.chance(20)),
        kind: if joins { "system_join_channel" } else { "" }.into(),
        ..Posted::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_cache_is_right_after_a_storm() {
    let number = |name: &str, or: u64| {
        let set = std::env::var(name).ok();
        set.map_or(or, |set| set.parse().unwrap())
    };
    let (from, storms) = (number("STORM_FROM", 1), number("STORMS", 4));
    let failed: Vec<String> = futures_util::stream::iter(from..from + storms)
        .map(|seed| async move { tokio::spawn(storm(seed)).await })
        .buffer_unordered(number("STORMS_AT_ONCE", 12) as usize)
        .filter_map(|ended| async move {
            match ended {
                Ok(ended) => ended.err(),
                Err(error) => Some(format!("{error}")),
            }
        })
        .collect()
        .await;
    assert!(
        failed.is_empty(),
        "{} of {storms}:\n{}",
        failed.len(),
        failed.join("\n")
    );
}
