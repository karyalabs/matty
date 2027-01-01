//! Channel bookmarks (#226) and Apps calls reach the server, the store and
//! the app.

use crate::common::{
    self, asked, bookmark, connected, made, next, on, opened, refused, server, server_licensed,
    until, wait_for,
};
use matty_api::models::{AppBinding, AppCall, AppContext, ChannelBookmark};
use matty_api::ws::WsEvent;
use matty_sync::{
    AppAnswer, AppCommand, BookmarkCommand, ChangeSet, Command, CommandError, Request,
};
use serde_json::json;
use wiremock::ResponseTemplate;
use wiremock::matchers::{body_json, body_partial_json};

fn ids(change: &ChangeSet) -> Vec<String> {
    let ChangeSet::Bookmarks { bookmarks, .. } = change else {
        panic!("{change:?}")
    };
    bookmarks.iter().map(|b| b.id.clone()).collect()
}

fn is_bookmarks(change: &ChangeSet) -> bool {
    matches!(change, ChangeSet::Bookmarks { channel_id, .. } if channel_id == "c1")
}

#[tokio::test(flavor = "multi_thread")]
async fn bookmarks_load_change_and_undo_a_refusal() {
    let server = server_licensed(json!({})).await;
    on(&server, "GET", "channels/c1/bookmarks")
        .answer(json!([bookmark("b", 1), bookmark("a", 0)]))
        .await;
    on(&server, "POST", "channels/c1/bookmarks")
        .and(body_partial_json(json!({
            "display_name": "Docs", "link_url": "https://example.com/docs", "type": "link"
        })))
        .once(made(bookmark("c", 2)))
        .await;
    on(&server, "POST", "channels/c1/bookmarks/c/sort_order")
        .and(body_json(json!(0)))
        .once(json!([
            bookmark("c", 0),
            bookmark("a", 1),
            bookmark("b", 2)
        ]))
        .await;
    on(&server, "DELETE", "channels/c1/bookmarks/a")
        .once(refused(403, "api.context.permissions.app_error", "No."))
        .await;
    let (sync, changes) = opened(&server);
    // The server's list, in bar order.
    let first = next(&changes, |c| is_bookmarks(c) && ids(c).len() == 2).await;
    assert_eq!(ids(&first), ["a", "b"]);

    sync.send(Command::Bookmark(BookmarkCommand::AddLink {
        channel_id: "c1".into(),
        display_name: "Docs".into(),
        link_url: "https://example.com/docs".into(),
        emoji: String::new(),
    }));
    let added = next(&changes, |c| is_bookmarks(c) && ids(c).len() == 3).await;
    assert_eq!(ids(&added), ["a", "b", "c"]);

    // A move shows at once, then the server's answer agrees.
    sync.send(Command::Bookmark(BookmarkCommand::Move {
        channel_id: "c1".into(),
        bookmark_id: "c".into(),
        index: 0,
    }));
    let moved = next(&changes, is_bookmarks).await;
    assert_eq!(ids(&moved), ["c", "a", "b"]);

    // A refused delete shows at once, then comes back with the reason.
    sync.send(Command::Bookmark(BookmarkCommand::Delete {
        channel_id: "c1".into(),
        bookmark_id: "a".into(),
    }));
    let gone = next(&changes, |c| {
        is_bookmarks(c) && !ids(c).contains(&"a".into())
    })
    .await;
    assert_eq!(ids(&gone).len(), 2);
    let (action, error) = wait_for!(
        changes, ChangeSet::Failed(CommandError::Server { action, error, .. }) => (action, error)
    );
    assert_eq!(action, "delete bookmark");
    assert!(error.contains("permission"), "{error}");
    // It is back in its place, then as the server's list has it.
    let back = next(&changes, is_bookmarks).await;
    assert_eq!(ids(&back), ["c", "a", "b"]);
    let back = next(&changes, |c| {
        is_bookmarks(c) && ids(c).contains(&"a".into())
    })
    .await;
    assert_eq!(ids(&back), ["a", "b"]);
}

