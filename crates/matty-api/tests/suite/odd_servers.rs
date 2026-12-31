//! A server that is not quite Mattermost: a fork, a proxy that writes the
//! JSON again, a row its database got wrong. Nothing it sends may take more
//! with it than the odd thing itself.
//!
//! The first tests take every recorded answer and spoil it in one place at a
//! time, in every place: a `null`, a float for a whole number, another type.
//! `ROUNDS=<n>` spoils `n` places at once as well, at random, that many times
//! for each recording (none by default: one place at a time is every place).

use std::collections::HashMap;

use matty_api::{
    ApiError, Client,
    capabilities::OldFormat,
    lenient,
    models::{
        Channel, ChannelMember, Emoji, Post, PostList, Preference, SearchResults,
        SidebarCategories, Status, Team, TeamMember, User, UserThreads,
    },
    ws::{RawEvent, WsEvent},
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use wiremock::MockServer;
use wiremock::matchers::query_param;

use crate::common::{ok, on, recorded};

/// One place in a JSON value: the keys and indexes that lead to it.
type Place = Vec<String>;

fn places(value: &Value, here: &mut Place, all: &mut Vec<Place>) {
    let inner: Vec<(String, &Value)> = match value {
        Value::Object(members) => members.iter().map(|(k, v)| (k.clone(), v)).collect(),
        Value::Array(items) => (items.iter().enumerate())
            .map(|(index, item)| (index.to_string(), item))
            .collect(),
        _ => Vec::new(),
    };
    for (key, inner) in inner {
        here.push(key);
        all.push(here.clone());
        places(inner, here, all);
        here.pop();
    }
}

fn every_place(value: &Value) -> Vec<Place> {
    let mut all = Vec::new();
    places(value, &mut Vec::new(), &mut all);
    all
}

/// The first place of each kind: `posts/<id>/message` is one kind whichever
/// post it is. A recording holds many of the same thing, and spoiling each
/// of them finds nothing the first did not.
fn every_kind_of_place(value: &Value) -> Vec<Place> {
    let mut seen: HashMap<Vec<String>, usize> = HashMap::new();
    let mut all = every_place(value);
    all.retain(|place| {
        let is_id = |key: &String| {
            key.parse::<usize>().is_ok()
                || (key.len() == 26 && key.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        };
        let kind = (place.iter())
            .map(|key| {
                if is_id(key) {
                    "*".to_owned()
                } else {
                    key.clone()
                }
            })
            .collect();
        let count = seen.entry(kind).or_default();
        *count += 1;
        *count <= 1
    });
    all
}

fn at<'a>(value: &'a mut Value, place: &[String]) -> Option<&'a mut Value> {
    place.iter().try_fold(value, |value, key| match value {
        Value::Object(members) => members.get_mut(key),
        Value::Array(items) => items.get_mut(key.parse::<usize>().ok()?),
        _ => None,
    })
}

/// The ways one place is spoiled.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spoil {
    /// `null`, as a server writes what it has not got.
    Null,
    /// A whole number as a float, as a proxy's JSON library may write it.
    Float,
    /// Another type altogether.
    Other,
}

const SPOILS: [Spoil; 3] = [Spoil::Null, Spoil::Float, Spoil::Other];

/// Spoils `place`. False when that changes nothing there.
fn spoil(value: &mut Value, place: &[String], how: Spoil) -> bool {
    let Some(target) = at(value, place) else {
        return false;
    };
    let spoiled = match (how, &*target) {
        (Spoil::Null, Value::Null) => return false,
        (Spoil::Null, _) => Value::Null,
        (Spoil::Float, Value::Number(number)) => match number.as_i64() {
            // What a float holds exactly, so the number is still the same.
            Some(whole) if whole.abs() < (1 << 53) => json!(whole as f64),
            _ => return false,
        },
        (Spoil::Float, _) => return false,
        (Spoil::Other, Value::String(_)) => json!(7),
        (Spoil::Other, Value::Number(_) | Value::Bool(_)) => json!("seven"),
        (Spoil::Other, Value::Array(_)) => json!({"odd": true}),
        (Spoil::Other, Value::Object(_) | Value::Null) => json!(["odd"]),
    };
    *target = spoiled;
    true
}

