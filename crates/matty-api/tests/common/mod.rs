//! Mock answers the tests of this crate and of `matty-sync` share.
#![allow(dead_code)] // Each test file uses some of these.

use serde::{Serialize, de::DeserializeOwned};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockBuilder, MockServer, ResponseTemplate};

/// The answer a Mattermost 10.5 server gave, recorded as `name`.
pub fn fixture<T: DeserializeOwned>(name: &str) -> T {
    let path = format!(
        "{}/../matty-api/tests/fixtures/v10.5/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// The start of an answer to `verb` on the whole path `route`.
pub fn on(verb: &str, route: impl Into<String>) -> MockBuilder {
    Mock::given(method(verb)).and(path(route))
}

/// A 200 with `body`.
pub fn ok(body: impl Serialize) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

/// Has `server` answer `verb` on `route` with `body` from now on.
pub async fn serve(
    server: &MockServer,
    verb: &str,
    route: impl Into<String>,
    body: impl Serialize,
) {
    on(verb, route).respond_with(ok(body)).mount(server).await;
}
