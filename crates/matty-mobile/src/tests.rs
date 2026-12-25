//! The bridge over the demo workspace, as Dart uses it but without Flutter.

use std::sync::{Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use matty_api::models::Post;
use matty_markdown::ImageDimensions;
use matty_notify::MentionKeys;

use crate::api::rows::{
    ActivityKind, ActivityRow, ChannelKind, ChannelRow, ClearAfter, CoreEvent, LinkPlace, LinkStep,
    Me, PostRow, Presence, Priority, Profile, RichBlock, SendPriority, Span, Transfer,
    WrittenPicture,
};
use crate::api::{actions, you};
use crate::session::{allowed_priority, not_posted, written_image};
use crate::{session, text};

/// There is one open workspace per process, so these tests take turns.
static TURN: Mutex<()> = Mutex::new(());

struct App {
    events: mpsc::Receiver<CoreEvent>,
    _turn: MutexGuard<'static, ()>,
}

impl App {
    fn open() -> Self {
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        Self {
            events: start(),
            _turn: turn,
        }
    }

    /// Waits for the first event `pick` takes something from.
    fn until<T>(&self, pick: impl FnMut(CoreEvent) -> Option<T>) -> T {
        first(&self.events, pick)
    }

    fn channels(&self) -> Vec<ChannelRow> {
        self.until(|event| match event {
            CoreEvent::Home { sections, .. } if !sections.is_empty() => {
                Some(sections.into_iter().flat_map(|s| s.channels).collect())
            }
            _ => None,
        })
    }

    fn posts(&self, channel: &str, ready: impl Fn(&[PostRow]) -> bool) -> Vec<PostRow> {
        self.until(|event| match event {
            CoreEvent::Channel { id, posts, .. } if id == channel && ready(&posts) => Some(posts),
            _ => None,
        })
    }
}

fn start() -> mpsc::Receiver<CoreEvent> {
    let (sender, events) = mpsc::channel();
    let opening = session::next_opening();
    session::open_demo(opening, move |event| sender.send(event).is_ok()).unwrap();
    events
}

#[track_caller]
fn first<T>(events: &mpsc::Receiver<CoreEvent>, mut pick: impl FnMut(CoreEvent) -> Option<T>) -> T {
    let mut problems = Vec::new();
    loop {
        // The engine tries for 15 seconds when a server has trouble.
        let Ok(event) = events.recv_timeout(Duration::from_secs(40)) else {
            panic!("waited 40 seconds for something that did not come, after {problems:?}");
        };
        if let CoreEvent::Failed { message } = &event {
            problems.push(message.clone());
        }
        if let Some(found) = pick(event) {
            return found;
        }
    }
}

fn plain(post: &PostRow) -> String {
    let mut text = String::new();
    for block in &post.blocks {
        if let RichBlock::Paragraph { spans } = block {
            text.extend(spans.iter().map(|span| span.text.as_str()));
        }
    }
    text
}

#[test]
fn a_channel_opens_and_takes_a_message() {
    let app = App::open();
    let channels = app.channels();
    let channel = channels
        .iter()
        .find(|c| c.kind == ChannelKind::Public)
        .unwrap()
        .id
        .clone();

    actions::open_channel(channel.clone());
    let before = app.posts(&channel, |posts| !posts.is_empty());
    assert!(before.is_sorted_by_key(|post| post.created_at));

    actions::send_message(
        session::DEMO_KEY.into(),
        channel.clone(),
        String::new(),
        "Hello **there** :tada:".into(),
        Vec::new(),
        None,
    );
    let after = app.posts(&channel, |posts| {
        posts.last().is_some_and(|p| plain(p) == "Hello there 🎉")
    });
    let sent = after.last().unwrap();
    assert!(sent.mine);
    let RichBlock::Paragraph { spans } = &sent.blocks[0] else {
        panic!("a paragraph, got {:?}", sent.blocks);
    };
    assert!(spans.iter().any(|span| span.bold && span.text == "there"));
}

#[test]
fn direct_messages_have_their_own_list() {
    let app = App::open();
    let (sections, messages) = app.until(|event| match event {
        CoreEvent::Home {
            sections, messages, ..
        } if !messages.is_empty() => Some((sections, messages)),
        _ => None,
    });
    assert!(sections.iter().all(|s| s.title != "Direct Messages"));
    let private = |c: &ChannelRow| matches!(c.kind, ChannelKind::Direct | ChannelKind::Group);
    assert!(messages.iter().all(private));
    assert!(messages.is_sorted_by_key(|c| std::cmp::Reverse(c.last_post_at)));
}

#[test]
fn a_message_is_saved_and_unsaved() {
    let app = App::open();
    let channel = app.channels()[0].id.clone();
    actions::open_channel(channel.clone());
    let post = app
        .posts(&channel, |posts| !posts.is_empty())
        .pop()
        .unwrap();
    actions::set_saved(post.id.clone(), true);
    app.posts(&channel, |posts| {
        posts.iter().any(|p| p.id == post.id && p.saved)
    });
    actions::set_saved(post.id.clone(), false);
    app.posts(&channel, |posts| {
        posts.iter().any(|p| p.id == post.id && !p.saved)
    });
}

#[test]
fn the_users_own_message_is_edited_and_deleted() {
    let app = App::open();
    let channel = app.channels()[0].id.clone();
    actions::open_channel(channel.clone());
    let others = app.posts(&channel, |posts| !posts.is_empty());
    assert!(
        others
            .iter()
            .filter(|post| !post.mine)
            .all(|p| !p.can_edit && !p.can_delete)
    );
    actions::send_message(
        session::DEMO_KEY.into(),
        channel.clone(),
        String::new(),
        "Frist".into(),
        Vec::new(),
        None,
    );
    let sent = |posts: &[PostRow]| {
        posts
            .last()
            .is_some_and(|p| p.source == "Frist" && !p.sending)
    };
    let post = app.posts(&channel, sent).pop().unwrap();
    assert!(post.can_edit && post.can_delete && !post.edited);

    actions::edit_message(session::DEMO_KEY.into(), post.id.clone(), "First".into());
    let posts = app.posts(&channel, |posts| posts.iter().any(|p| p.source == "First"));
    assert!(posts.iter().any(|p| p.id == post.id && p.edited));

    actions::delete_message(post.id.clone());
    app.posts(&channel, |posts| posts.iter().all(|p| p.id != post.id));
}

#[test]
fn a_reaction_is_added_and_taken_back() {
    let app = App::open();
    let channel = app.channels()[0].id.clone();
    actions::open_channel(channel.clone());
    let post = app
        .posts(&channel, |posts| !posts.is_empty())
        .pop()
        .unwrap()
        .id;
    let mine = |posts: &[PostRow]| {
        posts.iter().find(|p| p.id == post).is_some_and(|p| {
            p.reactions
                .iter()
                .any(|r| r.name == "badminton_racquet_and_shuttlecock" && r.mine && r.emoji == "🏸")
        })
    };

    let name = "badminton_racquet_and_shuttlecock";
    actions::toggle_reaction(post.clone(), name.into());
    app.posts(&channel, mine);
    actions::toggle_reaction(post.clone(), name.into());
    app.posts(&channel, |posts| !mine(posts));
}

/// What a Flutter hot restart does: Dart starts over while Rust lives on.
#[test]
fn opening_again_ends_the_old_stream() {
    let app = App::open();
    app.channels();
    let again = start();
    first(&again, |event| {
        matches!(event, CoreEvent::Home { .. }).then_some(())
    });
    // The old stream ends once what was on its way has been read.
    while let Ok(_event) = app.events.recv_timeout(Duration::from_secs(20)) {}
    assert_eq!(
        app.events.try_recv().unwrap_err(),
        mpsc::TryRecvError::Disconnected
    );
}

/// The phone builds read their own toolchain file (see its comment).
#[test]
fn the_toolchain_is_the_repositorys() {
    let channel = |file: &'static str| {
        file.lines()
            .find(|line| line.starts_with("channel"))
            .unwrap()
    };
    assert_eq!(
        channel(include_str!("../rust-toolchain.toml")),
        channel(include_str!("../../../rust-toolchain.toml"))
    );
}

