//! `cargo bench -p matty-sync --bench large`: what the engine costs a person
//! whose cache has grown large, measured from the command the app sends to
//! the change it draws. No server and no window: the engine reads a
//! database on disk the way `matty --offline` does.
//!
//! The cache is made once and kept (`--base FILE`, by default in the
//! system's temporary folder), so a later run, on another commit, measures
//! the same bytes. Each run works on a copy. `bench/README.md` says how to
//! compare two commits.
//!
//!     cargo bench -p matty-sync --bench large                # 480,000 posts
//!     cargo bench -p matty-sync --bench large -- --posts 48000 --json out.json
//!     cargo bench -p matty-sync --bench large -- --only search
//!
//! The corpus, at the default size: one team, 2,300 channels the user is in
//! (2,000 public, 300 direct), 20,000 people, 480,000 posts. One busy
//! channel holds a quarter of them with 40% replies, one thread has 3,000
//! replies, the rest are spread over the other channels. One post in thirty
//! has reactions, one in fifty a file, 2,000 threads are followed, and a
//! tenth of the channels have unread messages.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use matty_api::models::{
    Channel, ChannelMember, FileInfo, Post, PostMetadata, Reaction, SidebarCategories,
    SidebarCategory, Team, User, UserThread,
};
use matty_api::ws::{Posted, WsEvent};
use matty_store::{Store, posts, sidebar};
use matty_sync::{ChangeSet, Command, SyncHandle};

type Changes = async_channel::Receiver<ChangeSet>;
type Error = Box<dyn std::error::Error>;

const ME: &str = "me";
const TEAM: &str = "t";
const BUSY: &str = "c0000";
const THREADS_CHANNEL: &str = "c0001";
const LONG_THREAD: &str = "megaroot";
/// 2026-01-01, in ms. Posts count forward from it a second apart.
const EPOCH: i64 = 1_767_225_600_000;
/// How long a step may take before the run gives up on it.
const LIMIT: Duration = Duration::from_secs(60);

const WORDS: &[&str] = &[
    "the",
    "deploy",
    "review",
    "thanks",
    "meeting",
    "release",
    "build",
    "broken",
    "fixed",
    "today",
    "tomorrow",
    "ticket",
    "customer",
    "report",
    "branch",
    "merge",
    "please",
    "look",
    "again",
    "staging",
    "production",
    "rollback",
    "latency",
    "dashboard",
    "invoice",
    "draft",
    "design",
    "screenshot",
    "question",
    "answer",
    "agree",
    "later",
    "lunch",
    "standup",
    "notes",
    "plan",
    "budget",
    "hiring",
    "interview",
    "offer",
    "laptop",
    "password",
    "reset",
    "access",
    "team",
    "sprint",
    "retro",
    "demo",
    "launch",
    "blocked",
];
/// In one post of about ten thousand.
const RARE: &str = "zebrafish";

/// A small deterministic generator, so the corpus is the same on every
/// machine without a dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

struct Sizes {
    posts: usize,
    channels: usize,
    users: usize,
}

impl Sizes {
    fn of(posts: usize) -> Self {
        Self {
            posts,
            channels: (posts / 209).clamp(20, 2300),
            users: (posts / 24).clamp(100, 20_000),
        }
    }

    fn direct_from(&self) -> usize {
        self.channels - self.channels * 300 / 2300
    }

    fn busy_posts(&self) -> usize {
        self.posts / 4
    }

    fn long_thread(&self) -> usize {
        (self.posts / 160).min(3000)
    }
}

fn channel_id(i: usize) -> String {
    format!("c{i:04}")
}

fn user_id(i: usize) -> String {
    format!("u{i:05}")
}

fn message(rng: &mut Rng, n: usize) -> String {
    let words = 6 + rng.below(40);
    let mut text = String::with_capacity(words * 8);
    for w in 0..words {
        if w > 0 {
            text.push(' ');
        }
        text.push_str(WORDS[rng.below(WORDS.len())]);
    }
    if n % 9973 == 0 {
        text.push(' ');
        text.push_str(RARE);
    }
    if n % 50 == 7 {
        text.push_str("\n\n```rust\nfn main() { eprintln!(\"hello\"); }\n```");
    }
    text
}

