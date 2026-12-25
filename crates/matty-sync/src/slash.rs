//! Slash commands (#210, PLAN §4.3): what a line that starts with `/` asks
//! for, and what an app keeps about them while the user types one.
//!
//! The list for a `/` starts with Mattermost's own commands ([`BUILTINS`]).
//! The server's suggestions join it when they arrive: plugins' and
//! integrations' commands and, past a command's name, what may follow it.
//!
//! A line that is sent runs instead of being posted. The app does some
//! commands itself ([`Local`]); the rest go to the server's
//! `commands/execute`.

use std::collections::HashMap;

use matty_api::models::{CommandResponse, CommandSuggestion, Post};

use crate::ephemeral::EPHEMERAL;
use crate::{ChangeSet, CommandError};

/// One of Mattermost's own commands, for the list shown before the server
/// answers (and without one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Builtin {
    /// Its name, without the `/`.
    pub trigger: &'static str,
    /// Its arguments, such as `[message]`.
    pub hint: &'static str,
    /// What it does, in English.
    pub description: &'static str,
}

const fn builtin(trigger: &'static str, hint: &'static str, description: &'static str) -> Builtin {
    Builtin {
        trigger,
        hint,
        description,
    }
}

/// Mattermost's own commands, in its words.
pub const BUILTINS: &[Builtin] = &[
    builtin("away", "", "Set your status to away"),
    builtin("code", "[text]", "Display text as a code block"),
    builtin("collapse", "", "Collapse link previews"),
    builtin(
        "dnd",
        "",
        "Do not disturb: no desktop or push notifications",
    ),
    builtin(
        "echo",
        "[message] [delay]",
        "Echo back text from your account",
    ),
    builtin("expand", "", "Expand link previews"),
    builtin("groupmsg", "@[usernames] [message]", "Send a group message"),
    builtin("header", "[text]", "Edit the channel header"),
    builtin("help", "", "Open the Mattermost help page"),
    builtin(
        "invite",
        "@[username] ~[channel]",
        "Invite a user to a channel",
    ),
    builtin("join", "~[channel]", "Join a channel"),
    builtin("kick", "@[username]", "Remove a member from the channel"),
    builtin("leave", "", "Leave the current channel"),
    builtin("logout", "", "Sign out of this server"),
    builtin("me", "[message]", "Do an action"),
    builtin("msg", "@[username] [message]", "Send a direct message"),
    builtin(
        "mute",
        "~[channel]",
        "Mute the current channel or the one named",
    ),
    builtin("offline", "", "Set your status to offline"),
    builtin("online", "", "Set your status to online"),
    builtin("purpose", "[text]", "Edit the channel purpose"),
    builtin("remove", "@[username]", "Remove a member from the channel"),
    builtin("rename", "[text]", "Rename the channel"),
    builtin("search", "[text]", "Search messages"),
    builtin("settings", "", "Open Settings"),
    builtin("shortcuts", "", "Show keyboard shortcuts"),
    builtin("shrug", "[message]", "Add ¯\\_(ツ)_/¯ to your message"),
];

/// A row of the list for a command being typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// The whole line it completes to, from its `/`.
    pub line: String,
    /// What may come after it, such as `[message]`, or empty.
    pub hint: String,
    /// What it does, or empty.
    pub description: String,
    /// It follows a command's name, rather than being one.
    pub argument: bool,
}

impl From<&CommandSuggestion> for Suggestion {
    fn from(found: &CommandSuggestion) -> Self {
        Self {
            line: format!("/{}", found.complete.trim_end()),
            hint: found.hint.clone(),
            description: found.description.clone(),
            argument: true,
        }
    }
}

/// Where a command was typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In a channel.
    Channel,
    /// In a reply.
    Thread,
}

/// A command Matty runs itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Local {
    /// The keyboard shortcut sheet.
    Shortcuts,
    /// Preferences.
    Settings,
    /// Search for the text, or open search.
    Search(String),
    /// The channel's "Leave channel" confirmation.
    Leave,
    /// Mute or unmute the channel.
    Mute,
    /// The channel's "Edit header" dialog.
    Header,
    /// The channel's "Edit purpose" dialog.
    Purpose,
    /// Set the user's status, by the server's name for it.
    Status(&'static str),
    /// Post the text as a code block, as any message is sent.
    Code(String),
    /// Collapse (`true`) or expand link previews.
    CollapsePreviews(bool),
    /// Sign out of the server.
    SignOut,
}

