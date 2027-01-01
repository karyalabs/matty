//! What a launch and a reconnect ask the server about the cached channels,
//! and that a channel they leave alone has what it missed once it is read.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use matty_api::Client;
use matty_api::models::Post;
use matty_api::ws::ConnectionState;
use matty_store::{Store, posts};
use matty_sync::{ChangeSet, Command, Connection, SyncHandle};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;
use tokio_tungstenite::tungstenite::Message;
use wiremock::matchers::{method, path_regex};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use crate::common::{ME, fixture, get, ok, until, wait_for};

const DAY: i64 = 24 * 60 * 60 * 1000;

type Changes = async_channel::Receiver<ChangeSet>;

/// The posts of each channel, as the server has them.
type Channels = Arc<Mutex<BTreeMap<String, BTreeMap<String, Post>>>>;

/// A server with a socket, whose channels hold one post each, "old", and an
/// account that has them all cached.
struct Town {
    /// Runs while this does.
    _api: MockServer,
    url: String,
    channels: Channels,
    /// The channels asked to catch up, with their `since`.
    asks: Arc<Mutex<Vec<(String, i64)>>>,
    /// How many latest pages were asked for.
    pages: Arc<AtomicUsize>,
    /// How many times the team's channels were asked for.
    teams: Arc<AtomicUsize>,
    /// Whether asking for posts fails.
    failing: Arc<AtomicBool>,
    /// Whether posts and the team's channels take a while to come.
    slow: Arc<AtomicBool>,
    /// The longest any answer takes, in milliseconds; each takes its own time.
    jitter: Arc<AtomicU64>,
    /// What the user has seen of each channel.
    seen: Arc<Mutex<BTreeMap<String, Seen>>>,
    /// Whether the server resumes a socket that comes back.
    resumes: Arc<AtomicBool>,
    sockets: Arc<AtomicUsize>,
    /// Whether requests wait until a socket is up.
    socket_first: Arc<AtomicBool>,
    /// Whether a socket waits until this is false again.
    socket_late: Arc<AtomicBool>,
    /// What the connected sockets send.
    events: broadcast::Sender<Value>,
    dir: tempfile::TempDir,
}

/// How long an answer takes while [`Town::slow`].
const SLOW: Duration = Duration::from_millis(500);

/// The user's membership of a channel, as the server has it.
#[derive(Clone, Default)]
struct Seen {
    messages: usize,
    mentions: i64,
    at: i64,
}

/// The same numbers for the same seed (xorshift).
struct Random(u64);

impl Random {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % end
    }

    fn one_in(&mut self, times: u64) -> bool {
        self.below(times) == 0
    }
}

fn post(id: &str, channel_id: &str, at: i64) -> Post {
    Post {
        id: id.into(),
        channel_id: channel_id.into(),
        user_id: "ada".into(),
        create_at: at,
        update_at: at,
        message: id.into(),
        ..Post::default()
    }
}

/// `c000` and on; the last one has the newest post.
fn name(index: usize) -> String {
    format!("c{index:03}")
}

fn old(channel_id: &str) -> String {
    format!("{channel_id}-old")
}

fn list(posts: impl Iterator<Item = Post>) -> ResponseTemplate {
    let mut posts: Vec<Post> = posts.collect();
    posts.sort_by_key(|post| std::cmp::Reverse(post.create_at));
    let order: Vec<_> = posts.iter().map(|post| post.id.clone()).collect();
    let posts: BTreeMap<_, _> = posts.into_iter().map(|p| (p.id.clone(), p)).collect();
    ok(json!({"order": order, "posts": posts}))
}

/// The channel in `channels/{id}/...` or `users/{me}/channels/{id}/...`.
fn channel_in(request: &Request) -> String {
    let mut parts = request.url.path().split('/');
    parts.find(|part| *part == "channels").unwrap();
    parts.next().unwrap().to_owned()
}

fn member(id: &str, seen: &Seen) -> Value {
    json!({"channel_id": id, "user_id": ME, "msg_count": seen.messages,
           "mention_count": seen.mentions, "last_viewed_at": seen.at,
           "last_update_at": seen.at})
}

/// As on the server, a post or an edit moves a channel's time, a delete or a
/// reaction does not.
fn channel(id: &str, posts: &BTreeMap<String, Post>) -> Value {
    let times = posts.values().map(|post| post.create_at.max(post.edit_at));
    json!({"id": id, "team_id": "t1", "type": "O", "name": id, "display_name": id,
           "last_post_at": times.max().unwrap_or(0), "total_msg_count": posts.len()})
}

impl Town {
    async fn new(count: usize) -> Self {
        let ids: Vec<String> = (0..count).map(name).collect();
        let channels: Channels = Arc::new(Mutex::new(
            ids.iter()
                .zip(1000..)
                .map(|(id, at)| (id.clone(), [(old(id), post(&old(id), id, at))].into()))
                .collect(),
        ));
        let dir = tempfile::tempdir().unwrap();
        {
            let store = Store::open(&dir.path().join("account.sqlite")).unwrap();
            posts::set_cursor(store.conn(), "me", ME).unwrap();
            for post in channels.lock().unwrap().values().flat_map(BTreeMap::values) {
                posts::insert_posts(store.conn(), std::slice::from_ref(post)).unwrap();
                posts::note_seen(store.conn(), post).unwrap();
            }
        }
        let api = MockServer::start().await;
        let jitter = Arc::<AtomicU64>::default();
        let random = Arc::new(Mutex::new(Random(0x9E37_79B9)));
        let pause = {
            let jitter = jitter.clone();
            move || {
                let longest = jitter.load(Ordering::Relaxed);
                Duration::from_millis(random.lock().unwrap().below(longest + 1))
            }
        };
        let seen: Arc<Mutex<BTreeMap<_, _>>> = Arc::new(Mutex::new(
            ids.iter().map(|id| (id.clone(), Seen::default())).collect(),
        ));
        for mock in [
            get("users/me", json!({"id": ME, "username": "me"})),
            get("config/client", fixture("config_client")),
            get("license/client", fixture("license_client")),
            get("users/me/preferences", json!([])),
            get(
                "users/me/teams",
                json!([{"id": "t1", "name": "one", "type": "O"}]),
            ),
            get(
                "users/me/teams/t1/channels/categories",
                json!({"categories": [], "order": []}),
            ),
            get("emoji", json!([])),
        ] {
            mock.mount(&api).await;
        }
        let (told, delay) = (seen.clone(), pause.clone());
        Mock::given(method("GET"))
            .and(path_regex("/teams/t1/channels/members$"))
            .respond_with(move |_: &Request| {
                let told = told.lock().unwrap();
                let members = told.iter().map(|(id, seen)| member(id, seen));
                ok(members.collect::<Vec<_>>()).set_delay(delay())
            })
            .mount(&api)
            .await;
        let failing = Arc::new(AtomicBool::new(false));
        let slow = Arc::new(AtomicBool::new(false));
        let teams = Arc::<AtomicUsize>::default();
        let (held, delay) = (channels.clone(), pause.clone());
        let (delays, asked) = (slow.clone(), teams.clone());
        Mock::given(method("GET"))
            .and(path_regex("/users/me/teams/t1/channels$"))
            .respond_with(move |_: &Request| {
                asked.fetch_add(1, Ordering::Relaxed);
                let held = held.lock().unwrap();
                let channels = held.iter().map(|(id, posts)| channel(id, posts));
                let wait = if delays.load(Ordering::Relaxed) {
                    SLOW
                } else {
                    delay()
                };
                ok(channels.collect::<Vec<_>>()).set_delay(wait)
            })
            .mount(&api)
            .await;
        let (told, delay) = (seen.clone(), pause.clone());
        Mock::given(method("GET"))
            .and(path_regex("/channels/[^/]+/members/me$"))
            .respond_with(move |request: &Request| {
                let id = channel_in(request);
                ok(member(&id, &told.lock().unwrap()[&id])).set_delay(delay())
            })
            .mount(&api)
            .await;
        let (held, delay) = (channels.clone(), pause.clone());
        Mock::given(method("GET"))
            .and(path_regex("/channels/[^/]+$"))
            .respond_with(move |request: &Request| {
                let id = channel_in(request);
                ok(channel(&id, &held.lock().unwrap()[&id])).set_delay(delay())
            })
            .mount(&api)
            .await;
        let asks: Arc<Mutex<Vec<(String, i64)>>> = Arc::default();
        let (held, fails, log) = (channels.clone(), failing.clone(), asks.clone());
        let (delays, pages) = (slow.clone(), Arc::<AtomicUsize>::default());
        let counted = pages.clone();
        Mock::given(method("GET"))
            .and(path_regex("/channels/[^/]+/posts(/unread)?$"))
            .respond_with(move |request: &Request| {
                let channel_id = channel_in(request);
                let held = held.lock().unwrap()[&channel_id].clone().into_values();
                let mut query = request.url.query_pairs();
                let answer = if let Some((_, since)) = query.find(|(key, _)| key == "since") {
                    let since = since.parse().unwrap();
                    log.lock().unwrap().push((channel_id, since));
                    if fails.load(Ordering::Relaxed) {
                        return ResponseTemplate::new(500);
                    }
                    list(held.filter(|post| post.update_at > since))
                } else {
                    counted.fetch_add(1, Ordering::Relaxed);
                    if fails.load(Ordering::Relaxed) {
                        let wait = if delays.load(Ordering::Relaxed) {
                            SLOW
                        } else {
                            Duration::ZERO
                        };
                        return ResponseTemplate::new(500).set_delay(wait);
                    }
                    list(held.filter(|post| post.delete_at == 0))
                };
                let wait = if delays.load(Ordering::Relaxed) {
                    SLOW
                } else {
                    pause()
                };
                answer.set_delay(wait)
            })
            .mount(&api)
            .await;
        let resumes = Arc::new(AtomicBool::new(true));
        let sockets = Arc::<AtomicUsize>::default();
        let events = broadcast::channel(256).0;
        let socket_first = Arc::<AtomicBool>::default();
        let socket_late = Arc::<AtomicBool>::default();
        let url = socket_before(
            &api,
            resumes.clone(),
            sockets.clone(),
            socket_first.clone(),
            socket_late.clone(),
            events.clone(),
        )
        .await;
        Self {
            _api: api,
            url,
            channels,
            asks,
            pages,
            teams,
            failing,
            slow,
            jitter,
            seen,
            resumes,
            sockets,
            socket_first,
            socket_late,
            events,
            dir,
        }
    }