/// Writes the corpus through the store's own functions, the ones the
/// engine fills a cache with.
fn seed(path: &Path, sizes: &Sizes) -> Result<(), Error> {
    let started = Instant::now();
    let mut store = Store::open(path)?;
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    {
        let tx = store.write()?;
        posts::set_cursor(&tx, "me", ME)?;
        sidebar::upsert_teams(
            &tx,
            &[Team {
                id: TEAM.into(),
                name: TEAM.into(),
                display_name: "Large".into(),
                ..Team::default()
            }],
        )?;
        let mut users = vec![User {
            id: ME.into(),
            username: "me".into(),
            ..User::default()
        }];
        users.extend((0..sizes.users).map(|i| User {
            id: user_id(i),
            username: format!("person{i:05}"),
            first_name: WORDS[i % WORDS.len()].into(),
            last_name: format!("{}son", WORDS[(i / 7) % WORDS.len()]),
            ..User::default()
        }));
        sidebar::upsert_users(&tx, &users)?;

        let mut channels = Vec::new();
        let mut members = Vec::new();
        for i in 0..sizes.channels {
            let direct = i >= sizes.direct_from();
            let id = channel_id(i);
            let unread = i % 10 == 3;
            channels.push(Channel {
                id: id.clone(),
                team_id: if direct { String::new() } else { TEAM.into() },
                kind: if direct { "D".into() } else { "O".into() },
                name: if direct {
                    format!("{ME}__{}", user_id(i))
                } else {
                    format!("channel-{i:04}")
                },
                display_name: format!("{} {} {i}", WORDS[i % WORDS.len()], WORDS[(i / 3) % 50]),
                total_msg_count: 1000,
                total_msg_count_root: 700,
                last_post_at: EPOCH + i as i64,
                ..Channel::default()
            });
            members.push(ChannelMember {
                channel_id: id,
                user_id: ME.into(),
                msg_count: if unread { 990 } else { 1000 },
                msg_count_root: if unread { 693 } else { 700 },
                mention_count: i64::from(i % 100 == 3),
                ..ChannelMember::default()
            });
        }
        sidebar::upsert_channels(&tx, &channels)?;
        sidebar::upsert_channel_members(&tx, &members)?;
        let direct_from = sizes.direct_from();
        let category = |id: &str, kind: &str, range: std::ops::Range<usize>| SidebarCategory {
            id: id.into(),
            team_id: TEAM.into(),
            kind: kind.into(),
            display_name: id.into(),
            channel_ids: range.map(channel_id).collect(),
            ..SidebarCategory::default()
        };
        sidebar::replace_categories(
            &tx,
            TEAM,
            &SidebarCategories {
                categories: vec![
                    category("favorites", "favorites", 0..10),
                    category("channels", "channels", 10..direct_from),
                    category(
                        "direct_messages",
                        "direct_messages",
                        direct_from..sizes.channels,
                    ),
                ],
                order: vec![
                    "favorites".into(),
                    "channels".into(),
                    "direct_messages".into(),
                ],
            },
        )?;
        tx.commit()?;
    }

    // Posts, a second apart, in batches the size of a fetched page run.
    let mut n = 0usize;
    let mut batch: Vec<Post> = Vec::with_capacity(5000);
    let mut followed: Vec<UserThread> = Vec::new();
    let mut recent_roots: Vec<String> = Vec::new();
    let flush = |store: &mut Store, batch: &mut Vec<Post>| -> Result<(), Error> {
        let tx = store.write()?;
        posts::insert_posts(&tx, batch)?;
        tx.commit()?;
        batch.clear();
        Ok(())
    };
    let mut post = |rng: &mut Rng, channel: &str, root: &str, id: Option<&str>| -> Post {
        n += 1;
        let id = id.map_or_else(|| format!("p{n:07}"), str::to_owned);
        let at = EPOCH + n as i64 * 1000;
        let mut metadata = PostMetadata::default();
        if n % 30 == 0 {
            for r in 0..1 + rng.below(5) {
                metadata.reactions.push(Reaction {
                    user_id: user_id(rng.below(sizes.users)),
                    post_id: id.clone(),
                    emoji_name: ["+1", "tada", "eyes", "heart", "rocket"][r].into(),
                    create_at: at + 1,
                });
            }
        }
        if n % 50 == 0 {
            metadata.files.push(FileInfo {
                id: format!("f{n:07}"),
                post_id: id.clone(),
                channel_id: channel.into(),
                create_at: at,
                name: format!("picture-{n}.png"),
                extension: "png".into(),
                size: 120_000,
                mime_type: "image/png".into(),
                width: 1600,
                height: 900,
                has_preview_image: true,
                ..FileInfo::default()
            });
        }
        Post {
            id,
            channel_id: channel.into(),
            user_id: user_id(rng.below(sizes.users)),
            root_id: root.into(),
            create_at: at,
            update_at: at,
            message: message(rng, n),
            metadata,
            ..Post::default()
        }
    };

    // The other channels first, so the busy channel and the long thread
    // hold the newest posts, as a channel someone lives in does.
    let spread = sizes.posts - sizes.busy_posts() - sizes.long_thread() - 1;
    for i in 0..spread {
        let channel = channel_id(2 + i % (sizes.channels - 2));
        batch.push(post(&mut rng, &channel, "", None));
        if batch.len() == 5000 {
            flush(&mut store, &mut batch)?;
        }
    }
    for _ in 0..sizes.busy_posts() {
        let reply = rng.below(10) < 4 && !recent_roots.is_empty();
        let root = if reply {
            recent_roots[rng.below(recent_roots.len())].clone()
        } else {
            String::new()
        };
        let mut made = post(&mut rng, BUSY, &root, None);
        if !reply {
            made.reply_count = 3;
            if recent_roots.len() == 40 {
                recent_roots.remove(0);
            }
            recent_roots.push(made.id.clone());
            if followed.len() < 2000 && rng.below(20) == 0 {
                followed.push(UserThread {
                    id: made.id.clone(),
                    reply_count: 3,
                    last_reply_at: made.create_at + 60_000,
                    last_viewed_at: made.create_at,
                    unread_replies: i64::from(followed.len() % 8 == 0),
                    post: made.clone(),
                    ..UserThread::default()
                });
            }
        }
        batch.push(made);
        if batch.len() == 5000 {
            flush(&mut store, &mut batch)?;
        }
    }
    let mut root = post(&mut rng, THREADS_CHANNEL, "", Some(LONG_THREAD));
    root.reply_count = sizes.long_thread() as i64;
    batch.push(root);
    for _ in 0..sizes.long_thread() {
        batch.push(post(&mut rng, THREADS_CHANNEL, LONG_THREAD, None));
    }
    flush(&mut store, &mut batch)?;
    {
        let tx = store.write()?;
        posts::upsert_threads(&tx, TEAM, &followed)?;
        tx.commit()?;
    }
    store
        .conn()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
    eprintln!(
        "made the cache: {} posts, {} channels, {} people in {:.1?} ({} MB)",
        sizes.posts,
        sizes.channels,
        sizes.users,
        started.elapsed(),
        std::fs::metadata(path)?.len() / 1_000_000
    );
    Ok(())
}

