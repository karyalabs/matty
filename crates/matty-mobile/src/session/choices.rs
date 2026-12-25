//! What the user chose in Matty that Mattermost has no setting for: people
//! whose messages they hid, words they muted, mutes that end by themselves,
//! what they put aside or marked done, private notes and saved replies. The
//! desktop app keeps the same choices.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use matty_api::models::{Post, Preference};
use matty_sync::choices::{
    self, CHANNEL_LINKS, CHANNEL_NOTES, HIDDEN_CHANNELS, HIDDEN_PEOPLE, MENTION_DONE,
    MENTION_SNOOZE, MUTE_UNTIL, OWN_NAMES, PERSON_NOTES, SAVED_DONE, SAVED_DUE, SAVED_NOTES, TAGS,
    THREAD_PIN, THREAD_SNOOZE, holds_word,
};
use matty_sync::{Command, Request, replies};

use super::{Session, State, lock, text, with_session};
use crate::api::choices::{Aside, HideUntil, Noted, OwnLink, Reply};
use crate::api::rows::{ColorTag, Hidden, PersonRow};

/// The categories that hold one choice for each person, channel or message.
const KEPT: [&str; 15] = [
    HIDDEN_PEOPLE,
    MUTE_UNTIL,
    THREAD_SNOOZE,
    THREAD_PIN,
    MENTION_SNOOZE,
    MENTION_DONE,
    SAVED_DONE,
    PERSON_NOTES,
    CHANNEL_NOTES,
    SAVED_NOTES,
    OWN_NAMES,
    TAGS,
    HIDDEN_CHANNELS,
    SAVED_DUE,
    CHANNEL_LINKS,
];

type Kept = HashMap<&'static str, HashMap<String, String>>;

#[derive(Default)]
pub struct Choices {
    /// What is chosen in each category, by the id of what it is about.
    kept: Kept,
    words: Vec<String>,
    replies: Vec<replies::SavedReply>,
    /// Hidden messages the user looked at anyway.
    shown: HashSet<String>,
    /// The next moment that changes something, which a thread waits for.
    waits_for: Option<i64>,
}

impl Choices {
    /// Whether anything is chosen otherwise now.
    pub fn know(&mut self, preferences: &[Preference]) -> bool {
        let mut kept = Kept::new();
        for one in preferences.iter().filter(|one| !one.value.is_empty()) {
            if let Some(category) = KEPT.iter().find(|category| **category == one.category) {
                let choices = kept.entry(category).or_default();
                choices.insert(one.name.clone(), one.value.clone());
            }
        }
        let words = choices::muted_words(preferences);
        let replies = replies::from_preferences(preferences);
        let changed = kept != self.kept || words != self.words || replies != self.replies;
        (self.kept, self.words, self.replies) = (kept, words, replies);
        changed
    }

    fn get(&self, category: &str, id: &str) -> Option<&str> {
        self.kept.get(category)?.get(id).map(String::as_str)
    }

    fn is(&self, category: &str, id: &str) -> bool {
        self.get(category, id) == Some("true")
    }

    fn time(&self, category: &str, id: &str) -> Option<i64> {
        let at = self.get(category, id)?.parse().ok();
        at.filter(|at| *at > 0)
    }

    /// Why a message of someone else is hidden, if it is.
    pub fn hides(&self, post: &Post) -> Option<Hidden> {
        if self.shown.contains(&post.id) {
            None
        } else if self.is(HIDDEN_PEOPLE, &post.user_id) {
            Some(Hidden::Person)
        } else {
            holds_word(&post.message, &self.words).then_some(Hidden::Word)
        }
    }

    pub fn mute_end(&self, channel_id: &str) -> Option<i64> {
        self.time(MUTE_UNTIL, channel_id)
    }

    /// When a thread or a mention comes back, while it is still away.
    pub fn away_until(&self, what: Aside, id: &str) -> Option<i64> {
        let until = self.time(what.snoozes(), id);
        until.filter(|until| *until > now())
    }

    pub fn pinned_at(&self, root_id: &str) -> Option<i64> {
        self.time(THREAD_PIN, root_id)
    }

    pub fn mention_done(&self, post_id: &str) -> bool {
        self.is(MENTION_DONE, post_id)
    }

    pub fn saved_done(&self, post_id: &str) -> bool {
        self.is(SAVED_DONE, post_id)
    }

    pub fn own_name(&self, channel_id: &str) -> Option<&str> {
        self.get(OWN_NAMES, channel_id)
    }