/// How many things an answer holds, when it is a list of them.
type Count = fn(&Value) -> Option<usize>;

fn decoded<T: DeserializeOwned>(value: &Value) -> Result<T, String> {
    // As the client reads an answer: from its bytes.
    lenient::from_slice(&serde_json::to_vec(value).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

fn list_of<T: DeserializeOwned>(value: &Value) -> Option<usize> {
    decoded::<Vec<T>>(value).ok().map(|list| list.len())
}

fn posts(value: &Value) -> Option<usize> {
    decoded::<PostList>(value).ok().map(|list| list.posts.len())
}

fn found(value: &Value) -> Option<usize> {
    (decoded::<SearchResults>(value).ok()).map(|results| results.list.posts.len())
}

fn threads(value: &Value) -> Option<usize> {
    (decoded::<UserThreads>(value).ok()).map(|threads| threads.threads.len())
}

fn categories(value: &Value) -> Option<usize> {
    (decoded::<SidebarCategories>(value).ok()).map(|sidebar| sidebar.categories.len())
}

fn one<T: DeserializeOwned>(value: &Value) -> Option<usize> {
    decoded::<T>(value).ok().map(|_| 1)
}

/// The recorded lists, how to count what one holds, and how deep in the
/// answer one of its things starts (`posts/<id>` is two keys deep).
fn lists() -> Vec<(&'static str, Count, usize)> {
    vec![
        ("my_teams", list_of::<Team>, 1),
        ("my_team_members", list_of::<TeamMember>, 1),
        ("my_channels", list_of::<Channel>, 1),
        ("public_channels", list_of::<Channel>, 1),
        ("my_channel_members", list_of::<ChannelMember>, 1),
        ("preferences", list_of::<Preference>, 1),
        ("emoji_page", list_of::<Emoji>, 1),
        ("users_page", list_of::<User>, 1),
        ("users_by_ids", list_of::<User>, 1),
        ("statuses", list_of::<Status>, 1),
        ("channel_posts", posts, 2),
        ("channel_posts_crt", posts, 2),
        ("channel_posts_since", posts, 2),
        ("posts_around_unread", posts, 2),
        ("pinned_posts", posts, 2),
        ("saved_posts", posts, 2),
        ("post_thread", posts, 2),
        ("search_posts", found, 2),
        ("user_threads", threads, 2),
        ("user_threads_unread", threads, 2),
        ("sidebar_categories", categories, 2),
    ]
}

/// Single things, which a `null` or a float anywhere must not break.
fn singles() -> Vec<(&'static str, Count)> {
    vec![
        ("users_me", one::<User>),
        ("direct_channel", one::<Channel>),
        ("group_channel", one::<Channel>),
        ("channel_member_added", one::<ChannelMember>),
        ("post_created", one::<Post>),
        ("post_reactions", one::<Post>),
        ("post_with_files", one::<Post>),
        ("post_opengraph", one::<Post>),
        ("post_attachment", one::<Post>),
        ("post_interactive", one::<Post>),
        ("config_client", one::<OldFormat>),
        ("license_client", one::<OldFormat>),
    ]
}

/// Whether spoiling `place` is inside one thing of a list that starts
/// `depth` keys deep: the rest of the list must then survive it.
fn inside_one(name: &str, place: &[String], depth: usize) -> bool {
    let container = match name {
        _ if depth == 1 => return true,
        "user_threads" | "user_threads_unread" => "threads",
        "sidebar_categories" => "categories",
        _ => "posts",
    };
    place.len() >= depth && place[0] == container
}

#[test]
fn one_spoiled_place_never_takes_the_rest_of_a_list() {
    let mut tried = 0;
    for (name, count, depth) in lists() {
        let answer = recorded(name);
        let whole = count(&answer).unwrap_or_else(|| panic!("{name} does not decode"));
        for place in every_kind_of_place(&answer) {
            for how in SPOILS {
                let mut odd = answer.clone();
                if !spoil(&mut odd, &place, how) {
                    continue;
                }
                tried += 1;
                let left = count(&odd);
                let at = place.join("/");
                if !inside_one(name, &place, depth) {
                    // The list itself, or what stands beside it. As something
                    // else it may not decode, and all that is asked is that
                    // it does not panic; a null or a float still decodes.
                    assert!(
                        how == Spoil::Other || left.is_some(),
                        "{name}: {how:?} at {at} lost the whole answer"
                    );
                    continue;
                }
                // A list of one odd thing is no list of what was asked for.
                if left.is_none() && how == Spoil::Other && whole == 1 {
                    continue;
                }
                let Some(left) = left else {
                    panic!("{name}: {how:?} at {at} lost the whole answer");
                };
                let least = match how {
                    // Nothing is lost to a null or a float.
                    Spoil::Null | Spoil::Float if place.len() > depth => whole,
                    _ => whole.saturating_sub(1),
                };
                assert!(
                    left >= least,
                    "{name}: {how:?} at {at} left {left} of {whole}"
                );
            }
        }
    }
    assert!(tried > 1_000, "only {tried} places were spoiled");
}

#[test]
fn a_null_or_a_float_anywhere_in_one_thing_still_decodes() {
    for (name, decodes) in singles() {
        let answer = recorded(name);
        assert!(decodes(&answer).is_some(), "{name} does not decode");
        for place in every_place(&answer) {
            for how in [Spoil::Null, Spoil::Float] {
                let mut odd = answer.clone();
                if spoil(&mut odd, &place, how) {
                    let at = place.join("/");
                    assert!(decodes(&odd).is_some(), "{name}: {how:?} at {at}");
                }
            }
            // Another type may fail, and must not panic.
            let mut odd = answer.clone();
            spoil(&mut odd, &place, Spoil::Other);
            let _ = decodes(&odd);
        }
    }
}

/// A small generator, so a failing round can be run again by its number.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }
}

#[test]
fn many_spoiled_places_at_once_never_panic() {
    let rounds: usize = std::env::var("ROUNDS")
        .ok()
        .and_then(|rounds| rounds.parse().ok())
        .unwrap_or(0);
    for (name, count, _) in lists() {
        let answer = recorded(name);
        let all = every_place(&answer);
        for round in 0..rounds {
            let mut dice = Dice(0x9e37_79b9_7f4a_7c15 ^ (round as u64 + 1));
            let mut odd = answer.clone();
            for _ in 0..=dice.roll(8) {
                let place = &all[dice.roll(all.len())];
                spoil(&mut odd, place, SPOILS[dice.roll(SPOILS.len())]);
            }
            let _ = count(&odd);
        }
    }
}

fn event(name: &str) -> Value {
    let path = format!(
        "{}/tests/fixtures/ws/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
}

fn event_names() -> Vec<String> {
    let dir = format!("{}/tests/fixtures/ws", env!("CARGO_MANIFEST_DIR"));
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter_map(|name| name.strip_suffix(".json").map(str::to_owned))
        .collect();
    names.sort();
    names
}

/// The event as the connection reads a frame, then by its name.
fn read_event(frame: &Value) -> Option<WsEvent> {
    let raw: RawEvent = lenient::from_value(frame.clone()).ok()?;
    Some(WsEvent::decode(&raw))
}

/// Spoils `place` of an event. Mattermost sends `post`, `reaction` and the
/// like as JSON inside a string: a place past one is spoiled inside it.
fn spoil_event(frame: &mut Value, place: &[String], how: Spoil) -> bool {
    for cut in 0..place.len() {
        let Some(Value::String(text)) = at(frame, &place[..cut]) else {
            continue;
        };
        let Ok(mut inner) = serde_json::from_str::<Value>(&text.clone()) else {
            return false;
        };
        if !inner.is_object() && !inner.is_array() {
            return false;
        }
        let changed = spoil(&mut inner, &place[cut..], how);
        if let Some(target) = at(frame, &place[..cut]) {
            *target = Value::String(inner.to_string());
        }
        return changed;
    }
    spoil(frame, place, how)
}

/// Every place of an event, those inside its JSON strings too.
fn event_places(frame: &Value) -> Vec<Place> {
    let mut all = every_place(frame);
    for place in all.clone() {
        let mut copy = frame.clone();
        let Some(Value::String(text)) = at(&mut copy, &place) else {
            continue;
        };
        let Ok(inner) = serde_json::from_str::<Value>(text) else {
            continue;
        };
        for within in every_place(&inner) {
            all.push(place.iter().cloned().chain(within).collect());
        }
    }
    all
}

#[test]
fn a_null_or_a_float_anywhere_in_an_event_still_decodes_it() {
    let mut tried = 0;
    for name in event_names() {
        let frame = event(&name);
        let variant = |event: &WsEvent| std::mem::discriminant(event);
        let whole = read_event(&frame).unwrap_or_else(|| panic!("{name} is no event"));
        assert!(!matches!(whole, WsEvent::Undecodable { .. }), "{name}");
        for place in event_places(&frame) {
            // Another event, or none, is not this event spoiled.
            if place == ["event"] {
                continue;
            }
            for how in SPOILS {
                let mut odd = frame.clone();
                if !spoil_event(&mut odd, &place, how) {
                    continue;
                }
                tried += 1;
                // Whatever it is, it is read without a panic.
                let read = read_event(&odd);
                if how == Spoil::Other {
                    continue;
                }
                let at = place.join("/");
                // An event with no data, or without the one thing it is
                // about, is rightly not decoded.
                if how == Spoil::Null && place[0] == "data" && place.len() <= 2 {
                    continue;
                }
                let Some(read) = read else {
                    panic!("{name}: {how:?} at {at} lost the frame");
                };
                assert!(
                    variant(&read) == variant(&whole),
                    "{name}: {how:?} at {at} decoded to {:.120}",
                    format!("{read:?}")
                );
            }
        }
    }
    assert!(tried > 1_000, "only {tried} places were spoiled");
}

#[test]
fn a_new_post_arrives_though_who_it_mentions_does_not_decode() {
    let mut frame = event("posted");
    frame["data"]["mentions"] = json!("[\"u1\", ");
    frame["data"]["followers"] = json!({"u1": true});
    let Some(WsEvent::Posted(posted)) = read_event(&frame) else {
        panic!("the post was lost");
    };
    assert!(!posted.post.id.is_empty());
    assert!(posted.mentions.is_empty() && posted.followers.is_empty());
}

async fn client(server: &MockServer) -> Client {
    Client::new(server.uri()).unwrap().with_token("t")
}

#[tokio::test]
async fn one_odd_team_does_not_fail_the_sign_in() {
    let server = MockServer::start().await;
    let mut teams = recorded("my_teams");
    let good = teams[0].clone();
    // A team whose row has no name, as a fork wrote it, and one that is
    // not a team at all.
    let mut odd = good.clone();
    odd["display_name"] = Value::Null;
    odd["id"] = json!("oddteam");
    teams.as_array_mut().unwrap().extend([odd, json!("gone")]);
    on(&server, "GET", "users/me/teams").answer(ok(teams)).await;

    let teams = client(&server).await.my_teams().await.unwrap();
    let ids: Vec<&str> = teams.iter().map(|team| team.id.as_str()).collect();
    assert!(ids.contains(&good["id"].as_str().unwrap()), "{ids:?}");
    let odd = teams.last().unwrap();
    assert_eq!(
        (odd.id.as_str(), odd.display_name.as_str()),
        ("oddteam", "")
    );
    assert_eq!(
        teams.len(),
        recorded("my_teams").as_array().unwrap().len() + 1
    );
}

#[tokio::test]
async fn one_odd_post_does_not_empty_the_channel() {
    let server = MockServer::start().await;
    let mut page = recorded("channel_posts");
    let ids: Vec<String> = serde_json::from_value(page["order"].clone()).unwrap();
    // One post with text where its time belongs, one whose reactions are
    // not a list of reactions, and one with nulls for what it has not got.
    page["posts"][&ids[0]]["create_at"] = json!("yesterday");
    page["posts"][&ids[1]]["metadata"] = json!({"reactions": [{"emoji_name": 7}, {
        "emoji_name": "tada", "user_id": "u1", "post_id": ids[1], "create_at": 1.7e12}]});
    page["posts"][&ids[2]]["message"] = Value::Null;
    page["posts"][&ids[2]]["metadata"] = Value::Null;
    on(&server, "GET", "channels/c1/posts")
        .answer(ok(page))
        .await;

    let query = matty_api::PostsQuery::latest(60);
    let list = (client(&server).await.channel_posts("c1", &query).await).unwrap();
    let sent = recorded("channel_posts")["posts"]
        .as_object()
        .unwrap()
        .len();
    assert_eq!(list.posts.len(), sent - 1, "only the odd post is gone");
    assert!(!list.posts.contains_key(&ids[0]));
    let reactions = &list.posts[&ids[1]].metadata.reactions;
    assert_eq!(reactions.len(), 1);
    assert_eq!(reactions[0].create_at, 1_700_000_000_000);
    assert_eq!(list.posts[&ids[2]].message, "");
    assert_eq!(list.ordered().count(), ids.len() - 1);
}

#[tokio::test]
async fn an_answer_that_does_not_decode_says_nothing_of_what_it_held() {
    let server = MockServer::start().await;
    on(&server, "GET", "posts/p1")
        .answer(ok(
            json!({"id": "p1", "message": "hello", "create_at": "Ada's secret plan"}),
        ))
        .await;
    let error = client(&server).await.get_post("p1").await.unwrap_err();
    assert!(matches!(error, ApiError::Decode(_)), "{error:?}");
    assert!(
        !format!("{error} {error:?}").contains("secret"),
        "{error:?}"
    );
}

fn emoji(page: usize, count: usize) -> Vec<Value> {
    (0..count)
        .map(|index| json!({"id": format!("e{page}x{index}"), "name": format!("matty{page}x{index}")}))
        .collect()
}

#[tokio::test]
async fn a_server_that_answers_every_page_full_is_not_asked_forever() {
    let server = MockServer::start().await;
    // It does not read `page`: every page is the first, and full.
    on(&server, "GET", "emoji").answer(ok(emoji(0, 200))).await;
    let all = tokio::time::timeout(
        std::time::Duration::from_secs(120),
        client(&server).await.all_emoji(),
    )
    .await
    .expect("the pages end")
    .unwrap();
    let asked = server.received_requests().await.unwrap().len();
    assert!(asked <= 500, "{asked} pages were asked for");
    assert_eq!(all.len(), asked * 200);
}

#[tokio::test]
async fn an_odd_emoji_on_a_full_page_does_not_end_the_list_there() {
    let server = MockServer::start().await;
    let mut first = emoji(0, 200);
    first[17] = json!({"id": "odd", "name": ["not", "a", "name"]});
    on(&server, "GET", "emoji")
        .and(query_param("page", "0"))
        .answer(ok(first))
        .await;
    on(&server, "GET", "emoji")
        .and(query_param("page", "1"))
        .answer(ok(emoji(1, 3)))
        .await;
    let all = client(&server).await.all_emoji().await.unwrap();
    assert_eq!(all.len(), 199 + 3);
    assert!(all.iter().all(|emoji| emoji.id != "odd"));
}

#[tokio::test]
async fn group_members_by_channel_decode_with_nulls_and_floats() {
    let server = MockServer::start().await;
    on(&server, "POST", "users/group_channels")
        .answer(ok(json!({"g1": [
            {"id": "u1", "username": "ada.lovelace", "timezone": null, "props": null},
            {"id": "u2", "username": "grace.hopper", "notify_props": null, "delete_at": 0.0}]})))
        .await;
    let members: HashMap<String, Vec<User>> = (client(&server)
        .await
        .group_channel_members(&["g1".to_owned()])
        .await)
        .unwrap();
    assert_eq!(members["g1"].len(), 2);
}

#[tokio::test]
async fn an_answer_that_inflates_without_end_is_refused() {
    use std::io::Write as _;

    // A few kilobytes of gzip that are 130 MiB of JSON.
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gzip.write_all(b"[").unwrap();
    let blank = vec![b' '; 1024 * 1024];
    for _ in 0..130 {
        gzip.write_all(&blank).unwrap();
    }
    gzip.write_all(b"]").unwrap();
    let body = gzip.finish().unwrap();
    assert!(body.len() < 1024 * 1024);
    let server = MockServer::start().await;
    on(&server, "GET", "users/me/teams")
        .answer(
            wiremock::ResponseTemplate::new(200)
                .insert_header("content-encoding", "gzip")
                .set_body_raw(body, "application/json"),
        )
        .await;
    let error = client(&server).await.my_teams().await.unwrap_err();
    assert!(error.to_string().contains("too large"), "{error}");
}