#[test]
fn a_channel_has_words_of_its_own() {
    let app = App::open();
    let channels = app.channels();
    let id = |name: &str| channels.iter().find(|c| c.name == name).unwrap().id.clone();
    let launch = id("Launch v2");
    actions::open_channel(launch.clone());
    let marked = |posts: &[PostRow]| {
        posts.iter().any(|post| {
            post.blocks.iter().any(|block| {
                matches!(block, RichBlock::Paragraph { spans }
                    if spans.iter().any(|span| span.mentions_me && span.text.eq_ignore_ascii_case("the")))
            })
        })
    };
    app.posts(&launch, |posts| !posts.is_empty() && !marked(posts));
    let words = actions::set_channel_words(launch.clone(), vec!["the, ,The".to_owned()]);
    assert_eq!(words, ["the"]);
    app.posts(&launch, marked);
    assert!(actions::set_channel_words(launch.clone(), Vec::new()).is_empty());
    app.posts(&launch, |posts| !marked(posts));
}

#[test]
fn a_search_is_finished_and_narrowed() {
    use crate::api::search::{
        SearchDays, search_between, search_days, search_in_channel, search_on_days,
        search_suggestions,
    };
    use crate::api::suggestions::SuggestionMark;
    let app = App::open();
    let channels = app.channels();
    actions::load_people();
    app.until(|event| matches!(event, CoreEvent::People { .. }).then_some(()));
    let suggest = |terms: &str| search_suggestions(terms.to_owned(), "2026-12-24".to_owned());

    let people = suggest("deploy -from:@aik");
    assert_eq!(people[0].value, "deploy -from:aiko ");
    assert_eq!(people[0].detail.split(" · ").next(), Some("@aiko"));
    assert!(matches!(people[0].mark, SuggestionMark::Person { .. }));
    assert_eq!(suggest("in:launch")[0].label, "Launch v2");
    assert_eq!(suggest("on:yes")[0].value, "on:2026-12-23 ");
    assert_eq!(suggest("on:").len(), 6);
    assert!(suggest("deploy").is_empty() && suggest("from:aiko ").is_empty());

    let days = |terms: &str| search_days(terms.to_owned(), "2026-12-24".to_owned(), 1);
    let on = |terms: &str, days| search_on_days(terms.to_owned(), days, "2026-12-24".to_owned(), 1);
    assert_eq!(days("deploy"), SearchDays::Any);
    let week = on("on:2026-01-01 deploy", SearchDays::Week);
    assert_eq!(week, "deploy after:2026-12-20");
    assert_eq!(days(&week), SearchDays::Week);
    assert_eq!(on(&week, SearchDays::Any), "deploy");
    let between = search_between(week, "2026-12-01".to_owned(), "2026-12-05".to_owned());
    assert_eq!(between, "deploy after:2026-11-30 before:2026-12-06");
    assert_eq!(days(&between), SearchDays::Other);

    let launch = channels.iter().find(|row| row.name == "Launch v2").unwrap();
    assert_eq!(search_in_channel(launch.id.clone()), "in:launch-v2 ");
}