    pub fn tag(&self, channel_id: &str) -> Option<ColorTag> {
        choices::ColorTag::from_name(self.get(TAGS, channel_id)?).map(color_tag)
    }

    pub fn hidden(&self, channel_id: &str) -> bool {
        self.get(HIDDEN_CHANNELS, channel_id).is_some()
    }

    /// Whether what a hidden channel waits for has not happened yet.
    pub fn away(&self, channel_id: &str, unread: bool, mentions: i32) -> bool {
        let until_new = self.get(HIDDEN_CHANNELS, channel_id) == Some(choices::HIDDEN_UNTIL_NEW);
        self.hidden(channel_id) && mentions == 0 && !(unread && until_new)
    }

    pub fn due(&self, post_id: &str) -> Option<String> {
        let day: jiff::civil::Date = self.get(SAVED_DUE, post_id)?.parse().ok()?;
        Some(day.to_string())
    }

    fn links(&self, channel_id: &str) -> Vec<(String, String)> {
        let links = self.get(CHANNEL_LINKS, channel_id);
        links.map(choices::parse_links).unwrap_or_default()
    }

    pub fn note(&self, on: Noted, id: &str) -> String {
        self.get(on.category(), id).unwrap_or_default().to_owned()
    }
}

impl Aside {
    const fn snoozes(self) -> &'static str {
        match self {
            Self::Thread => THREAD_SNOOZE,
            Self::Mention => MENTION_SNOOZE,
        }
    }
}

impl Noted {
    const fn category(self) -> &'static str {
        match self {
            Self::Person => PERSON_NOTES,
            Self::Channel => CHANNEL_NOTES,
            Self::Saved => SAVED_NOTES,
        }
    }
}

fn color_tag(tag: choices::ColorTag) -> ColorTag {
    ColorTag {
        name: tag.name().to_owned(),
        label: format!("{tag:?}"),
        color: tag.rgb(),
    }
}

/// The colors a channel can be marked with.
pub fn color_tags() -> Vec<ColorTag> {
    choices::ColorTag::ALL.into_iter().map(color_tag).collect()
}

fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

impl From<(String, String)> for OwnLink {
    fn from((name, url): (String, String)) -> Self {
        let address = choices::link_label(&url);
        Self {
            disguise: text::disguise(&name, &url),
            host: address
                .split(['/', '?', '#'])
                .next()
                .unwrap_or_default()
                .into(),
            name: if name.is_empty() {
                address.into()
            } else {
                name
            },
            url,
        }
    }
}

impl Session {
    /// Keeps a choice about `id`, or forgets it.
    fn choose(&self, category: &str, id: &str, value: Option<String>) {
        let preferences = |value| vec![choices::preference(category, id, value)];
        self.send(match value {
            Some(value) => Command::SetPreferences {
                preferences: preferences(value),
            },
            None => Command::DeletePreferences {
                preferences: preferences(String::new()),
            },
        });
    }

    fn mark(&self, category: &str, id: &str, on: bool) {
        self.choose(category, id, on.then(|| true.to_string()));
    }

    pub fn mute_channel(&self, channel_id: &str, mute: bool, until: Option<i64>) {
        lock(&self.state).mute(channel_id, mute, until);
    }

    pub fn hides_person(&self, user_id: &str) -> bool {
        lock(&self.state).choices.is(HIDDEN_PEOPLE, user_id)
    }

    pub fn hide_person(&self, user_id: &str, hide: bool) {
        self.mark(HIDDEN_PEOPLE, user_id, hide);
    }

    pub fn show_hidden(&self, post_id: String) {
        let mut state = lock(&self.state);
        state.choices.shown.insert(post_id);
        state.new_words = true;
        self.send(Command::ShowCache);
    }

    pub fn snooze(&self, what: Aside, id: &str, until: Option<i64>) {
        self.choose(what.snoozes(), id, until.map(|until| until.to_string()));
    }

    pub fn pin_thread(&self, root_id: &str, pin: bool) {
        self.choose(THREAD_PIN, root_id, pin.then(|| now().to_string()));
    }

    pub fn finish_mention(&self, post_id: &str, done: bool) {
        self.mark(MENTION_DONE, post_id, done);
    }

    pub fn finish_saved(&self, post_id: &str, done: bool) {
        self.mark(SAVED_DONE, post_id, done);
    }

    pub fn note(&self, on: Noted, id: &str) -> String {
        lock(&self.state).choices.note(on, id)
    }

    pub fn set_note(&self, on: Noted, id: &str, note: &str) {
        let note = choices::one_line(note);
        self.choose(on.category(), id, (!note.is_empty()).then_some(note));
    }

