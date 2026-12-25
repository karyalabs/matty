//! Integrations (#1071, #1073): a team's incoming webhooks, outgoing
//! webhooks and custom slash commands, listed, made, changed and deleted,
//! as the webapp's Integrations pages.

use std::sync::Arc;

use gpui_icons::LucideIcon;
use gpui_kit::base::v_flex;
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, Div, Entity, EventEmitter,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Stateful,
    Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use matty_api::models::{
    Bot, CustomCommand, IncomingWebhook, OAuthApp, OutgoingOAuthConnection, OutgoingWebhook,
};
use matty_sync::{IntegrationChange, Integrations, Request};

use crate::directory::{KeptList, kept_list, short_list};
use crate::fields::{FocusSoon as _, TextEntity as _};
use crate::priority::Features;
use crate::right_pane::list_for;
use crate::style::{
    self, TypeStyleExt as _, closes, col, ghost_sm, glyph, id, metrics, muted_icon, outline,
    outline_sm, primary, scaled,
};
use crate::t;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    checkbox::Checkbox,
    dialog::DialogHandle,
    field::{Field, FieldControl},
    input::{InputEvent, InputState},
    select::{Select, SelectEvent, SelectItem, SelectState},
    tabs::{Tab, Tabs},
    theme::UiTheme,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kind {
    #[default]
    Webhooks,
    Outgoing,
    Commands,
    Bots,
    /// OAuth 2.0 applications.
    Apps,
    /// Outgoing OAuth connections.
    Connections,
}

impl Kind {
    fn id(self) -> &'static str {
        match self {
            Self::Webhooks => "hooks",
            Self::Outgoing => "outgoing",
            Self::Commands => "commands",
            Self::Bots => "bots",
            Self::Apps => "apps",
            Self::Connections => "connections",
        }
    }

    /// The titles for adding and changing one, what the form says, and what
    /// shows once it is made.
    fn words(self) -> [SharedString; 4] {
        match self {
            Self::Webhooks => [
                t!("integrations-add-hook"),
                t!("integrations-edit-hook"),
                t!("integrations-add-hook-text"),
                t!("integrations-hook-created-text"),
            ],
            Self::Outgoing => [
                t!("integrations-add-outgoing"),
                t!("integrations-edit-outgoing"),
                t!("integrations-add-outgoing-text"),
                t!("integrations-outgoing-created-text"),
            ],
            Self::Commands => [
                t!("integrations-add-command"),
                t!("integrations-edit-command"),
                t!("integrations-add-command-text"),
                t!("integrations-command-created-text"),
            ],
            Self::Bots => [
                t!("integrations-add-bot"),
                t!("integrations-edit-bot"),
                t!("integrations-add-bot-text"),
                t!("integrations-add-bot-text"),
            ],
            Self::Apps => [
                t!("integrations-add-app"),
                t!("integrations-edit-app"),
                t!("integrations-add-app-text"),
                t!("integrations-app-made-text"),
            ],
            Self::Connections => [
                t!("integrations-add-connection"),
                t!("integrations-edit-connection"),
                t!("integrations-add-connection-text"),
                t!("integrations-add-connection-text"),
            ],
        }
    }

    /// The kinds the server has on, in the webapp's order.
    fn available(cx: &App) -> Vec<Self> {
        let features = Features::read(cx);
        [
            (Self::Webhooks, features.incoming_webhooks),
            (Self::Outgoing, features.outgoing_webhooks),
            (Self::Commands, features.custom_commands),
            (Self::Bots, features.bot_accounts),
            (Self::Apps, features.oauth_apps),
            (Self::Connections, features.outgoing_oauth_connections),
        ]
        .into_iter()
        .filter_map(|(kind, on)| on.then_some(kind))
        .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Mode {
    List,
    /// Making one, or changing the one `editing` names.
    Form,
    /// Waiting for the server.
    Saving,
    /// Made: its URL or token shows once here.
    Created(String),
    /// A bot's new access token, or an app's new secret, shown once
    /// (#1075).
    Secret(String),
    /// An app just made: its client ID and secret.
    AppMade {
        id: String,
        secret: String,
    },
}

/// Where checking a connection's credentials with its token service is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Check {
    #[default]
    NotYet,
    Checking,
    Works,
    Failed,
}

/// The grant a connection uses when it asks for a token.
const CLIENT_CREDENTIALS: &str = "client_credentials";
const PASSWORD_GRANT: &str = "password";

/// The server's limits on a command's trigger.
const TRIGGER_MAX: usize = 128;
/// The outgoing webhook channel choice for "any channel".
const ANY_CHANNEL: &str = "*";

/// A slash command's trigger as typed, without its slash.
fn trigger_problem(trigger: &str) -> Option<SharedString> {
    if trigger.is_empty() {
        Some(t!("integrations-trigger-empty"))
    } else if trigger.starts_with('/') {
        Some(t!("integrations-trigger-slash"))
    } else if trigger.contains(char::is_whitespace) {
        Some(t!("integrations-trigger-space"))
    } else if trigger.chars().count() > TRIGGER_MAX {
        Some(t!("channel-edit-too-long", max = TRIGGER_MAX))
    } else {
        None
    }
}

fn url_problem(url: &str) -> Option<SharedString> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    match rest {
        Some(host) if !host.is_empty() => None,
        _ => Some(t!("integrations-url-invalid")),
    }
}

/// What is wrong with a bot's `@name`, if anything: the server's rule of
/// 3 to 22 lowercase letters, digits, `.`, `-` or `_`, starting with a
/// letter.
fn username_problem(username: &str) -> Option<SharedString> {
    crate::profile_editor::username_problem(username).map(|_| t!("integrations-username-invalid"))
}