#[test]
fn messages_are_searched_and_saved() {
    let app = App::open();
    // Once the team is known.
    app.channels();
    let search = |terms: &str| {
        actions::search(terms.to_owned(), 0, false);
        app.until(|event| match event {
            CoreEvent::Found {
                terms: asked, rows, ..
            } if asked == terms => Some(rows),
            _ => None,
        })
    };
    let found = search("auth gets slow every evening");
    assert!(found.iter().any(|row| row.channel.name == "Off-Topic"));
    assert!(!found[0].author.is_empty() && !found[0].spans.is_empty());
    assert!(search("nobodywrotethis").is_empty());

    let saved = |is: &dyn Fn(&[ActivityRow]) -> bool| {
        app.until(|event| match event {
            CoreEvent::Saved { rows } if is(&rows) => Some(()),
            _ => None,
        });
    };
    let post_id = found[0].post_id.clone();
    let listed = |rows: &[ActivityRow]| rows.iter().any(|row| row.post_id == post_id);
    actions::load_saved();
    saved(&|_| true);
    actions::set_saved(post_id.clone(), true);
    saved(&|rows| listed(rows));
    actions::set_saved(post_id.clone(), false);
    saved(&|rows| !listed(rows));
}

#[test]
fn the_teams_channels_and_their_members_are_listed() {
    let app = App::open();
    let channels = app.channels();
    actions::browse_channels();
    let open = app.until(|event| match event {
        CoreEvent::Directory { rows } => Some(rows),
        _ => None,
    });
    assert!(
        open.iter()
            .all(|row| row.channel.kind == ChannelKind::Public)
    );
    assert!(open.iter().any(|row| row.joined));
    let leaves = |name: &str| channels.iter().find(|c| c.name == name).unwrap().can_leave;
    assert!(leaves("Off-Topic") && !leaves("Town Square"));

    actions::load_members(channels[0].id.clone());
    let members = app.until(|event| match event {
        CoreEvent::Members { channel_id, rows } if channel_id == channels[0].id => Some(rows),
        _ => None,
    });
    assert!(members.len() > 2);
}

