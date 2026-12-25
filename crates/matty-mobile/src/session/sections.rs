//! The sections of Home, which the server keeps for all of the user's devices.

use std::collections::HashSet;

use matty_store::sidebar::{SidebarChannel, SidebarSection};
use matty_sync::Command;
use matty_sync::sections::{CategoryKind, MAX_NAME, Sorting};

use super::{Session, State, lock};
use crate::api::rows::ChannelSection;
use crate::api::sections::{ChannelPlace, SectionName, SectionSort};

impl Session {
    pub fn create_section(&self, name: &str, channel_id: Option<String>) {
        let team_id = lock(&self.state).team.clone();
        self.send(Command::CreateCategory {
            team_id,
            name: name.trim().to_owned(),
            channel_id,
        });
    }

    /// Moves a section past the one drawn before or after it. Those that Home
    /// does not draw, such as Direct Messages, do not count.
    pub fn move_section(&self, section_id: String, up: bool) {
        let index = lock(&self.state).place_beside(&section_id, up);
        if let Some(index) = index {
            self.send(Command::PlaceCategory {
                category_id: section_id,
                index,
            });
        }
    }

    pub fn channel_place(&self, channel_id: &str) -> ChannelPlace {
        lock(&self.state).channel_place(channel_id)
    }

    /// Marks those of `channel_ids` read that are not.
    pub fn mark_read(&self, channel_ids: &[String]) {
        let unread: Vec<String> = lock(&self.state)
            .channels()
            .filter(|channel| channel_ids.contains(&channel.id) && is_unread(channel))
            .map(|channel| channel.id.clone())
            .collect();
        for channel_id in unread {
            self.send(Command::ViewChannel {
                channel_id,
                prev_channel_id: String::new(),
            });
        }
    }
}

/// Muted channels are read too: their messages count once they are not muted.
pub(super) fn is_unread(channel: &SidebarChannel) -> bool {
    channel.unreads.messages > 0 || channel.unreads.mentions > 0
}

/// Whether Home draws a section. One the user just made is empty, and has to
/// be there to be filled.
fn is_drawn(section: &SidebarSection) -> bool {
    section.kind != "direct_messages" && (section.kind == "custom" || !section.channels.is_empty())
}

/// Whether a channel is in the section of unread ones at the top, when the
/// user has that.
fn is_gathered(channel: &SidebarChannel, gathers: bool) -> bool {
    let unread = channel.unreads.messages > 0 && !channel.muted;
    gathers && (unread || channel.unreads.mentions > 0)
}

/// Where a section goes to be past the one Home shows before or after it. One
/// whose channels are all in the section of unread ones does not show.
fn place_beside(
    sections: &[SidebarSection],
    section_id: &str,
    up: bool,
    gathers: bool,
) -> Option<usize> {
    let shows = |section: &SidebarSection| {
        let mut channels = section.channels.iter();
        is_drawn(section)
            && (section.kind == "custom" || channels.any(|one| !is_gathered(one, gathers)))
    };
    let at = sections.iter().position(|s| s.id == section_id)?;
    if up {
        sections[..at].iter().rposition(shows)
    } else {
        Some(at + 1 + sections[at + 1..].iter().position(shows)?)
    }
}

impl State {
    /// The open team's sections, those with direct messages too, which can be
    /// listed under the team or under none.
    pub(super) fn listed_sections(&self) -> Vec<SidebarSection> {
        let mut seen = HashSet::new();
        [self.team.as_str(), ""]
            .iter()
            .filter_map(|team| self.sidebars.get(*team))
            .flat_map(|sections| sections.iter())
            .filter(|section| seen.insert(section.id.clone()))
            .cloned()
            .collect()
    }

