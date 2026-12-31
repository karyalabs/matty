//! What screen sharing mode keeps off the screen: everything that would
//! pop up over it, and the names a keyboard walk would step onto.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use matty_notify::{Badge, Notification, Notifier};

use super::MainWindow;
use super::switch_tests::launch;
use crate::live::Arrival;
use crate::live::tests::{change, channel as row, section, written};
use crate::memos::Memo;
use crate::nudges::Nudge;
use crate::settings;
use crate::sidebar::Step;
use crate::window_host::WindowHost as _;

/// Keeps what would have popped up.
#[derive(Clone, Default)]
pub(super) struct Popped(Rc<RefCell<Vec<Notification>>>);

impl Notifier for Popped {
    fn show(&self, notification: &Notification) {
        self.0.borrow_mut().push(notification.clone());
    }
    fn withdraw(&self, _: &str) {}
    fn withdraw_post(&self, post_id: &str) {
        self.0.borrow_mut().retain(|one| one.post_id != post_id);
    }
    fn set_badge(&self, _: Badge) {}
}

impl Popped {
    /// What popped up since last asked: title and text.
    pub(super) fn take(&self) -> Vec<String> {
        let all = self.0.take();
        all.iter()
            .map(|one| format!("{}|{}", one.title, one.body))
            .collect()
    }
}

pub(super) fn saved(host: &str) -> settings::SavedAccount {
    settings::SavedAccount {
        server: format!("http://{host}"),
        user_id: "me".into(),
        ..Default::default()
    }
}

/// A window signed in to an account, sharing the screen when `sharing`.
pub(super) fn window(
    sharing: bool,
    cx: &mut TestAppContext,
) -> (Entity<MainWindow>, Popped, &mut VisualTestContext) {
    let (view, sender, cx) = launch(cx);
    // Closed, the queue would end the window's live task.
    std::mem::forget(sender);
    let popped = Popped::default();
    view.update_in(cx, |this, _, cx| {
        this.notifier = Box::new(popped.clone());
        settings::change(cx, |settings| settings.sign_in_server(saved("localhost")));
        if sharing {
            this.toggle_screen_sharing(cx);
        }
    });
    (view, popped, cx)
}

fn reaction() -> crate::live::ReactionNotice {
    crate::live::ReactionNotice {
        user_id: "ada".into(),
        name: Some("Ada".into()),
        emoji: "tada".into(),
        post_id: "p1".into(),
        channel_id: "general".into(),
        root_id: String::new(),
        message: "secret plan".into(),
        channel_name: Some("general".into()),
        quiet: false,
        collapsed_threads: false,
    }
}

pub(super) fn arrival() -> Arrival {
    let arrived = matty_sync::Arrived {
        post: written("p2", "dm", "ada", "secret plan"),
        channel_type: "D".into(),
        channel_display_name: "Ada".into(),
        sender_name: "@ada".into(),
        team_display_name: String::new(),
        team_id: String::new(),
        mentioned: false,
        followed: false,
        channel_props: Default::default(),
        collapsed_threads: false,
    };
    let me = matty_notify::UserPrefs::from_props("me", "", &Default::default());
    Arrival::new(&arrived, "me", &me)
}

/// Everything besides the shown server's own messages that notifies, all
/// of it due now.
fn everything(view: &Entity<MainWindow>, cx: &mut VisualTestContext) {
    view.update_in(cx, |this, window, cx| {
        let account = this.account_key(cx).unwrap();
        settings::change(cx, |settings| {
            settings.reaction_notifications = true;
            settings.mention_reminder_hours = 1;
            settings.memos = vec![Memo {
                text: "secret plan".into(),
                due_ms: 1,
                repeat: None,
                channel_id: None,
            }];
            settings.nudges = vec![Nudge {
                post_id: "p1".into(),
                channel_id: "general".into(),
                account,
                thread: "p1".into(),
                direct: false,
                excerpt: "secret plan".into(),
                armed_ms: 0,
                due_ms: 1,
                awaited: Vec::new(),
            }];
        });
        this.unanswered = vec![super::recent_notifications::Unanswered {
            channel_id: "general".into(),
            post_id: "p3".into(),
            root_id: String::new(),
            body: "secret plan".into(),
            at: 1,
            reminded: false,
            direct: false,
        }];
        this.fire_memos(cx);
        this.fire_nudges(cx);
        this.remind_mentions(cx);
        this.say_reacted(&reaction(), window, cx);
        let other = saved("other");
        let store = matty_store::Store::open_in_memory().unwrap();
        this.follow(matty_sync::spawn(store).unwrap(), &other, cx);
        this.notify_from(&other.data_key(), &arrival(), cx);
    });
}

#[gpui_kit::test]
fn nothing_pops_up_over_a_shared_screen_until_it_ends(cx: &mut TestAppContext) {
    let (view, popped, cx) = window(true, cx);
    everything(&view, cx);
    assert_eq!(popped.take(), Vec::<String>::new());

    // The reminders were held, not dropped, and the other server's message
    // is in the summary.
    view.update(cx, |this, cx| {
        this.toggle_screen_sharing(cx);
        this.fire_memos(cx);
        this.fire_nudges(cx);
        this.remind_mentions(cx);
    });
    assert_eq!(popped.take().len(), 4);
}