#[test]
fn files_and_an_integrations_cards_are_carried() {
    let app = App::open();
    let mut files = Vec::new();
    let mut cards = Vec::new();
    for channel in app.channels() {
        actions::open_channel(channel.id.clone());
        for post in app.posts(&channel.id, |posts| !posts.is_empty()) {
            // Nothing is drawn as an empty message.
            assert!(
                !post.blocks.is_empty()
                    || !post.images.is_empty()
                    || !post.files.is_empty()
                    || !post.cards.is_empty()
            );
            files.extend(post.files);
            cards.extend(post.cards);
        }
    }
    assert!(
        files
            .iter()
            .all(|file| !file.name.is_empty() && file.size > 0)
    );
    assert!(!files.is_empty() && !cards.is_empty());
    assert!(
        cards
            .iter()
            .all(|card| !card.text.is_empty() || !card.title.is_empty())
    );

    // There is no server to fetch it from.
    actions::download(files[0].id.clone(), files[0].name.clone());
    app.until(|event| match event {
        CoreEvent::Download {
            state: Transfer::Failed { reason },
            ..
        } => Some(reason),
        _ => None,
    });
}

#[test]
fn custom_emoji_arrive_with_their_pictures() {
    let app = App::open();
    app.until(|event| match event {
        CoreEvent::CustomEmoji { name, bytes } if name == "shipit" && !bytes.is_empty() => Some(()),
        _ => None,
    });
}

#[test]
fn only_safe_links_can_be_tapped() {
    let app = App::open();
    let channel = app.channels().remove(0).id;
    actions::open_channel(channel.clone());
    app.posts(&channel, |posts| !posts.is_empty());
    actions::send_message(
        session::DEMO_KEY.into(),
        channel.clone(),
        String::new(),
        "[web](HTTPS://example.com) [mail](mailto:a@example.com) \
         [call](tel:123) [app](otherapp://do) [file](file:///etc/hosts) \
         [git**hub**.com/acme](https://elsewhere.example/login) \
         [gitlab.com ![logo](https://pictures.example/a.png)](https://gitlab.com) end"
            .into(),
        Vec::new(),
        None,
    );
    let posts = app.posts(&channel, |posts| {
        posts.last().is_some_and(|p| plain(p).ends_with("end"))
    });
    let RichBlock::Paragraph { spans } = &posts.last().unwrap().blocks[0] else {
        panic!("a paragraph");
    };
    let tappable: Vec<_> = spans
        .iter()
        .filter(|span| span.url.is_some())
        .map(|span| span.text.as_str())
        .collect();
    assert_eq!(
        tappable,
        [
            "web",
            "mail",
            "call",
            "git",
            "hub",
            ".com/acme",
            "gitlab.com ",
            "logo"
        ]
    );
    // A picture in a link goes where the link goes.
    let logo = spans.iter().find(|span| span.text == "logo").unwrap();
    assert_eq!(logo.url.as_deref(), Some("https://gitlab.com"));
    // One that names another site says so, on each of its pieces.
    let disguised: Vec<_> = spans
        .iter()
        .filter_map(|span| Some((span.text.as_str(), span.disguise.as_ref()?)))
        .map(|(text, sites)| (text, sites.shown.as_str(), sites.real.as_str()))
        .collect();
    let sites = |text| (text, "github.com", "elsewhere.example");
    assert_eq!(disguised, ["git", "hub", ".com/acme"].map(sites));
}