    fn cache(&self) -> PathBuf {
        self.dir.path().join("account.sqlite")
    }

    /// Starts Matty with `open` on screen, and waits for its catch-up.
    ///
    /// The socket comes up before the first answer. When it comes up after, as
    /// on a busy computer, Matty rightly asks again for what is on screen, and
    /// the tests could not say how many requests a launch makes.
    async fn launch(&self, open: &[&str]) -> (SyncHandle, Changes) {
        self.socket_first.store(true, Ordering::Relaxed);
        let (sync, changes) = self.start(open);
        // Both, in either order. That the server took the socket is not enough: a
        // reconnect asked for before Matty knows it is up starts the first
        // connection over, and that one catches up with less.
        let (mut resynced, mut connected) = (false, false);
        while !(resynced && connected) {
            match wait_for!(changes, ChangeSet::Connection(connection) => connection) {
                Connection::Resynced => resynced = true,
                Connection::Socket(ConnectionState::Connected { .. }) => connected = true,
                _ => {}
            }
        }
        self.socket_first.store(false, Ordering::Relaxed);
        (sync, changes)
    }

    fn start(&self, open: &[&str]) -> (SyncHandle, Changes) {
        let sync = matty_sync::spawn_at(self.cache(), None).unwrap();
        // Ahead of the connection, or a busy computer can miss its changes.
        let changes = sync.subscribe();
        for channel_id in open {
            let channel_id = (*channel_id).into();
            sync.send(Command::OpenChannel { channel_id });
        }
        sync.send(Command::Connect {
            client: Client::new(&self.url).unwrap().with_token("token"),
        });
        (sync, changes)
    }

    /// Quits, and waits until the cache is written.
    async fn quit(&self, sync: SyncHandle, changes: Changes) {
        drop(sync);
        while changes.recv().await.is_ok() {}
        self.sockets.store(0, Ordering::Relaxed);
    }

    /// `channel_id` as the server has it changes.
    fn change(&self, channel_id: &str, change: impl FnOnce(&mut BTreeMap<String, Post>)) {
        change(self.channels.lock().unwrap().get_mut(channel_id).unwrap());
    }

    fn add(&self, post: Post) {
        let channel_id = post.channel_id.clone();
        self.change(&channel_id, |posts| {
            posts.insert(post.id.clone(), post);
        });
    }

    /// A post is added and sent over the socket.
    fn send(&self, post: Post) {
        let data = json!({"post": json!(post).to_string(), "channel_type": "O"});
        self.add(post);
        self.events
            .send(json!({"event": "posted", "data": data}))
            .unwrap();
    }

    /// A post that is sent lands in the cache.
    async fn live(&self, post: Post) {
        let id = post.id.clone();
        self.send(post);
        let store = Store::open(&self.cache()).unwrap();
        let landed = async || posts::exists(store.conn(), &id).unwrap();
        assert!(until(landed).await, "{id} did not arrive");
    }

    /// The cache never held a post.
    fn forget_posts(&self) {
        let store = Store::open(&self.cache()).unwrap();
        for table in ["posts", "sync_cursors WHERE key LIKE 'posts_since:%'"] {
            let forget = format!("DELETE FROM {table}");
            store.conn().execute(&forget, []).unwrap();
        }
    }

    fn delete(&self, post_id: &str, channel_id: &str, at: i64) {
        self.change(channel_id, |posts| {
            let post = posts.get_mut(post_id).unwrap();
            (post.delete_at, post.update_at) = (at, at);
        });
    }

    /// The channels asked to catch up since the last call.
    fn asked(&self) -> Vec<String> {
        let asks = std::mem::take(&mut *self.asks.lock().unwrap());
        asks.into_iter().map(|(channel_id, _)| channel_id).collect()
    }
}

/// Serves `api` at another address, where a socket connects too.
async fn socket_before(
    api: &MockServer,
    resumes: Arc<AtomicBool>,
    sockets: Arc<AtomicUsize>,
    socket_first: Arc<AtomicBool>,
    socket_late: Arc<AtomicBool>,
    events: broadcast::Sender<Value>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let api = *api.address();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let (resumes, sockets) = (resumes.clone(), sockets.clone());
            let (socket_first, socket_late) = (socket_first.clone(), socket_late.clone());
            let mut events = events.subscribe();
            tokio::spawn(async move {
                let mut head = [0; 256];
                let length = stream.peek(&mut head).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&head[..length]);
                if !head.starts_with("GET /api/v4/websocket") {
                    while socket_first.load(Ordering::Relaxed)
                        && sockets.load(Ordering::Relaxed) == 0
                    {
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                    let mut api = TcpStream::connect(api).await.unwrap();
                    let _ = tokio::io::copy_bidirectional(&mut stream, &mut api).await;
                    return;
                }
                while socket_late.load(Ordering::Relaxed) {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
                let mut seq = 1;
                let resumed = head.contains("connection_id=") && resumes.load(Ordering::Relaxed);
                if resumed {
                    let (_, next) = head.split_once("sequence_number=").unwrap();
                    let digits = next.split(|c: char| !c.is_ascii_digit()).next();
                    seq = digits.unwrap().parse().unwrap();
                }
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                let id = sockets.fetch_add(1, Ordering::Relaxed);
                if !resumed {
                    // Late, as over a slow network: Matty has gone on.
                    if id > 0 {
                        tokio::time::sleep(Duration::from_millis(300)).await;
                    }
                    let hello = json!({"event": "hello", "seq": 0,
                                       "data": {"connection_id": format!("socket{id}")}});
                    let _ = socket.send(Message::text(hello.to_string())).await;
                }
                loop {
                    tokio::select! {
                        Ok(mut event) = events.recv() => {
                            event["seq"] = seq.into();
                            seq += 1;
                            if event.get("lost").is_some() {
                                continue;
                            }
                            let _ = socket.send(Message::text(event.to_string())).await;
                        }
                        message = socket.next() => if !matches!(message, Some(Ok(_))) {
                            break;
                        },
                    }
                }
            });
        }
    });
    url
}

