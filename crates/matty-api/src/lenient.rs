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
//! An answer with something left out is not the whole list any more, and
//! must never be taken for it: what it lacks is not gone from the server.
//! [`counted`] says how many elements the answers decoded inside it left
//! out, and whoever deletes what a list does not name asks it first.
//! [`on_oddity`] hears of every one, for the log.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fmt,
    future::Future,
    marker::PhantomData,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

use serde::{
    Deserialize, Deserializer,
    de::{self, DeserializeOwned, DeserializeSeed, MapAccess, SeqAccess, Visitor},
    forward_to_deserialize_any,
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

/// Decodes `bytes`, forgiving what the module's introduction lists.
pub fn read_slice<T: DeserializeOwned>(bytes: &[u8]) -> Result<Read<T>, serde_json::Error> {
    match serde_json::from_slice(bytes) {
        Ok(value) => Ok(Read { value, left_out: 0 }),
        Err(strict) => match serde_json::from_slice(bytes) {
            Ok(value) => again(value, strict),
            // Cut short or not JSON at all: nothing to read again.
            Err(_) => Err(strict),
        },
    }
}

/// [`read_slice`] for a value already parsed.
pub fn read_value<T: DeserializeOwned>(value: Value) -> Result<Read<T>, serde_json::Error> {
    match T::deserialize(&value) {
        Ok(value) => Ok(Read { value, left_out: 0 }),
        Err(strict) => again(value, strict),
    }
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
pub fn from_value<T: DeserializeOwned>(value: Value) -> Result<T, serde_json::Error> {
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
            let unused = Cell::new(0);
            if T::deserialize(Kindly::new(&alone, &unused)).is_ok()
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
    let skipped = Cell::new(0);
    match T::deserialize(Kindly::new(&value, &skipped)) {
        Ok(value) => Ok(Read {
            value,
            left_out: left_out + skipped.get(),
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
            // an empty name. One without its name must not pass for those:
            // the `null` stays, and the preference does not decode.
            let preference = members.contains_key("category") && members.contains_key("value");
            members.retain(|key, member| !member.is_null() || preference && key == "name");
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

/// The name [`list`], [`map`] and [`Page`] ask a deserializer by, as a
/// newtype struct. Every deserializer but [`Kindly`] answers that with the
/// value itself, which is then decoded as it is.
const SKIPPING: &str = "$matty::lenient::skipping";

/// A parsed answer on its second reading. It decodes like `&Value`, and
/// answers [`SKIPPING`] with a list or map whose odd elements can be passed
/// over, counting them.
#[derive(Clone, Copy)]
struct Kindly<'a> {
    value: &'a Value,
    left_out: &'a Cell<usize>,
}

impl<'a> Kindly<'a> {
    fn new(value: &'a Value, left_out: &'a Cell<usize>) -> Self {
        Self { value, left_out }
    }

    fn items(self, items: &'a [Value], skipping: bool) -> Items<'a> {
        Items {
            items: items.iter(),
            left_out: self.left_out,
            skipping,
        }
    }

    fn members(self, members: &'a serde_json::Map<String, Value>, skipping: bool) -> Members<'a> {
        Members {
            members: members.iter(),
            value: None,
            left_out: self.left_out,
            skipping,
        }
    }
}

impl<'de> Deserializer<'de> for Kindly<'de> {
    type Error = serde_json::Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        match self.value {
            Value::Array(items) => visitor.visit_seq(self.items(items, false)),
            Value::Object(members) => visitor.visit_map(self.members(members, false)),
            scalar => scalar.deserialize_any(visitor),
        }
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        match self.value {
            Value::Null => visitor.visit_none(),
            _ => visitor.visit_some(self),
        }
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        if name != SKIPPING {
            return visitor.visit_newtype_struct(self);
        }
        match self.value {
            Value::Array(items) => visitor.visit_seq(self.items(items, true)),
            Value::Object(members) => visitor.visit_map(self.members(members, true)),
            Value::Null => visitor.visit_unit(),
            // Not a list at all: all of it is left out.
            _ => {
                self.left_out.set(self.left_out.get() + 1);
                visitor.visit_unit()
            }
        }
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.value.deserialize_enum(name, variants, visitor)
    }

    forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct seq tuple tuple_struct map struct
        identifier ignored_any
    }
}

/// A list's elements. When `skipping`, one that does not decode is counted
/// and the next can still be asked for.
struct Items<'a> {
    items: std::slice::Iter<'a, Value>,
    left_out: &'a Cell<usize>,
    skipping: bool,
}

impl<'de> SeqAccess<'de> for Items<'de> {
    type Error = serde_json::Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Self::Error> {
        let Some(item) = self.items.next() else {
            return Ok(None);
        };
        let before = self.left_out.get();
        let read = seed.deserialize(Kindly::new(item, self.left_out));
        if read.is_err() && self.skipping {
            // The element, not what it had left out before it failed.
            self.left_out.set(before + 1);
        }
        read.map(Some)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.items.len())
    }
}

/// A map's members, like [`Items`].
struct Members<'a> {
    members: serde_json::map::Iter<'a>,
    value: Option<&'a Value>,
    left_out: &'a Cell<usize>,
    skipping: bool,
}

