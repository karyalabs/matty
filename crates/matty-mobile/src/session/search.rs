//! What a search can be finished with, and how one in a channel begins.

use std::collections::HashSet;
use std::sync::Arc;

use jiff::{Span, civil::Date};
use matty_api::models::{FileInfo, Post, User};
use matty_model::search_terms::{Naming, Typed, typed};
use matty_sync::{Answered, Command};

use super::{Session, State, lock};
use crate::api::rows::SearchReach;
use crate::api::suggestions::{Suggestion, SuggestionMark};

/// What the user searches for and what came of it.
#[derive(Default)]
pub struct Found {
    pub terms: String,
    all_teams: bool,
    time_zone_offset: i32,
    /// The newest request, and the page it asked for while that is on its way.
    /// An answer to anything else is left alone.
    id: u64,
    asked: Option<u32>,
    pub posts: Vec<Post>,
    pub files: Arc<[FileInfo]>,
    /// How many pages came, and whether the next one exists or failed.
    pub pages: u32,
    pub more: bool,
    pub more_failed: bool,
    pub problem: Option<String>,
    pub reach: SearchReach,
}

impl Found {
    /// Whether an answer is to the page on its way.
    pub fn awaits(&self, id: u64) -> bool {
        self.asked.is_some() && self.id == id
    }

    /// Takes in the page on its way, or what the phone has of the first one
    /// while the server looks for it.
    pub fn take(&mut self, by: Answered, posts: &[Post], files: Arc<[FileInfo]>, more: bool) {
        if by == Answered::CacheFirst {
            self.posts = posts.to_vec();
            self.reach = SearchReach::PhoneFirst;
            return;
        }
        if self.reach == SearchReach::PhoneFirst {
            self.posts.clear();
        }
        self.reach = match by {
            Answered::Cache => SearchReach::Phone,
            _ => SearchReach::Server,
        };
        // Only the first page has them.
        if self.asked.take() == Some(0) {
            self.files = files;
        }
        // New messages move others to later pages, so some can come twice.
        let known: HashSet<&str> = self.posts.iter().map(|post| post.id.as_str()).collect();
        let new: Vec<Post> = (posts.iter())
            .filter(|post| !known.contains(post.id.as_str()))
            .cloned()
            .collect();
        self.posts.extend(new);
        self.pages += 1;
        self.more = more;
        self.more_failed = false;
        self.problem = None;
    }

    /// Whether what failed was the page on its way. What came before stays.
    pub fn fail(&mut self, id: u64, why: String) -> bool {
        let awaited = self.awaits(id);
        if awaited {
            let first = self.asked.take() == Some(0);
            if self.reach == SearchReach::PhoneFirst {
                // What the phone has is all there is.
                self.reach = SearchReach::Phone;
            } else if first {
                self.problem = Some(why);
            } else {
                self.more_failed = true;
            }
        }
        awaited
    }
}

/// At most this many show at once, as on the desktop.
const SUGGESTIONS: usize = 6;

impl Session {
    pub fn search(&self, terms: String, time_zone_offset: i32, all_teams: bool) {
        let mut state = lock(&self.state);
        state.found = Found {
            terms,
            time_zone_offset,
            all_teams,
            id: state.found.id,
            ..Found::default()
        };
        self.ask_page(&mut state);
    }

    pub fn search_more(&self) {
        let mut state = lock(&self.state);
        if state.found.more && state.found.asked.is_none() {
            self.ask_page(&mut state);
        }
    }

    fn ask_page(&self, state: &mut State) {
        let team_id = state.team.clone();
        let found = &mut state.found;
        found.asked = Some(found.pages);
        found.id += 1;
        self.send(Command::Search {
            id: found.id,
            team_id,
            terms: found.terms.clone(),
            time_zone_offset: found.time_zone_offset,
            page: found.pages,
            all_teams: found.all_teams,
            cached_first: true,
        });
    }

