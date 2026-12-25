//! What the user chose in Matty that Mattermost has no setting for: people
//! whose messages they hid, words they muted, and mutes that end by
//! themselves. The desktop app keeps the same choices.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use matty_api::models::{Post, Preference};
use matty_sync::choices::{self, HIDDEN_PEOPLE, holds_word, mute_ends, muted_words, names_in};
use matty_sync::{Command, Request};

use super::{Session, State, lock, with_session};
use crate::api::rows::Hidden;

#[derive(Default)]
pub struct Choices {
    people: HashSet<String>,
    words: Vec<String>,
    /// Hidden messages the user looked at anyway.
    shown: HashSet<String>,
    mute_ends: HashMap<String, i64>,
    /// The end that a thread waits for.
    waits_for: Option<i64>,
}

impl Choices {
    /// Whether other messages are hidden now, and whether mutes end at other
    /// times.
    pub fn know(&mut self, preferences: &[Preference]) -> (bool, bool) {
        let (people, words) = (
            names_in(preferences, HIDDEN_PEOPLE),
            muted_words(preferences),
        );
        let hidden = people != self.people || words != self.words;
        (self.people, self.words) = (people, words);
        let ends = mute_ends(preferences);
        let moved = ends != self.mute_ends;
        self.mute_ends = ends;
        (hidden, moved)
    }

    /// Why a message of someone else is hidden, if it is.
    pub fn hides(&self, post: &Post) -> Option<Hidden> {
        if self.shown.contains(&post.id) {
            None
        } else if self.people.contains(&post.user_id) {
            Some(Hidden::Person)
        } else {
            holds_word(&post.message, &self.words).then_some(Hidden::Word)
        }
    }

    pub fn mute_end(&self, channel_id: &str) -> Option<i64> {
        self.mute_ends.get(channel_id).copied()
    }
}

impl Session {
    pub fn mute_channel(&self, channel_id: &str, mute: bool, until: Option<i64>) {
        lock(&self.state).mute(channel_id, mute, until);
    }

    pub fn hides_person(&self, user_id: &str) -> bool {
        lock(&self.state).choices.people.contains(user_id)
    }

    pub fn hide_person(&self, user_id: &str, hide: bool) {
        let preferences = vec![choices::preference(HIDDEN_PEOPLE, user_id, true)];
        self.send(if hide {
            Command::SetPreferences { preferences }
        } else {
            Command::DeletePreferences { preferences }
        });
    }

    pub fn show_hidden(&self, post_id: String) {
        let mut state = lock(&self.state);
        state.choices.shown.insert(post_id);
        state.new_words = true;
        self.send(Command::ShowCache);
    }
}

impl State {
    /// Mutes a channel, until a moment or until the user ends it, or ends that.
    fn mute(&mut self, channel_id: &str, mute: bool, until: Option<i64>) {
        // One by hand takes the place of one that ends by itself.
        if until.is_some() || self.choices.mute_ends.remove(channel_id).is_some() {
            self.sync.send(Command::SetPreferences {
                preferences: vec![choices::mute_until(channel_id, until)],
            });
        }
        let marks = if mute { "mention" } else { "all" };
        self.sync.send(Request::SetChannelNotifications {
            channel_id: channel_id.to_owned(),
            props: HashMap::from([("mark_unread".to_owned(), marks.to_owned())]),
        });
    }

    /// Ends the mutes whose time has come, and waits for the next one. Whichever
    /// Matty runs then does it: the server does not know when they end.
    pub fn end_mutes(&mut self) {
        // The server would not hear of it.
        if !self.online || !self.loaded {
            return;
        }
        let now = jiff::Timestamp::now().as_millisecond();
        let ends = &self.choices.mute_ends;
        let over: Vec<String> = ends
            .iter()
            .filter(|(_, until)| **until <= now)
            .map(|(channel_id, _)| channel_id.clone())
            .collect();
        for channel_id in over {
            self.mute(&channel_id, false, None);
        }
        let next = self.choices.mute_ends.values().min().copied();
        if next != self.choices.waits_for {
            self.choices.waits_for = next;
            if let Some(next) = next {
                let wait = Duration::from_millis((next - now).max(0) as u64);
                // The phone can stop this for a while. The first news after
                // that ends the mute too.
                std::thread::spawn(move || {
                    std::thread::sleep(wait);
                    with_session(|session| lock(&session.state).end_mutes());
                });
            }
        }
    }
}