    pub fn name_channel(&self, channel_id: &str, name: &str) {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let name: String = name.chars().take(choices::OWN_NAME_MAX).collect();
        self.choose(OWN_NAMES, channel_id, (!name.is_empty()).then_some(name));
    }

    pub fn tag_channel(&self, channel_id: &str, tag: &str) {
        let tag = choices::ColorTag::from_name(tag);
        self.choose(TAGS, channel_id, tag.map(|tag| tag.name().to_owned()));
    }

    pub fn hide_channel(&self, channel_id: &str, until: Option<HideUntil>) {
        let until = until.map(|until| match until {
            HideUntil::Mention => choices::HIDDEN.to_owned(),
            HideUntil::News => choices::HIDDEN_UNTIL_NEW.to_owned(),
        });
        self.choose(HIDDEN_CHANNELS, channel_id, until);
    }

    pub fn channel_links(&self, channel_id: &str) -> Vec<OwnLink> {
        let links = lock(&self.state).choices.links(channel_id);
        links.into_iter().map(OwnLink::from).collect()
    }

    /// The web links in a message that its channel does not have yet, named as
    /// the desktop app does: by the page's title or the text in the message.
    pub fn new_links_in(&self, post_id: &str) -> Vec<OwnLink> {
        let state = lock(&self.state);
        let Some(post) = state.shown_post(post_id) else {
            return Vec::new();
        };
        let kept = state.choices.links(&post.channel_id);
        let mut links: Vec<(String, String)> = Vec::new();
        for (url, label) in matty_markdown::link_labels(&matty_markdown::parse(&post.message)) {
            let known = kept.iter().chain(&links).any(|(_, known)| *known == url);
            if known || !(url.starts_with("https://") || url.starts_with("http://")) {
                continue;
            }
            let page = post.metadata.embeds.iter().find(|embed| embed.url == url);
            let title = page.and_then(|page| Some(page.opengraph()?.title));
            let name = [title.unwrap_or_default(), label]
                .into_iter()
                .find(|name| !name.trim().is_empty() && *name != url);
            links.push((name.unwrap_or_default(), url));
        }
        links.into_iter().map(OwnLink::from).collect()
    }

    pub fn keep_link(&self, channel_id: &str, name: &str, url: &str) {
        let mut links = lock(&self.state).choices.links(channel_id);
        let name = match name.trim() {
            "" => choices::link_label(url),
            name => name,
        };
        choices::add_link(&mut links, name, url);
        self.keep_links(channel_id, &links);
    }

    pub fn keep_link_of(&self, post_id: &str, link: &OwnLink) {
        let post = lock(&self.state).shown_post(post_id).cloned();
        if let Some(post) = post {
            self.keep_link(&post.channel_id, &link.name, &link.url);
        }
    }

    pub fn forget_link(&self, channel_id: &str, url: &str) {
        let mut links = lock(&self.state).choices.links(channel_id);
        links.retain(|(_, kept)| kept != url);
        self.keep_links(channel_id, &links);
    }

    pub fn keep_links(&self, channel_id: &str, links: &[(String, String)]) {
        let value = choices::links_value(links);
        self.choose(
            CHANNEL_LINKS,
            channel_id,
            (!value.is_empty()).then_some(value),
        );
    }

    pub fn set_due(&self, post_id: &str, day: &str) {
        let day: Option<jiff::civil::Date> = day.parse().ok();
        self.choose(SAVED_DUE, post_id, day.map(|day| day.to_string()));
    }

    pub fn muted_words(&self) -> Vec<String> {
        lock(&self.state).choices.words.clone()
    }

    /// Mutes one more word or phrase. Says why when it cannot.
    pub fn mute_word(&self, word: &str) -> Option<String> {
        let mut words = self.muted_words();
        for word in choices::parse_words(word) {
            if !words.contains(&word) {
                words.push(word);
            }
        }
        self.keep_words(&words)
    }

    pub fn unmute_word(&self, word: &str) {
        let mut words = self.muted_words();
        words.retain(|kept| kept != word);
        self.keep_words(&words);
    }

    fn keep_words(&self, words: &[String]) -> Option<String> {
        let kept = choices::words_preference(words);
        if kept.value.chars().count() > choices::WORDS_MAX {
            return Some("That is too many muted words to keep. Remove some first.".to_owned());
        }
        self.choose(
            &kept.category,
            &kept.name,
            (!words.is_empty()).then_some(kept.value),
        );
        None
    }