/// With the network gone too, a move or a delete that failed is taken back
/// from what the bar showed before.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_that_does_not_reach_the_server_is_taken_back() {
    let server = server_licensed(json!({})).await;
    on(&server, "GET", "channels/c1/bookmarks")
        .answer(json!([bookmark("a", 0), bookmark("b", 1)]))
        .await;
    let (sync, changes) = opened(&server);
    next(&changes, |c| is_bookmarks(c) && ids(c).len() == 2).await;
    // Every request fails from now on, the list's too.
    wiremock::Mock::given(wiremock::matchers::any())
        .respond_with(refused(503, "app.busy", "Busy."))
        .with_priority(1)
        .mount(&server)
        .await;
    sync.send(Command::Bookmark(BookmarkCommand::Delete {
        channel_id: "c1".into(),
        bookmark_id: "a".into(),
    }));
    let gone = next(&changes, is_bookmarks).await;
    assert_eq!(ids(&gone), ["b"]);
    assert_eq!(ids(&next(&changes, is_bookmarks).await), ["a", "b"]);
    sync.send(Command::Bookmark(BookmarkCommand::Move {
        channel_id: "c1".into(),
        bookmark_id: "b".into(),
        index: 0,
    }));
    assert_eq!(ids(&next(&changes, is_bookmarks).await), ["b", "a"]);
    assert_eq!(ids(&next(&changes, is_bookmarks).await), ["a", "b"]);
}

/// A file bookmark uploads its file as a bookmark's, then points the new
/// bookmark at it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_bookmark_uploads_its_file_first() {
    let server = server_licensed(json!({})).await;
    on(&server, "GET", "channels/c1/bookmarks")
        .answer(json!([]))
        .await;
    on(&server, "POST", "files?bookmark=true")
        .once(made(json!({
            "file_infos": [{"id": "f1", "name": "plan.pdf", "extension": "pdf", "size": 8}],
            "client_ids": ["bookmark"]
        })))
        .await;
    let mut file = bookmark("p", 0);
    file["type"] = json!("file");
    file["file_id"] = json!("f1");
    file["link_url"] = json!("");
    on(&server, "POST", "channels/c1/bookmarks")
        .and(body_partial_json(json!({
            "display_name": "Plan", "type": "file", "file_id": "f1", "emoji": "memo"
        })))
        .once(made(file))
        .await;
    let (sync, changes) = opened(&server);
    next(&changes, |c| is_bookmarks(c) && ids(c).is_empty()).await;
    sync.send(Command::Bookmark(BookmarkCommand::AddFile {
        channel_id: "c1".into(),
        display_name: "Plan".into(),
        emoji: "memo".into(),
        file_name: "plan.pdf".into(),
        bytes: b"%PDF-1.7"[..].into(),
    }));
    let bookmarks = wait_for!(
        changes, ChangeSet::Bookmarks { bookmarks, .. } if !bookmarks.is_empty() => bookmarks
    );
    assert_eq!(bookmarks[0].file_id, "f1");
}