impl<'de> MapAccess<'de> for Members<'de> {
    type Error = serde_json::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Self::Error> {
        let Some((key, value)) = self.members.next() else {
            return Ok(None);
        };
        self.value = Some(value);
        seed.deserialize(de::value::BorrowedStrDeserializer::new(key))
            .map(Some)
    }

    fn next_value_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<T::Value, Self::Error> {
        let value = self
            .value
            .take()
            .ok_or_else(|| de::Error::custom("a value asked for before its key"))?;
        let before = self.left_out.get();
        let read = seed.deserialize(Kindly::new(value, self.left_out));
        if read.is_err() && self.skipping {
            self.left_out.set(before + 1);
        }
        read
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.members.len())
    }
}

/// Decodes a list for [`list`] and [`Page`]: as it is on the first reading,
/// without its odd elements on the second.
struct Listed<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for Listed<T> {
    /// The elements that decoded, and how many were sent.
    type Value = (Vec<T>, usize);

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a list")
    }

    /// The first reading: `null` for an empty list, and nothing passed over.
    fn visit_newtype_struct<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        let items = Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default();
        let sent = items.len();
        Ok((items, sent))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok((Vec::new(), 0))
    }

    /// The second reading, from [`Kindly`], which says how many there are
    /// and goes on after an element that failed.
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let sent = seq.size_hint().unwrap_or(0);
        let mut items = Vec::with_capacity(sent.min(4096));
        for _ in 0..sent {
            if let Ok(Some(item)) = seq.next_element() {
                items.push(item);
            }
        }
        Ok((items, sent))
    }
}

/// A list the server sends as `null` when it is empty. On the second
/// reading, the elements that do not decode are left out and counted.
pub(crate) fn list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    let (items, _) = deserializer.deserialize_newtype_struct(SKIPPING, Listed(PhantomData))?;
    Ok(items)
}

/// [`Listed`] for a map by id.
struct Mapped<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for Mapped<T> {
    type Value = HashMap<String, T>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a map")
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        Ok(Option::<HashMap<String, T>>::deserialize(deserializer)?.unwrap_or_default())
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(HashMap::new())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let sent = map.size_hint().unwrap_or(0);
        let mut members = HashMap::with_capacity(sent.min(4096));
        for _ in 0..sent {
            let Some(key) = map.next_key::<String>()? else {
                break;
            };
            if let Ok(member) = map.next_value() {
                members.insert(key, member);
            }
        }
        Ok(members)
    }

    /// A list where the map belongs: all of it was left out, and counted.
    fn visit_seq<A: SeqAccess<'de>>(self, _: A) -> Result<Self::Value, A::Error> {
        Ok(HashMap::new())
    }
}

/// [`list`] for a map by id.
pub(crate) fn map<'de, D, T>(deserializer: D) -> Result<HashMap<String, T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    deserializer.deserialize_newtype_struct(SKIPPING, Mapped(PhantomData))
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

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Page<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (items, sent) =
            deserializer.deserialize_newtype_struct(SKIPPING, Listed(PhantomData))?;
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
