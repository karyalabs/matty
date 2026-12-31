//! Post, thread and read-state models decode the responses recorded from the
//! seeded Mattermost 10.5 dev server (`scripts/record-fixtures.py`), and the
//! endpoints send the queries and bodies the server expects.

use crate::common::{fixture, made, ok, on, recorded, refused, written};
use matty_api::{
    Client, Direction, NewPost, PostPatch, PostsQuery, ThreadQuery, ThreadsQuery,
    models::{
        ActionPress, ChannelUnreadAt, Draft, EmbedKind, Post, PostChange, PostList, UserThread,
        UserThreads,
    },
};
use serde_json::{Value, json};
use wiremock::matchers::{body_json, body_partial_json, header, query_param_is_missing};
use wiremock::{MockServer, ResponseTemplate};

#[test]
fn post_lists_decode_order_posts_and_paging() {
    let list: PostList = fixture("channel_posts");
    assert_eq!(list.order.len(), 30);
    assert!(list.order.iter().all(|id| list.posts.contains_key(id)));
    let ordered: Vec<&Post> = list.ordered().collect();
    assert!(
        ordered.windows(2).all(|w| w[0].create_at >= w[1].create_at),
        "channel lists are newest first"
    );
    // The newest page has nothing newer, and more posts before it.
    assert_eq!(list.next_post_id, "");
    assert!(!list.prev_post_id.is_empty());
    assert!(!list.posts.contains_key(&list.prev_post_id));

    let crt: PostList = fixture("channel_posts_crt");
    assert!(
        crt.ordered().all(|p| !p.is_reply()),
        "CRT leaves replies out"
    );
    assert!(crt.ordered().any(|p| p.reply_count > 0));

    let thread: PostList = fixture("post_thread");
    let posts: Vec<&Post> = thread.ordered().collect();
    let root = posts[0];
    assert!(!root.is_reply());
    assert!(posts[1..].iter().all(|p| p.root_id == root.id));
    assert!(
        posts.windows(2).all(|w| w[0].create_at <= w[1].create_at),
        "threads are oldest first"
    );
    // perPage=10 counts the root; the thread has more when replies overflow it.
    assert_eq!(thread.has_next, root.reply_count + 1 > posts.len() as i64);
}

