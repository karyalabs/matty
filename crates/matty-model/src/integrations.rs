//! The rules for a team's integrations: what the server takes, and what a
//! change must not lose.

use std::sync::Arc;

use matty_api::models::CustomCommand;

/// The server's limit on a slash command's trigger.
pub const MAX_TRIGGER: usize = 128;

/// Why a slash command can't have a trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerProblem {
    /// There is none.
    Empty,
    /// It has its slash.
    Slash,
    /// It is more than one word.
    Space,
    /// It is longer than [`MAX_TRIGGER`].
    TooLong,
}

/// What is wrong with a slash command's trigger as typed, without its slash.
pub fn trigger_problem(trigger: &str) -> Option<TriggerProblem> {
    if trigger.is_empty() {
        Some(TriggerProblem::Empty)
    } else if trigger.starts_with('/') {
        Some(TriggerProblem::Slash)
    } else if trigger.contains(char::is_whitespace) {
        Some(TriggerProblem::Space)
    } else if trigger.chars().count() > MAX_TRIGGER {
        Some(TriggerProblem::TooLong)
    } else {
        None
    }
}

/// Whether the server can call `url`.
pub fn is_callable(url: &str) -> bool {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .is_some_and(|host| !host.is_empty())
}

/// Words or URLs typed into one field, split on commas and spaces.
pub fn split_list(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// What the slash menu says of `command`, whose form asks for one
/// description only. A text of its own, set elsewhere, stays: it is not the
/// description that `saved` had. One that was follows the new description.
pub fn offer(command: &mut CustomCommand, saved: &CustomCommand) {
    let own = saved.auto_complete_desc != saved.description
        && (saved.auto_complete || !saved.auto_complete_desc.is_empty());
    if !command.auto_complete {
        command.auto_complete_desc.clear();
        command.auto_complete_hint.clear();
    } else if own {
        command
            .auto_complete_desc
            .clone_from(&saved.auto_complete_desc);
    } else {
        command.auto_complete_desc.clone_from(&command.description);
    }
}

/// A team's integrations as the server sent them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Integrations {
    /// The team.
    pub team_id: String,
    /// Its incoming webhooks, oldest first.
    pub hooks: Arc<[matty_api::models::IncomingWebhook]>,
    /// Its custom slash commands, oldest first.
    pub commands: Arc<[CustomCommand]>,
    /// Its outgoing webhooks, oldest first (#1073).
    pub outgoing: Arc<[matty_api::models::OutgoingWebhook]>,
    /// The bot accounts the user may see, disabled ones too (#1075).
    pub bots: Arc<[matty_api::models::Bot]>,
    /// The OAuth 2.0 applications the user may manage.
    pub apps: Arc<[matty_api::models::OAuthApp]>,
    /// The team's outgoing OAuth connections.
    pub connections: Arc<[matty_api::models::OutgoingOAuthConnection]>,
    /// The number of the change it answers, or 0.
    pub number: u32,
    /// The id of the webhook or command just made, so its URL or
    /// token can be shown.
    pub created: Option<String>,
    /// A bot token just made, shown once (#1075).
    pub secret: Option<String>,
    /// The connection just checked works (#1317).
    pub validated: bool,
    /// Why some of the lists did not load, when asking again may help; each
    /// of those then holds only what a change just made.
    pub failed: Option<String>,
}

impl Integrations {
    /// Adds what `old` has and these do not, for lists that did not load.
    pub fn keep(&mut self, old: &Self) {
        keep(&mut self.hooks, &old.hooks, |hook| &hook.id);
        keep(&mut self.outgoing, &old.outgoing, |hook| &hook.id);
        keep(&mut self.commands, &old.commands, |command| &command.id);
        keep(&mut self.bots, &old.bots, |bot| &bot.user_id);
        keep(&mut self.apps, &old.apps, |app| &app.id);
        keep(&mut self.connections, &old.connections, |one| &one.id);
    }
}

fn keep<T: Clone>(list: &mut Arc<[T]>, old: &[T], of: fn(&T) -> &String) {
    let known = |one: &&T| list.iter().any(|new| of(new) == of(one));
    let gone: Vec<T> = old.iter().filter(|one| !known(one)).cloned().collect();
    *list = gone.into_iter().chain(list.iter().cloned()).collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triggers_are_one_plain_word() {
        assert_eq!(trigger_problem("deploy"), None);
        assert_eq!(trigger_problem(""), Some(TriggerProblem::Empty));
        assert_eq!(trigger_problem("/deploy"), Some(TriggerProblem::Slash));
        assert_eq!(trigger_problem("deploy now"), Some(TriggerProblem::Space));
        assert_eq!(
            trigger_problem(&"x".repeat(MAX_TRIGGER + 1)),
            Some(TriggerProblem::TooLong)
        );
    }

    #[test]
    fn the_server_calls_web_addresses() {
        assert!(is_callable("https://ci.example.com/hook"));
        assert!(is_callable("http://10.0.0.2:8080"));
        assert!(!is_callable("ci.example.com"));
        assert!(!is_callable("https://"));
    }

    #[test]
    fn lists_split_on_commas_and_spaces() {
        assert_eq!(
            split_list("build, deploy  ship,,"),
            ["build", "deploy", "ship"]
        );
    }
}
