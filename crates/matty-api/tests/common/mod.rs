//! Mock answers the tests of this crate and of `matty-sync` share.
#![allow(dead_code)] // Each test file uses some of these.

use matty_api::{Client, Credentials, models::User};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Match, Mock, MockBuilder, MockServer, Request, ResponseTemplate};

/// Signs in to the real server at `url` as `login`.
pub async fn sign_in(url: &str, login: &str, password: &str) -> (Client, User) {
    let credentials = Credentials {
        login_id: login.into(),
        password: password.into(),
        ..Default::default()
    };
    let signed_in = Client::new(url).unwrap().login(&credentials).await.unwrap();
    (signed_in.client, signed_in.user)
}

/// The answer a Mattermost 10.5 server gave, recorded as `name`.
pub fn fixture<T: DeserializeOwned>(name: &str) -> T {
    let path = format!(
        "{}/../matty-api/tests/fixtures/v10.5/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// The answer written by hand as `name`, in the folder above the recordings.
pub fn written<T: DeserializeOwned>(name: &str) -> T {
    fixture(&format!("../{name}"))
}

/// [`fixture`] as it came.
pub fn recorded(name: &str) -> Value {
    fixture(name)
}

/// Matches `verb` on the whole path `route`, under `/api/v4` unless it starts
/// with a slash. A query in `route` must be among the request's.
pub fn request(verb: &str, route: impl Into<String>) -> MockBuilder {
    let route = route.into();
    let (whole, query) = route.split_once('?').unwrap_or((&route, ""));
    let whole = match whole.starts_with('/') {
        true => whole.to_owned(),
        false => format!("/api/v4/{whole}"),
    };
    let pairs = query.split('&').filter_map(|pair| pair.split_once('='));
    pairs.fold(
        Mock::given(method(verb)).and(path(whole)),
        |asked, (key, value)| asked.and(query_param(key, value)),
    )
}

/// The start of an answer by `server` to a [`request`].
pub fn on<'a>(server: &'a MockServer, verb: &str, route: impl Into<String>) -> Asked<'a> {
    Asked(server, request(verb, route))
}

/// A request a server is to answer.
pub struct Asked<'a>(&'a MockServer, MockBuilder);

impl Asked<'_> {
    pub fn and(self, matcher: impl Match + 'static) -> Self {
        Self(self.0, self.1.and(matcher))
    }

    /// Answers with `response` from now on.
    pub async fn answer(self, response: impl Response) {
        let mock = response.answers(self.1);
        mock.mount(self.0).await;
    }

    /// Answers with `response`, and the server must be asked exactly once.
    pub async fn once(self, response: impl Response) {
        let mock = response.answers(self.1);
        mock.expect(1).mount(self.0).await;
    }

    /// Answers with `response` over the mocks the account came with.
    pub async fn instead(self, response: impl Response) {
        let mock = response.answers(self.1);
        mock.with_priority(1).mount(self.0).await;
    }
}

/// What a mock answers: a response, the body of a 200, or whatever a
/// closure makes of the request.
pub trait Response {
    fn answers(self, asked: MockBuilder) -> Mock;
}

impl Response for ResponseTemplate {
    fn answers(self, asked: MockBuilder) -> Mock {
        asked.respond_with(self)
    }
}

impl Response for Value {
    fn answers(self, asked: MockBuilder) -> Mock {
        asked.respond_with(ok(self))
    }
}

impl<F: Fn(&Request) -> ResponseTemplate + Send + Sync + 'static> Response for F {
    fn answers(self, asked: MockBuilder) -> Mock {
        asked.respond_with(self)
    }
}

/// A 200 with `body`.
pub fn ok(body: impl Serialize) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(body)
}

/// A 201 with `body`.
pub fn made(body: impl Serialize) -> ResponseTemplate {
    ResponseTemplate::new(201).set_body_json(body)
}

/// The server's error `id`, in its words.
pub fn refused(status: u16, id: &str, message: &str) -> ResponseTemplate {
    ResponseTemplate::new(status)
        .set_body_json(json!({"id": id, "message": message, "status_code": status}))
}

/// A link bookmark in channel `c1`, as the server sends it.
pub fn bookmark(id: &str, order: i64) -> Value {
    json!({
        "id": id, "create_at": order + 1, "update_at": 1, "delete_at": 0,
        "channel_id": "c1", "owner_id": "me", "file_id": "",
        "display_name": id.to_uppercase(), "sort_order": order,
        "link_url": format!("https://example.com/{id}"), "type": "link"
    })
}
