//! Slash commands (#210): suggestions while typing one, and running one
//! with the server's answer or refusal.

use crate::common::{connected, on, refused, server, wait_for};
use matty_sync::{ChangeSet, Request};
use serde_json::json;
use wiremock::matchers::{body_json, query_param};

#[tokio::test(flavor = "multi_thread")]
async fn suggestions_come_back_for_the_line_typed() {
    let server = server().await;
    on(&server, "GET", "teams/t1/commands/autocomplete_suggestions")
        .and(query_param("user_input", "/jira "))
        .and(query_param("channel_id", "c1"))
        .once(json!([
            {"Complete": "jira create", "Suggestion": "create", "Hint": "[text]",
             "Description": "Create a new Issue", "IconData": ""}
        ]))
        .await;
    // A server without suggestions lists its commands instead.
    on(&server, "GET", "teams/t2/commands/autocomplete_suggestions")
        .answer(refused(
            404,
            "api.context.404.app_error",
            "Sorry, we could not find the page.",
        ))
        .await;
    on(&server, "GET", "teams/t2/commands/autocomplete")
        .once(json!([
            {"trigger": "shrug", "auto_complete": true, "auto_complete_desc": "Shrug"},
            {"trigger": "deploy", "auto_complete": true, "auto_complete_hint": "[branch]"}
        ]))
        .await;
    let (sync, changes) = connected(&server).await;
    sync.send(Request::SuggestCommands {
        team_id: "t1".into(),
        channel_id: "c1".into(),
        root_id: String::new(),
        user_input: "/jira ".into(),
    });
    let suggestions = wait_for!(
        changes, ChangeSet::CommandSuggestions { suggestions, user_input, channel_id, .. }
            if user_input == "/jira " && channel_id == "c1" => suggestions
    );
    assert_eq!(suggestions.len(), 1);
    assert_eq!(suggestions[0].complete, "jira create");
    sync.send(Request::SuggestCommands {
        team_id: "t2".into(),
        channel_id: "c2".into(),
        root_id: "r2".into(),
        user_input: "/de".into(),
    });
    let (suggestions, root_id) = wait_for!(
        changes, ChangeSet::CommandSuggestions { suggestions, root_id, user_input, .. }
            if user_input == "/de" => (suggestions, root_id)
    );
    assert_eq!(root_id, "r2");
    assert_eq!(suggestions.len(), 1);
    assert_eq!(suggestions[0].complete, "deploy");
    assert_eq!(suggestions[0].hint, "[branch]");
    server.verify().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_runs_and_answers_or_is_refused() {
    let server = server().await;
    on(&server, "POST", "commands/execute")
        .and(body_json(json!({
            "command": "/me waves",
            "channel_id": "c1",
            "team_id": "t1",
            "root_id": "r1"
        })))
        .once(json!({
            "response_type": "in_channel", "text": "*waves*"
        }))
        .await;
    on(&server, "POST", "commands/execute")
        .and(body_json(
            json!({"command": "/go", "channel_id": "c1", "team_id": "t1"}),
        ))
        .once(json!({
            "goto_location": "/matty/channels/town-square"
        }))
        .await;
    on(&server, "POST", "commands/execute")
        .and(body_json(
            json!({"command": "/nope", "channel_id": "c1", "team_id": "t1"}),
        ))
        .once(refused(
            404,
            "api.command.execute_command.not_found.app_error",
            "Command with a trigger of 'nope' not found.",
        ))
        .await;
    let (sync, changes) = connected(&server).await;
    let run = |command: &str, root_id: &str| Request::ExecuteCommand {
        team_id: "t1".into(),
        channel_id: "c1".into(),
        root_id: root_id.into(),
        command: command.into(),
    };
    sync.send(run("/me waves", "r1"));
    let (outcome, root_id) = wait_for!(
        changes, ChangeSet::CommandRan { outcome, root_id, command, .. }
            if command == "/me waves" => (outcome, root_id)
    );
    assert_eq!(root_id, "r1");
    let answer = outcome.unwrap();
    assert!(!answer.is_ephemeral());
    sync.send(run("/go", ""));
    let outcome = wait_for!(
        changes, ChangeSet::CommandRan { outcome, command, .. }
            if command == "/go" => outcome
    );
    let goto = outcome.unwrap().goto_location;
    assert_eq!(
        goto,
        format!("{}/matty/channels/town-square", server.uri()),
        "a path is on the server"
    );
    sync.send(run("/nope", ""));
    let outcome = wait_for!(
        changes, ChangeSet::CommandRan { outcome, command, .. }
            if command == "/nope" => outcome
    );
    assert_eq!(
        outcome.unwrap_err(),
        "Command with a trigger of 'nope' not found."
    );
    server.verify().await;
}