#[test]
fn activity_has_mentions_and_the_newest_replies() {
    let app = App::open();
    let (rows, mentions) = app.until(|event| match event {
        CoreEvent::Activity { rows, mentions, .. }
            if rows.iter().any(|r| r.kind == ActivityKind::Mention)
                && rows.iter().any(|r| r.in_thread)
                && rows.iter().all(|r| !r.author.is_empty()) =>
        {
            Some((rows, mentions))
        }
        _ => None,
    });
    assert!(rows.is_sorted_by_key(|row| std::cmp::Reverse(row.at)));
    let text = |row: &ActivityRow| {
        row.spans
            .iter()
            .map(|s| s.text.as_str())
            .collect::<String>()
    };

    let first = &rows[0];
    assert_eq!(first.kind, ActivityKind::Mention);
    assert_eq!((first.channel.name.as_str(), mentions), ("Launch v2", 1));
    assert!(first.unread && text(first).starts_with("@maya are the final"));

    let reply = rows
        .iter()
        .find(|r| r.channel.name == "Design Crit")
        .unwrap();
    assert!(text(reply).starts_with("Data says 30% drop"), "{reply:?}");
    assert!(matches!(
        reply.kind,
        ActivityKind::Reply | ActivityKind::ReplyToMe
    ));
    // Without its replies on the phone, a thread shows how it started.
    assert!(rows.iter().any(|r| r.kind == ActivityKind::Thread));

    // Reading the channel reads the mention.
    actions::open_channel(first.channel.id.clone());
    app.until(|event| match event {
        CoreEvent::Activity { mentions: 0, .. } => Some(()),
        _ => None,
    });
}

#[test]
fn direct_messages_show_who_is_here_and_what_was_said_last() {
    let app = App::open();
    let rows = app.until(|event| match event {
        CoreEvent::Home { messages, .. } => {
            let ready = messages.iter().any(|row| row.name == "Lena, Sam")
                && messages.iter().any(|row| row.preview.starts_with("You: "));
            ready.then_some(messages)
        }
        _ => None,
    });
    let with = |name: &str| rows.iter().find(|row| row.name == name).unwrap();
    assert_eq!(with("Lena").presence, Some(Presence::Online));
    assert_eq!(with("Theo").presence, Some(Presence::Offline));
    assert!(rows.iter().all(|row| !row.preview.is_empty()), "{rows:?}");
    assert_eq!(with("Lena, Sam").kind, ChannelKind::Group);
    let mine = rows.iter().find(|row| row.is_me).unwrap();
    assert!(!mine.preview.starts_with("You: "));

    let theo = with("Theo").user_id.clone().unwrap();
    assert_eq!(actions::message_person(theo).unwrap().name, "Theo");
}

#[test]
fn a_message_is_pinned_and_marked_unread() {
    let app = App::open();
    let channels = app.channels();
    let channel = channels.iter().find(|c| c.name == "Off-Topic").unwrap();
    actions::open_channel(channel.id.clone());
    let posts = app.posts(&channel.id, |posts| posts.len() > 2);
    let post = posts.iter().rev().find(|post| !post.mine).unwrap();
    actions::set_pinned(post.id.clone(), true);
    app.posts(&channel.id, |posts| {
        posts.iter().any(|p| p.id == post.id && p.pinned)
    });
    actions::mark_unread(post.id.clone());
    app.posts(&channel.id, |posts| {
        posts.iter().any(|p| p.id == post.id && p.first_unread)
    });
}

