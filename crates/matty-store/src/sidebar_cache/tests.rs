use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use matty_api::models::{
    Channel, ChannelMember, ChannelUnreadAt, Post, Preference, SidebarCategories, SidebarCategory,
    Team, User, UserThread,
};

use super::*;
use crate::sidebar::NewPost;
use crate::{Store, posts};

const ME: &str = "me";
const TEAMS: [&str; 3] = ["t0", "t1", "t2"];
const CHANNELS: u64 = 40;
const PEOPLE: u64 = 12;

/// The same steps for the same seed (xorshift).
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

    fn count(&mut self) -> i64 {
        self.below(4) as i64
    }

    fn team(&mut self) -> &'static str {
        TEAMS[self.below(3) as usize]
    }

    /// Channels 0 to 24 are the teams', 25 to 34 direct messages and the
    /// rest group messages.
    fn channel(&mut self) -> Channel {
        let n = self.below(CHANNELS);
        let (team_id, kind, name) = match n {
            0..25 => (TEAMS[(n % 3) as usize], "O", format!("town{n}")),
            25..30 => ("", "D", format!("{ME}__u{}", n - 25)),
            30 => ("", "D", format!("{ME}__{ME}")),
            31..35 => ("", "D", format!("u{}__{ME}", n - 25)),
            _ => ("", "G", format!("group{n}")),
        };
        let total = self.count();
        Channel {
            id: format!("c{n}"),
            team_id: team_id.into(),
            kind: kind.into(),
            name,
            display_name: format!("Name {}", self.below(9)),
            purpose: format!("Purpose {}", self.below(3)),
            create_at: self.below(5000) as i64,
            last_post_at: self.below(5000) as i64,
            last_root_post_at: self.below(5000) as i64,
            total_msg_count: total + self.count(),
            total_msg_count_root: total,
            delete_at: i64::from(self.one_in(12)),
            ..Channel::default()
        }
    }

    fn member(&mut self, channel_id: String) -> ChannelMember {
        let mark_unread = if self.one_in(4) { "mention" } else { "all" };
        ChannelMember {
            channel_id,
            user_id: if self.one_in(6) { "u1" } else { ME }.into(),
            msg_count: self.count(),
            msg_count_root: self.count(),
            mention_count: self.count(),
            mention_count_root: self.count(),
            urgent_mention_count: self.count(),
            last_viewed_at: self.below(5000) as i64,
            notify_props: HashMap::from([("mark_unread".to_owned(), mark_unread.to_owned())]),
            ..ChannelMember::default()
        }
    }

    fn user(&mut self) -> User {
        let id = format!("u{}", self.below(PEOPLE));
        User {
            id: if self.one_in(8) { ME.into() } else { id },
            username: format!("name{}", self.below(50)),
            nickname: format!("nick{}", self.below(50)),
            is_bot: self.one_in(5),
            delete_at: i64::from(self.one_in(5)),
            ..User::default()
        }
    }

    fn category(&mut self, team_id: &str, n: u64) -> SidebarCategory {
        let mut channel_ids: Vec<String> = Vec::new();
        for _ in 0..self.below(20) {
            let channel = self.channel();
            if (channel.team_id.is_empty() || channel.team_id == team_id)
                && !channel_ids.contains(&channel.id)
            {
                channel_ids.push(channel.id);
            }
        }
        SidebarCategory {
            id: format!("{team_id}-{n}"),
            team_id: team_id.into(),
            kind: ["favorites", "channels", "direct_messages", "custom"][n as usize].into(),
            display_name: format!("Category {}", self.below(9)),
            sorting: ["alpha", "recent", "manual", ""][self.below(4) as usize].into(),
            collapsed: self.one_in(3),
            muted: self.one_in(4),
            channel_ids,
            ..SidebarCategory::default()
        }
    }

    fn categories(&mut self, team_id: &str) -> SidebarCategories {
        let categories: Vec<_> = (0..4).map(|n| self.category(team_id, n)).collect();
        let order = categories.iter().rev().map(|c| c.id.clone()).collect();
        SidebarCategories { categories, order }
    }

    fn preference(&mut self) -> Preference {
        let (category, name) = match self.below(3) {
            0 => ("direct_channel_show", format!("u{}", self.below(PEOPLE))),
            1 => ("group_channel_show", format!("c{}", self.below(CHANNELS))),
            _ => ("display_settings", "use_military_time".to_owned()),
        };
        Preference {
            user_id: ME.into(),
            category: category.into(),
            name,
            value: if self.one_in(2) { "true" } else { "false" }.into(),
        }
    }
}