/// Waits until `channel_id` shows `shown`.
async fn shows(changes: &Changes, channel_id: &str, shown: &[&str]) {
    let mut last = Vec::new();
    let found = async {
        loop {
            if let ChangeSet::Posts {
                channel_id: id,
                posts,
            } = changes.recv().await.unwrap()
                && id == channel_id
            {
                last = posts.iter().map(|post| post.message.clone()).collect();
                if last == shown {
                    break;
                }
            }
        }
    };
    let found = tokio::time::timeout(Duration::from_secs(15), found).await;
    assert!(found.is_ok(), "{channel_id} shows {last:?}, not {shown:?}");
}

fn open(sync: &SyncHandle, channel_id: &str) {
    sync.send(Command::OpenChannel {
        channel_id: channel_id.into(),
    });
}

fn close(sync: &SyncHandle, channel_id: &str) {
    sync.send(Command::CloseChannel {
        channel_id: channel_id.into(),
    });
}

/// Drops the socket and connects again, and waits for the catch-up.
async fn reconnect(sync: &SyncHandle, changes: &Changes) {
    sync.send(Command::Reconnect);
    wait_for!(changes, ChangeSet::Connection(Connection::Resynced));
}

#[tokio::test(flavor = "multi_thread")]
async fn channels_with_nothing_new_cost_no_request() {
    let town = Town::new(120).await;
    let (sync, changes) = town.launch(&["c005"]).await;
    assert_eq!(town.asked(), ["c005"], "at launch");
    reconnect(&sync, &changes).await;
    assert_eq!(town.asked(), ["c005"], "at a reconnect");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_channels_with_the_newest_posts_catch_up_and_the_rest_when_they_open() {
    let town = Town::new(120).await;
    for (index, at) in (0..120).zip(2000..) {
        let channel_id = name(index);
        town.add(post(&format!("{channel_id}-new"), &channel_id, at));
    }
    let (sync, changes) = town.launch(&["c005"]).await;
    let mut asked = town.asked();
    assert_eq!(asked.remove(0), "c005", "what is on screen goes first");
    asked.sort();
    assert_eq!(asked, (70..120).map(name).collect::<Vec<_>>());

    open(&sync, "c050");
    shows(&changes, "c050", &["c050-old", "c050-new"]).await;
    assert!(until(async || town.asked() == ["c050"]).await);

    // What one catch-up brought, the next does not ask for again.
    reconnect(&sync, &changes).await;
    let mut asked = town.asked();
    asked.retain(|channel_id| channel_id != "c005" && channel_id != "c050");
    asked.sort();
    assert_eq!(
        asked,
        (19..70).filter(|i| *i != 50).map(name).collect::<Vec<_>>()
    );
}

/// The server times a post before it sends it, so one can come after a later
/// one. When the socket drops between the two, the time of the last post seen
/// is past the one that was missed.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_and_an_edit_timed_before_the_last_one_seen_are_not_missed() {
    let town = Town::new(1).await;
    town.add(post("edited", "c000", 100_000));
    let (sync, changes) = town.launch(&["c000"]).await;
    town.live(post("seen", "c000", 200_000)).await;
    town.add(post("late", "c000", 199_900));
    town.change("c000", |posts| {
        let post = posts.get_mut("edited").unwrap();
        (post.message, post.edit_at, post.update_at) = ("late edit".into(), 199_800, 199_800);
    });
    reconnect(&sync, &changes).await;
    shows(&changes, "c000", &["c000-old", "late edit", "late", "seen"]).await;
}

/// What the cache holds comes again with the catch-up. An answer from before a
/// reaction and a reply that came live meanwhile does not take them away.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_that_comes_again_keeps_what_came_after_the_answer() {
    let town = Town::new(1).await;
    let (sync, changes) = town.launch(&["c000"]).await;
    let reply = |id: &str, at| Post {
        root_id: "root".into(),
        ..post(id, "c000", at)
    };
    let replied = |count, at| {
        town.change("c000", |posts| {
            let root = posts.get_mut("root").unwrap();
            (root.reply_count, root.update_at) = (count, at);
        });
    };
    town.live(post("root", "c000", 100_000)).await;
    town.live(reply("first", 101_000)).await;
    replied(1, 101_000);
    town.asked();
    town.slow.store(true, Ordering::Relaxed);
    sync.send(Command::Reconnect);
    assert!(until(async || town.asked() == ["c000"]).await);
    assert!(until(async || town.sockets.load(Ordering::Relaxed) > 1).await);

    let reaction = json!({"user_id": "bob", "post_id": "root", "emoji_name": "tada",
                          "create_at": 101_500});
    let data = json!({"reaction": reaction.to_string()});
    town.events
        .send(json!({"event": "reaction_added", "data": data}))
        .unwrap();
    town.live(reply("second", 102_000)).await;
    replied(2, 102_000);
    let store = Store::open(&town.cache()).unwrap();
    let root = || posts::post(store.conn(), "root").unwrap().unwrap();
    assert!(until(async || root().metadata.reactions.len() == 1).await);
    wait_for!(changes, ChangeSet::Connection(Connection::Resynced));
    town.quit(sync, changes).await;
    assert_eq!(root().metadata.reactions.len(), 1);
    assert_eq!(root().reply_count, 2);
}

/// A missed reply counts in its thread, also when a later post came first.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_timed_before_the_last_post_seen_counts() {
    let town = Town::new(1).await;
    let (sync, changes) = town.launch(&["c000"]).await;
    town.live(post("root", "c000", 100_000)).await;
    town.live(post("seen", "c000", 200_000)).await;
    town.add(Post {
        root_id: "root".into(),
        ..post("late", "c000", 199_900)
    });
    town.change("c000", |posts| {
        let root = posts.get_mut("root").unwrap();
        (root.reply_count, root.update_at) = (1, 199_900);
    });
    reconnect(&sync, &changes).await;
    town.quit(sync, changes).await;
    let store = Store::open(&town.cache()).unwrap();
    assert!(posts::exists(store.conn(), "late").unwrap());
    let root = posts::post(store.conn(), "root").unwrap().unwrap();
    assert_eq!(root.reply_count, 1);
}

/// The same words sent twice are two messages. The first comes again without
/// the id it was sent with, and the second is still waiting.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_sent_twice_is_not_taken_for_the_first_after_a_reconnect() {
    let town = Town::new(1).await;
    let (sync, changes) = town.launch(&["c000"]).await;
    let sent = Post {
        user_id: ME.into(),
        pending_post_id: format!("{ME}:1"),
        ..post("first", "c000", posts::now_ms())
    };
    town.live(sent).await;
    town.change("c000", |posts| {
        posts.get_mut("first").unwrap().pending_post_id.clear();
    });
    reconnect(&sync, &changes).await;
    town.quit(sync, changes).await;
    let store = Store::open(&town.cache()).unwrap();
    let first = posts::post(store.conn(), "first").unwrap().unwrap();
    assert_eq!(first.pending_post_id, format!("{ME}:1"));
}