/// What a line asks for when sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// Not a command: a message.
    Message,
    /// A command Matty runs.
    Local(Local),
    /// A command for the server, as typed.
    Server(String),
}

/// What the line is: a command starts with `/` and a name. `/ x` and `//x`
/// are messages, as are lines whose command needs what the place lacks.
pub fn parse(text: &str, place: Place) -> Line {
    let line = text.trim();
    let Some(rest) = line.strip_prefix('/') else {
        return Line::Message;
    };
    let (trigger, args) = rest
        .split_once(char::is_whitespace)
        .map_or((rest, ""), |(trigger, args)| (trigger, args.trim()));
    if trigger.is_empty() || trigger.starts_with('/') {
        return Line::Message;
    }
    let channel = place == Place::Channel;
    let local = match trigger.to_lowercase().as_str() {
        "shortcuts" => Some(Local::Shortcuts),
        "settings" => Some(Local::Settings),
        "search" => Some(Local::Search(args.to_owned())),
        "away" => Some(Local::Status("away")),
        "online" => Some(Local::Status("online")),
        "dnd" => Some(Local::Status("dnd")),
        "offline" => Some(Local::Status("offline")),
        "logout" => Some(Local::SignOut),
        "collapse" => Some(Local::CollapsePreviews(true)),
        "expand" => Some(Local::CollapsePreviews(false)),
        "code" if !args.is_empty() => Some(Local::Code(code_block(rest, trigger))),
        // The channel's own dialogs; with text, or in a thread, the server
        // does it.
        "leave" if channel && args.is_empty() => Some(Local::Leave),
        "mute" if channel && args.is_empty() => Some(Local::Mute),
        "header" if channel && args.is_empty() => Some(Local::Header),
        "purpose" if channel && args.is_empty() => Some(Local::Purpose),
        _ => None,
    };
    match local {
        Some(local) => Line::Local(local),
        None => Line::Server(line.to_owned()),
    }
}

/// `/code`'s text as a fenced block, keeping its lines and indents.
fn code_block(rest: &str, trigger: &str) -> String {
    let text = rest[trigger.len()..]
        .strip_prefix([' ', '\t'])
        .unwrap_or(&rest[trigger.len()..]);
    let text = text.trim_end();
    let text = text.strip_prefix('\n').unwrap_or(text);
    let fence = matty_markdown::code_fence(text);
    format!("{fence}\n{text}\n{fence}")
}

/// What a server answer means for the view that ran the command.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
    /// The command went: the composer clears, if it still holds it.
    pub done: Option<String>,
    /// A place to open.
    pub goto: Option<String>,
}

/// A view's slash command state: the server's suggestions for the lines it
/// asked about, the line running, and the refusal shown.
#[derive(Debug, Default)]
pub struct Slash {
    /// The server's suggestions by the line asked about; `None` while asked.
    server: HashMap<String, Option<Vec<CommandSuggestion>>>,
    /// The `/` query the autocomplete shows now.
    query: Option<String>,
    /// The line waiting for the server.
    running: Option<String>,
    /// The server's refusal of `running`, and the line refused.
    error: Option<(String, String)>,
    /// The command line whose arguments the composer suggests now, such
    /// as `/jira create `: past the name, where `/` no longer triggers.
    line: Option<String>,
    /// The composer text last seen by [`Slash::text_changed`].
    seen: String,
}

/// Whether `text` is a command past its name, such as `/jira create`,
/// whose arguments the server suggests for the whole line (gpuicn#136).
fn arguments_line(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('/') else {
        return false;
    };
    rest.chars()
        .next()
        .is_some_and(|c| c != '/' && !c.is_whitespace())
        && rest.contains(char::is_whitespace)
        && !text.contains('\n')
}

impl Slash {
    /// Forgets what the server said, for another channel or thread.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The line waiting for the server.
    pub fn running(&self) -> Option<&str> {
        self.running.as_deref()
    }

    /// What follows `/` in the composer while its autocomplete is open.
    pub fn query(&self) -> Option<&str> {
        self.query.as_deref()
    }

    /// The refusal shown above the composer.
    pub fn error(&self) -> Option<&str> {
        self.error.as_ref().map(|(_, error)| error.as_str())
    }

