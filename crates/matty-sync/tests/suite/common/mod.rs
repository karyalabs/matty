//! A mock server with one team and one channel, and a connected engine.

#[path = "../../../../matty-api/tests/common/mod.rs"]
mod api;

use std::time::Duration;

pub use api::{Response, bookmark, fixture, made, ok, on, recorded, refused, request, written};

use matty_api::Client;
use matty_store::Store;
use matty_sync::{ChangeSet, Command, Connection, SyncHandle};
use serde_json::{Value, json};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub const ME: &str = "me";

pub fn get(route: &str, body: Value) -> Mock {
    request("GET", route).respond_with(ok(body))
}

pub async fn server() -> MockServer {
    server_with_config(json!({})).await
}

/// [`server`], with `overrides` laid over the recorded client config.
pub async fn server_with_config(overrides: Value) -> MockServer {
    account_on(MockServer::start().await, overrides).await
}

/// [`server`] on a server of its own rather than one from wiremock's pool,
/// so dropping it closes its port, as a network that went away (#163).
pub async fn server_unpooled() -> MockServer {
    account_on(MockServer::builder().start().await, json!({})).await
}

/// [`server`] with an Enterprise license, for licensed features such as
/// channel bookmarks.
pub async fn server_licensed(overrides: Value) -> MockServer {
    let server = MockServer::start().await;
    // Mounted first, so it answers before the recorded (unlicensed) one.
    get("license/client", written("license_client_enterprise"))
        .mount(&server)
        .await;
    account_on(server, overrides).await
}

/// [`server`] whose account answers only after `delay`, so commands sent
/// at connect arrive before the account has loaded.
pub async fn server_slow_account(delay: Duration) -> MockServer {
    let server = MockServer::start().await;
    // Mounted first, so it answers before the quick one.
    request("GET", "users/me")
        .respond_with(ok(json!({"id": ME, "username": "me"})).set_delay(delay))
        .mount(&server)
        .await;
    account_on(server, json!({})).await
}

/// [`server`], whose team answers with its channels only after `delay`.
pub async fn server_slow_channels(delay: Duration) -> MockServer {
    let server = MockServer::start().await;
    // Mounted first, so it answers before the quick one.
    request("GET", "users/me/teams/t1/channels")
        .respond_with(
            ok(json!([{"id": "c1", "team_id": "t1", "type": "O", "name": "c1", "display_name": "C1"}]))
                .set_delay(delay),
        )
        .mount(&server)
        .await;
    account_on(server, json!({})).await
}

async fn account_on(server: MockServer, overrides: Value) -> MockServer {
    let mut config: Value = fixture("config_client");
    for (key, value) in overrides.as_object().unwrap() {
        config[key] = value.clone();
    }
    for mock in [
        get("users/me", json!({"id": ME, "username": "me"})),
        get("config/client", config),
        get("license/client", fixture("license_client")),
        get("users/me/preferences", json!([])),
        get(
            "users/me/teams",
            json!([{"id": "t1", "name": "one", "display_name": "One", "type": "O"}]),
        ),
        get(
            "users/me/teams/t1/channels",
            json!([{"id": "c1", "team_id": "t1", "type": "O", "name": "c1", "display_name": "C1"}]),
        ),
        get(
            &format!("users/{ME}/teams/t1/channels/members"),
            json!([{"channel_id": "c1", "user_id": ME, "notify_props": {"mark_unread": "all"}}]),
        ),
        get(
            "users/me/teams/t1/channels/categories",
            json!({"categories": [{"id": "cat", "team_id": "t1", "type": "channels",
                    "display_name": "Channels", "channel_ids": ["c1"]}], "order": ["cat"]}),
        ),
        get("emoji", json!([])),
        get(
            &format!("users/{ME}/channels/c1/posts/unread"),
            json!({"order": [], "posts": {}}),
        ),
    ] {
        mock.mount(&server).await;
    }
    server
}

pub fn created() -> ResponseTemplate {
    ResponseTemplate::new(201).set_body_json(json!({
        "id": "server1", "channel_id": "c1", "user_id": ME, "create_at": 100,
        "update_at": 100, "message": "hello", "pending_post_id": "me:1"
    }))
}

/// Signs in to `server`.
pub fn connect(server: &MockServer) -> Command {
    Command::Connect {
        client: Client::new(server.uri()).unwrap().with_token("token"),
    }
}

/// An engine over `store`, signing in to `server`.
pub fn spawned_over(
    store: Store,
    server: &MockServer,
) -> (SyncHandle, async_channel::Receiver<ChangeSet>) {
    let sync = matty_sync::spawn(store).unwrap();
    let changes = sync.subscribe();
    sync.send(connect(server));
    (sync, changes)
}