/// A root that changed after the missed reply came with the server's count.
#[tokio::test(flavor = "multi_thread")]
async fn a_missed_reply_that_the_server_counted_is_not_counted_again() {
    let town = Town::new(1).await;
    let (sync, changes) = town.launch(&["c000"]).await;
    town.live(post("root", "c000", 199_000)).await;
    town.add(Post {
        root_id: "root".into(),
        ..post("late", "c000", 199_900)
    });
    let pinned = Post {
        is_pinned: true,
        reply_count: 1,
        update_at: 200_000,
        ..post("root", "c000", 199_000)
    };
    town.add(pinned.clone());
    let data = json!({"post": json!(pinned).to_string()});
    town.events
        .send(json!({"event": "post_edited", "data": data}))
        .unwrap();
    let store = Store::open(&town.cache()).unwrap();
    let root = || posts::post(store.conn(), "root").unwrap().unwrap();
    assert!(until(async || root().is_pinned).await);
    reconnect(&sync, &changes).await;
    town.quit(sync, changes).await;
    assert!(posts::exists(store.conn(), "late").unwrap());
    assert_eq!(root().reply_count, 1);
}

/// A network can hold the socket back long after the lists loaded. No event
/// tells of a message from in between, in any channel.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_from_before_the_first_socket_counts() {
    let town = Town::new(2).await;
    town.socket_late.store(true, Ordering::Relaxed);
    let (sync, changes) = town.start(&["c001"]);
    wait_for!(changes, ChangeSet::Connection(Connection::Resynced));
    town.add(post("missed", "c000", 100_000));

    let store = Store::open(&town.cache()).unwrap();
    let count = || {
        let channel = matty_store::sidebar::channel(store.conn(), "c000").unwrap();
        channel.unwrap().total_msg_count
    };
    assert_eq!(count(), 1);
    town.socket_late.store(false, Ordering::Relaxed);
    assert!(until(async || count() == 2).await, "it is not unread");
    town.quit(sync, changes).await;
}

/// A reply whose delete was missed no longer counts, and its event, when it
/// comes after all, does not take away another.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_deleted_before_the_last_post_seen_counts_no_more() {
    let town = Town::new(1).await;
    let (sync, changes) = town.launch(&["c000"]).await;
    let reply = |id: &str, at| Post {
        root_id: "root".into(),
        ..post(id, "c000", at)
    };
    town.live(post("root", "c000", 100_000)).await;
    town.live(reply("stays", 100_500)).await;
    town.live(reply("gone", 101_000)).await;
    town.live(post("seen", "c000", 102_000)).await;
    town.change("c000", |posts| {
        let gone = posts.get_mut("gone").unwrap();
        (gone.delete_at, gone.update_at) = (101_900, 101_900);
    });
    reconnect(&sync, &changes).await;
    let store = Store::open(&town.cache()).unwrap();
    let count = || {
        let root = posts::post(store.conn(), "root").unwrap();
        root.unwrap().reply_count
    };
    assert!(until(async || count() == 1).await);

    let deleted = Post {
        delete_at: 101_900,
        ..reply("gone", 101_000)
    };
    let data = json!({"post": json!(deleted).to_string()});
    town.events
        .send(json!({"event": "post_deleted", "data": data}))
        .unwrap();
    town.live(post("after", "c000", 103_000)).await;
    town.quit(sync, changes).await;
    assert_eq!(count(), 1);
}

/// Nor is its thread unread for it. The cache may never have had the reply.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_not_unread_for_a_reply_deleted_meanwhile() {
    for held in [true, false] {
        let town = Town::new(1).await;
        let (sync, changes) = town.launch(&["c000"]).await;
        let root = post("root", "c000", 100_000);
        let reply = Post {
            root_id: "root".into(),
            ..post("reply", "c000", 101_000)
        };
        town.live(root.clone()).await;
        if held {
            town.live(reply.clone()).await;
        }
        let thread = json!({"id": "root", "reply_count": 1, "last_reply_at": 101_000,
            "unread_replies": 1, "unread_mentions": 1, "post": json!(root)});
        let data = json!({"thread": thread.to_string()});
        let event = json!({"event": "thread_updated", "data": data,
            "broadcast": {"team_id": "t1"}});
        town.events.send(event).unwrap();
        let store = Store::open(&town.cache()).unwrap();
        let unread = || {
            let threads = posts::threads(store.conn(), "t1", false, 9).unwrap();
            threads
                .first()
                .map(|t| (t.unread_replies, t.unread_mentions))
        };
        assert!(until(async || unread() == Some((1, 1))).await);

        town.change("c000", |posts| {
            posts.insert(
                "reply".into(),
                Post {
                    delete_at: 103_000,
                    update_at: 103_000,
                    ..reply
                },
            );
            posts.get_mut("root").unwrap().update_at = 103_000;
        });
        reconnect(&sync, &changes).await;
        assert!(
            until(async || unread() == Some((0, 0))).await,
            "held: {held}"
        );
        town.quit(sync, changes).await;
    }
}

/// An answer from before a reply was deleted does not count it again.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_deleted_after_the_answer_stays_uncounted() {
    let town = Town::new(1).await;
    let (sync, changes) = town.launch(&["c000"]).await;
    let reply = Post {
        root_id: "root".into(),
        ..post("reply", "c000", 101_000)
    };
    town.live(post("root", "c000", 100_000)).await;
    town.live(reply.clone()).await;
    town.change("c000", |posts| {
        let root = posts.get_mut("root").unwrap();
        (root.reply_count, root.update_at) = (1, 101_000);
    });
    town.asked();
    town.slow.store(true, Ordering::Relaxed);
    sync.send(Command::Reconnect);
    assert!(until(async || town.asked() == ["c000"]).await);
    assert!(until(async || town.sockets.load(Ordering::Relaxed) > 1).await);

    let deleted = Post {
        delete_at: 102_000,
        ..reply
    };
    let data = json!({"post": json!(deleted).to_string()});
    town.events
        .send(json!({"event": "post_deleted", "data": data}))
        .unwrap();
    wait_for!(changes, ChangeSet::Connection(Connection::Resynced));
    town.quit(sync, changes).await;
    let store = Store::open(&town.cache()).unwrap();
    let root = posts::post(store.conn(), "root").unwrap().unwrap();
    assert_eq!(root.reply_count, 0);
}

/// An old post that the cache does not have comes again for its new reply. It
/// is not stored: scrolling up would start at it and skip what came after it.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_post_with_a_new_reply_makes_no_gap() {
    let town = Town::new(1).await;
    let (sync, changes) = town.launch(&["c000"]).await;
    town.live(Post {
        root_id: "root".into(),
        ..post("reply", "c000", 200_000)
    })
    .await;
    town.add(Post {
        update_at: 200_000,
        reply_count: 1,
        ..post("root", "c000", 500)
    });
    reconnect(&sync, &changes).await;
    town.quit(sync, changes).await;
    let store = Store::open(&town.cache()).unwrap();
    assert!(!posts::exists(store.conn(), "root").unwrap());
    assert!(posts::exists(store.conn(), "reply").unwrap());
}

/// A missed edit changes the words, and not which unsent message it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_missed_edit_keeps_the_id_a_message_was_sent_with() {
    let town = Town::new(1).await;
    let (sync, changes) = town.launch(&["c000"]).await;
    let sent = Post {
        user_id: ME.into(),
        pending_post_id: format!("{ME}:1"),
        ..post("mine", "c000", 199_000)
    };
    town.live(sent).await;
    town.live(post("seen", "c000", 200_000)).await;
    town.change("c000", |posts| {
        let mine = posts.get_mut("mine").unwrap();
        mine.pending_post_id.clear();
        mine.message = "fixed".into();
        (mine.edit_at, mine.update_at) = (199_900, 199_900);
    });
    reconnect(&sync, &changes).await;
    town.quit(sync, changes).await;
    let store = Store::open(&town.cache()).unwrap();
    let mine = posts::post(store.conn(), "mine").unwrap().unwrap();
    assert_eq!(mine.message, "fixed");
    assert_eq!(mine.pending_post_id, format!("{ME}:1"));
}