fn team(id: &str) -> Team {
    Team {
        id: id.into(),
        name: id.into(),
        display_name: id.to_uppercase(),
        ..Team::default()
    }
}

fn fill(conn: &Connection, random: &mut Random) -> Result<()> {
    sidebar::upsert_teams(conn, &TEAMS.map(team))?;
    for _ in 0..CHANNELS * 3 {
        let channel = random.channel();
        let member = random.member(channel.id.clone());
        sidebar::upsert_channels(conn, &[channel])?;
        sidebar::upsert_channel_members(conn, &[member])?;
        // Not everyone is known at first.
        if random.one_in(12) {
            sidebar::upsert_users(conn, &[random.user()])?;
        }
    }
    for team_id in TEAMS {
        sidebar::replace_categories(conn, team_id, &random.categories(team_id))?;
    }
    Ok(())
}

/// One write the sync engine makes, on any of what the sidebar shows.
fn step(conn: &Connection, random: &mut Random) -> Result<&'static str> {
    let channel = random.channel();
    let id = channel.id.as_str();
    Ok(match random.below(44) {
        0..12 => {
            let post = NewPost {
                create_at: random.below(9000) as i64,
                is_root: !random.one_in(3),
                by_me: random.one_in(4),
                sent_here: random.one_in(2),
                mentions_me: random.one_in(3),
                urgent: random.one_in(9),
                uncounted: random.one_in(7),
            };
            sidebar::count_post(conn, id, ME, &post)?;
            "a post"
        }
        12..17 => {
            sidebar::mark_viewed(conn, id, ME, random.below(9000) as i64, None)?;
            "a read"
        }
        17..19 => {
            let state = ChannelUnreadAt {
                last_viewed_at: random.below(5000) as i64,
                msg_count: random.count(),
                msg_count_root: random.count(),
                mention_count: random.count(),
                mention_count_root: random.count(),
                urgent_mention_count: random.count(),
                ..Default::default()
            };
            sidebar::set_read_state(conn, id, ME, &state)?;
            "marked unread"
        }
        19..21 => {
            sidebar::upsert_channel_members(conn, &[random.member(id.to_owned())])?;
            "a membership"
        }
        21..23 => {
            sidebar::upsert_channels(conn, &[channel])?;
            "a channel"
        }
        23 => {
            // A group message made a channel, or a channel moved.
            let team_id = random.team().into();
            sidebar::upsert_channels(conn, &[Channel { team_id, ..channel }])?;
            "a moved channel"
        }
        24 => {
            sidebar::set_channel_deleted(conn, id, i64::from(random.one_in(2)))?;
            "archived or restored"
        }
        25 => {
            sidebar::delete_channel(conn, id)?;
            "left a channel"
        }
        26..29 => {
            sidebar::upsert_users(conn, &[random.user()])?;
            "a user"
        }
        29..31 | 40..44 => {
            sidebar::upsert_preferences(conn, &[random.preference()])?;
            "a preference"
        }
        31 => {
            sidebar::delete_preferences(conn, &[random.preference()])?;
            "a deleted preference"
        }
        32 => {
            let team_id = random.team();
            let n = random.below(4);
            sidebar::upsert_category(conn, team_id, &random.category(team_id, n), n as i64)?;
            "a category"
        }
        33 => {
            let team_id = random.team();
            match random.below(3) {
                0 => sidebar::delete_category(conn, &format!("{team_id}-1"))?,
                1 => sidebar::set_category_order(conn, team_id, &[format!("{team_id}-2")])?,
                _ => sidebar::replace_categories(conn, team_id, &random.categories(team_id))?,
            }
            "the categories"
        }
        34..37 => {
            let thread = UserThread {
                id: format!("root{}", random.below(9)),
                unread_replies: random.count(),
                unread_mentions: random.count(),
                post: Post {
                    channel_id: id.into(),
                    ..Post::default()
                },
                ..UserThread::default()
            };
            posts::upsert_threads(conn, &channel.team_id, &[thread])?;
            posts::set_following(conn, "root1", random.one_in(2))?;
            "a thread"
        }
        37 => {
            sidebar::set_team_order(conn, &[random.team().into()])?;
            "the team order"
        }
        38 if random.one_in(4) => {
            sidebar::delete_team(conn, random.team())?;
            "left a team"
        }
        38 => {
            fill(conn, random)?;
            "a whole load"
        }
        _ => {
            let member = random.member(id.to_owned());
            sidebar::forget_other_memberships(conn, &channel.team_id, ME, &[member])?;
            "other memberships forgotten"
        }
    })
}

