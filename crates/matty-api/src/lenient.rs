//! Decoding an answer that is not quite what Mattermost sends: a fork, a
//! proxy that writes the JSON again, or a row the server's own database got
//! wrong.
//!
//! An answer is first decoded as it is, which is all a well-behaved server
//! ever costs. Only when that fails is it read again more kindly:
//!
//! - a `null` is taken as a field left out, so it decodes to the default;
//! - a whole number written as a float (`1.7e12`, `5.0`) is a whole number;
//! - an element of a list or a map that still does not decode is left out,
//!   so that one odd post, channel or user does not take the rest with it.
//!
//! What cannot be read after that fails with the first error.
//!
//! Both readings go through `serde_json::from_slice`, also of a value that was
//! parsed already, which is written out again for it. Serde's code for a model
//! is compiled once for each kind of deserializer that reads it, and for all
//! models together one more kind is hundreds of kilobytes of the web app,
//! which has little room left.
//!
//! An answer with something left out is not the whole list any more, and
//! must never be taken for it: what it lacks is not gone from the server.
//! [`counted`] says how many elements the answers decoded inside it left
//! out, and whoever deletes what a list does not name asks it first.
//! [`on_oddity`] hears of every one, for the log.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    future::Future,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

use serde::{
    Deserialize, Deserializer,
    de::{self, DeserializeOwned},
};
use serde_json::Value;

/// Something a server did that Mattermost does not, which the app got past.
/// It never holds what the server sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Oddity<'a> {
    /// Elements of an answer did not decode and were left out.
    LeftOut {
        /// The path asked, or the event's name.
        from: &'a str,
        /// How many.
        count: usize,
    },
    /// A paged list went on for this many full pages and was cut there.
    EndlessPages {
        /// How many pages were read.
        pages: usize,
    },
}