/// A delete does not move a channel's time, so nothing tells Matty of one it
/// missed. A restart, a reconnect and a post that arrives before the channel
/// opens all leave that to find.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_missed_off_screen_shows_when_the_channel_opens() {
    let town = Town::new(3).await;
    town.add(post("doomed", "c000", 1500));
    let (sync, changes) = town.launch(&["c002"]).await;
    // Seen, then left.
    open(&sync, "c000");
    shows(&changes, "c000", &["c000-old", "doomed"]).await;
    close(&sync, "c000");
    town.quit(sync, changes).await;
    town.asked();

    town.delete("doomed", "c000", 1600);
    let (sync, changes) = town.launch(&["c002"]).await;
    reconnect(&sync, &changes).await;
    town.quit(sync, changes).await;
    let (sync, changes) = town.launch(&["c002"]).await;
    town.live(post("live", "c000", 1700)).await;
    assert!(!town.asked().contains(&"c000".to_owned()));

    open(&sync, "c000");
    shows(&changes, "c000", &["c000-old", "live"]).await;
    assert_eq!(town.asked(), ["c000"]);
    // It has all its news now, and opening it again asks nothing.
    close(&sync, "c000");
    open(&sync, "c000");
    open(&sync, "c001");
    assert!(until(async || town.asked() == ["c001"]).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_and_an_edit_missed_off_screen_are_there_when_the_channel_opens() {
    let town = Town::new(3).await;
    let (sync, changes) = town.launch(&["c002"]).await;
    town.add(post("missed", "c000", 2000));
    town.change("c001", |posts| {
        let post = posts.get_mut("c001-old").unwrap();
        (post.message, post.edit_at, post.update_at) = ("edited".into(), 2100, 2100);
    });
    reconnect(&sync, &changes).await;
    town.quit(sync, changes).await;
    let store = Store::open(&town.cache()).unwrap();
    let stored = |id: &str| posts::post(store.conn(), id).unwrap().unwrap().message;
    assert_eq!(stored("missed"), "missed");
    assert_eq!(stored("c001-old"), "edited");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_catch_up_that_failed_or_was_cut_short_starts_again_at_the_same_place() {
    let town = Town::new(3).await;
    town.add(post("missed", "c000", 2000));
    town.failing.store(true, Ordering::Relaxed);
    let (sync, changes) = town.launch(&["c002"]).await;
    // Newer than the missed one.
    town.live(post("live", "c000", 3000)).await;
    town.quit(sync, changes).await;

    town.failing.store(false, Ordering::Relaxed);
    town.slow.store(true, Ordering::Relaxed);
    town.asked();
    let (sync, changes) = town.start(&["c002"]);
    assert!(until(async || town.asked().contains(&"c000".to_owned())).await);
    town.quit(sync, changes).await;

    town.slow.store(false, Ordering::Relaxed);
    let (_sync, changes) = town.launch(&["c000"]).await;
    let last = town.asks.lock().unwrap().last().cloned();
    assert_eq!(last, Some(("c000".to_owned(), 1)));
    shows(&changes, "c000", &["c000-old", "missed", "live"]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_that_failed_to_catch_up_tries_again_when_it_opens() {
    let town = Town::new(1).await;
    town.add(post("doomed", "c000", 1500));
    let (sync, changes) = town.launch(&["c000"]).await;
    town.delete("doomed", "c000", 1600);
    town.failing.store(true, Ordering::Relaxed);
    reconnect(&sync, &changes).await;
    town.failing.store(false, Ordering::Relaxed);
    close(&sync, "c000");
    open(&sync, "c000");
    shows(&changes, "c000", &["c000-old"]).await;
}

/// After a long gap the latest page takes the place of the cached posts, and
/// of one that arrived while that page was on its way.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_that_arrives_while_a_channel_starts_over_is_kept() {
    let town = Town::new(3).await;
    town.add(post("missed", "c000", DAY));
    town.slow.store(true, Ordering::Relaxed);
    let (_sync, changes) = town.start(&[]);
    wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
    assert!(until(async || town.pages.load(Ordering::Relaxed) == 1).await);
    town.live(post("live", "c000", DAY + 1)).await;
    wait_for!(changes, ChangeSet::Connection(Connection::Resynced));
    assert!(until(async || town.asked() == ["c000"]).await);
    let store = Store::open(&town.cache()).unwrap();
    let live = async || posts::exists(store.conn(), "live").unwrap();
    assert!(until(live).await);
}

/// A message can come before its channel's first page, which then never does.
/// Its delete is found all the same, also after a newer message.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_is_not_missed_when_the_first_page_never_came() {
    missed_delete(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_first_page_tells_of_a_delete_before_it() {
    missed_delete(false).await;
}

async fn missed_delete(news: bool) {
    let town = Town::new(1).await;
    town.forget_posts();
    town.failing.store(true, Ordering::Relaxed);
    let (sync, changes) = town.start(&["c000"]);
    wait_for!(
        changes,
        ChangeSet::Connection(Connection::ChannelFailed { .. })
    );
    assert!(until(async || town.sockets.load(Ordering::Relaxed) > 0).await);
    town.failing.store(false, Ordering::Relaxed);
    town.slow.store(true, Ordering::Relaxed);
    town.pages.store(0, Ordering::Relaxed);
    sync.send(Command::Reconnect);
    assert!(until(async || town.pages.load(Ordering::Relaxed) > 0).await);
    town.live(post("doomed", "c000", 1500)).await;
    town.quit(sync, changes).await;
    let store = Store::open(&town.cache()).unwrap();
    assert!(!posts::exists(store.conn(), "c000-old").unwrap());
    drop(store);

    town.slow.store(false, Ordering::Relaxed);
    town.delete("doomed", "c000", 1600);
    let (sync, changes) = town.launch(&[]).await;
    // Long after, past what a catch-up asks for again.
    if news {
        town.live(post("live", "c000", 200_000)).await;
    }
    open(&sync, "c000");
    let shown: &[_] = if news {
        &["c000-old", "live"]
    } else {
        &["c000-old"]
    };
    shows(&changes, "c000", shown).await;
}

/// An event the cache could not store does not come again. The channel's
/// catch-up brings it, also after a later event that was stored.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_the_cache_could_not_store_comes_with_the_catch_up() {
    let town = Town::new(3).await;
    let (sync, changes) = town.launch(&["c002"]).await;
    let store = Store::open(&town.cache()).unwrap();
    let full = "CREATE TRIGGER full BEFORE INSERT ON posts WHEN NEW.id = 'lost'
                BEGIN SELECT RAISE(ABORT, 'disk full'); END";
    store.conn().execute_batch(full).unwrap();
    town.asked();
    town.send(post("lost", "c002", 1500));
    assert!(until(async || town.asked() == ["c002"]).await);
    store.conn().execute_batch("DROP TRIGGER full").unwrap();
    town.live(post("live", "c002", 1600)).await;
    reconnect(&sync, &changes).await;
    shows(&changes, "c002", &["c002-old", "lost", "live"]).await;
}

/// The server's `hello` says it could not resume after Matty has gone on
/// with the socket and caught up. What came between is in neither.
#[tokio::test(flavor = "multi_thread")]
async fn a_socket_the_server_cannot_resume_misses_nothing_before_its_hello() {
    let town = Town::new(3).await;
    let (sync, changes) = town.launch(&["c002"]).await;
    town.resumes.store(false, Ordering::Relaxed);
    town.asked();
    sync.send(Command::Reconnect);
    assert!(until(async || town.asked() == ["c002"]).await);
    town.add(post("between", "c002", 1500));
    shows(&changes, "c002", &["c002-old", "between"]).await;
    assert_eq!(town.asked(), ["c002"]);
}

/// A post that arrives before the first page of a channel the cache never
/// held does not stand for that page.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_that_comes_before_a_channels_first_page_does_not_replace_it() {
    let town = Town::new(1).await;
    town.forget_posts();
    town.failing.store(true, Ordering::Relaxed);
    let (sync, changes) = town.start(&["c000"]);
    wait_for!(
        changes,
        ChangeSet::Connection(Connection::ChannelFailed { .. })
    );
    assert!(until(async || town.sockets.load(Ordering::Relaxed) > 0).await);
    town.failing.store(false, Ordering::Relaxed);
    town.slow.store(true, Ordering::Relaxed);
    town.pages.store(0, Ordering::Relaxed);
    sync.send(Command::Reconnect);
    assert!(until(async || town.pages.load(Ordering::Relaxed) > 0).await);
    town.live(post("live", "c000", DAY)).await;
    shows(&changes, "c000", &["c000-old", "live"]).await;
}

/// A busy channel does not wait for its opening, when all that arrived
/// would come again.
#[tokio::test(flavor = "multi_thread")]
async fn a_busy_channel_catches_up_before_it_opens() {
    let town = Town::new(3).await;
    town.add(post("doomed", "c000", 1500));
    let (sync, changes) = town.launch(&["c002"]).await;
    town.quit(sync, changes).await;
    town.delete("doomed", "c000", 1600);
    let (_sync, _changes) = town.launch(&["c002"]).await;
    town.asked();
    for at in 2000..2100 {
        town.live(post(&format!("live{at}"), "c000", at)).await;
    }
    assert!(until(async || town.asks.lock().unwrap().len() == 1).await);
    assert_eq!(town.asked(), ["c000"]);
}

/// An answer from before the socket dropped says nothing about what came
/// after it.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_from_before_a_gap_does_not_end_the_catch_up() {
    let town = Town::new(3).await;
    town.add(post("doomed", "c000", 1500));
    let (sync, changes) = town.launch(&["c002"]).await;
    town.quit(sync, changes).await;
    let (sync, changes) = town.launch(&["c002"]).await;
    town.asked();

    town.slow.store(true, Ordering::Relaxed);
    open(&sync, "c000");
    assert!(until(async || town.asked() == ["c000"]).await);
    close(&sync, "c000");
    town.delete("doomed", "c000", 1600);
    reconnect(&sync, &changes).await;

    open(&sync, "c000");
    shows(&changes, "c000", &["c000-old"]).await;
}

/// However long the gap, a channel on screen keeps the posts the user is
/// reading: it gets what changed, not the latest page. But the server sends
/// no more than 1000 changes, and does not say when it has more.
#[tokio::test(flavor = "multi_thread")]
async fn a_channel_on_screen_starts_over_only_when_too_much_changed() {
    let town = Town::new(1).await;
    let store = Store::open(&town.cache()).unwrap();
    let cached = post("unknown to the server", "c000", 1000);
    posts::insert_posts(store.conn(), &[cached]).unwrap();
    drop(store);
    for (from, count, kept) in [(DAY, 1, true), (2 * DAY, 1000, false)] {
        for at in from..from + count {
            town.add(post(&format!("new{at}"), "c000", at));
        }
        let (sync, changes) = town.launch(&["c000"]).await;
        town.quit(sync, changes).await;
        let store = Store::open(&town.cache()).unwrap();
        let cached = posts::exists(store.conn(), "unknown to the server").unwrap();
        assert_eq!(cached, kept, "{count} new posts");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peek_and_a_thread_catch_their_channel_up() {
    let town = Town::new(3).await;
    town.add(post("doomed", "c000", 1500));
    let (sync, changes) = town.launch(&["c002"]).await;
    town.quit(sync, changes).await;
    town.delete("doomed", "c000", 1600);
    let (sync, changes) = town.launch(&["c002"]).await;
    town.asked();

    let channel_id = "c000".to_owned();
    sync.send(Command::Peek { channel_id });
    let peeked = |posts: &[Post]| posts.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
    let cached = wait_for!(changes, ChangeSet::Peeked { posts, .. } => peeked(&posts));
    assert_eq!(cached, ["c000-old", "doomed"], "the cache answers at once");
    let caught_up = wait_for!(changes, ChangeSet::Peeked { posts, .. } => peeked(&posts));
    assert_eq!(caught_up, ["c000-old"]);
    assert_eq!(town.asked(), ["c000"]);

    sync.send(Command::OpenThread {
        root_id: old("c001"),
    });
    assert!(until(async || town.asked() == ["c001"]).await);
}

/// A message or a read that comes while the teams' answer is on its way, from
/// before it, still counts.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_from_before_a_message_does_not_undo_its_count() {
    let town = Town::new(3).await;
    let (sync, changes) = town.launch(&[]).await;
    town.slow.store(true, Ordering::Relaxed);
    let before = town.teams.load(Ordering::Relaxed);
    sync.send(Command::Reconnect);
    assert!(until(async || town.teams.load(Ordering::Relaxed) > before).await);
    town.live(post("live", "c000", 2000)).await;
    wait_for!(changes, ChangeSet::Connection(Connection::Resynced));
    let store = Store::open(&town.cache()).unwrap();
    let counted = async || town.differs(&store, "c000").is_none();
    assert!(until(counted).await, "{:?}", town.differs(&store, "c000"));
}

impl Town {
    /// One thing that happens on the server at `at`, whose event may be lost.
    fn happen(&self, random: &mut Random, at: i64) -> String {
        let channel_id = name(random.below(self.channels.lock().unwrap().len() as u64) as usize);
        let lost = random.one_in(3);
        let ids: Vec<String> = self.channels.lock().unwrap()[&channel_id]
            .values()
            .filter(|post| post.delete_at == 0)
            .map(|post| post.id.clone())
            .collect();
        let chosen = ids.get(random.below(ids.len().max(1) as u64) as usize);
        let changed = |id: &str| json!(self.channels.lock().unwrap()[&channel_id][id]).to_string();
        let mut event = match (random.below(8), chosen) {
            (0, Some(id)) => {
                self.change(&channel_id, |posts| {
                    let post = posts.get_mut(id).unwrap();
                    post.message = format!("edited at {at}");
                    (post.edit_at, post.update_at) = (at, at);
                });
                json!({"event": "post_edited", "data": {"post": changed(id)}})
            }
            (1, Some(id)) => {
                let before = changed(id);
                self.delete(id, &channel_id, at);
                let mut post: Value = serde_json::from_str(&before).unwrap();
                post["delete_at"] = at.into();
                json!({"event": "post_deleted", "data": {"post": post.to_string()}})
            }
            (2, _) => {
                let messages = self.channels.lock().unwrap()[&channel_id].len();
                let seen = Seen {
                    messages,
                    mentions: 0,
                    at,
                };
                self.seen.lock().unwrap().insert(channel_id.clone(), seen);
                json!({"event": "multiple_channels_viewed",
                       "data": {"channel_times": {&channel_id: at}}})
            }
            _ => {
                let new = post(&format!("p{at}"), &channel_id, at);
                let mentions: &[&str] = if random.one_in(3) { &[ME] } else { &[] };
                let mut seen = self.seen.lock().unwrap();
                seen.get_mut(&channel_id).unwrap().mentions += mentions.len() as i64;
                let data = json!({"post": json!(new).to_string(), "channel_type": "O",
                                  "mentions": json!(mentions).to_string()});
                self.add(new);
                json!({"event": "posted", "data": data})
            }
        };
        let what = format!("{at} {channel_id} lost={lost} {event}");
        if lost {
            event["lost"] = true.into();
        }
        let _ = self.events.send(event);
        what
    }

    /// What the cache has of a channel that the server has not, or the other
    /// way around.
    fn differs(&self, store: &Store, channel_id: &str) -> Option<String> {
        let conn = store.conn();
        let held = self.channels.lock().unwrap()[channel_id].clone();
        let count = held.len() as i64;
        let held: Vec<(String, String)> = held
            .into_values()
            .filter(|post| post.delete_at == 0)
            .map(|post| (post.id, post.message))
            .collect();
        let mut cached = conn
            .prepare(
                "SELECT id, message FROM posts WHERE channel_id = ?1 AND delete_at = 0 ORDER BY id",
            )
            .unwrap();
        let cached: Vec<(String, String)> = cached
            .query_map([channel_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        if cached != held {
            return Some(format!("{channel_id}: {cached:?}, not {held:?}"));
        }
        let seen = self.seen.lock().unwrap()[channel_id].clone();
        let unread = (count - seen.messages as i64, seen.mentions);
        let shown: (i64, i64) = conn
            .query_row(
                "SELECT ch.total_msg_count - m.msg_count, m.mention_count
                 FROM channels ch JOIN channel_members m ON m.channel_id = ch.id
                 WHERE ch.id = ?1",
                [channel_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        (shown != unread).then(|| format!("{channel_id}: unread {shown:?}, not {unread:?}"))
    }
}

/// Whatever is lost, late, out of order or refused on the way, a channel
/// opened once the network is back is the server's, and so is its unread
/// count.
#[tokio::test(flavor = "multi_thread")]
async fn after_any_bad_network_the_cache_is_what_the_server_has() {
    for seed in 1..=2_u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let town = Town::new(6).await;
        let mut on_screen: Vec<String> = vec![name(0)];
        let (mut sync, mut changes) = town.launch(&["c000"]).await;
        let mut at = 10_000;
        let mut log = Vec::new();
        for _ in 0..80 {
            at += 1 + random.below(50) as i64;
            match random.below(24) {
                0..14 => log.push(town.happen(&mut random, at)),
                14..17 => {
                    let channel_id = name(random.below(6) as usize);
                    log.push(format!("toggle {channel_id}"));
                    if on_screen.contains(&channel_id) {
                        on_screen.retain(|id| *id != channel_id);
                        close(&sync, &channel_id);
                    } else {
                        open(&sync, &channel_id);
                        on_screen.push(channel_id);
                    }
                }
                17..19 => {
                    let resumes = random.one_in(2);
                    town.resumes.store(resumes, Ordering::Relaxed);
                    log.push(format!("reconnect resumes={resumes}"));
                    sync.send(Command::Reconnect);
                }
                19 => {
                    let failing = random.one_in(2);
                    log.push(format!("failing={failing}"));
                    town.failing.store(failing, Ordering::Relaxed);
                }
                20..22 => town.jitter.store(random.below(60), Ordering::Relaxed),
                22 if random.one_in(3) => {
                    log.push("restart".into());
                    town.quit(sync, changes).await;
                    let shown: Vec<&str> = on_screen.iter().map(String::as_str).collect();
                    (sync, changes) = town.start(&shown);
                }
                _ => at += random.below(3) as i64 * DAY / 5,
            }
            tokio::time::sleep(Duration::from_millis(random.below(12))).await;
        }
        town.failing.store(false, Ordering::Relaxed);
        town.jitter.store(0, Ordering::Relaxed);
        reconnect(&sync, &changes).await;
        let store = Store::open(&town.cache()).unwrap();
        for index in 0..6 {
            open(&sync, &name(index));
        }
        let differs = || (0..6).find_map(|index| town.differs(&store, &name(index)));
        let same = until(async || differs().is_none()).await;
        assert!(same, "seed {seed}: {:?}\n{}", differs(), log.join("\n"));
    }
}

/// The open channel's news is asked for before the account has loaded, and
/// shows with it, though the page asked for after that is slow. What changes
/// between that early page and the connection comes as ever.
#[tokio::test(flavor = "multi_thread")]
async fn an_open_channels_news_does_not_wait_for_a_page_after_the_account() {
    let town = Town::new(2).await;
    let (me, unread) = ("/users/me$", "/channels/c001/posts/unread$");
    let slow = |path: &str, answer: ResponseTemplate, wait: Duration| {
        let mock = wiremock::Mock::given(method("GET")).and(path_regex(path));
        mock.respond_with(answer.set_delay(wait))
    };
    // Long enough for a busy computer to ask for the page meanwhile.
    let account_takes = Duration::from_secs(2);
    let account = ok(json!({"id": ME, "username": "me"}));
    slow(me, account, account_takes)
        .with_priority(1)
        .mount(&town._api)
        .await;
    town.add(post("news", "c001", 2000));
    town.add(post("deleted", "c001", 2001));
    let page = list(town.channels.lock().unwrap()["c001"].clone().into_values());
    wiremock::Mock::given(method("GET"))
        .and(path_regex(unread))
        .respond_with(page)
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&town._api)
        .await;
    let refused = ResponseTemplate::new(500);
    slow(unread, refused, Duration::from_millis(600))
        .with_priority(2)
        .mount(&town._api)
        .await;

    let started = std::time::Instant::now();
    let (_sync, changes) = town.start(&["c001"]);
    let asked = || async {
        let requests = town._api.received_requests().await.unwrap();
        let at = |r: &&Request| r.url.path().ends_with("/channels/c001/posts/unread");
        requests.iter().filter(at).count()
    };
    assert!(until(async || asked().await == 1).await);
    assert!(
        started.elapsed() < account_takes,
        "before the account answered"
    );
    town.delete("deleted", "c001", 2500);
    town.add(post("later", "c001", 3000));
    shows(&changes, "c001", &["c001-old", "news", "later"]).await;
    assert_eq!(asked().await, 2, "and once more after it");
}

/// A delete missed in a channel that is not on screen: nothing catches it up
/// until it opens. A reply comes while that answer is on its way.
#[tokio::test(flavor = "multi_thread")]
async fn a_missed_delete_leaves_a_new_reply_unread() {
    let town = Town::new(2).await;
    let (sync, changes) = town.launch(&["c001"]).await;
    let store = Store::open(&town.cache()).unwrap();
    let root = post("root", "c000", 100_000);
    let reply = |id: &str, at| Post {
        root_id: "root".into(),
        ..post(id, "c000", at)
    };
    let thread = |count: i64, last: i64| {
        let t = json!({"id": "root", "reply_count": count, "last_reply_at": last, "last_viewed_at": 0,
            "unread_replies": count, "unread_mentions": count, "post": json!(root)});
        town.events
            .send(
                json!({"event": "thread_updated", "data": {"thread": t.to_string()},
            "broadcast": {"team_id": "t1"}}),
            )
            .unwrap();
    };
    let unread = || {
        posts::threads(store.conn(), "t1", false, 9)
            .unwrap()
            .first()
            .map(|t| (t.reply_count, t.unread_replies, t.unread_mentions))
    };
    town.live(root.clone()).await;
    town.live(reply("a", 101_000)).await;
    thread(1, 101_000);
    assert!(until(async || unread() == Some((1, 1, 1))).await);
    reconnect(&sync, &changes).await;
    thread(1, 101_000);
    town.asked();
    // Deleted, missed.
    town.change("c000", |p| {
        let a = p.get_mut("a").unwrap();
        (a.delete_at, a.update_at) = (102_000, 102_000);
        let r = p.get_mut("root").unwrap();
        (r.update_at, r.reply_count) = (102_000, 0);
    });
    reconnect(&sync, &changes).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    town.slow.store(true, Ordering::Relaxed);
    open(&sync, "c000");
    assert!(until(async || town.asked().contains(&"c000".to_owned())).await);
    let mut new = reply("d", 103_000);
    new.reply_count = 1;
    town.events
        .send(
            json!({"event": "posted", "data": {"post": json!(new).to_string(), "channel_type": "O",
        "mentions": json!([ME]).to_string()}}),
        )
        .unwrap();
    thread(1, 103_000);
    assert!(until(async || posts::exists(store.conn(), "d").unwrap()).await);
    tokio::time::sleep(Duration::from_millis(100)).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let now = unread();
    town.quit(sync, changes).await;
    assert_eq!(now, Some((1, 1, 1)));
}

/// A channel and its membership are asked for (here: it was converted). While
/// the membership is on its way, a mention arrives. The user had viewed here,
/// just before an older post's event came.
#[tokio::test(flavor = "multi_thread")]
async fn a_mention_outlives_a_membership_from_before_it() {
    let town = Town::new(2).await;
    let (sync, changes) = town.launch(&["c001"]).await;
    let store = Store::open(&town.cache()).unwrap();
    let state = || {
        let c = matty_store::sidebar::channel(store.conn(), "c000")
            .unwrap()
            .unwrap();
        let m = matty_store::sidebar::channel_member(store.conn(), "c000", ME)
            .unwrap()
            .unwrap();
        (
            c.total_msg_count,
            m.msg_count,
            m.mention_count,
            m.last_viewed_at,
            m.last_update_at,
        )
    };
    // Viewed here: this computer's time, later than the post's, whose event comes next.
    sync.send(Command::ViewChannel {
        channel_id: "c000".into(),
        prev_channel_id: String::new(),
    });
    assert!(until(async || state().3 > 0).await);
    town.live(post("p", "c000", 100_000)).await;
    // The server's view has read p too.
    *town.seen.lock().unwrap().get_mut("c000").unwrap() = Seen {
        messages: 2,
        mentions: 0,
        at: 100_000,
    };
    let stale = member("c000", &town.seen.lock().unwrap()["c000"]);
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    Mock::given(method("GET"))
        .and(path_regex("/channels/c000/members/me$"))
        .respond_with(move |_: &Request| {
            count.fetch_add(1, Ordering::Relaxed);
            ok(stale.clone()).set_delay(SLOW)
        })
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&town._api)
        .await;
    town.events
        .send(json!({"event": "channel_converted", "data": {"channel_id": "c000"}}))
        .unwrap();
    assert!(until(async || asked.load(Ordering::Relaxed) == 1).await);
    let q = post("q", "c000", 101_000);
    *town.seen.lock().unwrap().get_mut("c000").unwrap() = Seen {
        messages: 2,
        mentions: 1,
        at: 100_000,
    };
    town.add(q.clone());
    town.events
        .send(
            json!({"event": "posted", "data": {"post": json!(q).to_string(), "channel_type": "O",
        "mentions": json!([ME]).to_string()}}),
        )
        .unwrap();
    assert!(until(async || state().2 == 1).await);
    tokio::time::sleep(Duration::from_secs(3)).await;
    let now = state();
    town.quit(sync, changes).await;
    assert_eq!(now.2, 1, "{now:?}");
}

/// Starts with an empty cache, which ends in no catch-up.
async fn start_read(town: &Town) -> (SyncHandle, Changes) {
    // Read, so that its page is not fetched ahead.
    town.seen.lock().unwrap().get_mut("c000").unwrap().messages =
        town.channels.lock().unwrap()["c000"].len();
    let (sync, changes) = town.start(&[]);
    wait_for!(
        changes,
        ChangeSet::Connection(Connection::Socket(ConnectionState::Connected { .. }))
    );
    tokio::time::sleep(Duration::from_millis(700)).await;
    (sync, changes)
}

/// Opens a channel the cache never held; its first page takes SLOW and fails.
async fn first_page_fails_slowly(town: &Town) -> (SyncHandle, Changes) {
    town.forget_posts();
    let (sync, changes) = start_read(town).await;
    town.failing.store(true, Ordering::Relaxed);
    town.slow.store(true, Ordering::Relaxed);
    town.pages.store(0, Ordering::Relaxed);
    open(&sync, "c000");
    assert!(until(async || town.pages.load(Ordering::Relaxed) > 0).await);
    (sync, changes)
}

/// A message that came while the first page failed does not stand for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_page_that_failed_comes_after_a_reconnect() {
    let town = Town::new(1).await;
    let (sync, changes) = first_page_fails_slowly(&town).await;
    town.live(post("live", "c000", DAY)).await;
    wait_for!(
        changes,
        ChangeSet::Connection(Connection::ChannelFailed { .. })
    );
    town.failing.store(false, Ordering::Relaxed);
    town.slow.store(false, Ordering::Relaxed);
    sync.send(Command::Reconnect);
    shows(&changes, "c000", &["c000-old", "live"]).await;
}

/// As above, when the connection starts over with the page on its way.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_page_comes_after_two_reconnects() {
    let town = Town::new(1).await;
    town.forget_posts();
    town.failing.store(true, Ordering::Relaxed);
    let (sync, changes) = town.start(&["c000"]);
    wait_for!(
        changes,
        ChangeSet::Connection(Connection::ChannelFailed { .. })
    );
    assert!(until(async || town.sockets.load(Ordering::Relaxed) > 0).await);
    town.failing.store(false, Ordering::Relaxed);
    town.slow.store(true, Ordering::Relaxed);
    town.pages.store(0, Ordering::Relaxed);
    sync.send(Command::Reconnect);
    assert!(until(async || town.pages.load(Ordering::Relaxed) > 0).await);
    town.live(post("live", "c000", DAY)).await;
    sync.send(Command::Reconnect);
    shows(&changes, "c000", &["c000-old", "live"]).await;
}

/// Nor does the delete of a message the cache never had.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_does_not_stand_for_the_first_page() {
    let town = Town::new(1).await;
    town.add(post("gone", "c000", DAY));
    let (sync, changes) = first_page_fails_slowly(&town).await;
    town.delete("gone", "c000", DAY + 1);
    let gone = Post {
        delete_at: DAY + 1,
        update_at: DAY + 1,
        ..post("gone", "c000", DAY)
    };
    town.events
        .send(json!({"event": "post_deleted", "data": {"post": json!(gone).to_string()}}))
        .unwrap();
    wait_for!(
        changes,
        ChangeSet::Connection(Connection::ChannelFailed { .. })
    );
    town.failing.store(false, Ordering::Relaxed);
    town.slow.store(false, Ordering::Relaxed);
    sync.send(Command::Reconnect);
    shows(&changes, "c000", &["c000-old"]).await;
}

