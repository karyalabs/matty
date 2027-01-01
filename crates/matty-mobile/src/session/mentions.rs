//! The messages that mention the user, in every team, page by page.

use std::collections::HashSet;

use matty_api::models::Post;
use matty_sync::{Command, LISTING_PAGE, Listing};

use super::State;

const PAGE: usize = LISTING_PAGE as usize;

/// The messages that mention the user, newest first.
#[derive(Default)]
pub struct Mentioned {
    /// The server has said once which there are, even if none.
    pub known: bool,
    pub posts: Vec<Post>,
    /// There are older ones.
    pub more: bool,
    /// Older ones were asked for, or could not be loaded.
    pub asked: bool,
    pub failed: bool,
}

impl Mentioned {
    /// Takes in the newest page. Older ones that were loaded stay.
    pub fn refresh(&mut self, newest: &[Post]) {
        self.known = true;
        let full = newest.len() >= PAGE;
        let mut before = Vec::new();
        if full && self.posts.len() > PAGE {
            before = self.after(newest);
        }
        if before.is_empty() {
            self.more = full;
        }
        self.posts = newest.iter().cloned().chain(before).collect();
    }

    /// Takes in the page asked for. New mentions since then move messages to
    /// later pages, so it can have some that are there already.
    pub fn extend(&mut self, page: &[Post]) {
        let known: HashSet<&str> = self.posts.iter().map(|post| post.id.as_str()).collect();
        let older: Vec<Post> = page
            .iter()
            .filter(|post| !known.contains(post.id.as_str()))
            .cloned()
            .collect();
        self.more = page.len() >= PAGE && !older.is_empty();
        self.posts.extend(older);
        self.asked = false;
    }

    /// Those of `posts` that come after the end of `newest`.
    fn after(&self, newest: &[Post]) -> Vec<Post> {
        let last = newest.last().map_or(0, |post| post.create_at);
        let listed: HashSet<&str> = newest.iter().map(|post| post.id.as_str()).collect();
        self.posts
            .iter()
            .filter(|post| post.create_at <= last && !listed.contains(post.id.as_str()))
            .cloned()
            .collect()
    }

    /// Before this moment some are missing.
    pub fn from(&self) -> Option<i64> {
        self.posts.last().filter(|_| self.more).map(|p| p.create_at)
    }
}

impl State {
    /// Looks for the user's newest mentions, once it is known what those are:
    /// a search for less would show too few first.
    pub fn ask_mentions(&mut self) {
        if !self.mentions.known {
            self.mentions.failed = false;
        }
        if self.keys_known && !self.team.is_empty() {
            self.ask_mentions_page(0);
        }
    }

    pub fn ask_older_mentions(&mut self) {
        if self.mentions.more && !self.mentions.asked {
            self.mentions.asked = true;
            self.mentions.failed = false;
            self.ask_mentions_page((self.mentions.posts.len() / PAGE) as u32);
        }
    }

    fn ask_mentions_page(&self, page: u32) {
        self.sync.send(Command::LoadListing(Listing::Mentions {
            // Every team.
            team_id: String::new(),
            terms: self.keys.search_terms(),
            page,
        }));
    }
}
