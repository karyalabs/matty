//! How the user wants names, times, messages and channels shown. Mattermost
//! keeps it with the account, so its other apps and the desktop app follow.

use std::path::PathBuf;
use std::sync::Arc;

use matty_api::ServerCapabilities;
use matty_api::capabilities::CollapsedThreads;
use matty_api::models::{NameFormat, Preference};
use matty_model::sections::UNREADS_ID;
use matty_sync::Command;

use crate::api::rows::{ChannelRow, ChannelSection, Clock, Display, DisplayChange, NameStyle};

const DISPLAY: &str = "display_settings";
const ADVANCED: &str = "advanced_settings";
const SIDEBAR: &str = "sidebar_settings";

/// What the settings come from.
#[derive(Default)]
pub struct Settings {
    pub account: Option<Arc<[Preference]>>,
    pub server: Option<Arc<ServerCapabilities>>,
    /// Replies stay in their threads, as the engine worked out.
    pub threads: Option<bool>,
    /// Where the phone keeps the last ones, so that nothing changes a moment
    /// after the app opens.
    pub kept: Option<PathBuf>,
}

impl Settings {
    /// Those the phone kept, or Mattermost's own.
    pub fn last(&self) -> Display {
        let kept = self.kept.as_ref().and_then(|path| std::fs::read(path).ok());
        kept.and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default()
    }

    pub fn keep(&self, display: &Display) {
        if let Some(path) = &self.kept
            && let Ok(text) = serde_json::to_vec(display)
        {
            let _ = path.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(path, text);
        }
    }

    /// The settings, once the account's and the server's are both known.
    pub fn now(&self, names: NameFormat) -> Option<Display> {
        let (account, server) = (self.account.as_ref()?, self.server.as_ref()?);
        let chosen = |category: &str, name: &str| {
            account
                .iter()
                .find(|p| p.category == category && p.name == name)
                .map(|p| p.value.as_str())
        };
        let on = |category: &str, name: &str| chosen(category, name) != Some("false");
        Some(Display {
            names: (!server.teammate_name_display_locked).then_some(match names {
                NameFormat::NicknameFullName => NameStyle::Nickname,
                NameFormat::FullName => NameStyle::FullName,
                NameFormat::Username => NameStyle::Username,
            }),
            clock: match chosen(DISPLAY, "use_military_time") {
                None => Clock::Phone,
                Some("true") => Clock::Hours24,
                Some(_) => Clock::Hours12,
            },
            emoticons: on(DISPLAY, "render_emoticons_as_emoji"),
            link_previews: server.link_previews.then_some(on(DISPLAY, "link_previews")),
            collapse_previews: chosen(DISPLAY, "collapse_previews") == Some("true"),
            joins: chosen(ADVANCED, "join_leave")
                .map_or(server.join_leave_default, |value| value != "false"),
            threads: self.threads.unwrap_or(true),
            may_choose_threads: matches!(
                server.collapsed_threads,
                CollapsedThreads::DefaultOn | CollapsedThreads::DefaultOff
            ),
            open_at_newest: chosen(ADVANCED, "unread_scroll_position") == Some("start_from_newest"),
            group_unreads: chosen(SIDEBAR, "show_unread_section")
                .map_or(server.unread_section_default, |value| value == "true"),
        })
    }
}

/// What tells the server about a change.
pub fn command(change: DisplayChange) -> Command {
    let preference = |category: &str, name: &str, value: &str| Preference {
        user_id: String::new(),
        category: category.to_owned(),
        name: name.to_owned(),
        value: value.to_owned(),
    };
    let switch = |category, name, on| preference(category, name, if on { "true" } else { "false" });
    let clock = |value| preference(DISPLAY, "use_military_time", value);
    let preference = match change {
        DisplayChange::Threads(on) => return Command::SetCollapsedThreads { on },
        // As the phone is means the account says nothing.
        DisplayChange::Clock(Clock::Phone) => {
            return Command::DeletePreferences {
                preferences: vec![clock("")],
            };
        }
        DisplayChange::Clock(Clock::Hours12) => clock("false"),
        DisplayChange::Clock(Clock::Hours24) => clock("true"),
        DisplayChange::Names(names) => preference(
            DISPLAY,
            "name_format",
            match names {
                NameStyle::Nickname => "nickname_full_name",
                NameStyle::FullName => "full_name",
                NameStyle::Username => "username",
            },
        ),
        DisplayChange::Emoticons(on) => switch(DISPLAY, "render_emoticons_as_emoji", on),
        DisplayChange::LinkPreviews(on) => switch(DISPLAY, "link_previews", on),
        DisplayChange::CollapsePreviews(on) => switch(DISPLAY, "collapse_previews", on),
        DisplayChange::Joins(on) => switch(ADVANCED, "join_leave", on),
        DisplayChange::OpenAtNewest(on) => preference(
            ADVANCED,
            "unread_scroll_position",
            if on {
                "start_from_newest"
            } else {
                "start_from_left_off"
            },
        ),
        DisplayChange::GroupUnreads(on) => switch(SIDEBAR, "show_unread_section", on),
    };
    Command::SetPreferences {
        preferences: vec![preference],
    }
}

/// Moves the unread channels to a section of their own at the top, the one
/// with the newest message first, as the desktop app's sidebar does.
pub fn group_unreads(sections: &mut Vec<ChannelSection>) {
    let mut unread: Vec<ChannelRow> = Vec::new();
    for section in sections.iter_mut() {
        let rows = std::mem::take(&mut section.channels);
        for row in rows {
            if !row.unread && row.mentions == 0 {
                section.channels.push(row);
            } else if unread.iter().all(|other| other.id != row.id) {
                unread.push(row);
            }
        }
    }
    // One the user just made is empty, and has to be there to be filled.
    sections.retain(|section| section.custom || !section.channels.is_empty());
    if unread.is_empty() {
        return;
    }
    unread.sort_by_key(|row| std::cmp::Reverse(row.last_post_at));
    let unreads = ChannelSection {
        id: UNREADS_ID.to_owned(),
        title: "Unreads".to_owned(),
        channels: unread,
        ..ChannelSection::default()
    };
    sections.insert(0, unreads);
}