    /// The composer shows `query` after `/`. Returns the lines to ask the
    /// server about: the name so far, and once it names a command with
    /// arguments, what may follow it. Offline (`online` false) there is no
    /// one to ask, and they are asked once back.
    pub fn typing(&mut self, query: &str, online: bool) -> Vec<String> {
        self.query = Some(query.to_owned());
        if !online {
            return Vec::new();
        }
        let mut ask = vec![format!("/{query}")];
        if self.takes_arguments(query) {
            ask.push(format!("/{query} "));
        }
        ask.retain(|line| !self.server.contains_key(line));
        for line in &ask {
            self.server.insert(line.clone(), None);
        }
        ask
    }

    /// The autocomplete closed.
    pub fn closed(&mut self) {
        self.query = None;
    }

    /// The composer's whole text is now `text`. Past a command's name the
    /// server suggests the line's arguments: returns the line to ask about,
    /// unless it was asked already or Matty is offline.
    pub fn line_typing(&mut self, text: &str, online: bool) -> Option<String> {
        if !arguments_line(text) {
            self.line = None;
            return None;
        }
        self.line = Some(text.to_owned());
        if !online || self.server.contains_key(text) {
            return None;
        }
        self.server.insert(text.to_owned(), None);
        Some(text.to_owned())
    }

    /// Whether the composer's text differs from when this was last asked,
    /// so a view watching its composer acts on edits, not caret moves.
    pub fn text_changed(&mut self, text: &str) -> bool {
        if self.seen == text {
            return false;
        }
        text.clone_into(&mut self.seen);
        true
    }

    /// The command line whose arguments are suggested now.
    pub fn line(&self) -> Option<&str> {
        self.line.as_deref()
    }

    /// What the server has suggested for `line`.
    fn answers(&self, line: &str) -> &[CommandSuggestion] {
        self.server
            .get(line)
            .and_then(Option::as_deref)
            .unwrap_or_default()
    }

    /// The same, and until the server has answered for `line`, what still
    /// fits of its last answer on the way there. So the list does not close
    /// and open again with every letter.
    fn answers_so_far(&self, line: &str) -> Vec<&CommandSuggestion> {
        if let Some(Some(found)) = self.server.get(line) {
            return found.iter().collect();
        }
        let typed = line.to_lowercase();
        let before = line
            .char_indices()
            .rev()
            .find_map(|(end, _)| self.server.get(&line[..end])?.as_ref());
        before
            .into_iter()
            .flatten()
            .filter(|found| format!("/{}", found.complete.to_lowercase()).starts_with(&typed))
            .collect()
    }

    /// The server's suggestions for the command line, each the whole line
    /// it completes to; one that would leave the line as it is is left out.
    pub fn line_suggestions(&self) -> Vec<Suggestion> {
        let Some(line) = &self.line else {
            return Vec::new();
        };
        let typed = line.trim_end();
        let mut rows: Vec<Suggestion> = self
            .answers_so_far(line)
            .into_iter()
            .map(Suggestion::from)
            .filter(|row| row.line != "/" && row.line != typed)
            .collect();
        rows.dedup_by(|a, b| a.line == b.line);
        rows
    }

    /// Whether `trigger` names a command with arguments, as far as Matty
    /// or the server has said.
    fn takes_arguments(&self, trigger: &str) -> bool {
        let trigger = trigger.to_lowercase();
        if trigger.is_empty() {
            return false;
        }
        let builtin = BUILTINS
            .iter()
            .any(|command| command.trigger == trigger && !command.hint.is_empty());
        let server = self
            .server
            .values()
            .flatten()
            .flatten()
            .any(|found| found.complete.to_lowercase() == trigger && !found.hint.is_empty());
        builtin || server
    }

    /// Takes the server's suggestions for `user_input`. Returns whether the
    /// autocomplete shows them now, and any line to ask about next: what
    /// follows a command the answer says takes arguments.
    pub fn suggested(
        &mut self,
        user_input: &str,
        suggestions: &[CommandSuggestion],
    ) -> (bool, Option<String>) {
        if !self.server.contains_key(user_input) {
            return (false, None);
        }
        self.server
            .insert(user_input.to_owned(), Some(suggestions.to_vec()));
        if self.line.as_deref() == Some(user_input) {
            return (true, None);
        }
        let Some(query) = self.query.clone() else {
            return (false, None);
        };
        let shown = user_input == format!("/{query}") || user_input == format!("/{query} ");
        let next = format!("/{query} ");
        let follow = (shown && !self.server.contains_key(&next) && self.takes_arguments(&query))
            .then(|| {
                self.server.insert(next.clone(), None);
                next
            });
        (shown, follow)
    }

