//! Words the user has marked in one channel only. The phone keeps them, as the
//! desktop app does: no server knows them, so they notify nobody.

use std::borrow::Cow;
use std::collections::HashMap;

use matty_notify::{MentionKeys, typed_words};
use matty_sync::Command;

use super::{Session, State, lock};

impl Session {
    pub fn know_channel_words(&self, words: HashMap<String, Vec<String>>) {
        let mut state = lock(&self.state);
        state.new_words = !words.is_empty();
        state.channel_words = words;
    }

    pub fn set_channel_words(&self, channel_id: String, words: &[String]) -> Vec<String> {
        let words = typed_words(&words.join(","));
        let mut state = lock(&self.state);
        if words.is_empty() {
            state.channel_words.remove(&channel_id);
        } else {
            state.channel_words.insert(channel_id, words.clone());
        }
        state.new_words = true;
        self.send(Command::ShowCache);
        words
    }
}

impl State {
    /// What to mark in `channel_id`: the user's own keywords and its words.
    pub fn keys_in(&self, channel_id: &str) -> Cow<'_, MentionKeys> {
        match self.channel_words.get(channel_id) {
            Some(words) => {
                let mut keys = self.keys.clone();
                keys.highlight.extend(words.iter().cloned());
                Cow::Owned(keys)
            }
            None => Cow::Borrowed(&self.keys),
        }
    }
}