static HEARD: OnceLock<fn(Oddity<'_>)> = OnceLock::new();

/// Has `hear` told of every [`Oddity`] from now on, in this process. The
/// first call wins. This crate keeps no log, so its user's does.
pub fn on_oddity(hear: fn(Oddity<'_>)) {
    let _ = HEARD.set(hear);
}

pub(crate) fn tell(oddity: Oddity<'_>) {
    if let Some(hear) = HEARD.get() {
        hear(oddity);
    }
}

thread_local! {
    /// The [`counted`] futures being polled on this thread, outermost first.
    static COUNTING: RefCell<Vec<Arc<AtomicUsize>>> = const { RefCell::new(Vec::new()) };
}

/// One [`counted`] future, in [`COUNTING`] for as long as it is polled.
struct Polling;

impl Polling {
    fn start(count: &Arc<AtomicUsize>) -> Self {
        COUNTING.with(|counting| counting.borrow_mut().push(count.clone()));
        Self
    }
}

impl Drop for Polling {
    fn drop(&mut self) {
        COUNTING.with(|counting| counting.borrow_mut().pop());
    }
}

/// Runs `future` and says how many elements the answers decoded in it left
/// out. More than none means its lists are not whole: add what they hold,
/// and delete nothing for being absent from them.
///
/// An answer is decoded where its request is awaited, so this counts the
/// requests `future` itself awaits and no others, whatever else runs on the
/// thread. A task `future` spawns is not counted.
pub async fn counted<F: Future>(future: F) -> (F::Output, usize) {
    let count = Arc::new(AtomicUsize::new(0));
    let mut future = std::pin::pin!(future);
    let output = std::future::poll_fn(|context| {
        let _polling = Polling::start(&count);
        future.as_mut().poll(context)
    })
    .await;
    (output, count.load(Ordering::Relaxed))
}

/// Notes that the answer `from` left `count` elements out.
pub(crate) fn left_out(from: &str, count: usize) {
    if count == 0 {
        return;
    }
    COUNTING.with(|counting| {
        for counted in counting.borrow().iter() {
            counted.fetch_add(count, Ordering::Relaxed);
        }
    });
    tell(Oddity::LeftOut { from, count });
}

/// What an answer decoded to, and how many of its elements were left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Read<T> {
    /// The answer.
    pub value: T,
    /// How many elements of its lists and maps did not decode. Not none:
    /// the lists are not whole.
    pub left_out: usize,
}

impl<T> Read<T> {
    /// The answer, with what it left out noted as from `from`.
    pub fn noted(self, from: &str) -> T {
        left_out(from, self.left_out);
        self.value
    }
}

thread_local! {
    /// On a second reading, how many elements it has passed over so far.
    /// [`list`], [`map`] and [`Page`] read by it, and are strict without.
    static KINDLY: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Sets [`KINDLY`], and puts back what it was however the reading ends.
struct Reading(Option<usize>);

impl Reading {
    fn start(kindly: Option<usize>) -> Self {
        Self(KINDLY.replace(kindly))
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        KINDLY.set(self.0);
    }
}

/// Counts `count` more elements as passed over, on a second reading.
fn pass_over(count: usize) {
    KINDLY.set(KINDLY.get().map(|before| before + count));
}

/// Decodes `value`, passing over the odd elements of its [`list`]s and
/// [`map`]s, and counts them.
fn kindly<T: DeserializeOwned>(value: &Value) -> Result<Read<T>, serde_json::Error> {
    let bytes = serde_json::to_vec(value)?;
    let _reading = Reading::start(Some(0));
    let value = serde_json::from_slice(&bytes)?;
    Ok(Read {
        value,
        left_out: KINDLY.get().unwrap_or(0),
    })
}

/// Decodes `bytes`, forgiving what the module's introduction lists.
pub fn read_slice<T: DeserializeOwned>(bytes: &[u8]) -> Result<Read<T>, serde_json::Error> {
    let strict = {
        let _reading = Reading::start(None);
        serde_json::from_slice(bytes)
    };
    match strict {
        Ok(value) => Ok(Read { value, left_out: 0 }),
        Err(strict) => match serde_json::from_slice(bytes) {
            Ok(value) => again(value, strict),
            // Cut short or not JSON at all: nothing to read again.
            Err(_) => Err(strict),
        },
    }
}

/// [`read_slice`] for a value already parsed.
pub fn read_value<T: DeserializeOwned>(value: &Value) -> Result<Read<T>, serde_json::Error> {
    read_slice(&serde_json::to_vec(value)?)
}

/// [`read_slice`], with what was left out [`counted`] and told to
/// [`on_oddity`] as from nowhere in particular.
pub fn from_slice<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_json::Error> {
    Ok(read_slice(bytes)?.noted(""))
}

/// [`from_slice`] for text.
pub fn from_str<T: DeserializeOwned>(text: &str) -> Result<T, serde_json::Error> {
    from_slice(text.as_bytes())
}

/// [`from_slice`] for a value already parsed.
pub fn from_value<T: DeserializeOwned>(value: &Value) -> Result<T, serde_json::Error> {
    Ok(read_value(value)?.noted(""))
}

/// The second, kinder reading of an answer that `strict` refused.
fn again<T: DeserializeOwned>(
    mut value: Value,
    strict: serde_json::Error,
) -> Result<Read<T>, serde_json::Error> {
    let mut left_out = match &mut value {
        // A list's own elements are counted as they are read: a page is
        // the last one by how many were sent, nulls and all.
        Value::Array(items) => items.iter_mut().map(tidy).sum(),
        other => tidy(other),
    };
    if let Value::Array(items) = &mut value {
        // A list of `T`'s elements decodes one of them alone, so this finds
        // the odd ones without knowing what `T` is a list of.
        let sent = items.len();
        let nulls = items.iter().filter(|item| item.is_null()).count();
        let mut kept = Vec::with_capacity(sent);
        for item in items.drain(..) {
            let alone = Value::Array(vec![item]);
            if kindly::<T>(&alone).is_ok()
                && let Value::Array(mut one) = alone
            {
                kept.append(&mut one);
            }
        }
        // Nothing in it is what was asked for: that is another answer, not
        // a list with an odd element.
        if kept.is_empty() && sent > nulls {
            return Err(strict);
        }
        left_out += sent - kept.len();
        *items = kept;
    }
    match kindly(&value) {
        Ok(read) => Ok(Read {
            value: read.value,
            left_out: left_out + read.left_out,
        }),
        Err(_) => Err(strict),
    }
}

/// Takes the `null`s out of objects and lists, and writes floats that are
/// whole numbers as whole numbers. Returns how many list elements went: a
/// `null` there is an element the server could not write.
fn tidy(value: &mut Value) -> usize {
    match value {
        Value::Object(members) => {
            // A preference is known by its category and name, and some have
            // an empty name or value. One without either must not pass for
            // those: the `null` stays, and the preference does not decode.
            let preference = members.contains_key("category") && members.contains_key("value");
            members.retain(|key, member| {
                !member.is_null() || preference && matches!(key.as_str(), "name" | "value")
            });
            members.values_mut().map(tidy).sum()
        }
        Value::Array(items) => {
            let sent = items.len();
            items.retain(|item| !item.is_null());
            sent - items.len() + items.iter_mut().map(tidy).sum::<usize>()
        }
        Value::Number(number) if number.is_f64() => {
            // Every float in this range that is whole is an `i64` exactly.
            const LIMIT: f64 = 9.0e18;
            if let Some(float) = number.as_f64()
                && float.fract() == 0.0
                && (-LIMIT..=LIMIT).contains(&float)
            {
                *number = (float as i64).into();
            }
            0
        }
        _ => 0,
    }
}

/// What is wrong with a value, for an error or the log, without anything
/// the server sent: serde quotes the value it could not read, a field or a
/// variant it does not know, and any of them may be someone's message.
pub fn reason(error: &serde_json::Error) -> String {
    let text = error.to_string();
    // "invalid type: string "...", expected ...": what was expected is the
    // decoder's own words.
    if let Some((_, expected)) = text.rsplit_once(", expected ") {
        return format!("expected {expected}");
    }
    // Anything else in quotes may be the server's.
    let mut plain = String::with_capacity(text.len());
    let mut quote = None;
    for character in text.chars() {
        match quote {
            Some(open) if character == open => quote = None,
            Some(_) => {}
            None if matches!(character, '`' | '"' | '\'') => {
                quote = Some(character);
                plain.push('…');
            }
            None => plain.push(character),
        }
    }
    plain
}

/// Decodes one element of a list or map on the second reading. One that does
/// not is counted as one, whatever it had passed over before it failed.
fn element<T: DeserializeOwned>(item: &Value) -> Option<T> {
    let before = KINDLY.get();
    let read = serde_json::to_vec(item)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    if read.is_none() {
        KINDLY.set(before);
        pass_over(1);
    }
    read
}

/// The elements of a list that decoded, and how many were sent: `null` is an
/// empty list, and nothing is passed over on the first reading.
fn listed<'de, D, T>(deserializer: D) -> Result<(Vec<T>, usize), D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    if KINDLY.get().is_none() {
        let items = Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default();
        let sent = items.len();
        return Ok((items, sent));
    }
    match Value::deserialize(deserializer)? {
        Value::Array(items) => Ok((items.iter().filter_map(element).collect(), items.len())),
        Value::Null => Ok((Vec::new(), 0)),
        Value::Object(_) => Err(de::Error::custom("an object, expected a list")),
        // Not a list at all: all of it is left out.
        _ => {
            pass_over(1);
            Ok((Vec::new(), 0))
        }
    }
}