#[test]
fn metadata_decodes_embeds_images_files_and_reactions() {
    let post: Post = fixture("post_opengraph");
    let embed = &post.metadata.embeds[0];
    assert_eq!(embed.kind, EmbedKind::OpenGraph);
    let og = embed.opengraph().unwrap();
    assert_eq!(og.title, "Matty preview page");
    assert_eq!(og.site_name, "Matty dev server");
    let image_url = &og.images[0].url;
    let image = &post.metadata.images[image_url];
    assert!(image.width > 0 && image.height > 0);
    assert_eq!(image.format, "png");

    let post: Post = fixture("post_image_link");
    let embed = &post.metadata.embeds[0];
    assert_eq!(embed.kind, EmbedKind::Image);
    assert_eq!(embed.opengraph(), None);
    let image = &post.metadata.images[&embed.url];
    assert_eq!((image.width, image.height), (300, 51));

    let post: Post = fixture("post_link");
    assert_eq!(post.metadata.embeds[0].kind, EmbedKind::Link);

    let post: Post = fixture("post_attachment");
    assert_eq!(post.metadata.embeds[0].kind, EmbedKind::MessageAttachment);
    let attachment = &post.attachments()[0];
    assert_eq!(attachment.title, "Build 42");
    assert_eq!(attachment.color, "#2eb67d");
    assert_eq!(attachment.fields.len(), 2);
    assert_eq!(attachment.fields[1].value, json!(95));
    assert!(attachment.fields[0].short);

    // An interactive message, as the server sends it: the integration's
    // URL stripped, each action sealed into a cookie.
    let post: Post = written("post_interactive");
    let attachment = &post.attachments()[0];
    assert_eq!(
        attachment.author_icon,
        "https://deploy.example.com/icon.png"
    );
    assert_eq!(attachment.thumb_url, "https://deploy.example.com/thumb.png");
    assert_eq!(
        attachment.footer_icon,
        "https://deploy.example.com/footer.png"
    );
    assert!(!attachment.fields[2].short);
    let actions: Vec<(&str, bool, bool)> = attachment
        .actions
        .iter()
        .map(|a| (a.id.as_str(), a.is_select(), a.disabled))
        .collect();
    assert_eq!(
        actions,
        [
            ("approve", false, false),
            ("reject", false, true),
            ("region", true, false),
            ("reviewer", true, false)
        ]
    );
    assert_eq!(attachment.actions[0].style, "primary");
    assert!(!attachment.actions[0].cookie.is_empty());
    let region = &attachment.actions[2];
    assert_eq!(region.default_option, "eu-central-1");
    assert_eq!(region.options[1].text, "US East");
    assert_eq!(attachment.actions[3].data_source, "users");
    assert!(attachment.actions[3].options.is_empty(), "null options");

    let post: Post = fixture("post_with_files");
    let file = &post.metadata.files[0];
    assert_eq!(post.file_ids, vec![file.id.clone()]);
    assert_eq!(file.mime_type, "image/png");
    let (w, h) = file
        .name
        .trim_start_matches("image-")
        .trim_end_matches(".png")
        .split_once('x')
        .unwrap();
    assert_eq!(
        (file.width, file.height),
        (w.parse().unwrap(), h.parse().unwrap())
    );
    assert!(file.has_preview_image);

    let post: Post = fixture("post_reactions");
    let names: Vec<&str> = post
        .metadata
        .reactions
        .iter()
        .map(|r| r.emoji_name.as_str())
        .collect();
    assert_eq!(names, ["matty", "+1"]);
}

#[test]
fn unknown_embed_kinds_and_null_lists_decode() {
    let post: Post = serde_json::from_value(json!({
        "id": "p",
        "props": null,
        "file_ids": null,
        "participants": null,
        "metadata": {
            "embeds": [{"type": "something_new", "url": "https://example.com"}],
            "reactions": null,
            "files": null
        }
    }))
    .unwrap();
    assert_eq!(post.metadata.embeds[0].kind, EmbedKind::Unknown);
    assert!(post.props.is_empty() && post.file_ids.is_empty());
    assert!(post.attachments().is_empty());
}

#[test]
fn since_responses_surface_deletes() {
    let list: PostList = fixture("channel_posts_since");
    let changes = list.changes();
    let deleted: Vec<&str> = changes
        .iter()
        .filter_map(|c| match c {
            PostChange::Deleted { id, .. } => Some(*id),
            PostChange::Upsert(_) => None,
        })
        .collect();
    let raw: Value = fixture("channel_posts_since");
    let expected: Vec<&str> = raw["posts"]
        .as_object()
        .unwrap()
        .values()
        .filter(|p| p["delete_at"].as_i64().unwrap() > 0)
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    assert!(!expected.is_empty());
    assert_eq!(deleted.len(), expected.len());
    assert!(expected.iter().all(|id| deleted.contains(id)));

    // The edited post is an upsert carrying the new message.
    let edited = changes.iter().find_map(|c| match c {
        PostChange::Upsert(p) if p.edit_at > 0 => Some(p),
        _ => None,
    });
    assert_eq!(edited.unwrap().message, "Edited by the recorder");
    // Oldest change first.
    let times: Vec<i64> = list
        .changes()
        .iter()
        .map(|c| match c {
            PostChange::Upsert(p) => list.posts[&p.id].update_at,
            PostChange::Deleted { id, .. } => list.posts[*id].update_at,
        })
        .collect();
    assert!(times.windows(2).all(|w| w[0] <= w[1]));
}