#[test]
fn a_draft_is_kept_until_it_is_emptied() {
    let app = App::open();
    let channel = app.channels().remove(0);
    let drafts = |count: usize| {
        app.until(|event| match event {
            CoreEvent::Drafts { rows } if rows.len() == count => Some(rows),
            _ => None,
        })
    };
    let save = |account: &str, text: &str| {
        actions::save_draft(
            account.into(),
            channel.id.clone(),
            String::new(),
            text.into(),
            Vec::new(),
        );
    };
    save("another", "For another server");
    save(session::DEMO_KEY, "Half a thou");
    let rows = drafts(1);
    assert_eq!(
        (&rows[0].text[..], &rows[0].channel.id),
        ("Half a thou", &channel.id)
    );
    save("another", "");
    save(session::DEMO_KEY, "");
    drafts(0);
}

#[test]
fn a_message_that_cannot_be_scheduled_says_so() {
    let app = App::open();
    let channel = app.channels().remove(0);
    let tomorrow = jiff::Timestamp::now().as_millisecond() + 24 * 60 * 60_000;
    actions::schedule_message(
        channel.id,
        String::new(),
        "Good morning".into(),
        Vec::new(),
        tomorrow,
        None,
    );
    // The demo has no server to keep it.
    let why = app.until(|event| match event {
        CoreEvent::NotScheduled { message } => Some(message),
        _ => None,
    });
    assert_eq!(why, "You need to be connected to do that.");

    assert_eq!(not_posted(""), None);
    assert_eq!(
        not_posted("channel_archived"),
        Some("The channel is archived.")
    );
    assert_eq!(not_posted("something_new"), Some("Couldn't send"));
}

#[test]
fn a_message_is_marked_as_the_server_allows() {
    let urgent = SendPriority {
        level: Some(Priority::Urgent),
        ack: true,
    };
    let sent = allowed_priority(urgent, true, true).unwrap();
    assert_eq!((&sent.priority[..], sent.requested_ack), ("urgent", true));
    assert!(!sent.persistent_notifications);
    assert!(!allowed_priority(urgent, true, false).unwrap().requested_ack);
    assert_eq!(allowed_priority(urgent, false, true), None);
    let only_ack = SendPriority {
        ack: true,
        ..SendPriority::default()
    };
    assert_eq!(allowed_priority(only_ack, true, false), None);
    assert_eq!(allowed_priority(only_ack, true, true).unwrap().priority, "");
    assert_eq!(session::priority(Some(urgent), "a thread"), None);
}

#[test]
fn a_thread_is_unfollowed() {
    let app = App::open();
    let root = app.until(|event| match event {
        CoreEvent::Activity { rows, .. } => rows.into_iter().find(|row| row.in_thread),
        _ => None,
    });
    let following = |yes: bool| {
        app.until(|event| match event {
            CoreEvent::Thread { root_id, posts, .. }
                if root_id == root.root_id && posts.first().is_some_and(|p| p.following == yes) =>
            {
                Some(())
            }
            _ => None,
        })
    };
    actions::open_thread(root.root_id.clone());
    following(true);
    actions::follow_thread(root.root_id.clone(), false);
    following(false);
    // Only what the user asked for and did not get is worth a message.
    while let Ok(event) = app.events.recv_timeout(Duration::from_millis(300)) {
        assert!(!matches!(event, CoreEvent::Failed { .. }), "{event:?}");
    }
}

/// A server with one channel, `~launch`.
fn known(keys: &MentionKeys) -> text::Known<'_> {
    text::Known {
        keys,
        is_custom: &|_| false,
        channel: &|name| (name == "launch").then(|| "Launch *2027*".to_owned()),
        emoticons: true,
    }
}