/// Whatever is written, through this connection or another, read and rolled
/// back or not, the answers from memory are those of a whole read.
#[test]
fn answers_are_those_of_a_whole_read_after_every_write() -> Result<()> {
    for seed in 1..=2 {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("cache.sqlite");
        let mut store = Store::open(&path)?;
        let other = Store::open(&path)?;
        let mut cache = SidebarCache::new(store.conn_mut())?;
        let mut random = Random(seed * 0x9E37_79B9);
        fill(store.conn(), &mut random)?;
        let mut mode = UnreadMode::CollapsedThreads;
        let mut from_memory = 0;
        for n in 0..600 {
            let what = match random.below(60) {
                0 => {
                    step(other.conn(), &mut random)?;
                    "another connection's write"
                }
                1 => {
                    let transaction = store.write()?;
                    step(&transaction, &mut random)?;
                    cache.teams_with_unreads(&transaction, ME, mode)?;
                    transaction.execute_batch("SAVEPOINT inner")?;
                    step(&transaction, &mut random)?;
                    cache.teams_with_unreads(&transaction, ME, mode)?;
                    transaction.execute_batch("ROLLBACK TO inner")?;
                    assert_eq!(
                        cache.teams_with_unreads(&transaction, ME, mode)?,
                        sidebar::teams_with_unreads(&transaction, ME, mode)?,
                        "the rail, seed {seed}, step {n}: a savepoint rolled back"
                    );
                    transaction.rollback()?;
                    "a write rolled back"
                }
                2 => {
                    mode = match mode {
                        UnreadMode::CollapsedThreads => UnreadMode::AllPosts,
                        UnreadMode::AllPosts => UnreadMode::CollapsedThreads,
                    };
                    "collapsed threads switched"
                }
                3..10 => {
                    for _ in 0..random.below(5) {
                        step(store.conn(), &mut random)?;
                    }
                    "several writes"
                }
                _ => step(store.conn(), &mut random)?,
            };
            let conn = store.conn();
            let at = format!("seed {seed}, step {n}: {what}");
            // The rail was read at every step, so it is there unless forgotten.
            from_memory += usize::from(cache.catch_up(conn, ME, mode)?.counts.is_some());
            // A team is not always looked at: its sidebar waits until it is.
            for team_id in TEAMS {
                if random.one_in(5) {
                    continue;
                }
                assert_eq!(
                    cache.sidebar_and_closed(conn, team_id, ME, mode)?,
                    sidebar::sidebar_and_closed(conn, team_id, ME, mode)?,
                    "the sidebar of {team_id}, {at}"
                );
            }
            assert_eq!(
                cache.teams_with_unreads(conn, ME, mode)?,
                sidebar::teams_with_unreads(conn, ME, mode)?,
                "the rail, {at}"
            );
            let mut muted = sidebar::muted_mentions(conn, ME, mode, None)?;
            muted.sort_by(|a, b| a.channel_id.cmp(&b.channel_id));
            assert_eq!(
                cache.muted_mentions(conn, ME, mode)?,
                muted,
                "the muted channels, {at}"
            );
        }
        assert!(from_memory > 300, "seed {seed}: {from_memory} from memory");
    }
    Ok(())
}

/// SQLite gives the last row's number to the next row once it is deleted:
/// the channel left must go, also from the rail, not only the one joined show.
#[test]
fn a_channel_left_goes_when_another_takes_its_row() -> Result<()> {
    let store = Store::open_in_memory()?;
    let conn = store.conn();
    let channel = |id: &str| Channel {
        id: id.into(),
        team_id: "t0".into(),
        ..Channel::default()
    };
    let member = |id: &str| ChannelMember {
        channel_id: id.into(),
        user_id: ME.into(),
        mention_count: i64::from(id == "b"),
        ..ChannelMember::default()
    };
    sidebar::upsert_teams(conn, &[team("t0")])?;
    sidebar::upsert_channels(conn, &["a", "b", "c"].map(channel))?;
    sidebar::upsert_channel_members(conn, &["a", "b"].map(member))?;
    let category = SidebarCategory {
        id: "all".into(),
        channel_ids: ["a", "b", "c"].map(str::to_owned).into(),
        ..SidebarCategory::default()
    };
    sidebar::upsert_category(conn, "t0", &category, 0)?;
    let shown = || -> Result<Vec<String>> {
        let (sections, _) = store.sidebar_and_closed("t0", ME, UnreadMode::AllPosts)?;
        Ok(sections[0].channels.iter().map(|c| c.id.clone()).collect())
    };
    let mentions =
        || -> Result<i64> { Ok(store.teams_with_unreads(ME, UnreadMode::AllPosts)?[0].mentions) };
    assert_eq!((shown()?, mentions()?), (vec!["a".into(), "b".into()], 1));
    sidebar::forget_other_memberships(conn, "t0", ME, &[member("a")])?;
    sidebar::upsert_channel_members(conn, &[member("c")])?;
    assert_eq!((shown()?, mentions()?), (vec!["a".into(), "c".into()], 0));
    Ok(())
}