    /// The people whose messages are hidden, of those the phone knows.
    pub fn hidden_people(&self) -> Vec<PersonRow> {
        let hidden = |state: &State| -> Vec<String> {
            let people = state.choices.kept.get(HIDDEN_PEOPLE).into_iter().flatten();
            let people = people.filter(|(_, value)| *value == "true");
            people.map(|(id, _)| id.clone()).collect()
        };
        let ids = hidden(&lock(&self.state));
        let mut people = self.people(&ids);
        people.sort_by_key(|person| person.name.to_lowercase());
        people
    }

    /// The saved replies, filled in for where they would go.
    pub fn replies(&self, channel_id: &str, root_id: &str, date: &str) -> Vec<Reply> {
        let state = lock(&self.state);
        let (channel, person) = state.place(channel_id, root_id);
        let kept = state.choices.replies.iter();
        kept.map(|reply| Reply {
            slot: reply.slot,
            name: reply.name.clone().unwrap_or_default(),
            title: replies::title(reply.name.as_deref(), &reply.text),
            text: reply.text.clone(),
            filled: replies::fill(&reply.text, &channel, person.as_deref(), date),
        })
        .collect()
    }

    pub fn save_reply(&self, slot: Option<i64>, name: &str, text: &str) -> Option<String> {
        let text = text.trim();
        let value = replies::encode(name, text);
        if value.chars().count() > replies::MAX_CHARS {
            return Some(format!("Use at most {} characters.", replies::MAX_CHARS));
        }
        let slot = {
            let kept = &lock(&self.state).choices.replies;
            let mut others = kept.iter().filter(|reply| Some(reply.slot) != slot);
            if others.any(|reply| reply.text.trim() == text) {
                return Some("You already have a reply with this text.".to_owned());
            }
            slot.unwrap_or_else(|| replies::new_slot(kept.iter().map(|reply| reply.slot), now()))
        };
        self.choose(replies::CATEGORY, &slot.to_string(), Some(value));
        None
    }

    pub fn delete_reply(&self, slot: i64) {
        self.choose(replies::CATEGORY, &slot.to_string(), None);
    }
}

impl State {
    /// The name of a channel, and of whom a message there is for: the other
    /// person in a direct message, or who started the thread.
    fn place(&self, channel_id: &str, root_id: &str) -> (String, Option<String>) {
        let channel = self.channel(channel_id);
        let name = channel.map_or_else(String::new, |channel| channel.display_name.clone());
        let person = if root_id.is_empty() {
            let other = channel.and_then(|channel| channel.dm_user_id.as_deref());
            other
                .and_then(|id| self.users.get(id))
                .map(|user| self.names.of(user))
        } else {
            let root = self.shown_post(root_id);
            root.filter(|root| !self.wrote(root))
                .map(|root| self.author(root))
        };
        (name, person)
    }

    /// Mutes a channel, until a moment or until the user ends it, or ends that.
    fn mute(&mut self, channel_id: &str, mute: bool, until: Option<i64>) {
        // One by hand takes the place of one that ends by itself.
        let ends = self.choices.kept.get_mut(MUTE_UNTIL);
        let ended = ends.and_then(|ends| ends.remove(channel_id));
        if until.is_some() || ended.is_some() {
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

    /// Ends the mutes whose time has come, and waits for the next moment that
    /// changes something. Whichever Matty runs then does it: the server does
    /// not know. Whether something that was put aside may be back.
    pub fn keep_time(&mut self) -> bool {
        let now = now();
        // The server would not hear of it otherwise.
        if self.online && self.loaded {
            let ends = self.choices.kept.get(MUTE_UNTIL).into_iter().flatten();
            let over: Vec<String> = ends
                .filter(|(_, until)| (1..=now).contains(&until.parse().unwrap_or(0)))
                .map(|(channel_id, _)| channel_id.clone())
                .collect();
            for channel_id in over {
                self.mute(&channel_id, false, None);
            }
        }
        let times = [MUTE_UNTIL, THREAD_SNOOZE, MENTION_SNOOZE]
            .into_iter()
            .filter_map(|category| self.choices.kept.get(category))
            .flat_map(HashMap::values)
            .filter_map(|until| until.parse::<i64>().ok());
        let next = times.filter(|until| *until > now).min();
        let before = std::mem::replace(&mut self.choices.waits_for, next);
        if let Some(next) = next.filter(|_| next != before) {
            let wait = Duration::from_millis((next - now) as u64);
            // The phone can stop this for a while. The first news after that
            // does the same.
            std::thread::spawn(move || {
                std::thread::sleep(wait);
                with_session(|session| session.send(Command::ShowCache));
            });
        }
        before.is_some_and(|before| before <= now)
    }
}