/// Words or URLs typed into one field, split on commas and spaces.
fn split_list(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A copy of the one of `list` with `id`, or an empty one.
fn found<T: Clone + Default>(list: &[T], id: Option<&str>, of: fn(&T) -> &String) -> T {
    let one = id.and_then(|id| list.iter().find(|one| of(one) == id));
    one.cloned().unwrap_or_default()
}

/// Adds to `list` what `old` has and it does not.
fn keep<T: Clone>(list: &mut Arc<[T]>, old: &[T], of: fn(&T) -> &String) {
    let known = |one: &&T| list.iter().any(|new| of(new) == of(one));
    let gone: Vec<T> = old.iter().filter(|one| !known(one)).cloned().collect();
    *list = gone.into_iter().chain(list.iter().cloned()).collect();
}

/// `field` with its problem, or the hint it has without one.
fn noted<C: FieldControl>(
    field: Field<C>,
    problem: Option<SharedString>,
    hint: Option<SharedString>,
) -> Field<C> {
    match (problem, hint) {
        (Some(problem), _) => field.error(problem),
        (None, Some(hint)) => field.description(hint),
        (None, None) => field,
    }
}

/// A labelled select.
fn pick(id: &'static str, select: &Entity<SelectState>, label: SharedString) -> Field<Select> {
    Field::from_control(id, Select::new(select).aria_label(label.clone())).label(label)
}

/// What is wrong with an outgoing webhook's URLs, if anything.
fn callbacks_problem(urls: &[String]) -> Option<SharedString> {
    if urls.is_empty() {
        return Some(t!("integrations-callbacks-empty"));
    }
    urls.iter().find_map(|url| url_problem(url))
}

/// "Integrations…": the team's webhooks and slash commands.
pub struct IntegrationsView {
    team_id: String,
    server: String,
    /// The team's channels the user is in, by id, for a webhook's channel.
    channels: Vec<(SharedString, SharedString)>,
    kind: Kind,
    mode: Mode,
    /// The webhook or command the form changes; `None` while making one.
    editing: Option<String>,
    loaded: Option<Arc<Integrations>>,
    error: Option<SharedString>,
    confirm_delete: Option<String>,
    /// The app whose New secret was pressed once: the row asks before the
    /// old secret stops working (#2145).
    confirm_secret: Option<String>,
    copied: bool,
    tried: bool,
    name: Entity<InputState>,
    description: Entity<InputState>,
    channel: Entity<SelectState>,
    trigger: Entity<InputState>,
    url: Entity<InputState>,
    method: Entity<SelectState>,
    hint: Entity<InputState>,
    autocomplete: bool,
    out_channel: Entity<SelectState>,
    words: Entity<InputState>,
    when: Entity<SelectState>,
    callbacks: Entity<InputState>,
    content_type: Entity<SelectState>,
    username: Entity<InputState>,
    homepage: Entity<InputState>,
    icon: Entity<InputState>,
    trusted: bool,
    client_id: Entity<InputState>,
    client_secret: Entity<InputState>,
    token_url: Entity<InputState>,
    grant: Entity<SelectState>,
    grant_user: Entity<InputState>,
    grant_password: Entity<InputState>,
    audiences: Entity<InputState>,
    /// Whether the Trusted box is offered: only system admins can set it.
    pub may_trust: bool,
    /// The pending save is a bot token, so a refusal goes back to the list.
    making_token: bool,
    /// Checking the connection in the form with its token service.
    check: Check,
    handle: DialogHandle,
    focus_first: bool,
    /// The dialog itself, focused when the focused control goes away (a
    /// deleted row, a finished form), so Escape still closes it.
    focus: gpui_kit::FocusHandle,
    refocus: bool,
    list: KeptList<Kind>,
    _subscriptions: Vec<gpui_kit::Subscription>,
}

impl EventEmitter<Request> for IntegrationsView {}

impl IntegrationsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = |placeholder: SharedString, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let name = input(t!("integrations-name-placeholder"), window, cx);
        let description = input(t!("integrations-description-placeholder"), window, cx);
        let trigger = input(t!("integrations-trigger-placeholder"), window, cx);
        let url = input(t!("integrations-url-placeholder"), window, cx);
        let hint = input(t!("integrations-hint-placeholder"), window, cx);
        let words = input(t!("integrations-words-placeholder"), window, cx);
        let callbacks = input(t!("integrations-callbacks-placeholder"), window, cx);
        let username = input(t!("integrations-username-placeholder"), window, cx);
        let homepage = input(t!("integrations-homepage-placeholder"), window, cx);
        let icon = input(t!("integrations-icon-placeholder"), window, cx);
        let client_id = input(SharedString::default(), window, cx);
        let client_secret = cx.new(|cx| InputState::new(window, cx).masked(true));
        let token_url = input(t!("integrations-token-url-placeholder"), window, cx);
        let grant_user = input(SharedString::default(), window, cx);
        let grant_password = cx.new(|cx| InputState::new(window, cx).masked(true));
        let audiences = input(t!("integrations-audiences-placeholder"), window, cx);
        let select = |items: Vec<SelectItem>, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| SelectState::new(items, window, cx))
        };
        let channel = select(Vec::new(), window, cx);
        let out_channel = select(Vec::new(), window, cx);
        let method = select(
            vec![
                SelectItem::new("P", "POST"), // i18n-ignore
                SelectItem::new("G", "GET"),  // i18n-ignore
            ],
            window,
            cx,
        );
        let when = select(
            vec![
                SelectItem::new("0", t!("integrations-when-first")),
                SelectItem::new("1", t!("integrations-when-starts")),
            ],
            window,
            cx,
        );
        let content_type = select(
            vec![
                SelectItem::new(
                    "application/x-www-form-urlencoded",
                    "application/x-www-form-urlencoded",
                ), // i18n-ignore
                SelectItem::new("application/json", "application/json"), // i18n-ignore
            ],
            window,
            cx,
        );
        let grant = select(
            vec![
                SelectItem::new(CLIENT_CREDENTIALS, t!("integrations-grant-client")),
                SelectItem::new(PASSWORD_GRANT, t!("integrations-grant-password")),
            ],
            window,
            cx,
        );
        let mut subscriptions = Vec::new();
        for field in [
            &name,
            &description,
            &trigger,
            &url,
            &hint,
            &words,
            &callbacks,
            &username,
            &homepage,
            &icon,
            &client_id,
            &client_secret,
            &token_url,
            &grant_user,
            &grant_password,
            &audiences,
        ] {
            subscriptions.push(cx.subscribe(field, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.save(cx);
                } else {
                    this.retype();
                    cx.notify();
                }
            }));
        }
        for select in [
            &channel,
            &method,
            &out_channel,
            &when,
            &content_type,
            &grant,
        ] {
            subscriptions.push(cx.subscribe(select, |this, _, _: &SelectEvent, cx| {
                this.retype();
                cx.notify()
            }));
        }
        Self {
            team_id: String::new(),
            server: String::new(),
            channels: Vec::new(),
            kind: Kind::Webhooks,
            mode: Mode::List,
            editing: None,
            loaded: None,
            error: None,
            confirm_delete: None,
            confirm_secret: None,
            copied: false,
            tried: false,
            name,
            description,
            channel,
            trigger,
            url,
            method,
            hint,
            autocomplete: false,
            out_channel,
            words,
            when,
            callbacks,
            content_type,
            username,
            homepage,
            icon,
            trusted: false,
            client_id,
            client_secret,
            token_url,
            grant,
            grant_user,
            grant_password,
            audiences,
            may_trust: false,
            making_token: false,
            check: Check::NotYet,
            handle: DialogHandle::new(false),
            focus_first: false,
            focus: cx.focus_handle(),
            refocus: false,
            list: kept_list(),
            _subscriptions: subscriptions,
        }
    }

    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    #[cfg(test)]
    pub(crate) fn error_for_tests(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// Opens on the team's lists, which sync is asked for; `channels` are
    /// the team's channels the user is in.
    pub fn open(
        &mut self,
        team_id: String,
        server: String,
        channels: Vec<(SharedString, SharedString, bool)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.team_id != team_id {
            self.loaded = None;
        }
        self.list = kept_list();
        self.team_id = team_id;
        self.server = server.trim_end_matches('/').to_owned();
        let items: Vec<SelectItem> = channels
            .iter()
            .map(|(id, name, _)| SelectItem::new(id.clone(), name.clone()))
            .collect();
        // Outgoing webhooks only hear public channels.
        let mut any = vec![SelectItem::new(ANY_CHANNEL, t!("integrations-any-channel"))];
        any.extend(
            channels
                .iter()
                .filter(|(_, _, public)| *public)
                .map(|(id, name, _)| SelectItem::new(id.clone(), name.clone())),
        );
        self.channels = channels
            .into_iter()
            .map(|(id, name, _)| (id, name))
            .collect();
        self.channel
            .update(cx, |select, cx| select.set_items(items, cx));
        self.out_channel
            .update(cx, |select, cx| select.set_items(any, cx));
        let kinds = Kind::available(cx);
        if !kinds.contains(&self.kind)
            && let Some(first) = kinds.first()
        {
            self.kind = *first;
        }
        self.mode = Mode::List;
        self.error = None;
        self.confirm_delete = None;
        self.confirm_secret = None;
        self.handle.open(window, cx);
        cx.notify();
    }

    /// The server's answer; a list for another team is dropped.
    pub fn set(&mut self, result: Result<Arc<Integrations>, SharedString>, cx: &mut Context<Self>) {
        match result {
            Ok(mut integrations) => {
                if integrations.team_id != self.team_id {
                    return;
                }
                if self.check == Check::Checking {
                    self.check = if integrations.validated {
                        Check::Works
                    } else {
                        Check::NotYet
                    };
                }
                if self.mode == Mode::Saving {
                    self.refocus = true;
                    self.copied = false;
                    self.mode = match (&integrations.secret, &integrations.created) {
                        (Some(secret), Some(id)) => Mode::AppMade {
                            id: id.clone(),
                            secret: secret.clone(),
                        },
                        (Some(secret), None) => Mode::Secret(secret.clone()),
                        (None, Some(created)) => Mode::Created(created.clone()),
                        (None, None) => Mode::List,
                    };
                }
                self.error = integrations
                    .failed
                    .as_ref()
                    .map(|reason| t!("integrations-not-loaded", reason = reason.clone()));
                // A list that did not load keeps what it had.
                if let (Some(_), Some(old)) = (&self.error, &self.loaded) {
                    let all = Arc::make_mut(&mut integrations);
                    keep(&mut all.hooks, &old.hooks, |hook| &hook.id);
                    keep(&mut all.outgoing, &old.outgoing, |hook| &hook.id);
                    keep(&mut all.commands, &old.commands, |command| &command.id);
                    keep(&mut all.bots, &old.bots, |bot| &bot.user_id);
                    keep(&mut all.apps, &old.apps, |app| &app.id);
                    keep(&mut all.connections, &old.connections, |one| &one.id);
                }
                self.loaded = Some(integrations);
            }
            Err(error) => {
                if self.check == Check::Checking {
                    self.check = Check::Failed;
                }
                if self.mode == Mode::Saving {
                    self.mode = if self.making_token {
                        Mode::List
                    } else {
                        Mode::Form
                    };
                }
                self.error = Some(error);
            }
        }
        cx.notify();
    }

    fn set_choice(select: &Entity<SelectState>, value: &str, window: &mut Window, cx: &mut App) {
        let value: Option<SharedString> = (!value.is_empty()).then(|| value.to_owned().into());
        select.update(cx, |select, cx| select.set_value(value, window, cx));
    }

    /// The form, empty for a new one or filled from the one with `id`.
    fn start_form(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.making_token = false;
        let loaded = self.loaded.clone().unwrap_or_default();
        let one = id.as_deref();
        let hook = found(&loaded.hooks, one, |hook| &hook.id);
        let command = found(&loaded.commands, one, |command| &command.id);
        let outgoing = found(&loaded.outgoing, one, |hook| &hook.id);
        let bot = found(&loaded.bots, one, |bot| &bot.user_id);
        let app = found(&loaded.apps, one, |app| &app.id);
        let connection = found(&loaded.connections, one, |connection| &connection.id);
        let (name, description) = match self.kind {
            Kind::Webhooks => (hook.display_name.clone(), hook.description.clone()),
            Kind::Commands => (command.display_name.clone(), command.description.clone()),
            Kind::Outgoing => (outgoing.display_name.clone(), outgoing.description.clone()),
            Kind::Bots => (bot.display_name.clone(), bot.description.clone()),
            Kind::Apps => (app.name.clone(), app.description.clone()),
            Kind::Connections => (connection.name.clone(), String::new()),
        };
        let callbacks = match self.kind {
            Kind::Apps => app.callback_urls,
            _ => outgoing.callback_urls,
        };
        for (input, text) in [
            (&self.name, name),
            (&self.description, description),
            (&self.trigger, command.trigger),
            (&self.url, command.url),
            (&self.hint, command.auto_complete_hint),
            (&self.words, outgoing.trigger_words.join(", ")),
            (&self.callbacks, callbacks.join(" ")),
            (&self.username, bot.username),
            (&self.homepage, app.homepage),
            (&self.icon, app.icon_url),
            (&self.client_id, connection.client_id),
            // The server never sends secrets back; empty keeps the saved one.
            (&self.client_secret, String::new()),
            (&self.token_url, connection.oauth_token_url),
            (&self.grant_user, connection.credentials_username),
            (&self.grant_password, String::new()),
            (&self.audiences, connection.audiences.join(" ")),
        ] {
            input.set_text(text, window, cx);
        }
        self.trusted = app.is_trusted;
        let first = self
            .channels
            .first()
            .map(|(id, _)| id.to_string())
            .unwrap_or_default();
        for (select, value, default) in [
            (&self.grant, &connection.grant_type, CLIENT_CREDENTIALS),
            (&self.channel, &hook.channel_id, &first),
            (&self.out_channel, &outgoing.channel_id, ANY_CHANNEL),
            (&self.method, &command.method, "P"),
            (
                &self.content_type,
                &outgoing.content_type,
                "application/x-www-form-urlencoded",
            ),
        ] {
            let value = if value.is_empty() { default } else { value };
            Self::set_choice(select, value, window, cx);
        }
        Self::set_choice(&self.when, &outgoing.trigger_when.to_string(), window, cx);
        self.autocomplete = command.auto_complete;
        self.editing = id;
        self.check = Check::NotYet;
        self.tried = false;
        self.error = None;
        self.confirm_delete = None;
        self.confirm_secret = None;
        self.mode = Mode::Form;
        self.focus_first = true;
        cx.notify();
    }

    fn value(input: &Entity<InputState>, cx: &App) -> String {
        input.read(cx).value().trim().to_owned()
    }

    fn choice(select: &Entity<SelectState>, cx: &App) -> String {
        select
            .read(cx)
            .value()
            .map(|value| value.to_string())
            .unwrap_or_default()
    }

    /// An outgoing webhook needs trigger words unless it has a channel.
    fn words_problem(&self, cx: &App) -> Option<SharedString> {
        let any = Self::choice(&self.out_channel, cx) == ANY_CHANNEL;
        (any && split_list(&Self::value(&self.words, cx)).is_empty())
            .then(|| t!("integrations-words-needed"))
    }

    fn problems(&self, cx: &App) -> bool {
        match self.kind {
            Kind::Webhooks => self.channel.read(cx).value().is_none(),
            Kind::Commands => {
                trigger_problem(&Self::value(&self.trigger, cx)).is_some()
                    || url_problem(&Self::value(&self.url, cx)).is_some()
            }
            Kind::Outgoing => {
                self.words_problem(cx).is_some()
                    || callbacks_problem(&split_list(&Self::value(&self.callbacks, cx))).is_some()
            }
            Kind::Bots => username_problem(&Self::value(&self.username, cx)).is_some(),
            Kind::Apps => {
                Self::value(&self.name, cx).is_empty()
                    || url_problem(&Self::value(&self.homepage, cx)).is_some()
                    || callbacks_problem(&split_list(&Self::value(&self.callbacks, cx))).is_some()
            }
            Kind::Connections => self.connection_problems(cx).iter().any(Option::is_some),
        }
    }

    /// The saved connection the form changes, or an empty one.
    fn edited_connection(&self) -> OutgoingOAuthConnection {
        let saved = self.loaded.as_ref().map(|loaded| &*loaded.connections);
        let id = self.editing.as_deref();
        found(saved.unwrap_or_default(), id, |connection| &connection.id)
    }

    /// What is missing from a connection, field by field: name, client
    /// ID, secret, token URL, grant username, grant password, audiences.
    /// A secret or password is needed only for a new connection, or a
    /// grant switched to password, since the server keeps the saved ones.
    fn connection_problems(&self, cx: &App) -> [Option<SharedString>; 7] {
        let new = self.editing.is_none();
        let was_password = self.edited_connection().grant_type == PASSWORD_GRANT;
        let password = Self::choice(&self.grant, cx) == PASSWORD_GRANT;
        let missing = |input: &Entity<InputState>, problem: SharedString| {
            Self::value(input, cx).is_empty().then_some(problem)
        };
        [
            missing(&self.name, t!("integrations-connection-name-missing")),
            missing(&self.client_id, t!("integrations-client-id-missing")),
            new.then(|| {
                missing(
                    &self.client_secret,
                    t!("integrations-client-secret-missing"),
                )
            })
            .flatten(),
            url_problem(&Self::value(&self.token_url, cx)),
            password
                .then(|| missing(&self.grant_user, t!("integrations-grant-user-missing")))
                .flatten(),
            (password && !was_password)
                .then(|| {
                    missing(
                        &self.grant_password,
                        t!("integrations-grant-password-missing"),
                    )
                })
                .flatten(),
            callbacks_problem(&split_list(&Self::value(&self.audiences, cx))),
        ]
    }

    /// Asks for a new secret for the app with `app_id`; the old one stops
    /// working. The first press only asks (#2145): the server drops the old secret at
    /// once, and nothing can bring it back.
    fn regenerate_secret(&mut self, app_id: String, cx: &mut Context<Self>) {
        if self.confirm_secret.as_deref() != Some(app_id.as_str()) {
            self.confirm_secret = Some(app_id);
            self.confirm_delete = None;
            cx.notify();
            return;
        }
        self.confirm_secret = None;
        self.mode = Mode::Saving;
        self.making_token = true;
        self.error = None;
        self.refocus = true;
        cx.emit(Request::ChangeIntegration(
            IntegrationChange::RegenerateAppSecret {
                team_id: self.team_id.clone(),
                app_id,
            },
        ));
        cx.notify();
    }

    /// Asks for a new token for the bot with `user_id`.
    fn make_token(&mut self, user_id: String, cx: &mut Context<Self>) {
        let loaded = self.loaded.clone().unwrap_or_default();
        let username = found(&loaded.bots, Some(&user_id), |bot| &bot.user_id).username;
        self.mode = Mode::Saving;
        self.making_token = true;
        self.error = None;
        self.refocus = true;
        cx.emit(Request::ChangeIntegration(IntegrationChange::BotToken {
            team_id: self.team_id.clone(),
            user_id,
            description: t!("integrations-token-description", username = username).to_string(),
        }));
        cx.notify();
    }

    fn set_bot_active(&mut self, user_id: String, active: bool, cx: &mut Context<Self>) {
        self.refocus = true;
        cx.emit(Request::ChangeIntegration(
            IntegrationChange::SetBotActive {
                team_id: self.team_id.clone(),
                user_id,
                active,
            },
        ));
        cx.notify();
    }

    /// A change to the form makes an earlier check stale.
    fn retype(&mut self) {
        if self.check != Check::Checking {
            self.check = Check::NotYet;
        }
    }

    /// The connection as the form has it, over the saved one when editing.
    fn typed_connection(&self, cx: &App) -> Box<OutgoingOAuthConnection> {
        let grant_type = Self::choice(&self.grant, cx);
        let password = grant_type == PASSWORD_GRANT;
        let only_for_password = |input: &Entity<InputState>| {
            if password {
                Self::value(input, cx)
            } else {
                String::new()
            }
        };
        Box::new(OutgoingOAuthConnection {
            name: Self::value(&self.name, cx),
            client_id: Self::value(&self.client_id, cx),
            client_secret: Self::value(&self.client_secret, cx),
            oauth_token_url: Self::value(&self.token_url, cx),
            credentials_username: only_for_password(&self.grant_user),
            credentials_password: only_for_password(&self.grant_password),
            grant_type,
            audiences: split_list(&Self::value(&self.audiences, cx)),
            ..self.edited_connection()
        })
    }

    /// Asks the token service for a token with the form's credentials.
    fn validate(&mut self, cx: &mut Context<Self>) {
        if self.mode != Mode::Form || self.check == Check::Checking {
            return;
        }
        if self.problems(cx) {
            self.tried = true;
            cx.notify();
            return;
        }
        self.check = Check::Checking;
        self.error = None;
        cx.emit(Request::ChangeIntegration(
            IntegrationChange::ValidateConnection {
                team_id: self.team_id.clone(),
                connection: self.typed_connection(cx),
            },
        ));
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        // The answer to a check reads as the answer to a save.
        if self.mode != Mode::Form || self.check == Check::Checking {
            return;
        }
        if self.problems(cx) {
            self.tried = true;
            cx.notify();
            return;
        }
        let display_name = Self::value(&self.name, cx);
        let description = Self::value(&self.description, cx);
        let loaded = self.loaded.clone().unwrap_or_default();
        let editing = self.editing.as_deref();
        let team_id = self.team_id.clone();
        let change = match self.kind {
            Kind::Webhooks => {
                let channel_id = Self::choice(&self.channel, cx);
                match editing.and_then(|id| loaded.hooks.iter().find(|hook| hook.id == id)) {
                    Some(hook) => IntegrationChange::UpdateWebhook(Box::new(IncomingWebhook {
                        channel_id,
                        display_name,
                        description,
                        ..hook.clone()
                    })),
                    None => IntegrationChange::CreateWebhook {
                        team_id,
                        channel_id,
                        display_name,
                        description,
                    },
                }
            }
            Kind::Commands => {
                let offered = |text: String| {
                    if self.autocomplete {
                        text
                    } else {
                        String::new()
                    }
                };
                let saved = found(&loaded.commands, editing, |command| &command.id);
                // The form does not show this one, so a text of its own, set
                // elsewhere, stays. One that was the description follows it.
                let own = saved.auto_complete_desc != saved.description
                    && (saved.auto_complete || !saved.auto_complete_desc.is_empty());
                let auto_complete_desc = if own {
                    saved.auto_complete_desc.clone()
                } else {
                    description.clone()
                };
                let command = Box::new(CustomCommand {
                    team_id,
                    trigger: Self::value(&self.trigger, cx).to_lowercase(),
                    url: Self::value(&self.url, cx),
                    method: Self::choice(&self.method, cx),
                    display_name,
                    auto_complete: self.autocomplete,
                    auto_complete_desc: offered(auto_complete_desc),
                    auto_complete_hint: offered(Self::value(&self.hint, cx)),
                    description,
                    ..saved
                });
                if editing.is_some() {
                    IntegrationChange::UpdateCommand(command)
                } else {
                    IntegrationChange::CreateCommand(command)
                }
            }
            Kind::Outgoing => {
                let channel = Self::choice(&self.out_channel, cx);
                let hook = Box::new(OutgoingWebhook {
                    team_id,
                    channel_id: if channel == ANY_CHANNEL {
                        String::new()
                    } else {
                        channel
                    },
                    trigger_words: split_list(&Self::value(&self.words, cx)),
                    trigger_when: Self::choice(&self.when, cx).parse().unwrap_or_default(),
                    callback_urls: split_list(&Self::value(&self.callbacks, cx)),
                    content_type: Self::choice(&self.content_type, cx),
                    display_name,
                    description,
                    ..found(&loaded.outgoing, editing, |hook| &hook.id)
                });
                if editing.is_some() {
                    IntegrationChange::UpdateOutgoing(hook)
                } else {
                    IntegrationChange::CreateOutgoing(hook)
                }
            }
            Kind::Bots => {
                let username = Self::value(&self.username, cx);
                match editing.and_then(|id| loaded.bots.iter().find(|bot| bot.user_id == id)) {
                    Some(bot) => IntegrationChange::UpdateBot {
                        team_id,
                        bot: Box::new(Bot {
                            username,
                            display_name,
                            description,
                            ..bot.clone()
                        }),
                    },
                    None => IntegrationChange::CreateBot {
                        team_id,
                        username,
                        display_name,
                        description,
                    },
                }
            }
            Kind::Apps => {
                let app = Box::new(OAuthApp {
                    name: display_name,
                    description,
                    homepage: Self::value(&self.homepage, cx),
                    icon_url: Self::value(&self.icon, cx),
                    callback_urls: split_list(&Self::value(&self.callbacks, cx)),
                    is_trusted: self.trusted,
                    ..found(&loaded.apps, editing, |app| &app.id)
                });
                if editing.is_some() {
                    IntegrationChange::UpdateApp { team_id, app }
                } else {
                    IntegrationChange::CreateApp { team_id, app }
                }
            }
            Kind::Connections => {
                let connection = self.typed_connection(cx);
                if editing.is_some() {
                    IntegrationChange::UpdateConnection {
                        team_id,
                        connection,
                    }
                } else {
                    IntegrationChange::CreateConnection {
                        team_id,
                        connection,
                    }
                }
            }
        };
        self.making_token = false;
        self.mode = Mode::Saving;
        self.error = None;
        cx.emit(Request::ChangeIntegration(change));
        cx.notify();
    }

    fn delete(&mut self, id: String, cx: &mut Context<Self>) {
        if self.confirm_delete.as_deref() != Some(id.as_str()) {
            self.confirm_delete = Some(id);
            self.confirm_secret = None;
            cx.notify();
            return;
        }
        self.confirm_delete = None;
        self.refocus = true;
        let team_id = self.team_id.clone();
        cx.emit(Request::ChangeIntegration(match self.kind {
            Kind::Webhooks => IntegrationChange::DeleteWebhook {
                team_id,
                hook_id: id,
            },
            Kind::Outgoing => IntegrationChange::DeleteOutgoing {
                team_id,
                hook_id: id,
            },
            Kind::Commands => IntegrationChange::DeleteCommand {
                team_id,
                command_id: id,
            },
            // A bot is disabled, not deleted, as in the webapp.
            Kind::Bots => IntegrationChange::SetBotActive {
                team_id,
                user_id: id,
                active: false,
            },
            Kind::Apps => IntegrationChange::DeleteApp {
                team_id,
                app_id: id,
            },
            Kind::Connections => IntegrationChange::DeleteConnection {
                team_id,
                connection_id: id,
            },
        }));
        cx.notify();
    }

    fn hook_url(&self, hook_id: &str) -> String {
        format!("{}/hooks/{hook_id}", self.server)
    }

    fn channel_name(&self, channel_id: &str) -> SharedString {
        self.channels
            .iter()
            .find(|(id, _)| id.as_ref() == channel_id)
            .map_or_else(
                || t!("integrations-channel-unknown"),
                |(_, name)| name.clone(),
            )
    }

    fn row(
        &self,
        id: String,
        title: SharedString,
        detail: SharedString,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = UiTheme::read(cx).clone();
        let confirming = self.confirm_delete.as_deref() == Some(id.as_str());
        let bot = self.kind == Kind::Bots;
        let app = self.kind == Kind::Apps;
        let renewing = app && self.confirm_secret.as_deref() == Some(id.as_str());
        let detail = if renewing {
            t!("integrations-new-secret-ask")
        } else {
            detail
        };
        let kept = id.clone();
        let secreted = id.clone();
        let deleted = id.clone();
        let edited = id.clone();
        let tokened = id.clone();
        let enabled = id.clone();
        style::row(&theme, 3.)
            .id(id!("integrations.row.{id}"))
            .min_h(scaled(&theme, metrics::ROW_HEIGHT + 12.))
            .py(theme.space(1.5))
            .child(
                div()
                    .flex_shrink_0()
                    .size(scaled(&theme, 28.))
                    .rounded(theme.radius.md)
                    .bg(theme.colors.muted)
                    .centered()
                    .child(muted_icon(
                        match self.kind {
                            Kind::Webhooks => LucideIcon::Webhook,
                            Kind::Outgoing => LucideIcon::Send,
                            Kind::Commands => LucideIcon::SquareSlash,
                            Kind::Bots => LucideIcon::Bot,
                            Kind::Apps => LucideIcon::KeyRound,
                            Kind::Connections => LucideIcon::Link,
                        },
                        15.,
                        &theme,
                    )),
            )
            .child(
                v_flex()
                    .fill_w()
                    .child(
                        div()
                            .truncate()
                            .text(style::UI, theme.colors.foreground, &theme)
                            .child(title),
                    )
                    .child(div().truncate().muted(&theme).child(detail)),
            )
            .when(disabled, |row| {
                row.child(
                    ghost_sm(id!("integrations.enable.{id}"), t!("integrations-enable")).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.set_bot_active(enabled.clone(), true, cx)
                        }),
                    ),
                )
            })
            .when(bot && !disabled && !confirming, |row| {
                row.child(
                    ghost_sm(id!("integrations.token.{id}"), t!("integrations-add-token"))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.make_token(tokened.clone(), cx)),
                        ),
                )
            })
            .when(renewing, |row| {
                row.child(
                    ghost_sm(
                        id!("integrations.keep-secret.{kept}"),
                        t!("integrations-keep"),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.confirm_secret = None;
                        cx.notify();
                    })),
                )
            })
            .when(app && !confirming, |row| {
                row.child(
                    Button::new(id!("integrations.secret.{id}"))
                        .variant(if renewing {
                            ButtonVariant::Destructive
                        } else {
                            ButtonVariant::Ghost
                        })
                        .size(ButtonSize::Sm)
                        .label(if renewing {
                            t!("integrations-new-secret-confirm")
                        } else {
                            t!("integrations-new-secret")
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.regenerate_secret(secreted.clone(), cx)
                        })),
                )
            })
            .when(!disabled && !confirming && !renewing, |row| {
                row.child(
                    ghost_sm(id!("integrations.edit.{id}"), t!("integrations-edit")).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.start_form(Some(edited.clone()), window, cx)
                        }),
                    ),
                )
            })
            .when(confirming, |row| {
                row.child(
                    ghost_sm(id!("integrations.keep.{id}"), t!("integrations-keep")).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.confirm_delete = None;
                            cx.notify();
                        }),
                    ),
                )
            })
            .when(!disabled && !renewing, |row| {
                row.child(
                    Button::new(id!("integrations.delete.{id}"))
                        .variant(if confirming {
                            ButtonVariant::Destructive
                        } else {
                            ButtonVariant::Ghost
                        })
                        .size(ButtonSize::Sm)
                        .label(match (confirming, bot) {
                            (true, true) => t!("integrations-disable-confirm"),
                            (true, false) => t!("integrations-delete-confirm"),
                            (false, true) => t!("integrations-disable"),
                            (false, false) => t!("integrations-delete"),
                        })
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.delete(deleted.clone(), cx)),
                        ),
                )
            })
    }

    fn list(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        let named = |name: &str| match name {
            "" => t!("integrations-untitled"),
            name => name.to_owned().into(),
        };
        // Each one's id, title, detail and whether it is off.
        let rows: Vec<(String, SharedString, SharedString, bool)> = match (&self.loaded, self.kind)
        {
            (None, _) => Vec::new(),
            (Some(loaded), Kind::Webhooks) => loaded
                .hooks
                .iter()
                .filter(|hook| hook.delete_at == 0)
                .map(|hook| {
                    let title = named(&hook.display_name);
                    let channel = self.channel_name(&hook.channel_id);
                    let detail = if hook.description.is_empty() {
                        t!("integrations-hook-detail", channel = channel.to_string())
                    } else {
                        t!(
                            "integrations-hook-detail-described",
                            channel = channel.to_string(),
                            description = hook.description.clone()
                        )
                    };
                    (hook.id.clone(), title, detail, false)
                })
                .collect(),
            (Some(loaded), Kind::Outgoing) => loaded
                .outgoing
                .iter()
                .filter(|hook| hook.delete_at == 0)
                .map(|hook| {
                    let title = named(&hook.display_name);
                    let words = hook.trigger_words.join(", ");
                    let detail = match (hook.channel_id.is_empty(), words.is_empty()) {
                        (true, _) => t!("integrations-outgoing-detail-any", words = words),
                        (false, true) => t!(
                            "integrations-outgoing-detail-all",
                            channel = self.channel_name(&hook.channel_id).to_string()
                        ),
                        (false, false) => t!(
                            "integrations-outgoing-detail",
                            channel = self.channel_name(&hook.channel_id).to_string(),
                            words = words
                        ),
                    };
                    (hook.id.clone(), title, detail, false)
                })
                .collect(),
            (Some(loaded), Kind::Commands) => loaded
                .commands
                .iter()
                .filter(|command| command.delete_at == 0)
                .map(|command| {
                    let title: SharedString = if command.display_name.is_empty() {
                        format!("/{}", command.trigger).into()
                    } else {
                        format!("/{} · {}", command.trigger, command.display_name).into()
                    };
                    let detail: SharedString = if command.description.is_empty() {
                        command.url.clone().into()
                    } else {
                        command.description.clone().into()
                    };
                    (command.id.clone(), title, detail, false)
                })
                .collect(),
            (Some(loaded), Kind::Bots) => {
                // Enabled bots first, as the webapp lists them.
                let mut bots: Vec<&Bot> = loaded.bots.iter().collect();
                bots.sort_by_key(|bot| (bot.delete_at != 0, bot.username.clone()));
                bots.into_iter()
                    .map(|bot| {
                        let title: SharedString = if bot.display_name.is_empty() {
                            format!("@{}", bot.username).into()
                        } else {
                            format!("{} · @{}", bot.display_name, bot.username).into()
                        };
                        let disabled = bot.delete_at != 0;
                        let detail: SharedString = match (disabled, bot.description.is_empty()) {
                            (true, _) => t!("integrations-bot-disabled"),
                            (false, true) => t!("integrations-bot-detail"),
                            (false, false) => bot.description.clone().into(),
                        };
                        (bot.user_id.clone(), title, detail, disabled)
                    })
                    .collect()
            }
            (Some(loaded), Kind::Apps) => loaded
                .apps
                .iter()
                .map(|app| {
                    let title: SharedString = if app.is_trusted {
                        t!("integrations-app-trusted", name = app.name.clone())
                    } else {
                        app.name.clone().into()
                    };
                    let detail = t!("integrations-app-detail", id = app.id.clone());
                    (app.id.clone(), title, detail, false)
                })
                .collect(),
            (Some(loaded), Kind::Connections) => loaded
                .connections
                .iter()
                .map(|connection| {
                    let detail = t!(
                        "integrations-connection-detail",
                        url = connection.oauth_token_url.clone(),
                        audiences = connection.audiences.join(", ")
                    );
                    (
                        connection.id.clone(),
                        connection.name.clone().into(),
                        detail,
                        false,
                    )
                })
                .collect(),
        };
        let empty = match (&self.loaded, rows.is_empty(), self.kind) {
            // The error says why nothing shows.
            _ if self.error.is_some() => None,
            (None, ..) => Some(t!("integrations-loading")),
            (_, false, _) => None,
            (Some(_), true, Kind::Webhooks) => Some(t!("integrations-no-hooks")),
            (Some(_), true, Kind::Outgoing) => Some(t!("integrations-no-outgoing")),
            (Some(_), true, Kind::Commands) => Some(t!("integrations-no-commands")),
            (Some(_), true, Kind::Bots) => Some(t!("integrations-no-bots")),
            (Some(_), true, Kind::Apps) => Some(t!("integrations-no-apps")),
            (Some(_), true, Kind::Connections) => Some(t!("integrations-no-connections")),
        };
        if let Some(empty) = empty {
            return div()
                .id("integrations.list")
                .child(style::empty_list(empty, &theme))
                .into_any_element();
        }
        let list = list_for(&self.list, self.kind, rows.len());
        let max_h = scaled(&theme, (metrics::ROW_HEIGHT + 12.) * 7.);
        // Seven rows fit: they stand closer than in a list of a few.
        let height = (max_h / rows.len() as f32).max(max_h / 7.);
        let row = cx.processor(move |this: &mut Self, index: usize, _, cx| {
            let (id, title, detail, off) = rows.get(index)?.clone();
            let row = this.row(id, title, detail, off, cx).max_h(height);
            Some(row.into_any_element())
        });
        short_list("integrations.list", &list, max_h, px(0.), row).into_any_element()
    }

    fn form(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        let name = Field::new("integrations.name", &self.name).label(t!("integrations-name"));
        let description = Field::new("integrations.description", &self.description)
            .label(t!("integrations-description"));
        let body = col(&theme, 3.);
        // A problem shows once Save was tried.
        let tried = |problem: Option<SharedString>| problem.filter(|_| self.tried);
        match self.kind {
            Kind::Webhooks => {
                let channel = Field::from_control(
                    "integrations.channel",
                    Select::new(&self.channel)
                        .aria_label(t!("integrations-channel"))
                        .placeholder(t!("integrations-channel-placeholder")),
                )
                .label(t!("integrations-channel"));
                let missing = self.channel.read(cx).value().is_none();
                let problem = missing.then(|| t!("integrations-channel-missing"));
                let channel = noted(channel, tried(problem), None);
                body.child(name)
                    .child(description)
                    .child(channel)
                    .into_any_element()
            }
            Kind::Outgoing => {
                let channel = pick(
                    "integrations.out-channel",
                    &self.out_channel,
                    t!("integrations-channel"),
                );
                let words =
                    Field::new("integrations.words", &self.words).label(t!("integrations-words"));
                let words = noted(
                    words,
                    tried(self.words_problem(cx)),
                    Some(t!("integrations-words-hint")),
                );
                let when = pick("integrations.when", &self.when, t!("integrations-when"));
                let callbacks = Field::new("integrations.callbacks", &self.callbacks)
                    .label(t!("integrations-callbacks"));
                let callbacks = noted(
                    callbacks,
                    tried(callbacks_problem(&split_list(&Self::value(
                        &self.callbacks,
                        cx,
                    )))),
                    Some(t!("integrations-callbacks-hint")),
                );
                let content_type = pick(
                    "integrations.content-type",
                    &self.content_type,
                    t!("integrations-content-type"),
                );
                body.child(name)
                    .child(description)
                    .child(channel)
                    .child(words)
                    .child(when)
                    .child(callbacks)
                    .child(content_type)
                    .into_any_element()
            }
            Kind::Apps => {
                let unnamed = Self::value(&self.name, cx).is_empty();
                let name = noted(
                    Field::new("integrations.name", &self.name).label(t!("integrations-app-name")),
                    tried(unnamed.then(|| t!("integrations-app-name-missing"))),
                    None,
                );
                let homepage = noted(
                    Field::new("integrations.homepage", &self.homepage)
                        .label(t!("integrations-homepage")),
                    tried(url_problem(&Self::value(&self.homepage, cx))),
                    None,
                );
                let icon = Field::new("integrations.icon", &self.icon)
                    .label(t!("integrations-icon"))
                    .description(t!("integrations-icon-hint"));
                let callbacks = Field::new("integrations.callbacks", &self.callbacks)
                    .label(t!("integrations-app-callbacks"));
                let callbacks = noted(
                    callbacks,
                    tried(callbacks_problem(&split_list(&Self::value(
                        &self.callbacks,
                        cx,
                    )))),
                    Some(t!("integrations-app-callbacks-hint")),
                );
                let trusted = style::row(&theme, 2.)
                    .child(
                        Checkbox::new("integrations.trusted")
                            .checked(self.trusted)
                            .aria_label(t!("integrations-trusted"))
                            .on_change(cx.listener(move |this, &next, _, cx| {
                                this.trusted = next;
                                cx.notify();
                            })),
                    )
                    .child(
                        v_flex()
                            .child(
                                div()
                                    .text(style::UI, theme.colors.foreground, &theme)
                                    .child(t!("integrations-trusted")),
                            )
                            .child(div().muted(&theme).child(t!("integrations-trusted-hint"))),
                    );
                body.child(name)
                    .child(description)
                    .child(homepage)
                    .child(icon)
                    .child(callbacks)
                    .when(self.may_trust, |body| body.child(trusted))
                    .into_any_element()
            }
            Kind::Connections => {
                let [
                    name_problem,
                    id_problem,
                    secret_problem,
                    url_problem,
                    user_problem,
                    password_problem,
                    audiences_problem,
                ] = self.connection_problems(cx).map(tried);
                let editing = self.editing.is_some();
                let kept = || editing.then(|| t!("integrations-keep-secret"));
                let name = noted(
                    Field::new("integrations.name", &self.name).label(t!("integrations-name")),
                    name_problem,
                    None,
                );
                let client_id = noted(
                    Field::new("integrations.client-id", &self.client_id)
                        .label(t!("integrations-client-id")),
                    id_problem,
                    None,
                );
                let client_secret = Field::new("integrations.client-secret", &self.client_secret)
                    .label(t!("integrations-client-secret"));
                let client_secret = noted(client_secret, secret_problem, kept());
                let token_url = noted(
                    Field::new("integrations.token-url", &self.token_url)
                        .label(t!("integrations-token-url")),
                    url_problem,
                    None,
                );
                let grant = pick("integrations.grant", &self.grant, t!("integrations-grant"));
                let password = Self::choice(&self.grant, cx) == PASSWORD_GRANT;
                let grant_user = noted(
                    Field::new("integrations.grant-user", &self.grant_user)
                        .label(t!("integrations-grant-user")),
                    user_problem,
                    None,
                );
                let grant_password =
                    Field::new("integrations.grant-password", &self.grant_password)
                        .label(t!("integrations-grant-password-label"));
                let grant_password = noted(grant_password, password_problem, kept());
                let audiences = Field::new("integrations.audiences", &self.audiences)
                    .label(t!("integrations-audiences"));
                let audiences = noted(
                    audiences,
                    audiences_problem,
                    Some(t!("integrations-audiences-hint")),
                );
                body.child(name)
                    .child(client_id)
                    .child(client_secret)
                    .child(token_url)
                    .child(grant)
                    .when(password, |body| {
                        body.child(grant_user).child(grant_password)
                    })
                    .child(audiences)
                    .child(self.check_row(cx))
                    .into_any_element()
            }
            Kind::Bots => {
                let username_now = Self::value(&self.username, cx);
                let username = Field::new("integrations.username", &self.username)
                    .label(t!("integrations-username"));
                let problem = username_problem(&username_now)
                    .filter(|_| self.tried || !username_now.is_empty());
                let username = noted(username, problem, Some(t!("integrations-username-hint")));
                body.child(username)
                    .child(name)
                    .child(description)
                    .into_any_element()
            }
            Kind::Commands => {
                let trigger_now = Self::value(&self.trigger, cx);
                let url_now = Self::value(&self.url, cx);
                let trigger = Field::new("integrations.trigger", &self.trigger)
                    .label(t!("integrations-trigger"));
                let problem =
                    trigger_problem(&trigger_now).filter(|_| self.tried || !trigger_now.is_empty());
                let trigger = noted(trigger, problem, Some(t!("integrations-trigger-hint")));
                let url = Field::new("integrations.url", &self.url).label(t!("integrations-url"));
                let url = noted(
                    url,
                    tried(url_problem(&url_now)),
                    Some(t!("integrations-url-hint")),
                );
                let method = pick(
                    "integrations.method",
                    &self.method,
                    t!("integrations-method"),
                );
                let autocomplete = style::row(&theme, 2.)
                    .child(
                        Checkbox::new("integrations.autocomplete")
                            .checked(self.autocomplete)
                            .aria_label(t!("integrations-autocomplete"))
                            .on_change(cx.listener(move |this, &next, _, cx| {
                                this.autocomplete = next;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text(style::UI, theme.colors.foreground, &theme)
                            .child(t!("integrations-autocomplete")),
                    );
                body.child(trigger)
                    .child(url)
                    .child(method)
                    .child(name)
                    .child(description)
                    .child(autocomplete)
                    .when(self.autocomplete, |body| {
                        body.child(
                            Field::new("integrations.hint", &self.hint)
                                .label(t!("integrations-hint")),
                        )
                    })
                    .into_any_element()
            }
        }
    }

    /// Validate connection, and what the token service said.
    fn check_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let (note, color) = match self.check {
            Check::NotYet => (None, theme.colors.muted_foreground),
            Check::Checking => (
                Some(t!("integrations-validating")),
                theme.colors.muted_foreground,
            ),
            Check::Works => (Some(t!("integrations-validated")), theme.colors.foreground),
            Check::Failed => (
                Some(t!("integrations-validate-failed")),
                theme.colors.destructive,
            ),
        };
        style::row(&theme, 3.)
            .child(
                outline_sm("integrations.validate", t!("integrations-validate"))
                    .disabled(self.check == Check::Checking || self.mode == Mode::Saving)
                    .on_click(cx.listener(|this, _, _, cx| this.validate(cx))),
            )
            .when(self.check == Check::Works, |row| {
                row.child(glyph(
                    LucideIcon::CircleCheck,
                    15.,
                    theme.colors.foreground,
                    &theme,
                ))
            })
            .when_some(note, |row, note| {
                row.child(div().text(style::META, color, &theme).child(note))
            })
    }

    fn created(&self, id: &str, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        let loaded = self.loaded.clone().unwrap_or_default();
        if self.kind == Kind::Bots {
            let username = found(&loaded.bots, Some(id), |bot| &bot.user_id).username;
            let user_id = id.to_owned();
            return col(&theme, 3.)
                .child(
                    div()
                        .text(style::UI, theme.colors.foreground, &theme)
                        .child(t!("integrations-bot-created", username = username)),
                )
                .child(div().flex().child(
                    outline("integrations.bot-token", t!("integrations-add-token")).on_click(
                        cx.listener(move |this, _, _, cx| this.make_token(user_id.clone(), cx)),
                    ),
                ))
                .into_any_element();
        }
        let (note, secret) = match self.kind {
            Kind::Bots | Kind::Apps | Kind::Connections => (SharedString::default(), String::new()),
            Kind::Webhooks => (t!("integrations-hook-created"), self.hook_url(id)),
            Kind::Commands => (
                t!("integrations-command-created"),
                found(&loaded.commands, Some(id), |command| &command.id).token,
            ),
            Kind::Outgoing => (
                t!("integrations-outgoing-created"),
                found(&loaded.outgoing, Some(id), |hook| &hook.id).token,
            ),
        };
        self.secret_view(note, secret, cx)
    }

    fn secret_view(
        &self,
        note: SharedString,
        secret: String,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        let copy = secret.clone();
        col(&theme, 2.)
            .child(
                div()
                    .text(style::UI, theme.colors.foreground, &theme)
                    .child(note),
            )
            .child(
                div()
                    .id("integrations.secret")
                    .px(theme.space(3.))
                    .py(theme.space(2.))
                    .rounded(theme.radius.md)
                    .bg(theme.colors.muted)
                    .font_family(theme.fonts.mono.clone())
                    .text(style::META, theme.colors.foreground, &theme)
                    .child(secret),
            )
            .child(
                div().flex().child(
                    outline(
                        "integrations.copy",
                        if self.copied {
                            t!("integrations-copied")
                        } else {
                            t!("integrations-copy")
                        },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                        this.copied = true;
                        cx.notify();
                    })),
                ),
            )
            .into_any_element()
    }

    fn title(&self) -> (SharedString, SharedString) {
        let [add, edit, text, made] = self.kind.words();
        match self.mode {
            Mode::List => (
                t!("integrations-title"),
                t!("integrations-description-text"),
            ),
            Mode::Form | Mode::Saving if !self.making_token => {
                (if self.editing.is_some() { edit } else { add }, text)
            }
            Mode::Created(_) | Mode::AppMade { .. } => (add, made),
            _ if self.kind == Kind::Apps => (
                t!("integrations-new-secret"),
                t!("integrations-new-secret-text"),
            ),
            _ => (t!("integrations-add-token"), t!("integrations-token-text")),
        }
    }
}