#[test]
fn writes_and_read_state_decode() {
    let created: Post = fixture("post_created");
    assert!(
        created
            .pending_post_id
            .starts_with(&format!("{}:", created.user_id))
    );
    let patched: Post = fixture("post_patched");
    assert_eq!(patched.id, created.id);
    assert!(patched.edit_at > 0);

    let threads: UserThreads = fixture("user_threads");
    assert_eq!(threads.total, threads.threads.len() as i64);
    let thread = &threads.threads[0];
    assert_eq!(thread.id, thread.post.id);
    assert!(!thread.participants.is_empty());
    assert!(!thread.participants[0].username.is_empty(), "extended=true");
    let unread: UserThreads = fixture("user_threads_unread");
    assert!(unread.threads.iter().all(|t| t.unread_replies > 0));

    let read: UserThread = fixture("thread_read");
    assert_eq!(read.unread_replies, 0);
    let unread_at: ChannelUnreadAt = fixture("channel_unread_at");
    assert!(unread_at.last_viewed_at > 0);
    assert!(!unread_at.channel_id.is_empty());
}

#[tokio::test]
async fn channel_posts_sends_paging_or_since() {
    let server = MockServer::start().await;
    let list: Value = fixture("channel_posts");
    on(
        &server,
        "GET",
        "channels/c1/posts?before=p9&per_page=60&page=0&collapsedThreads=true",
    )
    .once(ok(&list))
    .await;
    on(&server, "GET", "channels/c1/posts?since=1700000000000")
        .and(query_param_is_missing("per_page"))
        .once(ok(&list))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let page = client
        .channel_posts("c1", &PostsQuery::before("p9", 60).collapsed_threads(true))
        .await
        .unwrap();
    assert_eq!(page.order.len(), 30);
    client
        .channel_posts("c1", &PostsQuery::since(1_700_000_000_000))
        .await
        .unwrap();
}

#[tokio::test]
async fn thread_and_threads_queries() {
    let server = MockServer::start().await;
    on(
        &server,
        "GET",
        "posts/r1/thread?perPage=50&direction=up&fromCreateAt=123&fromPost=p5",
    )
    .once(recorded("post_thread"))
    .await;
    on(
        &server,
        "GET",
        "users/u1/teams/t1/threads?since=99&per_page=25",
    )
    .once(recorded("user_threads_unread"))
    .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    client
        .post_thread("r1", &ThreadQuery::from("p5", 123, Direction::Up, 50))
        .await
        .unwrap();
    let query = ThreadsQuery {
        since: Some(99),
        per_page: 25,
        ..Default::default()
    };
    client.user_threads("u1", "t1", &query).await.unwrap();
}

#[tokio::test]
async fn writes_send_the_expected_bodies() {
    let server = MockServer::start().await;
    let created: Value = fixture("post_created");
    on(&server, "POST", "posts")
        .and(body_json(json!({
            "channel_id": "c1",
            "message": "hi",
            "root_id": "r1",
            "pending_post_id": "u1:1700000000000",
        })))
        .once(made(&created))
        .await;
    on(&server, "PUT", "posts/p1/patch")
        .and(body_json(json!({"message": "edited"})))
        .once(recorded("post_patched"))
        .await;
    on(&server, "DELETE", "posts/p1")
        .once(recorded("status_ok"))
        .await;
    on(&server, "POST", "channels/members/me/view")
        .and(body_json(json!({
            "channel_id": "c1",
            "prev_channel_id": "c0",
            "collapsed_threads_supported": true,
        })))
        .once(recorded("channel_viewed"))
        .await;
    on(&server, "POST", "users/u1/posts/p1/set_unread")
        .and(body_json(json!({"collapsed_threads_supported": true})))
        .once(recorded("channel_unread_at"))
        .await;
    for verb in ["PUT", "DELETE"] {
        on(&server, verb, "users/u1/teams/t1/threads/r1/following")
            .once(recorded("status_ok"))
            .await;
    }
    on(
        &server,
        "PUT",
        "users/u1/teams/t1/threads/r1/read/1700000000000",
    )
    .once(recorded("thread_read"))
    .await;

    let client = Client::new(server.uri()).unwrap().with_token("t");
    let post = client
        .create_post(&NewPost::new("c1", "hi", "u1:1700000000000").reply_to("r1"))
        .await
        .unwrap();
    assert_eq!(post.pending_post_id, created["pending_post_id"]);
    let patch = PostPatch {
        message: Some("edited".into()),
        ..Default::default()
    };
    client.patch_post("p1", &patch).await.unwrap();
    client.delete_post("p1").await.unwrap();
    client.view_channel("c1", "c0").await.unwrap();
    client.set_post_unread("u1", "p1", true).await.unwrap();
    client.follow_thread("u1", "t1", "r1").await.unwrap();
    client.unfollow_thread("u1", "t1", "r1").await.unwrap();
    client
        .mark_thread_read("u1", "t1", "r1", 1_700_000_000_000)
        .await
        .unwrap();
}

