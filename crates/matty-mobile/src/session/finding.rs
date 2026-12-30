//! Which people and channels go with what someone typed. How a name is found
//! is the desktop's rule (`matty_model::finding`).

use matty_api::models::User;
use matty_model::finding::fit;

use super::{Session, State, lock, suggest};
use crate::api::finding::{ChannelNames, FoundChannel, FoundPerson};

/// Below any name: only its purpose finds a channel.
const BY_PURPOSE: i32 = 100;

/// Someone's names, in lowercase.
#[derive(Default)]
pub(super) struct Names {
    /// Those their row shows.
    shown: [String; 2],
    others: [String; 2],
}

impl Names {
    /// How well `typed` finds them, better by a name that shows.
    fn rank(&self, typed: &str) -> Option<i32> {
        let shown = rank(typed, &self.shown);
        shown
            .into_iter()
            .chain(rank(typed, &self.others).map(|rank| rank + 1))
            .min()
    }
}

/// How well `typed` finds the best of `names`: every other number, for what is
/// found a little less well.
fn rank(typed: &str, names: &[String]) -> Option<i32> {
    let fits = names.iter().filter_map(|name| fit(typed, name));
    fits.min().map(|fit| fit as i32 * 2)
}

fn lowercase(typed: &str) -> String {
    typed.trim().to_lowercase()
}

impl State {
    pub(super) fn know_names(&mut self, user: &User) {
        let names = Names {
            shown: [&self.names.of(user), &user.username].map(|name| name.to_lowercase()),
            others: [&suggest::full_name(user), &user.nickname].map(|name| name.to_lowercase()),
        };
        self.found_by.insert(user.id.clone(), names);
    }
}

impl Session {
    pub fn people_named(&self, typed: &str) -> Vec<FoundPerson> {
        let typed = lowercase(typed);
        let typed = typed.trim_start_matches('@');
        let state = lock(&self.state);
        let found = state.found_by.iter().filter_map(|(id, names)| {
            Some(FoundPerson {
                rank: names.rank(typed)?,
                id: id.clone(),
            })
        });
        found.collect()
    }

    pub fn channels_named(&self, typed: &str, channels: &[ChannelNames]) -> Vec<FoundChannel> {
        let typed = lowercase(typed);
        let state = lock(&self.state);
        let find = |channel: &ChannelNames| {
            let names = [&channel.name, &channel.real_name].map(|name| name.to_lowercase());
            let Some(user_id) = &channel.user_id else {
                let by_purpose = || {
                    let purpose = channel.purpose.to_lowercase();
                    purpose.contains(&typed).then_some(BY_PURPOSE)
                };
                return match rank(&typed, &names) {
                    // The person alone comes before the groups they are in.
                    Some(rank) if rank > 0 && channel.group => Some(rank + 2),
                    found => found.or_else(by_purpose),
                };
            };
            let typed = typed.trim_start_matches('@');
            let person = state.found_by.get(user_id);
            rank(typed, &names)
                .into_iter()
                .chain(person.and_then(|names| names.rank(typed)))
                .min()
        };
        let mut found: Vec<FoundChannel> = channels
            .iter()
            .zip(0..)
            .filter_map(|(channel, at)| {
                Some(FoundChannel {
                    at,
                    rank: find(channel)?,
                })
            })
            .collect();
        found.sort_by_key(|found| found.rank);
        found
    }
}
