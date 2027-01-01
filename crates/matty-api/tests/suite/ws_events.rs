//! Every fixture in `tests/fixtures/ws/` decodes to its typed variant.

use matty_api::ws::{PluginNotice, RawEvent, WsEvent};
use serde_json::json;

fn fixture(name: &str) -> RawEvent {
    let path = format!(
        "{}/tests/fixtures/ws/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn decode(name: &str) -> WsEvent {
    let raw = fixture(name);
    assert_eq!(raw.event, name);
    WsEvent::decode(&raw)
}

#[test]
fn every_fixture_decodes_to_its_variant() {
    let dir = format!("{}/tests/fixtures/ws", env!("CARGO_MANIFEST_DIR"));
    let names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter_map(|name| name.strip_suffix(".json").map(str::to_string))
        .collect();
    assert_eq!(names.len(), 63);
    for name in names {
        let variant: String = match name.as_str() {
            "preference_changed" => "PreferencesChanged".into(),
            "show_toast" | "file_upload_rejected" | "file_download_rejected" => {
                "PluginNotice".into()
            }
            "memberrole_updated" => "TeamRolesUpdated".into(),
            "hello" => "Unknown".into(),
            _ => name
                .split('_')
                .map(|word| word[..1].to_uppercase() + &word[1..])
                .collect(),
        };
        let debug = format!("{:?}", decode(&name));
        assert!(
            debug == variant
                || debug.starts_with(&format!("{variant}("))
                || debug.starts_with(&format!("{variant} {{")),
            "{name} decoded to {debug:.200}"
        );
    }
}

#[test]
fn values_come_through() {
    let WsEvent::Posted(posted) = decode("posted") else {
        unreachable!()
    };
    assert_eq!(posted.post.message, "@tester ws fixture root");
    assert_eq!(posted.mentions.len(), 1);
    assert!(posted.post.pending_post_id.contains(':'));

    let WsEvent::ReactionAdded(reaction) = decode("reaction_added") else {
        unreachable!()
    };
    assert_eq!(reaction.emoji_name, "tada");

    let raw = fixture("typing");
    let WsEvent::Typing {
        channel_id,
        user_id,
        ..
    } = WsEvent::decode(&raw)
    else {
        unreachable!()
    };
    assert_eq!(channel_id, raw.broadcast.channel_id, "from broadcast");
    assert!(!user_id.is_empty());

    let WsEvent::ThreadUpdated { thread, .. } = decode("thread_updated") else {
        unreachable!()
    };
    assert_eq!(thread.id, thread.post.id);

    let WsEvent::SidebarCategoryUpdated(categories) = decode("sidebar_category_updated") else {
        unreachable!()
    };
    assert!(categories[0].display_name.starts_with("WS "));

    let WsEvent::ConfigChanged(config) = decode("config_changed") else {
        unreachable!()
    };
    assert!(config.contains_key("Version"));

    let WsEvent::PreferencesChanged(preferences) = decode("preference_changed") else {
        unreachable!()
    };
    assert_eq!(preferences[0].name, "use_military_time");

    let WsEvent::MultipleChannelsViewed { channel_times } = decode("multiple_channels_viewed")
    else {
        unreachable!()
    };
    assert!(channel_times.values().all(|t| *t > 0));

    let WsEvent::OpenDialog(open) = decode("open_dialog") else {
        unreachable!()
    };
    assert_eq!(open.url, "https://integrations.example.com/deploy/dialog");
    assert_eq!(open.dialog.callback_id, "deploy-1482");
    assert!(open.dialog.notify_on_cancel);
    let kinds: Vec<&str> = open
        .dialog
        .elements
        .iter()
        .map(|e| e.kind.as_str())
        .collect();
    assert_eq!(kinds, ["textarea", "select", "bool", "radio"]);
    assert_eq!(open.dialog.elements[0].min_length, 5);
    assert_eq!(open.dialog.elements[1].data_source, "users");
    assert!(open.dialog.elements[1].options.is_empty(), "null options");
    assert_eq!(open.dialog.elements[3].options[1].value, "night");

    for (name, said) in [
        (
            "show_toast",
            PluginNotice::Said("The export is ready.".into()),
        ),
        (
            "file_upload_rejected",
            PluginNotice::UploadBlocked("It holds a card number.".into()),
        ),
        (
            "file_download_rejected",
            PluginNotice::FileBlocked("You need clearance for it.".into()),
        ),
    ] {
        assert_eq!(decode(name), WsEvent::PluginNotice(said));
    }

    let WsEvent::ChannelBookmarkCreated {
        channel_id,
        bookmark,
    } = decode("channel_bookmark_created")
    else {
        unreachable!()
    };
    assert_eq!(channel_id, bookmark.channel_id);
    assert_eq!(
        (bookmark.display_name.as_str(), bookmark.emoji.as_str()),
        ("Docs", "book")
    );
    let WsEvent::ChannelBookmarkUpdated { update, .. } = decode("channel_bookmark_updated") else {
        unreachable!()
    };
    assert!(update.updated.is_some() && update.deleted.unwrap().delete_at > 0);
    let WsEvent::ChannelBookmarkSorted {
        channel_id,
        bookmarks,
    } = decode("channel_bookmark_sorted")
    else {
        unreachable!()
    };
    assert_eq!(
        channel_id,
        fixture("channel_bookmark_sorted").broadcast.channel_id
    );
    assert_eq!(bookmarks[1].sort_order, 1);

    let raw = fixture("user_removed");
    let WsEvent::UserRemoved { user_id, .. } = WsEvent::decode(&raw) else {
        unreachable!()
    };
    assert_eq!(user_id, raw.broadcast.user_id, "the removed user");
}

#[test]
fn unknown_events_are_not_errors() {
    let raw: RawEvent = serde_json::from_value(json!({
        "event": "custom_plugin_event",
        "data": {"anything": [1, 2, 3]},
        "broadcast": {"omit_users": null, "user_id": "", "channel_id": "c1", "team_id": ""},
        "seq": 7
    }))
    .unwrap();
    assert_eq!(WsEvent::decode(&raw), WsEvent::Unknown(raw.clone()));
}

#[test]
fn double_encoded_and_plain_posts_both_decode() {
    let post = json!({"id": "p1", "channel_id": "c1", "message": "hi", "create_at": 5});
    for data in [
        json!({"post": post.to_string(), "channel_type": "O"}),
        json!({"post": post, "channel_type": "O"}),
    ] {
        let raw: RawEvent =
            serde_json::from_value(json!({"event": "posted", "data": data, "seq": 1})).unwrap();
        let WsEvent::Posted(posted) = WsEvent::decode(&raw) else {
            panic!("expected Posted");
        };
        assert_eq!(posted.post.id, "p1");
        assert_eq!(posted.post.message, "hi");
        assert_eq!(posted.channel_type, "O");
    }
}

#[test]
fn broken_known_events_are_undecodable() {
    let raw: RawEvent = serde_json::from_value(json!({
        "event": "posted",
        "data": {"post": "{not json"},
        "seq": 3
    }))
    .unwrap();
    let WsEvent::Undecodable { error, .. } = WsEvent::decode(&raw) else {
        panic!("expected Undecodable");
    };
    assert!(error.contains("post"), "{error}");
}

/// The error goes to the log, so it must not quote the message.
#[test]
fn an_undecodable_post_keeps_its_text_out_of_the_error() {
    for post in [
        r#"{"message": "the launch code", "create_at": "soon"}"#,
        r#"{"message": "the launch code", "props": 1, "create_at": 5"#,
        r#"{"message": "hi", "create_at": "the launch code"}"#,
        r#""the launch code""#,
    ] {
        let raw: RawEvent = serde_json::from_value(json!({
            "event": "posted", "data": {"post": post}, "seq": 3
        }))
        .unwrap();
        let WsEvent::Undecodable { error, .. } = WsEvent::decode(&raw) else {
            panic!("expected Undecodable");
        };
        assert!(error.contains("post"), "{error}");
        assert!(!error.contains("launch"), "{error}");
    }
}

#[test]
fn group_changes_decode_to_groups_changed() {
    for name in [
        "received_group",
        "group_member_add",
        "group_member_delete",
        "received_group_associated_to_team",
        "received_group_not_associated_to_channel",
    ] {
        let raw: RawEvent = serde_json::from_value(json!({
            "event": name,
            "data": {"group_member": "{\"group_id\":\"g1\",\"user_id\":\"u1\"}"},
            "broadcast": {"omit_users": null, "user_id": "", "channel_id": "", "team_id": ""},
            "seq": 7
        }))
        .unwrap();
        assert_eq!(WsEvent::decode(&raw), WsEvent::GroupsChanged, "{name}");
    }
}

/// The server's bulk "read" variants of `thread_read_changed` carry no
/// thread: "Mark all as read" in another client's Threads view
/// (`UpdateThreadsReadForUser`) names only `broadcast.team_id`, and
/// marking direct and group messages read
/// (`MarkAllDirectAndGroupMessagesViewed`) one event per channel with only
/// `broadcast.channel_id`; the web app routes on those
/// (`handleThreadReadChanged`). Failing: the channel stays empty, so the
/// sync engine cannot tell which threads were read.
#[test]
fn bulk_thread_reads_keep_their_broadcast_channel() {
    let raw: RawEvent = serde_json::from_value(json!({
        "event": "thread_read_changed",
        "data": {"timestamp": 1_793_728_918_953_i64},
        "broadcast": {"omit_users": null, "user_id": "u1", "channel_id": "dm1", "team_id": ""},
        "seq": 11
    }))
    .unwrap();
    let WsEvent::ThreadReadChanged(read) = WsEvent::decode(&raw) else {
        unreachable!()
    };
    assert!(read.thread_id.is_empty());
    assert_eq!(read.channel_id, "dm1", "from broadcast");
}