#[tokio::test]
async fn reactions_and_drafts_send_the_expected_requests() {
    let server = MockServer::start().await;
    on(&server, "POST", "reactions")
        .and(body_json(
            json!({"user_id": "u1", "post_id": "p1", "emoji_name": "+1"}),
        ))
        .once(made(json!({
            "user_id": "u1", "post_id": "p1", "emoji_name": "+1", "create_at": 5,
            "update_at": 5, "delete_at": 0, "remote_id": "", "channel_id": "c1",
        })))
        .await;
    on(&server, "DELETE", "users/u1/posts/p1/reactions/+1")
        .once(recorded("status_ok"))
        .await;
    // Draft writes name the WebSocket connection, so the server leaves
    // their events off it.
    on(&server, "POST", "drafts")
        .and(header("connection-id", "conn-1"))
        .once(made(json!({
            "create_at": 1, "update_at": 2, "delete_at": 0, "user_id": "u1",
            "channel_id": "c1", "root_id": "", "message": "draft", "props": {},
            "metadata": {},
        })))
        .await;
    on(&server, "GET", "users/u1/teams/t1/drafts")
        .once(ResponseTemplate::new(200).set_body_string("null"))
        .await;
    for at in [
        "/api/v4/users/u1/channels/c1/drafts",
        "/api/v4/users/u1/channels/c1/drafts/r1",
    ] {
        on(&server, "DELETE", at)
            .and(header("connection-id", "conn-1"))
            .once(recorded("status_ok"))
            .await;
    }

    let client = Client::new(server.uri())
        .unwrap()
        .with_token("t")
        .with_connection_id("conn-1");
    let reaction = client.add_reaction("u1", "p1", "+1").await.unwrap();
    assert_eq!(reaction.create_at, 5);
    client.remove_reaction("u1", "p1", "+1").await.unwrap();
    let draft = Draft {
        user_id: "u1".into(),
        channel_id: "c1".into(),
        message: "draft".into(),
        ..Default::default()
    };
    assert_eq!(client.save_draft(&draft).await.unwrap().update_at, 2);
    assert!(client.drafts("u1", "t1").await.unwrap().is_empty());
    client.delete_draft("u1", "c1", "").await.unwrap();
    client.delete_draft("u1", "c1", "r1").await.unwrap();
}