    /// The sections Home draws, each in its own order.
    pub(super) fn drawn_sections(&mut self, listed: &[SidebarSection]) -> Vec<ChannelSection> {
        let mut drawn = Vec::new();
        for section in listed.iter().filter(|section| is_drawn(section)) {
            let sorting = Sorting::of(section);
            let mut channels: Vec<_> = section
                .channels
                .iter()
                .map(|channel| (channel.active_at, self.channel_row(channel)))
                .collect();
            match sorting {
                Sorting::Recent => channels.sort_by_key(|(at, _)| std::cmp::Reverse(*at)),
                Sorting::Alphabetical => {
                    channels.sort_by_cached_key(|(_, row)| row.name.to_lowercase());
                }
                Sorting::Manual => {}
            }
            drawn.push(ChannelSection {
                id: section.id.clone(),
                title: section.display_name.clone(),
                channels: channels.into_iter().map(|(_, row)| row).collect(),
                custom: section.kind == "custom",
                sort: match sorting {
                    Sorting::Alphabetical => SectionSort::Alphabetical,
                    Sorting::Recent => SectionSort::Recent,
                    Sorting::Manual => SectionSort::ByHand,
                },
                muted: section.muted,
                collapsed: section.collapsed,
                kept: true,
            });
        }
        drawn
    }

    fn place_beside(&self, section_id: &str, up: bool) -> Option<usize> {
        let sections = self.sidebars.get(&self.team)?;
        place_beside(sections, section_id, up, self.me.display.group_unreads)
    }

    fn channel_place(&self, channel_id: &str) -> ChannelPlace {
        let listed = self.listed_sections();
        let holds = |section: &&SidebarSection| section.channels.iter().any(|c| c.id == channel_id);
        let section = listed.iter().find(holds);
        let direct = self
            .channel(channel_id)
            .is_some_and(|channel| matches!(channel.kind.as_str(), "D" | "G"));
        let gathered = self
            .channel(channel_id)
            .is_some_and(|channel| is_gathered(channel, self.me.display.group_unreads));
        // Only a section in the user's own order has a next and a last place,
        // and the one of unread channels has its own order.
        let by_hand = section
            .filter(|section| Sorting::of(section) == Sorting::Manual && !gathered)
            .map(|section| &section.channels);
        ChannelPlace {
            section_id: section.map(|s| s.id.clone()).unwrap_or_default(),
            can_move_up: by_hand
                .and_then(|channels| channels.first())
                .is_some_and(|first| first.id != channel_id),
            can_move_down: by_hand
                .and_then(|channels| channels.last())
                .is_some_and(|last| last.id != channel_id),
            others: listed
                .iter()
                .filter(|section| {
                    CategoryKind::from_server(&section.kind).takes(direct) && !holds(section)
                })
                .map(|section| SectionName {
                    id: section.id.clone(),
                    title: section.display_name.clone(),
                })
                .collect(),
        }
    }
}

/// The most characters in a section's name.
pub fn longest_name() -> u32 {
    MAX_NAME as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use matty_store::sidebar::Unreads;

    fn channel(messages: i64, mentions: i64, muted: bool) -> SidebarChannel {
        SidebarChannel {
            id: String::new(),
            kind: "O".into(),
            name: String::new(),
            display_name: String::new(),
            dm_user_id: None,
            dm_user: None,
            unreads: Unreads {
                messages,
                mentions,
                ..Unreads::default()
            },
            muted,
            last_post_at: 0,
            active_at: 0,
            last_viewed_at: 0,
            shared: false,
            purpose: String::new(),
        }
    }

    fn section(id: &str, kind: &str, channels: Vec<SidebarChannel>) -> SidebarSection {
        SidebarSection {
            id: id.into(),
            kind: kind.into(),
            display_name: String::new(),
            sorting: String::new(),
            collapsed: false,
            muted: false,
            channels,
        }
    }

    #[test]
    fn a_section_moves_past_those_that_do_not_show() {
        let sections = [
            section("work", "custom", Vec::new()),
            section("favorites", "favorites", vec![channel(2, 0, false)]),
            section("channels", "channels", vec![channel(0, 0, false)]),
            section("direct", "direct_messages", vec![channel(0, 0, false)]),
        ];
        let past = |id, up, gathers| place_beside(&sections, id, up, gathers);
        assert_eq!(past("channels", true, false), Some(1));
        // Its only channel is with the unread ones, so nothing would move.
        assert_eq!(past("channels", true, true), Some(0));
        assert_eq!(past("work", false, true), Some(2));
        assert_eq!(past("channels", false, true), None);
    }

    #[test]
    fn unread_channels_are_gathered_as_home_shows_them() {
        assert!(is_gathered(&channel(1, 0, false), true));
        assert!(!is_gathered(&channel(1, 0, false), false));
        assert!(!is_gathered(&channel(1, 0, true), true));
        assert!(is_gathered(&channel(1, 1, true), true));
    }
}
