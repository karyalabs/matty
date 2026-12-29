//! Preferences mirrors the user's display and advanced settings from the
//! server and writes them back (#156, #157), and follows the user's
//! Mattermost themes (#214).

use crate::common::{ME, connected, on, saved_preferences, server, spawned, until, wait_for};
use matty_api::models::Preference;
use matty_sync::{ChangeSet, Command};
use serde_json::json;

fn triples(preferences: &[Preference]) -> Vec<(&str, &str, &str)> {
    let mut all: Vec<_> = preferences
        .iter()
        .map(|p| (p.category.as_str(), p.name.as_str(), p.value.as_str()))
        .collect();
    all.sort();
    all
}

#[tokio::test(flavor = "multi_thread")]
async fn the_users_display_and_advanced_settings_arrive_at_sign_in() {
    let server = server().await;
    on(&server, "GET", "users/me/preferences").instead(json!([
            {"user_id": ME, "category": "display_settings", "name": "message_display", "value": "compact"},
            {"user_id": ME, "category": "display_settings", "name": "name_format", "value": "full_name"},
            {"user_id": ME, "category": "advanced_settings", "name": "send_on_ctrl_enter", "value": "true"},
            {"user_id": ME, "category": "favorite_channel", "name": "c1", "value": "true"},
            {"user_id": ME, "category": "theme", "name": "", "value": "{\"type\":\"Onyx\"}"},
        ])).await;
    let (_sync, changes) = spawned(&server);

    let preferences = wait_for!(changes, ChangeSet::AccountPreferences(preferences) => preferences);
    // Favorites and other categories are not Preferences' business.
    assert_eq!(
        triples(&preferences),
        vec![
            ("advanced_settings", "send_on_ctrl_enter", "true"),
            ("display_settings", "message_display", "compact"),
            ("display_settings", "name_format", "full_name"),
            ("theme", "", "{\"type\":\"Onyx\"}"),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_theme_changed_elsewhere_arrives_with_the_others() {
    use matty_api::ws::WsEvent;
    let server = server().await;
    let (sync, changes) = connected(&server).await;
    let team_theme = Preference {
        user_id: ME.into(),
        category: "theme".into(),
        name: "t1".into(),
        value: r#"{"type":"Quartz"}"#.into(),
    };
    sync.send(Command::Event(Box::new(WsEvent::PreferencesChanged(vec![
        team_theme,
    ]))));
    let preferences = wait_for!(
        changes, ChangeSet::AccountPreferences(preferences)
            if preferences.iter().any(|p| p.category == "theme") => preferences
    );
    assert!(
        triples(&preferences).contains(&("theme", "t1", r#"{"type":"Quartz"}"#)),
        "{preferences:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_setting_is_saved_as_the_users_and_echoed() {
    let server = server().await;
    on(&server, "PUT", format!("users/{ME}/preferences"))
        .answer(json!({"status": "OK"}))
        .await;
    let (sync, changes) = connected(&server).await;
    let preference = |category: &str, name: &str, value: &str| Preference {
        category: category.into(),
        name: name.into(),
        value: value.into(),
        ..Preference::default()
    };

    sync.send(Command::SetPreferences {
        preferences: vec![
            preference("advanced_settings", "send_on_ctrl_enter", "false"),
            preference("advanced_settings", "code_block_ctrl_enter", "true"),
        ],
    });
    let echoed = wait_for!(
        changes, ChangeSet::AccountPreferences(echoed)
            if !echoed.is_empty() => echoed
    );
    assert_eq!(
        triples(&echoed),
        vec![
            ("advanced_settings", "code_block_ctrl_enter", "true"),
            ("advanced_settings", "send_on_ctrl_enter", "false"),
        ]
    );

    until(async || !saved_preferences(&server).await.is_empty()).await;
    let saved = saved_preferences(&server).await;
    assert_eq!(saved.len(), 2, "{saved:?}");
    for (sent, name, value) in [
        (&saved[0], "send_on_ctrl_enter", "false"),
        (&saved[1], "code_block_ctrl_enter", "true"),
    ] {
        assert_eq!(sent["user_id"], ME);
        assert_eq!(sent["category"], "advanced_settings");
        assert_eq!(sent["name"], name);
        assert_eq!(sent["value"], value);
    }
}

/// What was removed on another device while Matty was closed goes at sign in
/// and does not come back with the next change.
#[tokio::test(flavor = "multi_thread")]
async fn a_preference_removed_elsewhere_does_not_come_back() {
    let server = server().await;
    on(&server, "PUT", format!("users/{ME}/preferences"))
        .answer(json!({"status": "OK"}))
        .await;
    let preference = |category: &str, name: &str| Preference {
        category: category.into(),
        name: name.into(),
        value: "true".into(),
        ..Preference::default()
    };
    let store = matty_store::Store::open_in_memory().unwrap();
    let removed = [
        preference("matty_hidden_users", "u2"),
        preference("flagged_post", "p1"),
    ];
    matty_store::sidebar::upsert_preferences(store.conn(), &removed).unwrap();
    let (sync, changes) = crate::common::spawned_over(store, &server);
    let saved = wait_for!(changes, ChangeSet::Saved(saved) => saved);
    assert!(saved.is_empty(), "{saved:?}");
    wait_for!(
        changes,
        ChangeSet::Connection(matty_sync::Connection::Loaded)
    );
    sync.send(Command::SetPreferences {
        preferences: vec![preference("advanced_settings", "send_on_ctrl_enter")],
    });
    let all = wait_for!(
        changes, ChangeSet::AccountPreferences(all) if !all.is_empty() => all
    );
    assert_eq!(
        triples(&all),
        [("advanced_settings", "send_on_ctrl_enter", "true")]
    );
}