#[test]
fn messages_read_as_on_the_desktop() {
    let keys = MentionKeys::username("ada");
    // Each block on a line: bold in *stars*, each link in <angles>.
    let drawn = |message: &str| -> String {
        let blocks = text::blocks(message, &known(&keys), &|_, _| None);
        let lines = blocks.iter().map(|block| match block {
            RichBlock::Paragraph { spans } => spans.iter().map(show).collect(),
            RichBlock::ListItem { marker, spans, .. } => {
                format!("{marker} {}", spans.iter().map(show).collect::<String>())
            }
            RichBlock::Code { code, .. } => format!("[{code}]"),
            _ => "?".to_owned(),
        });
        lines.collect::<Vec<_>>().join("\n")
    };
    fn show(span: &Span) -> String {
        let text = match span.url {
            Some(_) => format!("<{}>", span.text),
            None => span.text.clone(),
        };
        if span.bold { format!("*{text}*") } else { text }
    }
    assert_eq!(drawn("It took ~12 years"), "It took ~12 years");
    assert_eq!(
        drawn("See ~launch and ~gone"),
        "See <~Launch *2027*> and ~gone"
    );
    assert_eq!(drawn("** bold ** and \\@ana"), "*bold* and @ana");
    assert_eq!(drawn("Steps:\n1. Open\n2. Go"), "Steps:\n1. Open\n2. Go");
    assert_eq!(drawn("```\nls\n``` #783\nDone"), "[ls]\n#783\nDone");
    assert_eq!(drawn("One\ntwo :) :tada:"), "One\ntwo 🙂 🎉");
}

#[test]
fn what_mentions_the_user_is_marked() {
    let keys = MentionKeys {
        username: "ada".into(),
        first_name: Some("Ada".into()),
        keywords: vec!["deploy".into(), "@ops".into()],
        groups: vec!["Developers".into()],
        ..Default::default()
    };
    // Each stretch marked for the user in [brackets], each link in <angles>.
    let drawn = |message: &str| -> String {
        let blocks = text::blocks(message, &known(&keys), &|_, _| None);
        let [RichBlock::Paragraph { spans }] = &blocks[..] else {
            panic!("one paragraph");
        };
        spans
            .iter()
            .map(|span| {
                let text = match span.url {
                    Some(_) => format!("<{}>", span.text),
                    None => span.text.clone(),
                };
                if span.mentions_me {
                    format!("[{text}]")
                } else {
                    text
                }
            })
            .collect()
    };
    assert_eq!(
        drawn("Ada, Deploy it; not redeploy :tada:"),
        "[Ada], [Deploy] it; not redeploy 🎉"
    );
    assert_eq!(
        drawn("@ada and @bea, @developers or @sales"),
        "[<@ada>] and <@bea>, [<@developers>] or <@sales>"
    );
    assert_eq!(drawn("@channel"), "@channel", "turned off in the settings");
    // Words inside names, links and code stay part of them.
    assert_eq!(
        drawn("@ada.deploy https://example.com/deploy `deploy`"),
        "<@ada.deploy> <https://example.com/deploy> deploy"
    );
}

#[test]
fn pictures_stand_between_the_lines() {
    // Each block in one line: text as it is, pictures as (name size link).
    fn drawn(blocks: &[RichBlock]) -> Vec<String> {
        blocks
            .iter()
            .map(|block| match block {
                RichBlock::Paragraph { spans } | RichBlock::ListItem { spans, .. } => {
                    spans.iter().map(|span| span.text.as_str()).collect()
                }
                RichBlock::Quote { blocks } => format!("> {}", drawn(blocks).join(" / ")),
                RichBlock::Pictures { pictures } => pictures
                    .iter()
                    .map(|WrittenPicture { image, url }| {
                        let link = url.as_deref().unwrap_or("-");
                        format!("({} {}x{} {link})", image.name, image.width, image.height)
                    })
                    .collect(),
                _ => "?".to_owned(),
            })
            .collect()
    }
    let post: Post = serde_json::from_value(serde_json::json!({
        "metadata": {"images": {
            "https://x.test/a.png": {"width": 400, "height": 200},
            "https://x.test/b.png": {"width": 30, "height": 20},
        }},
    }))
    .unwrap();
    let blocks = |message: &str| {
        let picture = |url: &str, asked: Option<&ImageDimensions>| written_image(url, asked, &post);
        let keys = MentionKeys::username("ada");
        text::blocks(message, &known(&keys), &picture)
    };
    let lines = |message: &str| drawn(&blocks(message));
    assert_eq!(
        lines("Before ![Plan](https://x.test/a.png) after"),
        ["Before", "(Plan 400x200 -)", "after"]
    );
    assert_eq!(
        lines("![](https://x.test/a.png)\n[![CI](https://x.test/b.png)](https://x.test/ci)"),
        ["(a.png 400x200 -)(CI 30x20 https://x.test/ci)"]
    );
    assert_eq!(
        lines("- One ![Plan](https://x.test/a.png)\n\n> ![Plan](https://x.test/a.png)"),
        ["One", "(Plan 400x200 -)", "> (Plan 400x200 -)"]
    );
    // In the size the message asks for.
    assert_eq!(
        lines("![Plan](https://x.test/a.png =100) ![Plan](https://x.test/b.png =60x50)"),
        ["(Plan 100x50 -)(Plan 60x50 -)"]
    );
    // Only those the server measured, whatever the message says of their size.
    assert_eq!(
        lines("![Plan](https://x.test/c.png =9x9) now"),
        ["Plan now"]
    );
    assert_eq!(lines("![Plan](file:///a.png =9x9)"), ["Plan"]);
    let line = text::one_line(blocks("See ![Plan](https://x.test/a.png)"));
    let line: String = line.iter().map(|span| span.text.as_str()).collect();
    assert_eq!(line.trim(), "See Plan");
}