#[tokio::test(flavor = "multi_thread")]
async fn events_keep_the_bar_current_and_it_shows_from_the_cache() {
    let server = server_licensed(json!({})).await;
    on(&server, "GET", "channels/c1/bookmarks")
        .answer(json!([]))
        .await;
    let (sync, changes) = opened(&server);
    next(&changes, |c| is_bookmarks(c) && ids(c).is_empty()).await;
    let made: ChannelBookmark = serde_json::from_value(bookmark("x", 0)).unwrap();
    sync.send(Command::Event(Box::new(WsEvent::ChannelBookmarkCreated {
        channel_id: "c1".into(),
        bookmark: Box::new(made),
    })));
    let shown = next(&changes, |c| is_bookmarks(c) && !ids(c).is_empty()).await;
    assert_eq!(ids(&shown), ["x"]);

    // Opening the channel again publishes the stored list at once.
    sync.send(Command::CloseChannel {
        channel_id: "c1".into(),
    });
    sync.send(Command::OpenChannel {
        channel_id: "c1".into(),
    });
    let again = next(&changes, is_bookmarks).await;
    assert_eq!(ids(&again), ["x"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_bookmarks_is_not_asked() {
    // Turned off, or unlicensed: the recorded 10.5 reports the flag on
    // and refuses every bookmark call without a license.
    for server in [
        server_licensed(json!({"FeatureFlagChannelBookmarks": "false"})).await,
        server().await,
    ] {
        let (_sync, _changes) = connected(&server).await;
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(!asked(&server, "/bookmarks").await, "no bookmarks request");
    }
}

fn context() -> AppContext {
    AppContext {
        app_id: "hello".into(),
        location: "/post_menu/send".into(),
        user_agent: "desktop".into(),
        channel_id: "c1".into(),
        team_id: "t1".into(),
        post_id: "p1".into(),
        ..AppContext::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_form_opens_as_a_dialog_and_its_errors_come_back_to_it() {
    let server = server().await;
    on(
        &server,
        "GET",
        "/plugins/com.mattermost.apps/api/v1/bindings",
    )
    .answer(json!([{
        "location": "/post_menu",
        "bindings": [{"app_id": "hello", "location": "send", "label": "Send hello",
                      "submit": {"path": "/send"}}]
    }]))
    .await;
    // The call answers with a form; its submission first fails on a
    // field, then goes through with a message.
    on(&server, "POST", "/plugins/com.mattermost.apps/api/v1/call")
        .and(body_partial_json(json!({"path": "/send"})))
        .answer(json!({
            "type": "form",
            "form": {"title": "Send hello", "submit": {"path": "/submit"},
                     "fields": [{"name": "to", "type": "text", "label": "To", "is_required": true}]}
        }))
        .await;
    on(&server, "POST", "/plugins/com.mattermost.apps/api/v1/call").and(body_partial_json(json!({"path": "/submit", "values": {"to": "nobody"}}))).answer(json!({
            "type": "error", "text": "Check the form.", "data": {"errors": {"to": "No such person."}}
        })).await;
    on(&server, "POST", "/plugins/com.mattermost.apps/api/v1/call")
        .and(body_partial_json(
            json!({"path": "/submit", "values": {"to": "ada"}}),
        ))
        .answer(json!({
            "type": "ok", "text": "Hello sent to ada"
        }))
        .await;
    let (sync, changes) = connected(&server).await;
    sync.send(Command::App(AppCommand::Bindings {
        channel_id: "c1".into(),
        team_id: "t1".into(),
    }));
    let bindings = wait_for!(changes, ChangeSet::AppBindings { bindings, .. } => bindings);
    let binding: AppBinding = bindings[0].bindings[0].clone();

    sync.send(Command::App(AppCommand::Run {
        call_id: "7".into(),
        binding: Box::new(binding),
        context: Box::new(context()),
    }));
    let dialog = wait_for!(changes, ChangeSet::OpenDialog(dialog) => dialog);
    assert!(dialog.url.starts_with(matty_sync::APP_DIALOG_URL));
    assert_eq!(dialog.dialog.elements[0].name, "to");

    let submit = |to: &str| Request::SubmitDialog {
        number: 7,
        url: dialog.url.clone(),
        callback_id: dialog.dialog.callback_id.clone(),
        state: dialog.dialog.state.clone(),
        channel_id: "c1".into(),
        team_id: "t1".into(),
        submission: [("to".to_owned(), json!(to))].into(),
        cancelled: false,
        refresh: false,
    };
    sync.send(submit("nobody"));
    let answer = wait_for!(changes, ChangeSet::DialogSubmitted { answer, .. } => answer);
    assert_eq!(answer.errors["to"], "No such person.");
    assert_eq!(answer.error, "Check the form.");

    sync.send(submit("ada"));
    let answer = wait_for!(changes, ChangeSet::DialogSubmitted { answer, .. } => answer);
    assert!(answer.accepted());
    let post = wait_for!(changes, ChangeSet::Ephemeral(post) => post);
    assert_eq!(post.message, "Hello sent to ada");
    assert_eq!(post.channel_id, "c1");
    let answered = next(&changes, |c| matches!(c, ChangeSet::AppAnswered { .. })).await;
    assert_eq!(
        answered,
        ChangeSet::AppAnswered {
            call_id: "7".into(),
            answer: AppAnswer::Done
        }
    );
}

/// An App may answer a form with another call to make: that call is made,
/// and the form is sent once.
#[tokio::test(flavor = "multi_thread")]
async fn a_form_answered_with_a_call_makes_that_call() {
    let server = server().await;
    let call = "/plugins/com.mattermost.apps/api/v1/call";
    on(&server, "POST", call)
        .and(body_partial_json(json!({"path": "/submit"})))
        .once(json!({"type": "call", "call": {"path": "/next"}}))
        .await;
    on(&server, "POST", call)
        .and(body_partial_json(json!({"path": "/next"})))
        .once(json!({"type": "ok", "text": "Filed"}))
        .await;
    let (sync, changes) = connected(&server).await;
    let binding: AppBinding = serde_json::from_value(json!({
        "app_id": "hello", "location": "file", "label": "File an issue",
        "form": {"submit": {"path": "/submit"}, "fields": [{"name": "to", "type": "text"}]}
    }))
    .unwrap();
    sync.send(Command::App(AppCommand::Run {
        call_id: "7".into(),
        binding: Box::new(binding),
        context: Box::new(context()),
    }));
    let dialog = wait_for!(changes, ChangeSet::OpenDialog(dialog) => dialog);
    sync.send(Request::SubmitDialog {
        number: 1,
        url: dialog.url.clone(),
        callback_id: dialog.dialog.callback_id.clone(),
        state: dialog.dialog.state.clone(),
        channel_id: "c1".into(),
        team_id: "t1".into(),
        submission: [("to".to_owned(), json!("ada"))].into(),
        cancelled: false,
        refresh: false,
    });
    let post = wait_for!(changes, ChangeSet::Ephemeral(post) => post);
    assert_eq!(post.message, "Filed");
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_apps_plugin_nothing_shows_and_a_call_failure_is_told() {
    // 501 is what a server says with plugins turned off.
    for status in [404, 501] {
        // A server of its own: its answer is remembered by address.
        let server = common::server_unpooled().await;
        on(
            &server,
            "GET",
            "/plugins/com.mattermost.apps/api/v1/bindings",
        )
        .once(ResponseTemplate::new(status))
        .await;
        on(&server, "POST", "/plugins/com.mattermost.apps/api/v1/call")
            .answer(ResponseTemplate::new(404))
            .await;
        let (sync, changes) = connected(&server).await;
        let bindings = || {
            Command::App(AppCommand::Bindings {
                channel_id: "c1".into(),
                team_id: "t1".into(),
            })
        };
        sync.send(bindings());
        // Once the answer is in, the next channel does not ask again.
        until(async || asked(&server, "/bindings").await).await;
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        sync.send(bindings());
        sync.send(Command::App(AppCommand::Run {
            call_id: "8".into(),
            binding: Box::new(AppBinding {
                submit: Some(AppCall {
                    path: "/x".into(),
                    ..AppCall::default()
                }),
                ..AppBinding::default()
            }),
            context: Box::new(context()),
        }));
        let answered = next(&changes, |c| {
            matches!(
                c,
                ChangeSet::AppAnswered { .. } | ChangeSet::AppBindings { .. }
            )
        })
        .await;
        assert!(
            matches!(
                &answered,
                ChangeSet::AppAnswered {
                    answer: AppAnswer::Failed(_),
                    ..
                }
            ),
            "{answered:?}"
        );
    }
}

/// A dynamic select's options come from the App's lookup call, with the
/// field and what the user typed.
#[tokio::test(flavor = "multi_thread")]
async fn a_dynamic_select_looks_up_its_options() {
    let server = server().await;
    on(&server, "POST", "/plugins/com.mattermost.apps/api/v1/call")
        .and(body_partial_json(json!({
            "path": "/issues/lookup", "selected_field": "issue", "query": "crash",
            "values": {"to": "ada"}
        })))
        .once(json!({
            "type": "ok",
            "data": {"items": [
                {"label": "MM-1 Crash on start", "value": "MM-1"},
                {"label": "MM-7 Crash on quit", "value": "MM-7"}
            ]}
        }))
        .await;
    let (sync, changes) = connected(&server).await;
    // A binding with its form given whole shows it without a call.
    let binding: AppBinding = serde_json::from_value(json!({
        "app_id": "hello", "location": "file", "label": "File an issue",
        "form": {
            "submit": {"path": "/submit"},
            "fields": [
                {"name": "to", "type": "text"},
                {"name": "issue", "type": "dynamic_select", "lookup": {"path": "/issues/lookup"}}
            ]
        }
    }))
    .unwrap();
    sync.send(Command::App(AppCommand::Run {
        call_id: "9".into(),
        binding: Box::new(binding),
        context: Box::new(context()),
    }));
    let dialog = wait_for!(changes, ChangeSet::OpenDialog(dialog) => dialog);
    assert_eq!(
        dialog.dialog.elements[1].data_source,
        matty_sync::APP_LOOKUP_SOURCE
    );
    sync.send(Command::App(AppCommand::Lookup {
        number: 7,
        callback_id: dialog.dialog.callback_id.clone(),
        state: dialog.dialog.state.clone(),
        field: "issue".into(),
        query: "crash".into(),
        values: [("to".to_owned(), json!("ada"))].into(),
    }));
    let (callback_id, field, query, options) = wait_for!(
        changes,
        ChangeSet::AppLookup { number: 7, callback_id, field, query, options }
            => (callback_id, field, query, options)
    );
    assert_eq!(
        (callback_id.as_str(), field.as_str(), query.as_str()),
        ("9", "issue", "crash")
    );
    let values: Vec<_> = options.iter().map(|o| o.value.as_str()).collect();
    assert_eq!(values, ["MM-1", "MM-7"]);
}

/// A dialog's dynamic select asks its own URL, from the dialog's channel,
/// with the form's values, the query and the field among them.
#[tokio::test(flavor = "multi_thread")]
async fn a_dialog_lookup_asks_the_fields_url() {
    let server = server().await;
    on(&server, "POST", "/api/v4/actions/dialogs/lookup")
        .and(body_partial_json(json!({
            "url": "https://hook.example.com/regions",
            "callback_id": "plan", "state": "s", "channel_id": "c1", "team_id": "t1",
            "submission": {"build": "1482", "query": "eu", "selected_field": "region"}
        })))
        .once(json!({"items": [{"text": "Frankfurt", "value": "eu"}]}))
        .await;
    let (sync, changes) = connected(&server).await;
    sync.send(Command::App(AppCommand::DialogLookup {
        number: 7,
        url: "https://hook.example.com/regions".into(),
        callback_id: "plan".into(),
        state: "s".into(),
        field: "region".into(),
        query: "eu".into(),
        values: [("build".to_owned(), json!("1482"))].into(),
        channel_id: "c1".into(),
        team_id: "t1".into(),
    }));
    let (callback_id, field, options) = wait_for!(
        changes,
        ChangeSet::AppLookup { callback_id, field, options, .. } => (callback_id, field, options)
    );
    assert_eq!((callback_id.as_str(), field.as_str()), ("plan", "region"));
    assert_eq!(
        (options[0].label.as_str(), options[0].value.as_str()),
        ("Frankfurt", "eu")
    );
}

/// A channel whose posts were fetched for a peek still asks for its
/// bookmarks when it opens.
#[tokio::test(flavor = "multi_thread")]
async fn a_peeked_channel_gets_its_bookmarks_when_it_opens() {
    let server = server_licensed(json!({})).await;
    on(&server, "GET", "channels/c1/bookmarks")
        .once(json!([bookmark("a", 0)]))
        .await;
    let (sync, changes) = common::spawned(&server);
    wait_for!(
        changes,
        ChangeSet::Connection(matty_sync::Connection::Loaded)
    );
    sync.send(Command::Peek {
        channel_id: "c1".into(),
    });
    assert!(common::until(async || common::asked(&server, "/c1/posts/unread").await).await);
    for _ in 0..2 {
        sync.send(Command::OpenChannel {
            channel_id: "c1".into(),
        });
        let shown = next(&changes, |c| is_bookmarks(c) && !ids(c).is_empty()).await;
        assert_eq!(ids(&shown), ["a"]);
    }
}