impl Render for IntegrationsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if self.focus_first {
            self.focus_first = false;
            let first = match self.kind {
                Kind::Webhooks | Kind::Outgoing => &self.name,
                Kind::Commands => &self.trigger,
                Kind::Bots => &self.username,
                Kind::Apps | Kind::Connections => &self.name,
            };
            first.focus_soon(window, cx);
        } else if self.refocus {
            self.refocus = false;
            let focus = self.focus.clone();
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
        let (title, description) = self.title();
        let body = match &self.mode {
            Mode::List => self.list(cx),
            Mode::Saving if self.making_token => div()
                .text(style::UI, theme.colors.muted_foreground, &theme)
                .child(t!("integrations-loading"))
                .into_any_element(),
            Mode::Form | Mode::Saving => self.form(cx),
            Mode::Created(id) => self.created(id, cx),
            Mode::Secret(token) => {
                let note = if self.kind == Kind::Apps {
                    t!("integrations-secret-created")
                } else {
                    t!("integrations-token-created")
                };
                self.secret_view(note, token.clone(), cx)
            }
            Mode::AppMade { id, secret } => {
                self.secret_view(t!("integrations-app-made", id = id), secret.clone(), cx)
            }
        };
        let footer = style::row(&theme, 2.);
        let footer = match &self.mode {
            Mode::List => footer
                .child(
                    outline("integrations.add", self.kind.words()[0].clone()).on_click(
                        cx.listener(|this, _, window, cx| this.start_form(None, window, cx)),
                    ),
                )
                .child(div().flex_1())
                .child(
                    outline("integrations.close", t!("team-members-close"))
                        .on_click(closes(&self.handle)),
                ),
            Mode::Form | Mode::Saving => footer
                .child(div().flex_1())
                .child(
                    outline("integrations.cancel", t!("group-editor-cancel")).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.mode = Mode::List;
                            this.error = None;
                            this.refocus = true;
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    primary("integrations.save", t!("integrations-save"))
                        .disabled(self.mode == Mode::Saving || self.check == Check::Checking)
                        .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                ),
            Mode::Created(_) | Mode::Secret(_) | Mode::AppMade { .. } => {
                footer.child(div().flex_1()).child(
                    primary("integrations.done", t!("integrations-done")).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.mode = Mode::List;
                            this.refocus = true;
                            cx.notify();
                        },
                    )),
                )
            }
        };
        let tabs = Kind::available(cx).into_iter().fold(
            Tabs::new("integrations.tabs")
                .aria_label(t!("integrations-title"))
                .selected(self.kind.id()),
            |tabs, kind| {
                tabs.item(Tab::new(
                    id!("integrations.tabs.{}", kind.id()),
                    kind.id(),
                    match kind {
                        Kind::Webhooks => t!("integrations-hooks"),
                        Kind::Outgoing => t!("integrations-outgoing"),
                        Kind::Commands => t!("integrations-commands"),
                        Kind::Bots => t!("integrations-bots"),
                        Kind::Apps => t!("integrations-apps"),
                        Kind::Connections => t!("integrations-connections"),
                    },
                ))
            },
        );
        col(&theme, 4.)
            .track_focus(&self.focus)
            .child(crate::style::heading(
                &theme,
                "integrations",
                title,
                description,
                cx,
            ))
            .when(self.mode == Mode::List, |column| {
                column.child(tabs.on_change(cx.listener(
                    move |this, value: &SharedString, _, cx| {
                        this.kind = Kind::available(cx)
                            .into_iter()
                            .find(|kind| kind.id() == value.as_ref())
                            .unwrap_or(this.kind);
                        this.confirm_delete = None;
                        this.confirm_secret = None;
                        cx.notify();
                    },
                )))
            })
            .when_some(self.error.clone(), |column, error| {
                column.child(
                    div()
                        .text(style::META, theme.colors.destructive, &theme)
                        .child(error),
                )
            })
            .child(body)
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triggers_are_one_plain_word() {
        assert!(trigger_problem("deploy").is_none());
        assert!(trigger_problem("").is_some());
        assert!(trigger_problem("/deploy").is_some());
        assert!(trigger_problem("deploy now").is_some());
        assert!(trigger_problem(&"x".repeat(TRIGGER_MAX + 1)).is_some());
    }

    #[test]
    fn command_urls_are_web_addresses() {
        assert!(url_problem("https://ci.example.com/hook").is_none());
        assert!(url_problem("http://10.0.0.2:8080").is_none());
        assert!(url_problem("ci.example.com").is_some());
        assert!(url_problem("https://").is_some());
    }

    #[test]
    fn lists_split_on_commas_and_spaces() {
        assert_eq!(
            split_list("build, deploy  ship,,"),
            vec!["build", "deploy", "ship"]
        );
        assert!(callbacks_problem(&split_list("")).is_some());
        assert!(callbacks_problem(&split_list("https://a.example https://b.example")).is_none());
        assert!(callbacks_problem(&split_list("https://a.example b.example")).is_some());
    }

    #[gpui_kit::test]
    fn a_list_that_did_not_load_keeps_what_it_had(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::init_for_tests);
        let window = cx.add_window(IntegrationsView::new);
        let view = window.root(cx).unwrap();
        let command = |id: &str| CustomCommand {
            id: id.into(),
            ..CustomCommand::default()
        };
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                let first = Integrations {
                    commands: Arc::from([command("a")]),
                    ..Integrations::default()
                };
                view.set(Ok(Arc::new(first.clone())), cx);
                assert!(view.error.is_none());
                let made = Integrations {
                    commands: Arc::from([command("b")]),
                    failed: Some("Busy.".into()),
                    ..Integrations::default()
                };
                view.set(Ok(Arc::new(made)), cx);
                assert!(view.error.as_ref().unwrap().contains("Busy."));
                let commands = &view.loaded.as_ref().unwrap().commands;
                let ids: Vec<_> = commands.iter().map(|one| one.id.as_str()).collect();
                assert_eq!(ids, ["a", "b"]);
                view.set(Ok(Arc::new(first)), cx);
                assert!(view.error.is_none());
                assert_eq!(view.loaded.as_ref().unwrap().commands.len(), 1);
            })
        });
    }

    /// The form has no field for the autocomplete description. One set
    /// elsewhere stays; one that is the description follows it.
    #[gpui_kit::test]
    fn editing_a_command_keeps_its_own_autocomplete_description(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::init_for_tests);
        let window = cx.add_window(IntegrationsView::new);
        let view = window.root(cx).unwrap();
        let saved = std::rc::Rc::new(std::cell::RefCell::new(None));
        cx.update(|cx| {
            let saved = saved.clone();
            cx.subscribe(&view, move |_, event: &Request, _| {
                if let Request::ChangeIntegration(IntegrationChange::UpdateCommand(command)) = event
                {
                    saved.replace(Some(command.auto_complete_desc.clone()));
                }
            })
            .detach();
        });
        for (offered, desc, expected) in [
            (true, "Ship a branch", "Ship a branch"),
            (true, "Deploys", "Deploys to staging"),
            (false, "", "Deploys to staging"),
        ] {
            let command = CustomCommand {
                id: "a".into(),
                trigger: "deploy".into(),
                url: "https://ci.example.com".into(),
                description: "Deploys".into(),
                auto_complete: offered,
                auto_complete_desc: desc.into(),
                ..CustomCommand::default()
            };
            window
                .update(cx, |view, window, cx| {
                    view.kind = Kind::Commands;
                    view.loaded = Some(Arc::new(Integrations {
                        commands: Arc::from([command]),
                        ..Integrations::default()
                    }));
                    view.start_form(Some("a".into()), window, cx);
                    view.description
                        .set_text("Deploys to staging".to_owned(), window, cx);
                    view.autocomplete = true;
                    view.save(cx);
                })
                .unwrap();
            assert_eq!(saved.take().as_deref(), Some(expected), "{desc:?}");
        }
    }

    /// The answer to Validate could not be told from the answer to a save.
    #[gpui_kit::test]
    fn a_connection_is_not_saved_while_it_is_validated(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::init_for_tests);
        let window = cx.add_window(IntegrationsView::new);
        let changes = std::rc::Rc::new(std::cell::Cell::new(0));
        window
            .update(cx, |view, window, cx| {
                let changes = changes.clone();
                cx.subscribe_self(move |_, event: &Request, _| {
                    if let Request::ChangeIntegration(_) = event {
                        changes.set(changes.get() + 1);
                    }
                })
                .detach();
                view.kind = Kind::Connections;
                view.start_form(None, window, cx);
                for (input, text) in [
                    (&view.name, "Tracker"),
                    (&view.client_id, "matty"),
                    (&view.client_secret, "secret"),
                    (&view.token_url, "https://auth.example.com/token"),
                    (&view.audiences, "https://tracker.example.com"),
                ] {
                    input.set_text(text, window, cx);
                }
                view.validate(cx);
                assert!(view.check == Check::Checking);
                view.save(cx);
                assert!(view.mode == Mode::Form);
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(changes.get(), 1, "only the check was asked for");
        window
            .update(cx, |view, _, cx| {
                let checked = Integrations {
                    validated: true,
                    ..Default::default()
                };
                view.set(Ok(Arc::new(checked)), cx);
                view.save(cx);
                assert!(view.mode == Mode::Saving);
            })
            .unwrap();
    }

    /// New secret asks first: the old secret dies at once (#2145).
    #[gpui_kit::test]
    fn a_new_secret_is_asked_for_twice(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::init_for_tests);
        let window = cx.add_window(IntegrationsView::new);
        let view = window.root(cx).unwrap();
        let asked = std::rc::Rc::new(std::cell::Cell::new(0));
        cx.update(|cx| {
            let asked = asked.clone();
            cx.subscribe(&view, move |_, event: &Request, _| {
                if let Request::ChangeIntegration(IntegrationChange::RegenerateAppSecret {
                    ..
                }) = event
                {
                    asked.set(asked.get() + 1);
                }
            })
            .detach();
        });
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                view.kind = Kind::Apps;
                view.regenerate_secret("app".into(), cx);
                assert_eq!(view.confirm_secret.as_deref(), Some("app"));
            })
        });
        assert_eq!(asked.get(), 0, "one press only asks");
        cx.update(|cx| {
            view.update(cx, |view, cx| view.regenerate_secret("app".into(), cx));
        });
        assert_eq!(asked.get(), 1);
    }

    /// Two hundred bots, the most the server is asked for, cost a frame what
    /// is in sight.
    #[gpui_kit::test]
    fn a_long_list_builds_only_the_rows_in_sight(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestQueryExt as _;
        cx.update(crate::init_for_tests);
        let (view, cx) = cx.add_window_view(IntegrationsView::new);
        let bots = (0..200).map(|index| Bot {
            user_id: format!("b{index}"),
            username: format!("bot{index}"),
            ..Default::default()
        });
        let bots = bots.collect();
        view.update(cx, |view, cx| {
            view.kind = Kind::Bots;
            view.loaded = Some(Arc::new(Integrations {
                bots,
                ..Default::default()
            }));
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let built = cx.update(|window, _| {
            let elements = window.elements().into_iter();
            let rows = elements.filter(|element| {
                matches!(element.path().last(), Some(gpui_kit::ElementId::Name(name))
                    if name.starts_with("integrations.delete.b"))
            });
            rows.count()
        });
        assert_eq!(built, 7);
    }
}