    pub fn search_suggestions(&self, terms: &str, today: Option<Date>) -> Vec<Suggestion> {
        let Some(typed) = typed(terms) else {
            return Vec::new();
        };
        let before = &terms[..typed.start];
        let whole = |name: &str| format!("{before}{}{name} ", typed.term);
        let mut state = lock(&self.state);
        match typed.naming {
            Naming::Person => {
                let rows = state.people_called(&typed, whole);
                state.ask_pictures(&rows);
                rows
            }
            Naming::Channel => {
                let rows = state.channels_called(&typed, whole);
                state.ask_pictures(&rows);
                rows
            }
            Naming::Day => today.map_or_else(Vec::new, |today| days_called(&typed, today, whole)),
        }
    }

    pub fn search_in(&self, channel_id: &str) -> String {
        let state = lock(&self.state);
        if let Some(archived) = state.archived.get(channel_id) {
            return format!("in:{} ", archived.name);
        }
        (state.channel(channel_id))
            .and_then(|channel| channel.in_search(&state.me.username))
            .map_or_else(String::new, |name| format!("in:{name} "))
    }
}

impl State {
    /// The best matches first, each part by name.
    fn people_called(&self, typed: &Typed<'_>, whole: impl Fn(&str) -> String) -> Vec<Suggestion> {
        let mut people: Vec<(u8, String, &User)> = (self.users.values())
            .filter(|user| user.delete_at == 0)
            .filter_map(|user| {
                let name = self.names.of(user);
                Some((typed.suggests(&user.username, &name)?, name, user))
            })
            .collect();
        people.sort_by(|a, b| (a.0, &a.1, &a.2.username).cmp(&(b.0, &b.1, &b.2.username)));
        people
            .into_iter()
            .take(SUGGESTIONS)
            .map(|(_, _, user)| self.person_suggestion(user, whole(&user.username), ""))
            .collect()
    }

    fn channels_called(
        &self,
        typed: &Typed<'_>,
        whole: impl Fn(&str) -> String,
    ) -> Vec<Suggestion> {
        let mut channels: Vec<_> = (self.sidebars.get(&self.team).into_iter())
            .flat_map(|sections| sections.iter())
            .flat_map(|section| &section.channels)
            .filter_map(|channel| {
                let name = self.title(channel);
                let handle = channel.in_search(&self.me.username)?;
                Some((typed.suggests(&handle, &name)?, handle, name, channel))
            })
            .collect();
        // The sidebar's order, channels before conversations.
        channels.sort_by_key(|(fits, ..)| *fits);
        channels
            .into_iter()
            .take(SUGGESTIONS)
            .map(|(_, handle, label, channel)| Suggestion {
                value: whole(&handle),
                label,
                detail: match channel.kind.as_str() {
                    // A group's name already lists its people.
                    "G" => String::new(),
                    "D" => handle,
                    _ => format!("~{handle}"),
                },
                mark: match &channel.dm_user_id {
                    Some(user_id) => SuggestionMark::Person {
                        user_id: user_id.clone(),
                        presence: self.presence(user_id),
                    },
                    None if channel.kind == "G" => SuggestionMark::Group,
                    None => SuggestionMark::Channel {
                        private: channel.kind == "P",
                    },
                },
            })
            .collect()
    }
}

/// Today and the days before it, by name or by date.
fn days_called(typed: &Typed<'_>, today: Date, whole: impl Fn(&str) -> String) -> Vec<Suggestion> {
    let name = typed.name.to_lowercase();
    (0..7)
        .filter_map(|back| {
            let day = today.checked_sub(Span::new().days(back)).ok()?;
            let label = match back {
                0 => "Today".to_owned(),
                1 => "Yesterday".to_owned(),
                _ => day.strftime("%A").to_string(),
            };
            let date = day.to_string();
            let offered = date != name
                && (date.starts_with(&name) || label.to_lowercase().starts_with(&name));
            offered.then(|| Suggestion {
                value: whole(&date),
                label,
                detail: date,
                mark: SuggestionMark::Day,
            })
        })
        .take(SUGGESTIONS)
        .collect()
}