    /// The rows for `query` after `/`: Matty's list of Mattermost's commands
    /// and the server's names, then, for a whole command name, its
    /// subcommands and arguments. `describe` says what a built-in command
    /// does; one without words is left out, whoever suggests it.
    pub fn suggestions(
        &self,
        query: &str,
        describe: impl Fn(&Builtin) -> Option<String>,
    ) -> Vec<Suggestion> {
        let typed = query.to_lowercase();
        let mut hidden = Vec::new();
        let mut names: Vec<(String, String, String)> = Vec::new();
        for command in BUILTINS.iter().filter(|c| c.trigger.starts_with(&typed)) {
            match describe(command) {
                Some(words) => names.push((command.trigger.into(), command.hint.into(), words)),
                None => hidden.push(command.trigger),
            }
        }
        for found in self.answers_so_far(&format!("/{query}")) {
            let name = found.complete.trim();
            if name.is_empty() || name.contains(char::is_whitespace) || hidden.contains(&name) {
                continue;
            }
            match names.iter_mut().find(|(known, ..)| known == name) {
                // The server's words for its own command win.
                Some(known) => {
                    if !found.description.is_empty() {
                        known.2.clone_from(&found.description);
                    }
                }
                None => names.push((
                    name.to_owned(),
                    found.hint.clone(),
                    found.description.clone(),
                )),
            }
        }
        names.sort_by(|a, b| a.0.cmp(&b.0));
        let names = names
            .into_iter()
            .map(|(name, hint, description)| Suggestion {
                line: format!("/{name}"),
                hint,
                description,
                argument: false,
            });
        let arguments = self
            .answers(&format!("/{query} "))
            .iter()
            .filter(|found| !found.complete.trim().is_empty())
            .map(Suggestion::from);
        let mut rows: Vec<Suggestion> = names.chain(arguments).collect();
        rows.dedup_by(|a, b| a.line == b.line);
        rows
    }

    /// Takes the whole text of a box that has no autocomplete of its own to
    /// say what is being typed. Returns the lines to ask the server about.
    pub fn typed(&mut self, text: &str, online: bool) -> Vec<String> {
        let asked = self.line_typing(text, online);
        let name = text
            .strip_prefix('/')
            .filter(|name| !name.starts_with('/') && !name.contains(char::is_whitespace));
        match name {
            Some(name) => self.typing(name, online),
            None => {
                self.closed();
                asked.into_iter().collect()
            }
        }
    }

    /// The command being typed, as last given to [`Slash::typed`].
    pub fn text(&self) -> String {
        match (&self.query, &self.line) {
            (Some(query), _) => format!("/{query}"),
            (None, Some(line)) => line.clone(),
            (None, None) => String::new(),
        }
    }

    /// The lines without an answer did not reach the server, and are asked
    /// about again when next typed.
    pub fn ask_again(&mut self) {
        self.server.retain(|_, found| found.is_some());
    }

    /// The rows for the text last given to [`Slash::typed`].
    pub fn rows(&self, describe: impl Fn(&Builtin) -> Option<String>) -> Vec<Suggestion> {
        match &self.query {
            Some(query) => self.suggestions(query, describe),
            None => self.line_suggestions(),
        }
    }

    /// The line went to the server.
    pub fn started(&mut self, line: &str) {
        self.running = Some(line.to_owned());
        self.error = None;
    }

    /// The composer's text changed: a refusal goes once the line does.
    /// Returns whether it went.
    pub fn edited(&mut self, text: &str) -> bool {
        if self
            .error
            .as_ref()
            .is_some_and(|(line, _)| line.trim() != text.trim())
        {
            self.error = None;
            return true;
        }
        false
    }

    /// The server answered a command run where this view is. Returns
    /// `None` when it was not this view's.
    pub fn ran(&mut self, command: &str, outcome: &Result<CommandResponse, String>) -> Option<Ran> {
        if self.running.as_deref() != Some(command) {
            return None;
        }
        self.running = None;
        Some(match outcome {
            Ok(response) => Ran {
                done: Some(command.to_owned()),
                goto: (!response.goto_location.is_empty()).then(|| response.goto_location.clone()),
            },
            Err(error) => {
                self.error = Some((command.to_owned(), error.clone()));
                Ran::default()
            }
        })
    }

