//! Slash commands (#210, PLAN §4.3).
//!
//! `/` at the start of a composer opens its autocomplete with the commands:
//! Mattermost's own, which Matty lists at once, and whatever the server
//! suggests for the line, which adds plugins' and integrations' commands
//! and, for a whole command name, its subcommands and dynamic arguments.
//!
//! Enter on a command line runs it instead of posting it. Commands Matty
//! has an action for run here ([`Local`]); the rest go to the server's
//! `commands/execute` through sync. The line stays in the composer until
//! the server answers: an answer clears it, and a refusal (such as an
//! unknown command) shows in the server's words above the composer, where
//! the user can fix the line. An ephemeral answer arrives as an ephemeral
//! message through the interactive session (#211), a dialog through
//! `open_dialog`, and a `goto_location` opens like a link in a message.
//!
//! The rules are in [`matty_model::slash`], which the phone app shares.

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div,
};
use matty_model::slash::{Builtin, Suggestion};
pub use matty_model::slash::{Line, Local, Place, Slash, parse};
pub use matty_sync::slash::{Change, ephemeral};

use crate::style::{self, TypeStyleExt as _};
use crate::ui::composer::ComposerSuggestion;
use crate::ui::theme::UiTheme;

/// The most rows the autocomplete lists.
const LIMIT: usize = 24;

/// What one of Mattermost's own commands does, from `slash-<trigger>` in
/// `slash.ftl`.
fn describe(command: &Builtin) -> String {
    crate::i18n::text(&format!("slash-{}", command.trigger), &[]).to_string()
}

/// A request a view makes of its window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Ask the server what may follow `user_input`.
    Suggest {
        channel_id: SharedString,
        root_id: SharedString,
        user_input: String,
    },
    /// Run the line on the server.
    Execute {
        channel_id: SharedString,
        root_id: SharedString,
        command: String,
    },
    /// Set the user's status, by the server's name for it.
    Status(&'static str),
    /// Collapse (`true`) or expand link previews.
    CollapsePreviews(bool),
    /// Search for the text, or open search.
    Search(String),
    SignOut,
}

/// The autocomplete rows for `query` after `/`.
pub fn suggestions(slash: &Slash, query: &str) -> Vec<ComposerSuggestion> {
    rows(slash.suggestions(query, |command| Some(describe(command))))
}

/// Shows `slash`'s suggestions for the command line in `composer`, over
/// the whole line, or closes them once the line is not a command past its
/// name (gpuicn#136). An empty list hides the popup until the server answers.
pub fn show_line(
    slash: &Slash,
    composer: &gpui_kit::Entity<crate::ui::composer::ComposerState>,
    cx: &mut App,
) {
    composer.update(cx, |composer, cx| match slash.line() {
        Some(line) => {
            let rows = rows(slash.line_suggestions());
            composer.open_suggestions(0..line.len(), rows, cx);
        }
        None => {
            if composer.suggestion_range().is_some() {
                composer.close_suggestions(cx);
            }
        }
    });
}

fn rows(suggestions: Vec<Suggestion>) -> Vec<ComposerSuggestion> {
    suggestions.into_iter().take(LIMIT).map(row).collect()
}

fn row(suggestion: Suggestion) -> ComposerSuggestion {
    let Suggestion {
        line,
        hint,
        description,
        argument,
    } = suggestion;
    let detail = match (hint.is_empty(), description.is_empty()) {
        (true, true) => None,
        (false, true) => Some(hint),
        (true, false) => Some(description),
        (false, false) => Some(format!("{hint} · {description}")),
    };
    let row = ComposerSuggestion::new(line.clone(), line).icon(if argument {
        LucideIcon::CornerDownRight
    } else {
        LucideIcon::Slash
    });
    match detail {
        Some(detail) => row.description(detail),
        None => row,
    }
}

/// The sync command for a request that only needs the server: asking for
/// suggestions, running a command, or setting the user's status.
pub fn sync_command(live: &crate::live::Live, request: &Request) -> Option<matty_sync::Command> {
    let team_id = live.team().unwrap_or_default().to_owned();
    Some(match request {
        Request::Suggest {
            channel_id,
            root_id,
            user_input,
        } => {
            // Suggestions are for a team; with none there is nothing to ask.
            if team_id.is_empty() {
                return None;
            }
            matty_sync::Request::SuggestCommands {
                team_id,
                channel_id: channel_id.to_string(),
                root_id: root_id.to_string(),
                user_input: user_input.clone(),
            }
            .into()
        }
        Request::Execute {
            channel_id,
            root_id,
            command,
        } => matty_sync::Request::ExecuteCommand {
            team_id,
            channel_id: channel_id.to_string(),
            root_id: root_id.to_string(),
            command: command.clone(),
        }
        .into(),
        Request::Status(status) => matty_sync::Request::SetStatus {
            status: (*status).into(),
            dnd_end_time: None,
        }
        .into(),
        Request::Search(_) | Request::SignOut | Request::CollapsePreviews(_) => return None,
    })
}

/// The refusal above the composer, as the server worded it.
pub fn error_line(id: SharedString, error: Option<&str>, cx: &App) -> Option<AnyElement> {
    let error = SharedString::from(error?.to_owned());
    let theme = UiTheme::read(cx).clone();
    Some(
        style::row(&theme, 1.5)
            .id(id)
            .role(gpui_kit::Role::Alert)
            .aria_label(error.clone())
            .pb(theme.space(1.5))
            .text(style::META, theme.colors.destructive, &theme)
            .child(
                lucide(LucideIcon::CircleExclamationPoint)
                    .size(theme.space(3.5))
                    .flex_shrink_0()
                    .text_color(theme.colors.destructive),
            )
            .child(div().min_w_0().child(error))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every built-in command has its description in `slash.ftl`, in the
    /// words the phone app has.
    #[test]
    fn every_builtin_has_a_description() {
        for command in matty_model::slash::BUILTINS {
            assert_eq!(describe(command), command.description);
        }
    }
}