#[tokio::test]
async fn post_actions_send_the_choice_and_the_cookie() {
    let server = MockServer::start().await;
    on(&server, "POST", "posts/p1/actions/approve")
        .and(body_json(json!({ "cookie": "sealed" })))
        .once(json!({ "status": "OK", "trigger_id": "" }))
        .await;
    on(&server, "POST", "posts/p1/actions/region")
        .and(body_json(json!({ "selected_option": "us-east-1" })))
        .once(json!({ "status": "OK" }))
        .await;
    on(&server, "POST", "posts/p1/actions/gone")
        .answer(refused(
            400,
            "api.post.do_action.action_integration.app_error",
            "Action integration error.",
        ))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    client
        .do_post_action(
            "p1",
            "approve",
            &ActionPress {
                cookie: "sealed".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    client
        .do_post_action(
            "p1",
            "region",
            &ActionPress {
                selected_option: Some("us-east-1".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    // One in the text: with what its link adds, and an answer that leads on.
    on(&server, "POST", "posts/p1/actions/ship")
        .and(body_json(json!({
            "integration_format": "mm_block",
            "query": { "ticket": "7" },
        })))
        .once(json!({ "status": "OK", "trigger_id": "t1", "goto_location": "/a/b" }))
        .await;
    let press = ActionPress {
        query: Some([("ticket".into(), "7".into())].into()),
        ..Default::default()
    };
    let answer = client.do_post_action("p1", "ship", &press).await.unwrap();
    assert_eq!(answer.trigger_id, "t1");
    assert_eq!(answer.goto_location, "/a/b");
    let error = client
        .do_post_action("p1", "gone", &ActionPress::default())
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("Action integration error"),
        "{error}"
    );
}

#[tokio::test]
async fn dialogs_submit_their_values_and_read_the_integrations_errors() {
    use matty_api::models::{SubmitDialogRequest, SubmitDialogResponse};
    let server = MockServer::start().await;
    on(&server, "POST", "actions/dialogs/submit")
        .and(body_json(json!({
            "type": "dialog_submission",
            "url": "https://hook.example.com/dialog",
            "callback_id": "deploy",
            "state": "s",
            "user_id": "u1",
            "channel_id": "c1",
            "team_id": "t1",
            "submission": {"reason": "hi", "notify": true},
            "cancelled": false
        })))
        .once(json!({
            "error": "Not now.",
            "errors": {"reason": "Say more."}
        }))
        .await;
    on(&server, "POST", "actions/dialogs/submit")
        .and(body_partial_json(
            json!({"cancelled": true, "callback_id": "gone"}),
        ))
        .once(ResponseTemplate::new(200).set_body_string("null"))
        .await;
    on(&server, "POST", "actions/dialogs/submit")
        .and(body_partial_json(json!({"callback_id": "quiet"})))
        .once(ResponseTemplate::new(200))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let submit = SubmitDialogRequest {
        kind: "dialog_submission".into(),
        url: "https://hook.example.com/dialog".into(),
        callback_id: "deploy".into(),
        state: "s".into(),
        user_id: "u1".into(),
        channel_id: "c1".into(),
        team_id: "t1".into(),
        submission: [
            ("reason".to_owned(), json!("hi")),
            ("notify".to_owned(), json!(true)),
        ]
        .into(),
        cancelled: false,
    };
    let answer = client.submit_dialog(&submit).await.unwrap();
    assert!(!answer.accepted());
    assert_eq!(answer.error, "Not now.");
    assert_eq!(answer.errors["reason"], "Say more.");
    let cancel = SubmitDialogRequest {
        callback_id: "gone".into(),
        submission: Default::default(),
        cancelled: true,
        ..submit.clone()
    };
    assert_eq!(
        client.submit_dialog(&cancel).await.unwrap(),
        SubmitDialogResponse::default(),
        "a null answer is a plain yes"
    );
    let quiet = SubmitDialogRequest {
        callback_id: "quiet".into(),
        ..submit
    };
    assert!(client.submit_dialog(&quiet).await.unwrap().accepted());
}

/// Mattermost 11: a dialog's dynamic select asks the server for options.
#[tokio::test]
async fn a_dialog_lookup_reads_its_items() {
    use matty_api::models::{PostActionOption, SubmitDialogRequest};
    let server = MockServer::start().await;
    on(&server, "POST", "actions/dialogs/lookup")
        .and(body_partial_json(json!({
            "url": "https://hook.example.com/regions",
            "submission": {"query": "eu", "selected_field": "region"}
        })))
        .once(json!({
            "items": [{"text": "Frankfurt", "value": "eu-central-1"}]
        }))
        .await;
    on(&server, "POST", "actions/dialogs/lookup")
        .and(body_partial_json(
            json!({"url": "https://hook.example.com/none"}),
        ))
        .once(json!({"items": null}))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let lookup = SubmitDialogRequest {
        url: "https://hook.example.com/regions".into(),
        submission: [
            ("query".to_owned(), json!("eu")),
            ("selected_field".to_owned(), json!("region")),
        ]
        .into(),
        ..SubmitDialogRequest::default()
    };
    assert_eq!(
        client.lookup_dialog(&lookup).await.unwrap(),
        vec![PostActionOption {
            text: "Frankfurt".into(),
            value: "eu-central-1".into(),
        }]
    );
    let none = SubmitDialogRequest {
        url: "https://hook.example.com/none".into(),
        ..lookup
    };
    assert!(client.lookup_dialog(&none).await.unwrap().is_empty());
}

/// Mattermost 11.10: a button in a dialog opens another one over it.
#[tokio::test]
async fn pressing_a_dialogs_button_answers_the_next_ones_trigger() {
    use matty_api::models::DialogPress;
    let server = MockServer::start().await;
    on(&server, "POST", "actions/dialogs/execute")
        .and(body_json(json!({
            "url": "https://hook.example.com/add", "context": {"what": "file"},
            "channel_id": "c", "team_id": "t"
        })))
        .once(json!({"trigger_id": "next"}))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let press = DialogPress {
        url: "https://hook.example.com/add".into(),
        context: [("what".to_owned(), "file".to_owned())].into(),
        channel_id: "c".into(),
        team_id: "t".into(),
    };
    assert_eq!(client.press_dialog_button(&press).await.unwrap(), "next");
}

/// Mattermost 11: an integration may answer with the next step's form.
#[test]
fn a_dialog_answer_can_carry_the_next_step() {
    use matty_api::models::SubmitDialogResponse;
    let answer: SubmitDialogResponse = serde_json::from_value(json!({
        "type": "form",
        "form": {"callback_id": "plan", "title": "Step 2", "elements": [
            {"name": "notes", "display_name": "Notes", "type": "textarea"}
        ]}
    }))
    .unwrap();
    let form = answer.next_form().expect("a next step");
    assert_eq!(form.title, "Step 2");
    assert_eq!(form.elements[0].kind, "textarea");
    let refused: SubmitDialogResponse = serde_json::from_value(json!({
        "type": "form", "form": {"title": "Step 2"}, "error": "Not now."
    }))
    .unwrap();
    assert!(refused.next_form().is_none(), "an error stays on this step");
    let plain: SubmitDialogResponse = serde_json::from_value(json!({"form": null})).unwrap();
    assert!(plain.next_form().is_none() && plain.accepted());
}

#[tokio::test]
async fn priority_goes_under_metadata_and_only_when_set() {
    use matty_api::models::PostPriority;
    let plain = serde_json::to_value(NewPost::new("c1", "hi", "u1:1")).unwrap();
    assert!(plain.get("metadata").is_none(), "{plain}");

    let server = MockServer::start().await;
    on(&server, "POST", "posts")
        .and(body_partial_json(json!({
            "message": "deploy now",
            "metadata": {"priority": {
                "priority": "urgent",
                "requested_ack": true,
                "persistent_notifications": true,
            }},
        })))
        .once(made(json!({
            "id": "p1", "channel_id": "c1", "message": "deploy now",
            "metadata": {
                "priority": {"priority": "urgent", "requested_ack": true},
                "acknowledgements": [{"user_id": "u2", "post_id": "p1", "acknowledged_at": 5}],
            },
        })))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let post = client
        .create_post(&NewPost {
            priority: Some(PostPriority {
                priority: PostPriority::URGENT.into(),
                requested_ack: true,
                persistent_notifications: true,
            }),
            ..NewPost::new("c1", "deploy now", "u1:1")
        })
        .await
        .unwrap();
    let priority = post.metadata.priority.unwrap();
    assert!(priority.is_urgent() && priority.requested_ack);
    assert_eq!(post.metadata.acknowledgements[0].user_id, "u2");
}

#[test]
fn a_label_only_priority_reads_its_null_requests_as_off() {
    // What a server without the acknowledgement license sends back for
    // an urgent post.
    let post: Post = serde_json::from_value(json!({
        "id": "p1", "channel_id": "c1", "message": "deploy now",
        "metadata": {"priority": {
            "priority": "urgent",
            "requested_ack": null,
            "persistent_notifications": null,
            "PostId": "p1",
        }},
    }))
    .unwrap();
    let priority = post.metadata.priority.unwrap();
    assert!(priority.is_urgent());
    assert!(!priority.requested_ack && !priority.persistent_notifications);
}

#[tokio::test]
async fn acknowledgements_post_and_delete_for_the_user() {
    let server = MockServer::start().await;
    on(&server, "POST", "users/u1/posts/p1/ack")
        .once(json!({
            "user_id": "u1", "post_id": "p1", "acknowledged_at": 1_700_000_000_000_i64,
        }))
        .await;
    on(&server, "DELETE", "users/u1/posts/p1/ack")
        .once(json!({"status": "OK"}))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let ack = client.acknowledge_post("u1", "p1").await.unwrap();
    assert_eq!(ack.acknowledged_at, 1_700_000_000_000);
    client.unacknowledge_post("u1", "p1").await.unwrap();
}

#[tokio::test]
async fn scheduled_posts_are_created_listed_changed_and_deleted() {
    use matty_api::models::{PostPriority, ScheduledMetadata, ScheduledPost};
    let server = MockServer::start().await;
    let stored = json!({
        "id": "s1", "user_id": "u1", "channel_id": "c1", "root_id": "",
        "message": "later", "props": {}, "file_ids": null,
        "metadata": {"priority": {"priority": "important"}},
        "scheduled_at": 1_800_000_000_000_i64, "processed_at": 0, "error_code": "",
    });
    on(&server, "POST", "posts/schedule")
        .and(body_partial_json(json!({
            "channel_id": "c1", "message": "later", "scheduled_at": 1_800_000_000_000_i64,
            "metadata": {"priority": {"priority": "important"}},
        })))
        .once(made(stored.clone()))
        .await;
    on(
        &server,
        "GET",
        "posts/scheduled/team/t1?includeDirectChannels=true",
    )
    .once(json!({
        "t1": [stored.clone()],
        "directChannels": [{"id": "s2", "channel_id": "d1", "message": "dm later"}],
    }))
    .await;
    on(&server, "PUT", "posts/schedule/s1")
        .and(body_partial_json(json!({"id": "s1", "message": "sooner"})))
        .once(ok(stored))
        .await;
    on(&server, "DELETE", "posts/schedule/s1")
        .once(json!({"id": "s1"}))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let created = client
        .schedule_post(&ScheduledPost {
            channel_id: "c1".into(),
            message: "later".into(),
            scheduled_at: 1_800_000_000_000,
            metadata: ScheduledMetadata {
                priority: Some(PostPriority {
                    priority: PostPriority::IMPORTANT.into(),
                    ..Default::default()
                }),
            },
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(created.id, "s1");
    let mut listed = client.scheduled_posts("t1", true).await.unwrap();
    listed.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[1].channel_id, "d1");
    client
        .update_scheduled_post(&ScheduledPost {
            message: "sooner".into(),
            ..created
        })
        .await
        .unwrap();
    client.delete_scheduled_post("s1").await.unwrap();
}