/// Waits for a change that `wanted` accepts and returns how long it took
/// from `start`, or `None` after [`LIMIT`].
fn wait(
    changes: &Changes,
    start: Instant,
    mut wanted: impl FnMut(&ChangeSet) -> bool,
) -> Option<Duration> {
    loop {
        match changes.try_recv() {
            Ok(change) if wanted(&change) => return Some(start.elapsed()),
            Ok(_) => {}
            Err(_) if start.elapsed() > LIMIT => return None,
            Err(_) => std::thread::sleep(Duration::from_micros(20)),
        }
    }
}

/// Lets the engine finish what it is doing and drops what it said.
fn settle(changes: &Changes) {
    quiet_for(changes, Duration::from_millis(40));
}

/// [`settle`] between small steps: the engine answers an event within
/// a few milliseconds or not at all.
fn breathe(changes: &Changes) {
    quiet_for(changes, Duration::from_millis(6));
}

fn quiet_for(changes: &Changes, time: Duration) {
    let mut quiet = Instant::now();
    while quiet.elapsed() < time {
        if changes.try_recv().is_ok() {
            quiet = Instant::now();
        } else {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn posts_of<'a>(channel: &'a str) -> impl FnMut(&ChangeSet) -> bool + 'a {
    move |c| matches!(c, ChangeSet::Posts { channel_id, .. } if channel_id == channel)
}

#[derive(Default)]
struct Report {
    rows: Vec<(String, Vec<Duration>)>,
    only: Option<String>,
}

impl Report {
    fn wants(&self, name: &str) -> bool {
        self.only.as_deref().is_none_or(|only| name.contains(only))
    }

    /// Runs `step` `runs` times; a step that gets no answer ends the row.
    fn measure(
        &mut self,
        name: &str,
        runs: usize,
        mut step: impl FnMut(usize) -> Option<Duration>,
    ) {
        if !self.wants(name) {
            return;
        }
        let mut times = Vec::with_capacity(runs);
        for run in 0..runs {
            match step(run) {
                Some(time) => times.push(time),
                None => {
                    eprintln!("{name}: no answer in {LIMIT:?} on run {run}");
                    break;
                }
            }
        }
        self.rows.push((name.into(), times));
    }

    fn print(&self) {
        eprintln!(
            "{:<44} {:>4} {:>10} {:>10} {:>10} {:>10}",
            "step", "runs", "median", "min", "p90", "max"
        );
        for (name, times) in &self.rows {
            let mut sorted = times.clone();
            sorted.sort();
            if sorted.is_empty() {
                eprintln!("{name:<44} no answer");
                continue;
            }
            let at = |q: usize| sorted[(sorted.len() * q / 100).min(sorted.len() - 1)];
            let ms = |d: Duration| format!("{:.2} ms", d.as_secs_f64() * 1000.0);
            eprintln!(
                "{name:<44} {:>4} {:>10} {:>10} {:>10} {:>10}",
                sorted.len(),
                ms(at(50)),
                ms(sorted[0]),
                ms(at(90)),
                ms(sorted[sorted.len() - 1])
            );
        }
    }

    fn json(&self) -> String {
        let rows: BTreeMap<&str, Vec<f64>> = self
            .rows
            .iter()
            .map(|(name, times)| {
                (
                    name.as_str(),
                    times.iter().map(|t| t.as_secs_f64() * 1000.0).collect(),
                )
            })
            .collect();
        serde_json::to_string_pretty(&rows).unwrap_or_default()
    }
}

fn start(path: &Path) -> Result<(SyncHandle, Changes), Error> {
    let media = path.with_file_name("media");
    let sync = matty_sync::spawn_at(path.to_owned(), Some(media))?;
    let changes = sync.subscribe();
    Ok((sync, changes))
}

fn posted(n: usize, channel: &str, root: &str) -> (String, Command) {
    let id = format!("new{n:06}");
    let at = EPOCH + 1_000_000_000 + n as i64 * 1000;
    let event = WsEvent::Posted(Box::new(Posted {
        post: Post {
            id: id.clone(),
            channel_id: channel.into(),
            user_id: user_id(n % 100),
            root_id: root.into(),
            create_at: at,
            update_at: at,
            message: format!("a new message, number {n}"),
            ..Post::default()
        },
        team_id: TEAM.into(),
        channel_type: "O".into(),
        ..Posted::default()
    }));
    (id, Command::Event(Box::new(event)))
}

fn run(path: &Path, sizes: &Sizes, report: &mut Report) -> Result<(), Error> {
    // Launch: the engine opens the database, publishes the sidebar and the
    // channel the app restores. A new engine each time.
    report.measure("launch: sidebar and the busy channel", 7, |_| {
        let begun = Instant::now();
        let (sync, changes) = start(path).ok()?;
        sync.send(Command::ShowCache);
        sync.send(Command::OpenChannel {
            channel_id: BUSY.into(),
        });
        let (mut sidebar, mut posts) = (false, false);
        let took = wait(&changes, begun, |c| {
            sidebar |= matches!(c, ChangeSet::Sidebar { .. });
            posts |= matches!(c, ChangeSet::Posts { channel_id, .. } if channel_id == BUSY);
            sidebar && posts
        });
        settle(&changes);
        drop(sync);
        std::thread::sleep(Duration::from_millis(100));
        took
    });

    let (sync, changes) = start(path)?;
    sync.send(Command::ShowCache);
    sync.send(Command::OpenChannel {
        channel_id: BUSY.into(),
    });
    wait(&changes, Instant::now(), posts_of(BUSY)).ok_or("the busy channel did not open")?;
    settle(&changes);

    // Switching: another channel each time, the last one closed.
    let mut open = BUSY.to_owned();
    report.measure("switch to a channel not seen this run", 40, |run| {
        let next = channel_id(10 + run * 17 % (sizes.direct_from() - 10));
        let begun = Instant::now();
        sync.send(Command::CloseChannel {
            channel_id: open.clone(),
        });
        sync.send(Command::OpenChannel {
            channel_id: next.clone(),
        });
        let took = wait(&changes, begun, posts_of(&next));
        open = next;
        settle(&changes);
        took
    });
    report.measure("switch back to the busy channel", 20, |run| {
        let (from, to) = if run % 2 == 0 {
            (open.clone(), BUSY.to_owned())
        } else {
            (BUSY.to_owned(), channel_id(12))
        };
        let begun = Instant::now();
        sync.send(Command::CloseChannel { channel_id: from });
        sync.send(Command::OpenChannel {
            channel_id: to.clone(),
        });
        let took = wait(&changes, begun, posts_of(&to));
        open = to;
        settle(&changes);
        if run % 2 == 0 {
            took
        } else {
            Some(Duration::ZERO)
        }
    });
    if let Some((_, times)) = report
        .rows
        .last_mut()
        .filter(|(name, _)| name.contains("back"))
    {
        times.retain(|time| !time.is_zero());
    }
    sync.send(Command::CloseChannel { channel_id: open });
    sync.send(Command::OpenChannel {
        channel_id: BUSY.into(),
    });
    settle(&changes);

    report.measure("scroll up: the next older page", 30, |_| {
        let begun = Instant::now();
        sync.send(Command::LoadOlder {
            channel_id: BUSY.into(),
        });
        let took = wait(
            &changes,
            begun,
            |c| matches!(c, ChangeSet::History { channel_id, .. } if channel_id == BUSY),
        );
        settle(&changes);
        took
    });
    sync.send(Command::LoadLatest {
        channel_id: BUSY.into(),
    });
    settle(&changes);

    report.measure("message arrives in the open channel", 200, |run| {
        let (id, event) = posted(run, BUSY, "");
        let begun = Instant::now();
        sync.send(event);
        let took = wait(&changes, begun, |c| {
            matches!(c, ChangeSet::Posts { channel_id, posts }
                if channel_id == BUSY && posts.last().is_some_and(|post| post.id == id))
        });
        breathe(&changes);
        took
    });
    settle(&changes);
    report.measure("message arrives in another channel", 200, |run| {
        let channel = channel_id(20 + run % 500);
        let (_, event) = posted(1000 + run, &channel, "");
        let begun = Instant::now();
        sync.send(event);
        let took = wait(&changes, begun, |c| matches!(c, ChangeSet::Sidebar { .. }));
        breathe(&changes);
        took
    });
    settle(&changes);
    report.measure("reaction on a message on screen", 200, |run| {
        let reaction = Reaction {
            user_id: user_id(run),
            post_id: "new000000".into(),
            emoji_name: "tada".into(),
            create_at: EPOCH + run as i64,
        };
        let begun = Instant::now();
        sync.send(Command::Event(Box::new(WsEvent::ReactionAdded(reaction))));
        let took = wait(&changes, begun, |c| {
            matches!(
                c,
                ChangeSet::ReactionChanged { .. }
                    | ChangeSet::Posts { .. }
                    | ChangeSet::PostChanged(_)
            )
        });
        breathe(&changes);
        took
    });
    settle(&changes);

    report.measure("open the 3,000-reply thread", 20, |_| {
        let begun = Instant::now();
        sync.send(Command::OpenThread {
            root_id: LONG_THREAD.into(),
        });
        let took = wait(
            &changes,
            begun,
            |c| matches!(c, ChangeSet::Thread { root_id, .. } if root_id == LONG_THREAD),
        );
        sync.send(Command::CloseThread {
            root_id: LONG_THREAD.into(),
        });
        settle(&changes);
        took
    });
    report.measure("reply arrives in the open long thread", 100, |run| {
        if run == 0 {
            sync.send(Command::OpenThread {
                root_id: LONG_THREAD.into(),
            });
            settle(&changes);
        }
        let (id, event) = posted(5000 + run, THREADS_CHANNEL, LONG_THREAD);
        let begun = Instant::now();
        sync.send(event);
        let took = wait(&changes, begun, |c| {
            matches!(c, ChangeSet::Thread { posts, .. }
                if posts.last().is_some_and(|post| post.id == id))
        });
        breathe(&changes);
        took
    });
    sync.send(Command::CloseThread {
        root_id: LONG_THREAD.into(),
    });
    settle(&changes);

    // Online, an open thread shows its newest page while older replies
    // wait to be loaded; the engine reads it again for every reply and
    // reaction. Read here as the engine reads it: whole, as it did, and
    // from the page's first reply on.
    {
        let cache = Store::open(path)?;
        let conn = cache.conn();
        let (at, id): (i64, String) = conn.query_row(
            "SELECT create_at, id FROM posts WHERE root_id = ?1
             ORDER BY create_at DESC, id DESC LIMIT 1 OFFSET 49",
            [LONG_THREAD],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        report.measure("long thread, newest page: read whole", 50, |_| {
            let begun = Instant::now();
            let mut thread = posts::thread(conn, LONG_THREAD).ok()?;
            thread.retain(|post| post.id == LONG_THREAD || (post.create_at, &post.id) >= (at, &id));
            (thread.len() >= 51).then(|| begun.elapsed())
        });
        report.measure("long thread, newest page: read from it on", 50, |_| {
            let begun = Instant::now();
            let thread = posts::thread_since(conn, LONG_THREAD, at, &id).ok()?;
            (thread.len() >= 51).then(|| begun.elapsed())
        });
    }

    report.measure("open the Threads list", 20, |_| {
        let begun = Instant::now();
        sync.send(Command::OpenThreadList {
            team_id: TEAM.into(),
        });
        let took = wait(&changes, begun, |c| {
            matches!(c, ChangeSet::ThreadList { .. })
        });
        sync.send(Command::CloseThreadList {
            team_id: TEAM.into(),
        });
        settle(&changes);
        took
    });

    let mut search_id = 0;
    let mut search = |report: &mut Report, name: &str, terms: &str, runs: usize| {
        report.measure(name, runs, |_| {
            search_id += 1;
            let id = search_id;
            let begun = Instant::now();
            sync.send(Command::Search {
                id,
                team_id: TEAM.into(),
                terms: terms.into(),
                time_zone_offset: 0,
                page: 0,
                all_teams: false,
                cached_first: true,
            });
            let took = wait(&changes, begun, |c| {
                matches!(c, ChangeSet::Search { id: found, .. } | ChangeSet::SearchFailed { id: found, .. }
                    if *found == id)
            });
            settle(&changes);
            took
        });
    };
    search(report, "search: a common word", "deploy", 15);
    search(report, "search: a rare word", RARE, 15);
    search(report, "search: two words", "rollback invoice", 15);
    search(report, "search: nothing matches", "xylophone", 15);
    search(
        report,
        "search: from a person",
        "from:person00042 deploy",
        15,
    );
    search(report, "search: in a channel", "in:channel-0042 deploy", 15);
    drop(sync);

    // The phone app lists the last message under each direct message, so
    // the engine sends those with every sidebar.
    let (sync, changes) = start(path)?;
    sync.send(Command::ShowPreviews);
    sync.send(Command::ShowCache);
    settle(&changes);
    report.measure("phone: message arrives in another channel", 100, |run| {
        let channel = channel_id(20 + run % 500);
        let (_, event) = posted(20_000 + run, &channel, "");
        let begun = Instant::now();
        sync.send(event);
        let took = wait(&changes, begun, |c| matches!(c, ChangeSet::Sidebar { .. }));
        breathe(&changes);
        took
    });
    drop(sync);

    // The cache at its size limit, as after months of use: a megabyte over
    // each time, the way a day's messages push it. The first two passes trim
    // the busy channel and the long thread's; after those no channel
    // has more than the 200 posts a trim leaves, and a pass can only look.
    // The engine answers nothing to the limit itself, so a peek sent after
    // it tells when it is free again. Last, because it drops posts.
    let (sync, changes) = start(path)?;
    sync.send(Command::ShowCache);
    settle(&changes);
    let pages = Store::open(path)?;
    let pass = |report: &mut Report, name: &str, runs: usize| {
        report.measure(name, runs, |_| {
            let used: i64 = pages
                .conn()
                .query_row(
                    "SELECT (page_count - freelist_count) * page_size
                     FROM pragma_page_count, pragma_freelist_count, pragma_page_size",
                    [],
                    |row| row.get(0),
                )
                .ok()?;
            let begun = Instant::now();
            sync.send(Command::SetCacheLimit {
                bytes: used - 1_000_000,
            });
            sync.send(Command::Peek {
                channel_id: BUSY.into(),
            });
            let took = wait(&changes, begun, |c| matches!(c, ChangeSet::Peeked { .. }));
            settle(&changes);
            took
        });
    };
    pass(report, "cache over its limit: first pass, trims", 1);
    pass(report, "cache over its limit: second pass, trims", 1);
    pass(report, "cache over its limit: nothing left to trim", 10);
    Ok(())
}

fn main() -> Result<(), Error> {
    let mut args = std::env::args().skip(1);
    let mut posts = 480_000usize;
    let mut base: Option<PathBuf> = None;
    let mut json: Option<PathBuf> = None;
    let mut report = Report::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--posts" => posts = args.next().ok_or("--posts N")?.parse()?,
            "--base" => base = args.next().map(PathBuf::from),
            "--json" => json = args.next().map(PathBuf::from),
            "--only" => report.only = args.next(),
            // What `cargo bench` adds.
            "--bench" => {}
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    let sizes = Sizes::of(posts);
    let base =
        base.unwrap_or_else(|| std::env::temp_dir().join(format!("matty-large-{posts}.sqlite")));
    if !base.exists() {
        let making = base.with_extension("making");
        let _ = std::fs::remove_file(&making);
        seed(&making, &sizes)?;
        std::fs::rename(&making, &base)?;
    }
    let dir = tempfile::tempdir()?;
    let work = dir.path().join("account.sqlite");
    std::fs::copy(&base, &work)?;
    // A cache from an older Matty gets its search index a minute after
    // the engine starts. Here it is built first, and timed.
    {
        // On a copy of its own, so the run below starts from the same
        // posts with the index as without.
        let scratch = dir.path().join("index.sqlite");
        std::fs::copy(&base, &scratch)?;
        let store = Store::open(&scratch)?;
        let size = |conn: &rusqlite::Connection| {
            conn.query_row(
                "SELECT page_count * page_size FROM pragma_page_count, pragma_page_size",
                [],
                |row| row.get::<_, i64>(0),
            )
        };
        // What the index adds to storing posts, a page of 60 at a time
        // as a channel fetch does.
        let mut rng = Rng(7);
        let mut stored = 0;
        let mut store_pages = |store: &mut Store| -> Result<f64, Error> {
            let started = Instant::now();
            for _ in 0..100 {
                let page: Vec<Post> = (0..60)
                    .map(|_| {
                        stored += 1;
                        Post {
                            id: format!("fresh{stored:07}"),
                            channel_id: channel_id(7),
                            user_id: user_id(stored % 50),
                            create_at: EPOCH + stored as i64,
                            update_at: EPOCH,
                            message: message(&mut rng, stored),
                            ..Post::default()
                        }
                    })
                    .collect();
                let tx = store.write()?;
                posts::insert_posts(&tx, &page)?;
                tx.commit()?;
            }
            Ok(started.elapsed().as_secs_f64() * 1e3 / 100.0)
        };
        let mut store = store;
        let without = store_pages(&mut store)?;
        let before = size(store.conn())?;
        let started = Instant::now();
        matty_store::search_index::build(store.conn())?;
        let took = started.elapsed();
        let after = size(store.conn())?;
        eprintln!(
            "search index: built in {:.0} ms, {:.1} MB on top of {:.1} MB",
            took.as_secs_f64() * 1e3,
            (after - before) as f64 / 1e6,
            before as f64 / 1e6
        );
        let with = store_pages(&mut store)?;
        eprintln!(
            "storing a page of 60 posts: {without:.2} ms without the index, {with:.2} ms with it"
        );
        matty_store::search_index::build(Store::open(&work)?.conn())?;
    }
    run(&work, &sizes, &mut report)?;
    report.print();
    if let Some(json) = json {
        std::fs::write(json, report.json())?;
    }
    Ok(())
}