/// A list the server sends as `null` when it is empty. On the second
/// reading, the elements that do not decode are left out and counted.
pub(crate) fn list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    Ok(listed(deserializer)?.0)
}

/// [`list`] for a map by id.
pub(crate) fn map<'de, D, T>(deserializer: D) -> Result<HashMap<String, T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    if KINDLY.get().is_none() {
        return Ok(Option::deserialize(deserializer)?.unwrap_or_default());
    }
    match Value::deserialize(deserializer)? {
        Value::Object(members) => Ok(members
            .into_iter()
            .filter_map(|(key, member)| Some((key, element(&member)?)))
            .collect()),
        Value::Null => Ok(HashMap::new()),
        // Not a map at all: all of it is left out.
        _ => {
            pass_over(1);
            Ok(HashMap::new())
        }
    }
}

/// One page of a list, which knows how many elements the server sent even
/// when some were left out: a page is the last one by what was sent.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Page<T> {
    /// The elements that decoded.
    pub(crate) items: Vec<T>,
    /// How many the server sent.
    pub(crate) sent: usize,
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Page<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (items, sent) = listed(deserializer)?;
        Ok(Self { items, sent })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_whole_float_is_a_whole_number_and_others_stay() {
        let mut value = json!({"at": 1.7e12, "ratio": 0.5, "huge": 1e30, "list": [2.0, null]});
        assert_eq!(tidy(&mut value), 1);
        assert_eq!(
            value,
            json!({"at": 1_700_000_000_000_i64, "ratio": 0.5, "huge": 1e30, "list": [2]})
        );
    }

    #[test]
    fn an_answer_that_is_no_list_of_what_was_asked_still_fails() {
        assert!(from_str::<Vec<u32>>(r#"["a", "b"]"#).is_err());
        let read = read_slice::<Vec<u32>>(br#"[1, "b", null, 3.0]"#).ok();
        assert_eq!(
            read.map(|read| (read.value, read.left_out)),
            Some((vec![1, 3], 2))
        );
        assert!(from_str::<Vec<u32>>("[1, 2").is_err());
    }

    #[test]
    fn a_page_counts_what_was_sent_nulls_too() {
        let page = read_slice::<Page<u32>>(br#"[1, "b", null, 3]"#).ok();
        let page = page.map(|read| (read.value.items, read.value.sent, read.left_out));
        assert_eq!(page, Some((vec![1, 3], 4, 2)));
    }
}