/// With "Hold notifications while screen sharing" off they do pop up, but
/// never with anyone's words. A reminder is nothing but words, so it still
/// waits until sharing ends.
#[gpui_kit::test]
fn what_pops_up_while_sharing_quotes_nobody(cx: &mut TestAppContext) {
    let (view, popped, cx) = window(true, cx);
    cx.update(|_, cx| settings::change(cx, |settings| settings.sharing_quiet = false));
    everything(&view, cx);
    let shown = popped.take();
    assert_eq!(shown.len(), 4, "{shown:?}");
    assert!(!shown.join("\n").contains("secret"), "{shown:?}");

    view.update(cx, |this, cx| {
        this.toggle_screen_sharing(cx);
        this.fire_memos(cx);
    });
    let shown = popped.take();
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(shown[0].ends_with("|secret plan"), "{shown:?}");
}

#[gpui_kit::test]
fn they_all_pop_up_otherwise(cx: &mut TestAppContext) {
    let (view, popped, cx) = window(false, cx);
    everything(&view, cx);
    let shown = popped.take();
    assert_eq!(shown.len(), 5, "{shown:?}");
    assert!(
        shown.iter().all(|one| one.contains("secret plan")),
        "{shown:?}"
    );
}

/// A message deleted on a server not shown takes its notification back.
#[gpui_kit::test]
fn a_deleted_message_takes_its_notification_back(cx: &mut TestAppContext) {
    let (view, popped, cx) = window(false, cx);
    view.update(cx, |this, cx| {
        let other = saved("other");
        let store = matty_store::Store::open_in_memory().unwrap();
        this.follow(matty_sync::spawn(store).unwrap(), &other, cx);
        let key = other.data_key();
        this.notify_from(&key, &arrival(), cx);
        assert_eq!(popped.0.borrow().len(), 1);
        let mut post = written("p2", "dm", "ada", "secret plan");
        let changed = |post: &matty_api::models::Post| {
            matty_sync::ChangeSet::PostChanged(std::sync::Arc::new(post.clone()))
        };
        this.heard(&key, &changed(&post), cx);
        assert_eq!(popped.0.borrow().len(), 1, "an edit leaves it");
        post.delete_at = 1;
        this.heard(&key, &changed(&post), cx);
        assert!(popped.take().is_empty());
        assert!(this.recent_notified.is_empty());
    });
}

