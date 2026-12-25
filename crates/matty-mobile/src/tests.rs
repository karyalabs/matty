//! The bridge over the demo workspace, as Dart uses it but without Flutter.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use matty_api::ServerCapabilities;
use matty_api::models::{Draft, Emoji, Group, Post, PostImage, Preference, User};
use matty_markdown::ImageDimensions;
use matty_notify::MentionKeys;
use matty_sync::{ChangeSet, Command, Picture};

use crate::api::rows::{
    ActivityKind, ActivityRow, ChannelKind, ChannelRow, ClearAfter, CoreEvent, LinkPlace, LinkStep,
    Me, PostRow, Presence, Profile, RichBlock, Span, Transfer, WrittenPicture,
};
use crate::api::{actions, you};
use crate::session::written_image;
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

    /// Waits until everything asked for so far has arrived.
    fn settle(&self) {
        // The first answers make the app ask for more.
        for _ in 0..2 {
            actions::load_members("settled".into());
            self.until(|event| match event {
                CoreEvent::Members { channel_id, .. } => (channel_id == "settled").then_some(()),
                _ => None,
            });
        }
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
    session::open_demo(move |event| sender.send(event).is_ok()).unwrap();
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
        channel.clone(),
        String::new(),
        "Hello **there** :tada:".into(),
        Vec::new(),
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
    actions::send_message(channel.clone(), String::new(), "Frist".into(), Vec::new());
    let sent = |posts: &[PostRow]| {
        posts
            .last()
            .is_some_and(|p| p.source == "Frist" && !p.sending)
    };
    let post = app.posts(&channel, sent).pop().unwrap();
    assert!(post.can_edit && post.can_delete && !post.edited);

    actions::edit_message(post.id.clone(), "First".into());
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
fn messages_are_searched_and_saved() {
    let app = App::open();
    // Once the team is known.
    app.channels();
    let search = |terms: &str| {
        actions::search(terms.to_owned(), 0, 0);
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

/// The engine names all emoji again with each connection and team shown.
#[test]
fn an_emojis_picture_is_loaded_once() {
    let app = App::open();
    app.channels();
    let session = session::session();
    let reports = session.reports();
    session.send(Command::ShowCache);
    let emoji = loop {
        if let ChangeSet::CustomEmoji(emoji) = reports.recv_blocking().unwrap() {
            break emoji;
        }
    };
    assert!(!emoji.is_empty());
    // How many pictures the engine is asked for when it names `emoji`.
    let asked = |emoji: Vec<Emoji>| {
        session.take(vec![ChangeSet::CustomEmoji(emoji.into())]);
        // It answers in order, and this one at once.
        session.send(Command::LoadPicture {
            picture: Picture::TeamIcon,
            id: "last".into(),
            version: Some(0),
        });
        let mut pictures = 0;
        loop {
            match reports.recv_blocking().unwrap() {
                ChangeSet::Picture {
                    picture: Picture::Emoji,
                    ..
                } => pictures += 1,
                ChangeSet::Picture {
                    picture: Picture::TeamIcon,
                    ..
                } => return pictures,
                _ => {}
            }
        }
    };
    // Those the reports above still brought.
    asked(emoji.to_vec());
    assert_eq!(asked(emoji.to_vec()), 0);

    // This one is not in the demo, so it is asked for again after it failed.
    let mut new = Emoji {
        id: "new".into(),
        ..emoji[0].clone()
    };
    assert_eq!(asked(vec![new.clone()]), 1);
    session.take(vec![ChangeSet::Picture {
        picture: Picture::Emoji,
        id: new.id.clone(),
        version: new.update_at,
        image: None,
    }]);
    assert_eq!(asked(vec![new.clone()]), 1);
    new.update_at += 1;
    assert_eq!(asked(vec![new]), 1);
}

#[test]
fn only_safe_links_can_be_tapped() {
    let app = App::open();
    let channel = app.channels().remove(0).id;
    actions::open_channel(channel.clone());
    app.posts(&channel, |posts| !posts.is_empty());
    actions::send_message(
        channel.clone(),
        String::new(),
        "[web](HTTPS://example.com) [mail](mailto:a@example.com) \
         [call](tel:123) [app](otherapp://do) [file](file:///etc/hosts) \
         [git**hub**.com/acme](https://elsewhere.example/login) \
         [gitlab.com ![logo](https://pictures.example/a.png)](https://gitlab.com) end"
            .into(),
        Vec::new(),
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
    actions::save_draft(
        channel.id.clone(),
        String::new(),
        "Half a thou".into(),
        Vec::new(),
    );
    let rows = drafts(1);
    assert_eq!(
        (&rows[0].text[..], &rows[0].channel.id),
        ("Half a thou", &channel.id)
    );
    actions::save_draft(channel.id, String::new(), String::new(), Vec::new());
    drafts(0);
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
fn known<'a>(keys: &'a MentionKeys, groups: &'a HashSet<String>) -> text::Known<'a> {
    text::Known {
        keys,
        groups,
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
        let blocks = text::blocks(message, &known(&keys, &HashSet::new()), &|_, _| None);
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
    let groups = ["developers", "sales"].map(str::to_owned).into();
    // Each stretch marked for the user in [brackets], each link in <angles>.
    let drawn = |message: &str| -> String {
        let blocks = text::blocks(message, &known(&keys, &groups), &|_, _| None);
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
        "[<@ada>] and <@bea>, [@developers] or @sales"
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
                    .map(|WrittenPicture { image, url, .. }| {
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
        let picture = |url: &str, asked: Option<&ImageDimensions>| {
            written_image(url, asked, &post.metadata.images)
        };
        let keys = MentionKeys::username("ada");
        text::blocks(message, &known(&keys, &HashSet::new()), &picture)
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

/// The user closed the conversation, which only leaves the sidebar.
#[test]
fn a_closed_conversations_messages_are_listed_and_linked_to() {
    let app = App::open();
    let messages = || {
        app.until(|event| match event {
            CoreEvent::Home { messages, .. } if !messages.is_empty() => Some(messages),
            _ => None,
        })
    };
    let ChannelRow { id, name, .. } = messages().remove(0);
    actions::open_channel(id.clone());
    let post = app.posts(&id, |posts| !posts.is_empty()).remove(0).id;
    actions::close_channel(id.clone());
    session::current().unwrap().send(Command::CloseDirect {
        channel_id: id.clone(),
    });
    while messages().iter().any(|channel| channel.id == id) {}

    actions::load_saved();
    actions::set_saved(post.clone(), true);
    let saved = app.until(|event| match event {
        CoreEvent::Saved { rows } => rows.into_iter().find(|row| row.post_id == post),
        _ => None,
    });
    assert_eq!(saved.channel.name, name);
    let link = actions::link_to(post);
    actions::follow_link(link.clone());
    let place = app.until(|event| match event {
        CoreEvent::Linked { url, place } if url == link => Some(place),
        _ => None,
    });
    assert!(matches!(place, LinkPlace::Channel { channel, .. } if channel.name == name));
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

mod commands;
mod reports;
mod signing_in;

/// Reading Markdown is most of the work of drawing a message.
#[test]
fn a_message_is_read_once() {
    let app = App::open();
    let channel = app.channels()[0].id.clone();
    app.settle();
    let session = session::session();
    let reads = |posts: &[Post]| {
        let before = text::PARSES.get();
        session.take(vec![
            // Draws the lists on the other tabs again.
            ChangeSet::Presence(Vec::new().into()),
            ChangeSet::Posts {
                channel_id: channel.clone(),
                posts: posts.into(),
            },
        ]);
        text::PARSES.get() - before
    };
    let mut posts: Vec<Post> = (0..50)
        .map(|n| post(&n.to_string(), &format!("Message **{n}**")))
        .collect();
    assert_eq!(reads(&posts), 50);
    assert_eq!(reads(&posts), 0);
    posts.push(post("50", "One more"));
    posts[0].message = "Edited".into();
    assert_eq!(reads(&posts), 2);

    // Those of messages that are gone do not pile up.
    for n in 0..30 {
        let posts: Vec<Post> = (0..50)
            .map(|post_n| post(&format!("{n}-{post_n}"), "Hello"))
            .collect();
        reads(&posts);
    }
    assert!(session.kept_texts() < 700, "{}", session.kept_texts());
}

/// Every list the app gets makes it draw all of its screens again.
#[test]
fn lists_are_sent_when_they_change() {
    let app = App::open();
    let (team, channel) = app.until(|event| match event {
        CoreEvent::Home {
            team_id, sections, ..
        } => Some((team_id, sections.first()?.channels[0].id.clone())),
        _ => None,
    });
    app.settle();
    let session = session::session();
    let sent = |burst: Vec<ChangeSet>| -> Vec<&str> {
        let name = |event: &CoreEvent| match event {
            CoreEvent::Home { .. } => "home",
            CoreEvent::Drafts { .. } => "drafts",
            CoreEvent::Activity { .. } => "activity",
            _ => "other",
        };
        session.take(burst).iter().map(name).collect()
    };
    let presence = || ChangeSet::Presence(Vec::new().into());
    assert_eq!(sent(vec![presence()]), ["home"]);

    let draft = |message: &str| ChangeSet::Draft {
        channel_id: channel.clone(),
        root_id: String::new(),
        draft: Some(Arc::new(Draft {
            message: message.into(),
            ..Draft::default()
        })),
        saved_here: false,
    };
    assert_eq!(sent(vec![draft("Hello")]), ["drafts"]);
    assert!(sent(vec![draft("Hello")]).is_empty());
    assert_eq!(sent(vec![presence(), draft("Hi")]), ["home", "drafts"]);

    let threads = |failed: bool| ChangeSet::ThreadList {
        team_id: team.clone(),
        threads: Vec::new().into(),
        roots: Vec::new().into(),
        newest: Vec::new().into(),
        more: true,
        failed,
    };
    assert_eq!(sent(vec![threads(false)]), ["activity"]);
    assert_eq!(sent(vec![threads(true)]), ["activity"]);
    assert!(sent(vec![threads(true)]).is_empty());
}

/// What a server says of itself. How things show is known once it has.
fn config() -> ChangeSet {
    let version = [("Version".to_owned(), "10.5.0".into())]
        .into_iter()
        .collect();
    let server = ServerCapabilities::from_old_format(&version, &Default::default());
    ChangeSet::Config(Arc::new(server.unwrap()))
}

#[test]
fn a_message_is_read_again_when_its_words_mean_something_else() {
    let app = App::open();
    let (team, me, channel) = app.until(|event| match event {
        CoreEvent::Home {
            team_id,
            me,
            sections,
            ..
        } if !sections.is_empty() => Some((team_id, me, sections[0].channels[0].id.clone())),
        _ => None,
    });
    app.settle();
    let session = session::session();
    let reports = session.reports();
    session.send(Command::ShowCache);
    let sections = loop {
        match reports.recv_blocking().unwrap() {
            ChangeSet::Sidebar { team_id, sections } if team_id == team => break sections,
            _ => {}
        }
    };
    app.settle();
    let draw = |change: Option<ChangeSet>, post: Post| {
        let posts = ChangeSet::Posts {
            channel_id: channel.clone(),
            posts: [post].into(),
        };
        let events = session.take(change.into_iter().chain([posts]).collect());
        let rows = events.into_iter().find_map(|event| match event {
            CoreEvent::Channel { id, mut posts, .. } if id == channel => posts.pop(),
            _ => None,
        });
        format!("{:?}", rows.unwrap().blocks)
    };
    let sidebar = |display_name: &str| {
        let mut sections = sections.to_vec();
        let channel = &mut sections[0].channels[0];
        channel.name = "plans".into();
        channel.display_name = display_name.into();
        ChangeSet::Sidebar {
            team_id: team.clone(),
            sections: sections.into(),
        }
    };
    let groups = |mine: &[&str]| ChangeSet::Groups {
        groups: [Group {
            id: "devs".into(),
            name: "devs".into(),
            ..Group::default()
        }]
        .into(),
        mine: mine.iter().map(|id| (*id).to_owned()).collect(),
    };
    let user = User {
        id: me.id.clone(),
        username: me.username.clone(),
        notify_props: [("mention_keys".to_owned(), "deploy".to_owned())].into(),
        ..User::default()
    };
    let emoji = Emoji {
        id: "new".into(),
        name: "brand_new".into(),
        ..Emoji::default()
    };
    let no_emoticons = Preference {
        category: "display_settings".into(),
        name: "render_emoticons_as_emoji".into(),
        value: "false".into(),
        ..Preference::default()
    };
    session.take(vec![config()]);
    for (id, message, change) in [
        ("keyword", "Time to deploy", ChangeSet::Me(user.into())),
        ("group", "Ask @devs", groups(&[])),
        ("own group", "Ask @devs", groups(&["devs"])),
        (
            "emoji",
            "A :brand_new: day",
            ChangeSet::CustomEmoji([emoji].into()),
        ),
        (
            "emoticon",
            "Hello :)",
            ChangeSet::AccountPreferences([no_emoticons].into()),
        ),
        ("channel", "See ~plans", sidebar("Plans")),
        ("renamed", "See ~plans", sidebar("Old plans")),
    ] {
        let before = draw(None, post(id, message));
        let after = draw(Some(change), post(id, message));
        assert_ne!(before, after, "{id}");
        assert_eq!(
            after,
            draw(None, post(&format!("new {id}"), message)),
            "{id}"
        );
    }
    // The rest comes with the message.
    let mut sent = post("own", "~found ![](https://example.com/a.png)");
    let before = draw(None, sent.clone());
    sent.props = [(
        "channel_mentions".into(),
        serde_json::json!({"found": "Found"}),
    )]
    .into();
    let named = draw(None, sent.clone());
    assert_ne!(before, named);
    let size = PostImage {
        width: 40,
        height: 30,
        ..PostImage::default()
    };
    sent.metadata.images = [("https://example.com/a.png".into(), size)].into();
    assert_ne!(named, draw(None, sent));

    // Another team has other channels.
    let before = draw(None, post("team", "See ~plans"));
    session.show_team("another".into());
    assert_ne!(before, draw(None, post("team", "See ~plans")));
}

fn post(id: &str, message: &str) -> Post {
    Post {
        id: id.into(),
        user_id: "someone".into(),
        create_at: 1,
        message: message.into(),
        ..Post::default()
    }
}