/// [`spawned_over`] an empty cache.
pub fn spawned(server: &MockServer) -> (SyncHandle, async_channel::Receiver<ChangeSet>) {
    spawned_over(Store::open_in_memory().unwrap(), server)
}

/// [`spawned`] with the channel `c1` on screen.
pub fn opened(server: &MockServer) -> (SyncHandle, async_channel::Receiver<ChangeSet>) {
    opened_over(Store::open_in_memory().unwrap(), server)
}

pub fn opened_over(
    store: Store,
    server: &MockServer,
) -> (SyncHandle, async_channel::Receiver<ChangeSet>) {
    let sync = matty_sync::spawn(store).unwrap();
    let changes = sync.subscribe();
    sync.send(Command::OpenChannel {
        channel_id: "c1".into(),
    });
    sync.send(connect(server));
    (sync, changes)
}

/// [`opened`], once the account has loaded.
pub async fn connected(server: &MockServer) -> (SyncHandle, async_channel::Receiver<ChangeSet>) {
    let (sync, changes) = opened(server);
    next(&changes, |c| {
        matches!(c, ChangeSet::Connection(Connection::Loaded))
    })
    .await;
    (sync, changes)
}

/// The paths of the requests `server` has had, such as `/api/v4/emoji`.
pub async fn requested(server: &MockServer) -> Vec<String> {
    let requests = server.received_requests().await.unwrap_or_default();
    requests.iter().map(|r| r.url.path().to_owned()).collect()
}

pub async fn next(
    changes: &async_channel::Receiver<ChangeSet>,
    stop: impl Fn(&ChangeSet) -> bool,
) -> ChangeSet {
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let change = changes.recv().await.unwrap();
            if stop(&change) {
                return change;
            }
        }
    })
    .await
    .unwrap()
}

/// Waits for the change that matches the pattern (and its `if`), and gives
/// what follows `=>`, from the names it binds.
macro_rules! wait_for {
    ($changes:expr, $change:pat $(if $guard:expr)?) => {
        $crate::common::wait_for!($changes, $change $(if $guard)? => ())
    };
    ($changes:expr, $change:pat $(if $guard:expr)? => $out:expr) => {{
        let found = async {
            loop {
                match $changes.recv().await.unwrap() {
                    $change $(if $guard)? => break $out,
                    matty_sync::ChangeSet::Failed(error) => eprintln!("refused: {error:?}"),
                    _ => {}
                }
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(15), found)
            .await
            .unwrap_or_else(|_| panic!("no {}", stringify!($change $(if $guard)?)))
    }};
}
pub(crate) use wait_for;

/// What each change in `seen` that matches the pattern (and its `if`) gives
/// after `=>`, in order.
macro_rules! all {
    ($seen:expr, $change:pat $(if $guard:expr)? => $out:expr) => {{
        let matching = $seen.iter().filter_map(|change| match change {
            $change $(if $guard)? => Some($out),
            _ => None,
        });
        matching.collect::<Vec<_>>()
    }};
}
pub(crate) use all;

/// Asks `done` again until it is true; false when it never is.
pub async fn until(done: impl AsyncFn() -> bool) -> bool {
    for _ in 0..500 {
        if done().await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

/// Whether `server` has had a request whose path ends with `path`.
pub async fn asked(server: &MockServer, path: &str) -> bool {
    requested(server).await.iter().any(|p| p.ends_with(path))
}

/// How many requests `server` has had whose path ends with `path`.
pub async fn times_asked(server: &MockServer, path: &str) -> usize {
    let paths = requested(server).await;
    paths.iter().filter(|p| p.ends_with(path)).count()
}

/// The bodies of the `verb` requests `server` has had whose path ends with
/// `path`, as JSON.
pub async fn sent(server: &MockServer, verb: &str, path: &str) -> Vec<Value> {
    let requests = server.received_requests().await.unwrap_or_default();
    requests
        .iter()
        .filter(|r| r.method.as_str() == verb && r.url.path().ends_with(path))
        .map(|r| serde_json::from_slice(&r.body).unwrap_or(Value::Null))
        .collect()
}

pub async fn saved_preferences(server: &MockServer) -> Vec<Value> {
    let bodies = sent(server, "PUT", &format!("/users/{ME}/preferences")).await;
    let lists = bodies.iter().map(|body| body.as_array().unwrap().clone());
    lists.flatten().collect()
}
