//! Slash commands: what the app lists while the user types one, and what a
//! line does when it is sent. The server's part comes as
//! `CoreEvent::Commands` and `CoreEvent::CommandRan`.

use flutter_rust_bridge::frb;
use matty_model::slash;

use crate::session::{session, session_of};

/// A row of the list for a command being typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandRow {
    /// The whole line it completes to, such as `/shrug`.
    pub line: String,
    /// What may come after it, such as `[message]`, or empty.
    pub hint: String,
    /// What it does, or empty.
    pub description: String,
}

/// What to do about a line the user sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendStep {
    /// Send a message.
    Message {
        /// Its text.
        text: String,
    },
    /// Wait: the server runs it, and `CoreEvent::CommandRan` says how it went.
    Wait,
    /// Nothing more. It is done.
    Done {
        /// What was done.
        said: String,
    },
    /// Search.
    Search {
        /// What for, or empty.
        terms: String,
    },
    /// Show the app's settings.
    Settings,
    /// Sign out, once the user is sure.
    SignOut,
    /// Leave the channel, once the user is sure.
    Leave,
    /// Change the channel's purpose or header.
    EditChannel,
}

/// The commands that go with the text in the box of a channel, or of the
/// thread `root_id` there. None when it is not a command. What the server adds
/// comes as `CoreEvent::Commands`.
#[frb(sync)]
pub fn commands_for(channel_id: String, root_id: String, text: String) -> Vec<CommandRow> {
    session().commands_for(channel_id, root_id, &text)
}

/// Whether a line asks for something to be done, now, and is not a message.
#[frb(sync)]
pub fn is_command(text: String) -> bool {
    slash::parse(&text, slash::Place::Channel) != slash::Line::Message
}

/// Finds out what a line is and does what Rust can do about it. Only a message
/// is left to send. Nothing happens, and it is null, when the open account is
/// not the one with the key `account`.
#[frb(sync)]
pub fn send_line(
    account: String,
    channel_id: String,
    root_id: String,
    text: String,
) -> Option<SendStep> {
    Some(session_of(&account)?.send_line(channel_id, root_id, text))
}
