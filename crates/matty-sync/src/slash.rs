//! What a change set says about the slash commands of one view.

use matty_api::models::{CommandResponse, CommandSuggestion, Post};
use matty_model::ephemeral::EPHEMERAL;

use crate::{ChangeSet, CommandError};

/// What a change set means for a view showing `channel_id`, in the thread
/// `root_id` (empty for the channel).
pub enum Change<'a> {
    /// The server's suggestions for a line.
    Suggested {
        /// The line asked about.
        user_input: &'a str,
        /// What may come next.
        suggestions: &'a [CommandSuggestion],
    },
    /// The server ran a command, or refused it.
    Ran {
        /// The line.
        command: &'a str,
        /// The answer, or the refusal.
        outcome: &'a Result<CommandResponse, String>,
    },
    /// A command did not go, or its answer did not come.
    Lost,
}

impl<'a> Change<'a> {
    /// The part of `change` for the view at `channel_id` and `root_id`.
    pub fn of(change: &'a ChangeSet, channel_id: &str, root_id: &str) -> Option<Self> {
        match change {
            ChangeSet::CommandSuggestions {
                channel_id: channel,
                root_id: root,
                user_input,
                suggestions,
            } if channel == channel_id && root == root_id => Some(Self::Suggested {
                user_input,
                suggestions,
            }),
            ChangeSet::CommandRan {
                channel_id: channel,
                root_id: root,
                command,
                outcome,
            } if channel == channel_id && root == root_id => Some(Self::Ran { command, outcome }),
            ChangeSet::Failed(CommandError::Server { action, target, .. })
                if *action == "run command" =>
            {
                (target == channel_id).then_some(Self::Lost)
            }
            ChangeSet::Failed(error) if error.action() == Some("run command") => Some(Self::Lost),
            _ => None,
        }
    }
}

/// The ephemeral message a command's answer carries outside the socket
/// (an Apps framework command's `ephemeral_text`), as the interactive
/// session keeps ephemeral messages.
pub fn ephemeral(change: &ChangeSet) -> Option<Post> {
    let ChangeSet::CommandRan {
        channel_id,
        root_id,
        command,
        outcome: Ok(response),
    } = change
    else {
        return None;
    };
    if response.ephemeral_text.is_empty() {
        return None;
    }
    let now = jiff::Timestamp::now().as_millisecond();
    Some(Post {
        id: format!("command-{now}-{}", command.len()),
        channel_id: channel_id.clone(),
        root_id: root_id.clone(),
        message: response.ephemeral_text.clone(),
        kind: EPHEMERAL.to_owned(),
        create_at: now,
        update_at: now,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_with_ephemeral_text_becomes_an_ephemeral_message() {
        let ran = |text: &str| ChangeSet::CommandRan {
            channel_id: "c1".into(),
            root_id: "r1".into(),
            command: "/app".into(),
            outcome: Ok(CommandResponse {
                ephemeral_text: text.into(),
                ..Default::default()
            }),
        };
        let post = ephemeral(&ran("Only you see this")).unwrap();
        assert!(matty_model::ephemeral::is_ephemeral(&post));
        assert_eq!(
            (post.channel_id.as_str(), post.root_id.as_str()),
            ("c1", "r1")
        );
        assert_eq!(post.message, "Only you see this");
        assert!(ephemeral(&ran("")).is_none());
    }

    /// A command that failed for any reason no longer holds up the next.
    #[test]
    fn a_command_the_server_failed_is_over() {
        let failed = |action| {
            ChangeSet::Failed(CommandError::Server {
                action,
                target: "c1".into(),
                error: "Too many requests.".into(),
            })
        };
        assert!(matches!(
            Change::of(&failed("run command"), "c1", ""),
            Some(Change::Lost)
        ));
        // One in another channel is another box's.
        assert!(Change::of(&failed("run command"), "c2", "").is_none());
        assert!(Change::of(&failed("edit"), "c1", "").is_none());
    }
}