    /// The command never reached the server, or its answer never came; the
    /// window's toast says so. Returns whether one was waiting.
    pub fn lost(&mut self) -> bool {
        self.running.take().is_some()
    }
}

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

    fn suggestion(complete: &str, hint: &str, description: &str) -> CommandSuggestion {
        CommandSuggestion {
            complete: complete.into(),
            hint: hint.into(),
            description: description.into(),
        }
    }

    fn lines(rows: &[Suggestion]) -> Vec<&str> {
        rows.iter().map(|row| row.line.as_str()).collect()
    }

    fn listed(slash: &Slash, query: &str) -> Vec<Suggestion> {
        slash.suggestions(query, |command| Some(command.description.to_owned()))
    }

    #[test]
    fn a_command_line_past_its_name_asks_once_and_lists_whole_lines() {
        let mut slash = Slash::default();
        assert_eq!(slash.line_typing("/jira", true), None, "still the name");
        assert_eq!(slash.line_typing("// x", true), None);
        assert_eq!(slash.line_typing("/ x", true), None);
        assert_eq!(slash.line_typing("/jira a\nb", true), None);
        assert_eq!(slash.line(), None);
        assert_eq!(
            slash.line_typing("/jira cr", true).as_deref(),
            Some("/jira cr")
        );
        assert_eq!(slash.line_typing("/jira cr", true), None, "asked once");
        assert_eq!(slash.line_typing("/jira c", false), None, "offline");
        assert_eq!(slash.line(), Some("/jira c"));
        slash.line_typing("/jira cr", true);
        let (shown, next) = slash.suggested(
            "/jira cr",
            &[
                suggestion("jira create ", "[project]", "Create"),
                suggestion("jira cr", "", ""),
            ],
        );
        assert!(shown);
        assert_eq!(next, None);
        assert_eq!(lines(&slash.line_suggestions()), ["/jira create"]);
        slash.line_typing("hello", true);
        assert!(slash.line_suggestions().is_empty());
    }

    #[test]
    fn lines_are_messages_local_or_for_the_server() {
        use Place::{Channel, Thread};
        assert_eq!(parse("hello", Channel), Line::Message);
        assert_eq!(parse("/ hello", Channel), Line::Message);
        assert_eq!(parse("//not a command", Channel), Line::Message);
        assert_eq!(
            parse("/me waves", Channel),
            Line::Server("/me waves".into())
        );
        assert_eq!(parse("  /shrug  ", Thread), Line::Server("/shrug".into()));
        assert_eq!(parse("/shortcuts", Thread), Line::Local(Local::Shortcuts));
        assert_eq!(parse("/Settings", Channel), Line::Local(Local::Settings));
        assert_eq!(
            parse("/search deploy notes", Channel),
            Line::Local(Local::Search("deploy notes".into()))
        );
        assert_eq!(parse("/dnd", Channel), Line::Local(Local::Status("dnd")));
        assert_eq!(
            parse("/expand", Channel),
            Line::Local(Local::CollapsePreviews(false))
        );
        assert_eq!(parse("/logout", Channel), Line::Local(Local::SignOut));
        // The channel's dialogs open with no text; with text the server
        // sets it, and a thread has no such dialogs.
        assert_eq!(parse("/header", Channel), Line::Local(Local::Header));
        assert_eq!(
            parse("/header Release day", Channel),
            Line::Server("/header Release day".into())
        );
        assert_eq!(parse("/leave", Thread), Line::Server("/leave".into()));
        assert_eq!(parse("/mute", Channel), Line::Local(Local::Mute));
        assert_eq!(
            parse("/code fn main() {}\n    run();", Channel),
            Line::Local(Local::Code("```\nfn main() {}\n    run();\n```".into()))
        );
        assert_eq!(parse("/code", Channel), Line::Server("/code".into()));
        // Code that holds a fence gets a longer one.
        assert_eq!(
            parse("/code ```\nx\n```", Channel),
            Line::Local(Local::Code("````\n```\nx\n```\n````".into()))
        );
    }

    #[test]
    fn names_list_at_once_and_the_server_adds_its_own() {
        let mut slash = Slash::default();
        assert_eq!(slash.typing("sh", true), ["/sh"]);
        assert_eq!(
            lines(&listed(&slash, "sh")),
            ["/shortcuts", "/shrug"],
            "Mattermost's own list before the server answers"
        );
        let (shown, next) = slash.suggested(
            "/sh",
            &[
                suggestion("shrug", "[message]", "Shrug, from the server"),
                suggestion("ship", "[env]", "Ship it"),
            ],
        );
        assert!(shown);
        assert_eq!(next, None);
        let rows = listed(&slash, "sh");
        assert_eq!(lines(&rows), ["/ship", "/shortcuts", "/shrug"]);
        assert_eq!(
            (rows[2].hint.as_str(), rows[2].description.as_str()),
            ("[message]", "Shrug, from the server")
        );
        // Asked once per line, and not offline.
        assert!(slash.typing("sh", true).is_empty());
        assert!(slash.typing("shr", false).is_empty());
        assert_eq!(slash.typing("shr", true), ["/shr"]);
    }

    #[test]
    fn a_whole_command_name_lists_its_arguments() {
        let mut slash = Slash::default();
        assert_eq!(slash.typing("jira", true), ["/jira"]);
        let (shown, next) = slash.suggested("/jira", &[suggestion("jira", "[command]", "Jira")]);
        assert!(shown);
        assert_eq!(next.as_deref(), Some("/jira "), "it takes arguments");
        slash.suggested(
            "/jira ",
            &[
                suggestion("jira create", "[text]", "Create a new Issue"),
                suggestion("jira connect", "", "Connect your account"),
            ],
        );
        assert_eq!(
            lines(&listed(&slash, "jira")),
            ["/jira", "/jira create", "/jira connect"]
        );
        // A built-in name with arguments asks for them straight away.
        assert_eq!(slash.typing("me", true), ["/me", "/me "]);
        // An answer for a line no longer typed is kept, not shown.
        slash.typing("x", true);
        assert_eq!(slash.suggested("/me", &[]), (false, None));
        assert_eq!(slash.suggested("/never-asked", &[]), (false, None));
    }

    #[test]
    fn a_refusal_shows_until_the_line_changes() {
        let mut slash = Slash::default();
        slash.started("/nope");
        assert_eq!(slash.running(), Some("/nope"));
        assert_eq!(
            slash.ran("/other", &Err("not mine".into())),
            None,
            "another view's command"
        );
        assert_eq!(
            slash.ran(
                "/nope",
                &Err("Command with a trigger of 'nope' not found.".into())
            ),
            Some(Ran::default())
        );
        assert_eq!(
            slash.error(),
            Some("Command with a trigger of 'nope' not found.")
        );
        assert!(!slash.edited("/nope "));
        assert!(slash.edited("/nop"));
        assert_eq!(slash.error(), None);
        slash.started("/go");
        let goto = CommandResponse {
            goto_location: "https://chat.example.com/t/channels/x".into(),
            ..Default::default()
        };
        assert_eq!(
            slash.ran("/go", &Ok(goto)),
            Some(Ran {
                done: Some("/go".into()),
                goto: Some("https://chat.example.com/t/channels/x".into()),
            })
        );
        slash.started("/away");
        assert!(slash.lost());
        assert!(!slash.lost());
    }

    #[test]
    fn a_plain_box_lists_names_and_then_arguments() {
        let mut slash = Slash::default();
        let shown = |slash: &Slash| {
            let known = |command: &Builtin| command.trigger != "shortcuts";
            let rows = slash.rows(|command| known(command).then(String::new));
            rows.into_iter().map(|row| row.line).collect::<Vec<_>>()
        };
        for text in ["", "sh", "/ sh", "//sh", "/sh\nx"] {
            assert!(slash.typed(text, true).is_empty(), "{text:?}");
            assert!(shown(&slash).is_empty(), "{text:?}");
        }
        assert_eq!(slash.typed("/", true), ["/"]);
        slash.suggested(
            "/",
            &[
                suggestion("shortcuts", "", "Left out, also when the server says it"),
                suggestion("ship", "[env]", "Ship it"),
                suggestion("jira", "", "Jira"),
            ],
        );
        // What the server said already counts until it says more.
        assert_eq!(slash.typed("/sh", true), ["/sh"]);
        assert_eq!(shown(&slash), ["/ship", "/shrug"]);
        assert_eq!(slash.typed("/ship ", true), ["/ship "]);
        assert!(shown(&slash).is_empty());
        slash.suggested(
            "/ship ",
            &[
                suggestion("ship staging", "", ""),
                suggestion("ship production", "", ""),
            ],
        );
        assert_eq!(shown(&slash), ["/ship staging", "/ship production"]);
        assert_eq!(slash.typed("/ship P", true), ["/ship P"]);
        assert_eq!(shown(&slash), ["/ship production"]);
        slash.suggested("/ship P", &[]);
        assert!(shown(&slash).is_empty());
    }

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
        assert!(crate::ephemeral::is_ephemeral(&post));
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