#[test]
fn emoji_and_links() {
    let app = App::open();
    app.channels();
    let choices = actions::emoji_choices();
    assert!(choices.iter().any(|c| c.name == "tada" && c.emoji == "🎉"));
    assert!(choices[0].emoji.is_empty(), "the server's own come first");
    let link = actions::link_to("abc".into());
    assert!(
        link.starts_with("http") && link.ends_with("/pl/abc"),
        "{link}"
    );
}

#[test]
fn links_lead_to_people_channels_and_messages() {
    let app = App::open();
    let channel = app.channels().remove(0);
    let (name, id) = (channel.name, channel.id);
    actions::open_channel(id.clone());
    let post = app.posts(&id, |posts| !posts.is_empty()).remove(0).id;
    let follow = |url: &str| {
        let step = actions::follow_link(url.into());
        assert!(matches!(step, LinkStep::Wait), "{url}: {step:?}");
        app.until(|event| match event {
            CoreEvent::Linked { url: found, place } if found == url => Some(place),
            _ => None,
        })
    };
    assert!(matches!(follow("matty://user/maya"),
        LinkPlace::Person { person } if person.username == "maya"));
    assert!(matches!(follow(&actions::link_to(post.clone())),
        LinkPlace::Channel { channel, post_id } if channel.name == name && post_id == post));
    let step = |url: &str| actions::follow_link(url.into());
    assert!(matches!(
        step("https://example.com"),
        LinkStep::Outside { ask: false }
    ));
    assert!(matches!(
        step("shortcuts://run"),
        LinkStep::Outside { ask: true }
    ));
    assert!(matches!(step("matty://hashtag/launch"),
        LinkStep::Search { terms } if terms == "#launch"));
    assert!(matches!(step("matty://special/here"), LinkStep::Nothing));
}

#[test]
fn the_user_changes_their_status_and_name() {
    let app = App::open();
    let me = |ready: &dyn Fn(&Me) -> bool| {
        app.until(|event| match event {
            CoreEvent::Home { me, .. } if ready(&me) => Some(me),
            _ => None,
        })
    };
    assert_eq!(me(&|_| true).presence, Some(Presence::Online));

    you::set_presence(Presence::Busy, None);
    me(&|me| me.presence == Some(Presence::Busy));

    let end = 4_000_000_000_000;
    you::set_status(
        "house".into(),
        " At home ".into(),
        ClearAfter::Today,
        Some(end),
    );
    let status = me(&|me| me.status.is_some()).status.unwrap();
    assert_eq!(
        (status.emoji.as_str(), status.text.as_str()),
        ("🏠", "At home")
    );
    assert_eq!(status.until, end);
    // One that has ended is not shown.
    you::set_status("house".into(), "At home".into(), ClearAfter::Today, Some(1));
    me(&|me| me.status.is_none());

    you::set_profile(Profile {
        first_name: "Grace".into(),
        last_name: "Hopper".into(),
        ..Profile::default()
    });
    assert_eq!(
        me(&|me| me.profile.first_name == "Grace").name,
        "Grace Hopper"
    );
}

mod attachments;
mod commands;
mod signing_in;
mod suggestions;