/// The page does not say if a message it lacks is newer or deleted.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_during_the_first_page_costs_one_catch_up() {
    let town = Town::new(1).await;
    let (sync, changes) = first_page_fails_slowly(&town).await;
    wait_for!(
        changes,
        ChangeSet::Connection(Connection::ChannelFailed { .. })
    );
    town.failing.store(false, Ordering::Relaxed);
    town.pages.store(0, Ordering::Relaxed);
    open(&sync, "c000");
    assert!(until(async || town.pages.load(Ordering::Relaxed) > 0).await);
    town.live(post("live", "c000", DAY)).await;
    shows(&changes, "c000", &["c000-old", "live"]).await;
    assert!(until(async || town.asked() == ["c000"]).await);
    for _ in 0..3 {
        open(&sync, "c000");
    }
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(town.asked().is_empty());
    assert_eq!(town.pages.load(Ordering::Relaxed), 1);
}

/// A lone message would look like all of the channel.
#[tokio::test(flavor = "multi_thread")]
async fn a_lone_message_waits_for_the_page_that_is_asked_again() {
    let town = Town::new(1).await;
    let (sync, changes) = first_page_fails_slowly(&town).await;
    town.live(post("live", "c000", DAY)).await;
    wait_for!(
        changes,
        ChangeSet::Connection(Connection::ChannelFailed { .. })
    );
    close(&sync, "c000");
    tokio::time::sleep(Duration::from_millis(200)).await;
    while changes.try_recv().is_ok() {}
    town.failing.store(false, Ordering::Relaxed);
    open(&sync, "c000");
    let first = wait_for!(changes, ChangeSet::Posts { posts, .. } => posts);
    let first: Vec<_> = first.iter().map(|p| p.id.clone()).collect();
    assert_eq!(first, ["c000-old", "live"]);
}