/// Alt+Down and the unread walk step only onto rows the sidebar shows.
#[gpui_kit::test]
fn the_keyboard_walk_skips_hidden_rows(cx: &mut TestAppContext) {
    let (view, _, cx) = window(true, cx);
    view.update_in(cx, |this, window, cx| {
        settings::change(cx, |settings| settings.sharing_hides_direct = true);
        let rows = vec![
            row("town", "O", 0, 0),
            row("ada", "D", 1, 1),
            row("general", "O", 1, 0),
        ];
        this.apply(&change::sidebar("t1", [section("c1", rows)]), window, cx);
        this.open_channel("town".into(), window, cx);
    });
    cx.run_until_parked();
    let next = |view: &Entity<MainWindow>, cx: &mut VisualTestContext| {
        view.update_in(cx, |this, window, cx| {
            let walked = this.unread_destination(Step::Next, cx);
            this.step_channel(Step::Next, window, cx);
            (
                format!("{walked:?}"),
                this.shown_channel(cx).unwrap().to_string(),
            )
        })
    };
    let (walked, stepped) = next(&view, cx);
    assert!(walked.contains("general"), "{walked}");
    assert_eq!(stepped, "general");
    // Not sharing, the direct message is next.
    view.update_in(cx, |this, window, cx| {
        this.toggle_screen_sharing(cx);
        this.open_channel("town".into(), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(next(&view, cx).1, "ada");
}

/// A note the mode hides cannot be written over by one typed meanwhile.
#[gpui_kit::test]
fn a_hidden_note_is_not_overwritten(cx: &mut TestAppContext) {
    let (view, _, cx) = window(false, cx);
    let key = crate::user_notes::channel_key("town");
    cx.update(|_, cx| crate::user_notes::set(&key, "Ask Ada first", cx));
    view.update(cx, |this, cx| this.toggle_screen_sharing(cx));
    let key_ = key.clone();
    cx.update(|window, cx| {
        crate::user_notes::edit(key_.into(), "town".into(), window, cx);
    });
    cx.run_until_parked();
    view.update_in(cx, |this, window, cx| {
        this.note_editor.update(cx, |editor, cx| {
            editor.type_for_tests("New note", window, cx);
        });
        this.toggle_screen_sharing(cx);
    });
    cx.update(|_, cx| {
        assert_eq!(
            crate::user_notes::note(&key, cx).as_deref(),
            Some("Ask Ada first")
        );
    });
}

/// What the user quieted on this computer stays quiet from a server that
/// is not shown too, and what they hid there is that server's own.
#[gpui_kit::test]
fn what_is_quieted_stays_quiet_from_another_server(cx: &mut TestAppContext) {
    let (view, popped, cx) = window(false, cx);
    let other = saved("other");
    let key = other.data_key();
    view.update(cx, |this, cx| {
        let store = matty_store::Store::open_in_memory().unwrap();
        this.follow(matty_sync::spawn(store).unwrap(), &other, cx);
        settings::change(cx, |settings| settings.servers.push(other.clone()));
    });
    let props = [("desktop".to_owned(), "all".to_owned())].into();
    let me = matty_notify::UserPrefs::from_props("me", "", &props);
    let shown = |text: &str, cx: &mut VisualTestContext| {
        let post = matty_api::models::Post {
            root_id: "root".into(),
            ..written("p2", "town", "ada", text)
        };
        let arrived = matty_sync::Arrived {
            post,
            channel_type: "O".into(),
            channel_display_name: "Town".into(),
            sender_name: "@ada".into(),
            team_display_name: "Team".into(),
            team_id: "team".into(),
            mentioned: text.contains("@me"),
            followed: true,
            channel_props: Default::default(),
            collapsed_threads: false,
        };
        let arrival = Arrival::new(&arrived, "me", &me);
        view.update(cx, |this, cx| this.notify_from(&key, &arrival, cx));
        popped.take().len()
    };
    type Quiet = fn(&mut settings::Settings);
    let quiets: [(&str, Quiet, usize); 4] = [
        ("team", |s| s.muted_teams = vec!["team".into()], 1),
        ("thread", |s| s.muted_threads = vec!["root".into()], 1),
        ("person", |s| s.quiet_people = vec!["ada".into()], 1),
        (
            "only another channel",
            |s| s.notify_only = Some(("general".into(), "general".into(), i64::MAX)),
            0,
        ),
    ];
    for (what, quiet, mentions) in quiets {
        assert_eq!(shown("hello", cx), 1, "before {what}");
        let before = cx.update(|_, cx| settings::get(cx).clone());
        cx.update(|_, cx| settings::change(cx, quiet));
        assert_eq!(shown("hello", cx), 0, "{what}");
        assert_eq!(shown("hello @me", cx), mentions, "{what}, mentioned");
        cx.update(|_, cx| settings::change(cx, |s| *s = before));
    }

    cx.update(|_, cx| settings::change(cx, |s| s.notify_spaced = vec!["town".into()]));
    assert_eq!([shown("one", cx), shown("two", cx)], [1, 0], "spaced out");
    cx.update(|_, cx| settings::change(cx, |s| s.notify_spaced.clear()));

    let mut hide = |category: &str, name: &str, value: &str| {
        let hidden = vec![crate::people_lists::preference(category, name, value)];
        let change = matty_sync::ChangeSet::AccountPreferences(hidden.into());
        view.update(cx, |this, cx| this.heard(&key, &change, cx));
        [shown("hello", cx), shown("a spoiler", cx)]
    };
    use crate::hidden_users::{CATEGORY, WORDS_CATEGORY};
    assert_eq!(hide(WORDS_CATEGORY, "list", "spoiler"), [1, 0]);
    assert_eq!(hide(CATEGORY, "ada", "true"), [0, 0]);
}

/// A VIP notifies from a server that is not shown too, by that server's
/// list, as do the people it lets through Do not disturb.
#[gpui_kit::test]
fn people_picked_on_another_server_notify_from_it(cx: &mut TestAppContext) {
    let (view, popped, cx) = window(false, cx);
    let other = saved("other");
    let key = other.data_key();
    view.update(cx, |this, cx| {
        let store = matty_store::Store::open_in_memory().unwrap();
        this.follow(matty_sync::spawn(store).unwrap(), &other, cx);
        settings::change(cx, |settings| settings.servers.push(other.clone()));
    });
    let picked = |category: Option<&str>, cx: &mut VisualTestContext| {
        let people =
            category.map(|category| crate::people_lists::preference(category, "ada", true));
        let change = matty_sync::ChangeSet::AccountPreferences(people.into_iter().collect());
        view.update(cx, |this, cx| this.heard(&key, &change, cx));
    };
    let shown = |arrival: &Arrival, cx: &mut VisualTestContext| {
        view.update(cx, |this, cx| this.notify_from(&key, arrival, cx));
        popped.take().len()
    };

    // A channel post that mentions nobody.
    let mut post = arrival();
    post.event.channel_kind = matty_notify::ChannelKind::Public;
    assert_eq!(shown(&post, cx), 0);
    picked(Some("matty_vip"), cx);
    assert_eq!(shown(&post, cx), 1);
    post.channel.muted = true;
    assert_eq!(shown(&post, cx), 0, "muted");

    picked(None, cx);
    cx.update(|_, cx| {
        settings::change(cx, |s| {
            s.paused_servers.insert(other.data_key(), i64::MAX);
        })
    });
    assert_eq!(shown(&arrival(), cx), 0);
    picked(Some("matty_dnd_allow"), cx);
    assert_eq!(shown(&arrival(), cx), 1);
}