/// SQLite empties a table without reporting its rows, unless told not to.
#[test]
fn an_emptied_table_empties_what_was_read() -> Result<()> {
    for table in WATCHED {
        let store = Store::open_in_memory()?;
        let conn = store.conn();
        let mut random = Random(0x9E37_79B9);
        fill(conn, &mut random)?;
        let read = || store.sidebar_and_closed(TEAMS[0], ME, UnreadMode::AllPosts);
        read()?;
        conn.execute(&format!("DELETE FROM {table}"), [])?;
        assert_eq!(
            read()?,
            sidebar::sidebar_and_closed(conn, TEAMS[0], ME, UnreadMode::AllPosts)?,
            "{table} emptied"
        );
        let left: i64 =
            conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
        assert_eq!(left, 0, "{table}");
    }
    Ok(())
}

/// Runs `work` and returns how many of SQLite's steps it took.
fn steps(store: &mut Store, work: impl FnOnce(&Store) -> Result<()>) -> Result<u64> {
    let count = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&count);
    store.conn_mut().progress_handler(
        1,
        Some(move || {
            counter.fetch_add(1, Ordering::Relaxed);
            false
        }),
    )?;
    work(store)?;
    store.conn_mut().progress_handler(0, None::<fn() -> bool>)?;
    Ok(count.load(Ordering::Relaxed))
}

/// What a post or a read costs does not grow with the number of channels.
#[test]
fn a_post_reads_one_channel_however_many_there_are() -> Result<()> {
    let cost = |channels: usize| -> Result<u64> {
        let mut store = Store::open_in_memory()?;
        let conn = store.conn();
        let ids: Vec<String> = (0..channels).map(|n| format!("c{n}")).collect();
        sidebar::upsert_teams(conn, &[team("t0")])?;
        for id in &ids {
            let channel = Channel {
                id: id.clone(),
                team_id: "t0".into(),
                kind: "O".into(),
                name: id.clone(),
                ..Channel::default()
            };
            let member = ChannelMember {
                channel_id: id.clone(),
                user_id: ME.into(),
                ..ChannelMember::default()
            };
            sidebar::upsert_channels(conn, &[channel])?;
            sidebar::upsert_channel_members(conn, &[member])?;
        }
        let category = SidebarCategory {
            id: "all".into(),
            channel_ids: ids,
            ..SidebarCategory::default()
        };
        sidebar::upsert_category(conn, "t0", &category, 0)?;
        let thread = UserThread {
            id: "root".into(),
            unread_replies: 1,
            post: Post {
                channel_id: "c3".into(),
                ..Post::default()
            },
            ..UserThread::default()
        };
        posts::upsert_threads(conn, "t0", &[thread])?;
        let read = |store: &Store| -> Result<()> {
            let mode = UnreadMode::CollapsedThreads;
            let (sections, _) = store.sidebar_and_closed("t0", ME, mode)?;
            assert_eq!(sections[0].channels.len(), channels);
            store.teams_with_unreads(ME, mode)?;
            store.muted_mentions(ME, mode)?;
            Ok(())
        };
        read(&store)?;
        steps(&mut store, |store| {
            let post = NewPost {
                is_root: true,
                mentions_me: true,
                ..NewPost::default()
            };
            sidebar::count_post(store.conn(), "c7", ME, &post)?;
            read(store)?;
            sidebar::mark_viewed(store.conn(), "c7", ME, 1, None)?;
            read(store)
        })
    };
    let (few, many) = (cost(20)?, cost(600)?);
    assert!(
        many < few * 2,
        "{few} steps with 20 channels, {many} with 600"
    );
    Ok(())
}
