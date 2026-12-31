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

use std::{cell::Cell, collections::HashMap};

use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::Value;

thread_local! {
    /// Set while an answer is decoded a second time, on this thread:
    /// [`list`], [`map`] and [`Page`] then leave out what does not decode.
    static SKIPPING: Cell<bool> = const { Cell::new(false) };
}

/// Turns [`SKIPPING`] on until dropped.
struct Skipping(bool);

impl Skipping {
    fn on() -> Self {
        Self(SKIPPING.with(|skipping| skipping.replace(true)))
    }
}

impl Drop for Skipping {
    fn drop(&mut self) {
        SKIPPING.with(|skipping| skipping.set(self.0));
    }
}

fn skipping() -> bool {
    SKIPPING.with(Cell::get)
}

/// Decodes `bytes`, forgiving what the module's introduction lists.
pub fn from_slice<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_json::Error> {
    serde_json::from_slice(bytes).or_else(|strict| {
        match serde_json::from_slice(bytes) {
            Ok(value) => again(value, strict),
            // Cut short or not JSON at all: nothing to read again.
            Err(_) => Err(strict),
        }
    })
}

/// [`from_slice`] for text.
pub fn from_str<T: DeserializeOwned>(text: &str) -> Result<T, serde_json::Error> {
    from_slice(text.as_bytes())
}

/// [`from_slice`] for a value already parsed.
pub fn from_value<T: DeserializeOwned>(value: Value) -> Result<T, serde_json::Error> {
    match T::deserialize(&value) {
        Ok(decoded) => Ok(decoded),
        Err(strict) => again(value, strict),
    }
}

/// The second, kinder reading of an answer that `strict` refused.
fn again<T: DeserializeOwned>(
    mut value: Value,
    strict: serde_json::Error,
) -> Result<T, serde_json::Error> {
    tidy(&mut value);
    let _skipping = Skipping::on();
    if let Value::Array(items) = &mut value {
        // A list of `T`'s elements decodes one of them alone, so this finds
        // the odd ones without knowing what `T` is a list of.
        let sent = items.len();
        let mut kept = Vec::with_capacity(sent);
        for item in items.drain(..) {
            let alone = Value::Array(vec![item]);
            if T::deserialize(&alone).is_ok()
                && let Value::Array(mut one) = alone
            {
                kept.append(&mut one);
            }
        }
        // Nothing in it is what was asked for: that is another answer, not
        // a list with an odd element.
        if kept.is_empty() && sent > 0 {
            return Err(strict);
        }
        *items = kept;
    }
    T::deserialize(&value).map_err(|_| strict)
}

/// Takes the `null`s out of objects and lists, and writes floats that are
/// whole numbers as whole numbers.
fn tidy(value: &mut Value) {
    match value {
        Value::Object(members) => {
            members.retain(|_, member| !member.is_null());
            members.values_mut().for_each(tidy);
        }
        Value::Array(items) => {
            items.retain(|item| !item.is_null());
            items.iter_mut().for_each(tidy);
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
        }
        _ => {}
    }
}

/// What is wrong with a value, for an error or the log: serde's "invalid
/// type: string "...", expected ..." without the value, which may be
/// someone's message.
pub fn reason(error: &serde_json::Error) -> String {
    let text = error.to_string();
    match text.rsplit_once(", expected ") {
        Some((_, expected)) => format!("expected {expected}"),
        None => text,
    }
}

/// A list the server sends as `null` when it is empty. On the second
/// reading, the elements that do not decode are left out.
pub(crate) fn list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    if !skipping() {
        return Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default());
    }
    Ok(match Value::deserialize(deserializer)? {
        Value::Array(items) => decodable(items).collect(),
        _ => Vec::new(),
    })
}

/// [`list`] for a map by id.
pub(crate) fn map<'de, D, T>(deserializer: D) -> Result<HashMap<String, T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    if !skipping() {
        return Ok(Option::<HashMap<String, T>>::deserialize(deserializer)?.unwrap_or_default());
    }
    Ok(match Value::deserialize(deserializer)? {
        Value::Object(members) => members
            .into_iter()
            .filter_map(|(key, member)| Some((key, T::deserialize(&member).ok()?)))
            .collect(),
        _ => HashMap::new(),
    })
}

fn decodable<T: DeserializeOwned>(items: Vec<Value>) -> impl Iterator<Item = T> {
    items
        .into_iter()
        .filter_map(|item| T::deserialize(&item).ok())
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
        if !skipping() {
            let items = Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default();
            let sent = items.len();
            return Ok(Self { items, sent });
        }
        let items = Option::<Vec<Value>>::deserialize(deserializer)?.unwrap_or_default();
        let sent = items.len();
        Ok(Self {
            items: decodable(items).collect(),
            sent,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_whole_float_is_a_whole_number_and_others_stay() {
        let mut value = json!({"at": 1.7e12, "ratio": 0.5, "huge": 1e30, "list": [2.0, null]});
        tidy(&mut value);
        assert_eq!(
            value,
            json!({"at": 1_700_000_000_000_i64, "ratio": 0.5, "huge": 1e30, "list": [2]})
        );
    }

    #[test]
    fn an_answer_that_is_no_list_of_what_was_asked_still_fails() {
        assert!(from_str::<Vec<u32>>(r#"["a", "b"]"#).is_err());
        assert_eq!(
            from_str::<Vec<u32>>(r#"[1, "b", null, 3.0]"#).ok(),
            Some(vec![1, 3])
        );
        assert!(from_str::<Vec<u32>>("[1, 2").is_err());
        assert!(!skipping());
    }

    #[test]
    fn a_page_counts_what_was_sent() {
        let page: Page<u32> = from_str(r#"[1, "b", 3]"#).unwrap_or(Page {
            items: Vec::new(),
            sent: 0,
        });
        assert_eq!((page.items, page.sent), (vec![1, 3], 3));
    }
}
