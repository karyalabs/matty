//! What the user does with the sections of Home. The server keeps them, so
//! every change arrives with the next `CoreEvent::Home`, on all devices.

use flutter_rust_bridge::frb;
use matty_sync::Command;

use crate::session::{self, sections, session, with_session};

/// How a section orders its channels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SectionSort {
    /// By name.
    #[default]
    Alphabetical,
    /// Those with something new first.
    Recent,
    /// As the user placed them.
    ByHand,
}

/// Where a channel is on Home, and where it can go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelPlace {
    /// The section it is in.
    pub section_id: String,
    /// The user orders its section by hand, and it is not the first there.
    pub can_move_up: bool,
    /// The user orders its section by hand, and it is not the last there.
    pub can_move_down: bool,
    /// The other sections that can hold it.
    pub others: Vec<SectionName>,
}

/// A section to move a channel to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionName {
    /// Category id.
    pub id: String,
    /// The name to show.
    pub title: String,
}

/// The most characters in a section's name.
#[frb(sync)]
pub fn longest_section_name() -> u32 {
    sections::longest_name()
}

/// Makes a section in the open team, with a channel in it when there is one.
pub fn create_section(name: String, channel_id: Option<String>) {
    with_session(|session| session.create_section(&name, channel_id));
}

/// Renames a section the user made.
pub fn rename_section(section_id: String, name: String) {
    session::send(Command::RenameCategory {
        category_id: section_id,
        name: name.trim().to_owned(),
    });
}

/// Deletes a section the user made. Its channels go back to the usual ones.
pub fn delete_section(section_id: String) {
    session::send(Command::DeleteCategory {
        category_id: section_id,
    });
}

/// Orders a section's channels.
pub fn sort_section(section_id: String, sort: SectionSort) {
    let sorting = match sort {
        SectionSort::Alphabetical => "alpha",
        SectionSort::Recent => "recent",
        SectionSort::ByHand => "manual",
    };
    session::send(Command::SortCategory {
        category_id: section_id,
        sorting: sorting.to_owned(),
    });
}

/// Mutes a section with every channel in it, or ends that.
pub fn mute_section(section_id: String, muted: bool) {
    session::send(Command::MuteCategory {
        category_id: section_id,
        muted,
    });
}

/// Closes a section, or opens it.
pub fn collapse_section(section_id: String, collapsed: bool) {
    session::send(Command::CollapseCategory {
        category_id: section_id,
        collapsed,
    });
}

/// Moves a section past the one above it or below it.
pub fn move_section(section_id: String, up: bool) {
    with_session(|session| session.move_section(section_id, up));
}

/// Where a channel is on Home, and where it can go.
#[frb(sync)]
pub fn channel_place(channel_id: String) -> ChannelPlace {
    session().channel_place(&channel_id)
}

/// Moves a channel to the top of another section.
pub fn move_to_section(channel_id: String, section_id: String) {
    session::send(Command::MoveToCategory {
        channel_ids: vec![channel_id],
        category_id: section_id,
    });
}

/// Moves a channel past the one above it or below it, in a section the user
/// orders by hand.
pub fn move_channel(section_id: String, channel_id: String, up: bool) {
    session::send(Command::MoveChannel {
        category_id: section_id,
        channel_id,
        up,
    });
}

/// Marks channels read.
pub fn mark_read(channel_ids: Vec<String>) {
    with_session(|session| session.mark_read(&channel_ids));
}

/// Marks a channel unread from its newest message on.
pub fn mark_channel_unread(channel_id: String) {
    with_session(|session| session.mark_channel_unread(channel_id));
}
