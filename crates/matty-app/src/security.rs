//! "Security" (#964): change the password, multi-factor authentication,
//! personal access tokens, and the devices signed in to the account, as the
//! web app's Profile > Security.

mod expiry;

use std::sync::Arc;

use base64::Engine as _;
use gpui_kit::base::v_flex;
use gpui_kit::{
    AppContext as _, Context, Div, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Rgba, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window, div, prelude::FluentBuilder as _,
};
use matty_api::{
    AccessToken, MfaSecret,
    models::{OAuthApp, Session},
};

use crate::fields::{FocusSoon as _, TextEntity as _};
use crate::style::{
    self, TypeStyleExt as _, closes, col, ghost, ghost_sm, id, outline, outline_sm, primary, row,
};
use crate::t;
use crate::ui::theme::locale::DirectionalStyled as _;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    dialog::{DialogHandle, dialog, dialog_description, dialog_popup, dialog_title},
    field::Field,
    input::{InputEvent, InputState},
    theme::UiTheme,
};
use matty_model::tokens;
use matty_sync::Request;

/// Where Deactivate account stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Deactivation {
    #[default]
    Idle,
    /// Asking "Deactivate your account?".
    Confirming,
    /// With the server.
    Busy,
    /// The server refused, and said why.
    Failed(SharedString),
}

/// Personal access tokens, as the Security dialog shows them.
#[derive(Default)]
struct Tokens {
    /// `None` until the server answers.
    list: Option<Arc<[AccessToken]>>,
    /// The form for a secret that is up.
    form: Option<TokenForm>,
    /// The token just made: its secret shows this once.
    created: Option<Arc<AccessToken>>,
    /// The token whose Delete waits for a second click.
    confirm_delete: Option<String>,
    /// Why the server refused the last change.
    error: Option<SharedString>,
    busy: bool,
}

/// What a personal access token's form makes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum TokenForm {
    /// A new token.
    New,
    /// A new secret for the token with this id.
    Again(String),
}

/// Where multi-factor authentication stands, as the Security dialog shows
/// it (#1049).
#[derive(Clone)]
enum Mfa {
    Off,
    /// Waiting for the server's secret.
    Starting,
    /// The secret and its QR code, until a code from the app confirms it.
    SettingUp {
        secret: Arc<MfaSecret>,
        qr: Option<Arc<gpui_kit::Image>>,
    },
    On,
}

impl EventEmitter<Request> for SecurityView {}

pub struct SecurityView {
    dialog: DialogHandle,
    current: Entity<InputState>,
    new: Entity<InputState>,
    confirm: Entity<InputState>,
    /// Whether the account signs in with a password Mattermost keeps.
    password: bool,
    /// The single sign-on service the account signs in through, such as
    /// `gitlab` or `ldap`; empty for a password.
    sign_in: String,
    /// When the password last changed, in milliseconds; 0 when unknown.
    password_updated: i64,
    /// `None` when the server is no OAuth 2.0 provider; `Some(None)` until
    /// it lists the apps the user authorized.
    apps: Option<Option<Arc<[OAuthApp]>>>,
    /// How the last change went: `Ok`, or the server's reason.
    result: Option<Result<(), SharedString>>,
    /// `None` until the server answers.
    sessions: Option<Arc<[Session]>>,
    /// `None` when the server or the account has no multi-factor
    /// authentication to offer.
    mfa: Option<Mfa>,
    /// Whether the server requires it to stay on.
    mfa_required: bool,
    mfa_code: Entity<InputState>,
    /// Why the server refused the last multi-factor step.
    mfa_error: Option<SharedString>,
    /// A multi-factor step is with the server.
    mfa_busy: bool,
    /// `None` when the server or the account's roles allow no tokens.
    tokens: Option<Tokens>,
    token_description: Entity<InputState>,
    token_expiry: expiry::ExpiryPicker,
    /// How long a token may last, where the server lets them expire.
    token_days: Option<u32>,
    /// A token can be given a new secret.
    token_rotation: bool,
    deactivation: Deactivation,
    /// Only multi-factor setup shows: the server requires it before
    /// anything else works (#1284).
    mfa_only: bool,
    focus_first: bool,
    _subscriptions: Vec<Subscription>,
}

/// The server's password rules in a sentence, as the web app spells them
/// out under New password.
fn rules_text(rules: &matty_api::PasswordRules) -> SharedString {
    let length = t!("security-rule-length", min = rules.min_length);
    let parts: Vec<SharedString> = [
        (rules.lowercase, t!("security-rule-lowercase")),
        (rules.uppercase, t!("security-rule-uppercase")),
        (rules.number, t!("security-rule-number")),
        (rules.symbol, t!("security-rule-symbol")),
    ]
    .into_iter()
    .filter_map(|(on, part)| on.then_some(part))
    .collect();
    if parts.is_empty() {
        t!("security-rule-only", length = length.to_string())
    } else {
        t!(
            "security-rule-with",
            length = length.to_string(),
            parts = match parts.split_last() {
                Some((last, rest)) if !rest.is_empty() => t!(
                    "security-rule-and",
                    rest = rest.join(", "),
                    last = last.to_string()
                )
                .to_string(),
                _ => parts.join(""),
            }
        )
    }
}

/// Why the typed passwords can't be sent yet, if they can't.
fn password_problem(
    current: &str,
    new: &str,
    confirm: &str,
    rules: &matty_api::PasswordRules,
) -> Option<SharedString> {
    if current.is_empty() || new.is_empty() {
        None
    } else if !rules.accepts(new) {
        Some(t!("security-weak"))
    } else if new != confirm {
        Some(t!("security-mismatch"))
    } else if new == current {
        Some(t!("security-same"))
    } else {
        None
    }
}

/// A token by what it is for.
fn token_name(token: &AccessToken) -> SharedString {
    if token.description.is_empty() {
        t!("security-token-untitled")
    } else {
        token.description.clone().into()
    }
}

/// When a token expires, if it ever does.
fn token_expiry_line(
    token: &AccessToken,
    status: tokens::Status,
    now: &jiff::Zoned,
) -> Option<SharedString> {
    let day = tokens::expiry_day(token, now)?;
    let date = crate::clock::long_date(day, false, true);
    Some(match status {
        tokens::Status::Expired => t!("security-token-expired-on", date = date),
        tokens::Status::Active {
            days_left: Some(days),
        } => t!("security-token-expires-soon", date = date, days = days),
        _ => t!("security-token-expires-on", date = date),
    })
}

impl SecurityView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut masked = || cx.new(|cx| InputState::new(window, cx).masked(true));
        let (current, new, confirm) = (masked(), masked(), masked());
        let mfa_code = cx.new(|cx| InputState::new(window, cx));
        let token_description = cx.new(|cx| InputState::new(window, cx));
        let mut subscriptions: Vec<Subscription> =
            [&current, &new, &confirm]
                .into_iter()
                .map(|input| {
                    cx.subscribe_in(input, window, |this, _, event: &InputEvent, window, cx| {
                        match event {
                            InputEvent::PressEnter { .. } => this.change_password(window, cx),
                            _ => {
                                this.result = None;
                                cx.notify();
                            }
                        }
                    })
                })
                .collect();
        subscriptions.push(cx.subscribe_in(
            &mfa_code,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.turn_on_mfa(window, cx),
                _ => {
                    this.mfa_error = None;
                    cx.notify();
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &token_description,
            window,
            |this, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => this.submit_token(cx),
                _ => cx.notify(),
            },
        ));
        let token_expiry = expiry::ExpiryPicker::new(window, cx);
        Self {
            dialog: DialogHandle::new(false),
            current,
            new,
            confirm,
            password: true,
            sign_in: String::new(),
            password_updated: 0,
            apps: None,
            result: None,
            sessions: None,
            mfa: None,
            mfa_required: false,
            mfa_code,
            mfa_error: None,
            mfa_busy: false,
            tokens: None,
            token_description,
            token_expiry,
            token_days: None,
            token_rotation: false,
            deactivation: Deactivation::Idle,
            mfa_only: false,
            focus_first: false,
            _subscriptions: subscriptions,
        }
    }

    /// How the account signs in, as `users/me` says (#958): its single
    /// sign-on service, or when its password last changed.
    pub fn set_account(&mut self, sign_in: &str, password_updated: i64, cx: &mut Context<Self>) {
        self.sign_in = sign_in.to_owned();
        self.password_updated = password_updated;
        cx.notify();
    }

    /// Offers Authorized apps, which come in [`Self::set_apps`], when the
    /// server lets apps sign people in with their account (#958).
    pub fn set_oauth(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.apps = enabled.then_some(None);
        cx.notify();
    }

    /// What the server allows for tokens: how many days one may last (0 for
    /// no limit, `None` where they never expire), and whether one can get a
    /// new secret.
    pub fn set_token_rules(&mut self, days: Option<u32>, rotation: bool) {
        self.token_days = days;
        self.token_rotation = rotation;
    }

    pub fn set_apps(&mut self, apps: Arc<[OAuthApp]>, cx: &mut Context<Self>) {
        if self.apps.is_some() {
            self.apps = Some(Some(apps));
            cx.notify();
        }
    }

    /// Whether the dialog is open.
    pub fn is_open(&self) -> bool {
        self.dialog.is_open()
    }

    /// Opens the dialog; `password` says whether the account has a
    /// Mattermost password to change rather than single sign-on, and `mfa`
    /// whether multi-factor authentication is on and whether the server
    /// requires it, when the server offers it. `tokens` says whether the
    /// account may make personal access tokens.
    pub fn open(
        &mut self,
        password: bool,
        mfa: Option<(bool, bool)>,
        tokens: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.password = password;
        self.result = None;
        self.sessions = None;
        self.mfa = mfa
            .filter(|_| password)
            .map(|(on, _)| if on { Mfa::On } else { Mfa::Off });
        self.mfa_required = mfa.is_some_and(|(_, required)| required);
        self.mfa_error = None;
        self.mfa_busy = false;
        self.mfa_code.set_text("", window, cx);
        self.tokens = tokens.then(Tokens::default);
        self.token_description.set_text("", window, cx);
        self.deactivation = Deactivation::Idle;
        self.mfa_only = false;
        self.clear(window, cx);
        self.dialog.open(window, cx);
        self.focus_first = password;
        cx.notify();
    }

    /// Opens on multi-factor setup alone, already asking for a secret: the
    /// server refuses everything else until it is on (#1284).
    pub fn open_mfa_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open(true, Some((false, true)), false, window, cx);
        self.mfa_only = true;
        self.focus_first = false;
        self.start_mfa(cx);
    }

    pub fn set_sessions(&mut self, sessions: Arc<[Session]>, cx: &mut Context<Self>) {
        self.sessions = Some(sessions);
        cx.notify();
    }

    pub fn password_changed(
        &mut self,
        result: Result<(), SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if result.is_ok() {
            self.clear(window, cx);
        }
        self.result = Some(result);
        cx.notify();
    }

    /// How deactivating went: gone closes the dialog (the window signs
    /// out), refused says why.
    pub fn deactivated(
        &mut self,
        result: Result<(), SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(()) => {
                self.deactivation = Deactivation::Idle;
                self.dialog.close(window, cx);
            }
            Err(said) => self.deactivation = Deactivation::Failed(said),
        }
        cx.notify();
    }

    /// Deactivate account, where the server lets users do it: a button,
    /// then a warning with Cancel and Deactivate.
    fn deactivate_section(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let note = |text: SharedString, color| note(text, color, &theme);
        let asking = matches!(
            self.deactivation,
            Deactivation::Confirming | Deactivation::Busy
        );
        let busy = self.deactivation == Deactivation::Busy;
        let actions = if asking {
            div()
                .flex()
                .gap(theme.space(2.))
                .child(
                    ghost("security.deactivate.cancel", t!("word-cancel"))
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.deactivation = Deactivation::Idle;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("security.deactivate.confirm")
                        .variant(ButtonVariant::Destructive)
                        .label(t!("security-deactivate-confirm"))
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.deactivation = Deactivation::Busy;
                            cx.emit(Request::DeactivateAccount);
                            cx.notify();
                        })),
                )
        } else {
            div().flex().child(
                outline("security.deactivate", t!("security-deactivate-button")).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.deactivation = Deactivation::Confirming;
                        cx.notify();
                    }),
                ),
            )
        };
        let error = match &self.deactivation {
            Deactivation::Failed(said) => Some(note(said.clone(), theme.colors.destructive)),
            _ => None,
        };
        col(&theme, 1.)
            .child(section_heading(t!("security-deactivate"), &theme))
            .child(if asking {
                note(t!("security-deactivate-ask"), theme.colors.destructive)
            } else {
                note(
                    t!("security-deactivate-hint"),
                    theme.colors.muted_foreground,
                )
            })
            .children(error)
            .child(div().pt(theme.space(1.)).child(actions))
    }

    /// The server's new secret: shows its QR code and asks for a code.
    pub fn set_mfa_secret(
        &mut self,
        secret: Arc<MfaSecret>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.mfa, Some(Mfa::Starting)) {
            return;
        }
        let qr = base64::engine::general_purpose::STANDARD
            .decode(secret.qr_code.trim())
            .ok()
            .map(|png| Arc::new(gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, png)));
        self.mfa = Some(Mfa::SettingUp { secret, qr });
        self.mfa_busy = false;
        self.mfa_code.focus_soon(window, cx);
        cx.notify();
    }

    /// How turning multi-factor authentication on or off went: whether it
    /// is on now, or the server's reason.
    pub fn mfa_changed(
        &mut self,
        result: Result<bool, SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mfa.is_none() {
            return;
        }
        self.mfa_busy = false;
        match result {
            Ok(on) => {
                self.mfa = Some(if on { Mfa::On } else { Mfa::Off });
                self.mfa_error = None;
                self.mfa_code.set_text("", window, cx);
                // Set up as the server required: nothing more to do here.
                if on && self.mfa_only {
                    self.dialog.close(window, cx);
                }
            }
            Err(error) => {
                if matches!(self.mfa, Some(Mfa::Starting)) {
                    self.mfa = Some(Mfa::Off);
                }
                self.mfa_error = Some(error);
            }
        }
        cx.notify();
    }

    /// The tokens after a change, with the one just made; or why the
    /// server refused.
    pub fn set_tokens(
        &mut self,
        result: Result<crate::live::AccessTokens, SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tokens) = self.tokens.as_mut() else {
            return;
        };
        tokens.busy = false;
        match result {
            Ok(answer) => {
                let mut list = answer.tokens.to_vec();
                // The rest of the list may not have come with a new token.
                if answer.created.is_some() {
                    let old = tokens.list.iter().flat_map(|old| old.iter());
                    for one in old {
                        if !list.iter().any(|new| new.id == one.id) {
                            list.push(one.clone());
                        }
                    }
                }
                tokens.list = Some(list.into());
                tokens.confirm_delete = None;
                tokens.error = None;
                if let Some(created) = answer.created {
                    tokens.created = Some(created);
                    tokens.form = None;
                    self.token_description.set_text("", window, cx);
                }
            }
            Err(error) => tokens.error = Some(error),
        }
        cx.notify();
    }

    fn start_token(&mut self, form: TokenForm, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tokens) = self.tokens.as_mut() else {
            return;
        };
        let new = form == TokenForm::New;
        tokens.form = Some(form);
        tokens.created = None;
        tokens.confirm_delete = None;
        tokens.error = None;
        self.token_expiry
            .reset(self.token_days.unwrap_or_default(), window, cx);
        if new {
            self.token_description.focus_soon(window, cx);
        }
        cx.notify();
    }

    /// What the token form asks the server for, once it can.
    fn token_request(&self, cx: &gpui_kit::App) -> Option<Request> {
        let tokens = self.tokens.as_ref().filter(|tokens| !tokens.busy)?;
        let expires_at = match self.token_days {
            Some(_) => self.token_expiry.expires_at(cx)?,
            None => 0,
        };
        match tokens.form.as_ref()? {
            TokenForm::New => {
                let description = self.token_description.typed(cx);
                (!description.is_empty()).then_some(Request::CreateAccessToken {
                    description,
                    expires_at,
                })
            }
            TokenForm::Again(token_id) => Some(Request::RotateAccessToken {
                token_id: token_id.clone(),
                expires_at,
            }),
        }
    }

    fn submit_token(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.token_request(cx) {
            self.token_action(request, cx);
        }
    }

    fn cancel_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tokens) = self.tokens.as_mut() {
            tokens.form = None;
            tokens.error = None;
        }
        self.token_description.set_text("", window, cx);
        cx.notify();
    }

    fn token_action(&mut self, request: Request, cx: &mut Context<Self>) {
        let Some(tokens) = self.tokens.as_mut() else {
            return;
        };
        if tokens.busy {
            return;
        }
        tokens.busy = true;
        tokens.error = None;
        cx.emit(request);
        cx.notify();
    }

    fn tokens_section(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let note = |text: SharedString, color| note(text, color, &theme);
        let created = tokens.created.clone().map(|created| {
            let secret = created.token.clone();
            col(&theme, 2.)
                .p(theme.space(3.))
                .rounded(theme.radius.md)
                .border_1()
                .border_color(theme.colors.border)
                .bg(theme.colors.muted)
                .child(note(t!("security-token-copy-now"), theme.colors.foreground))
                .child(
                    div()
                        .id("security.token.secret")
                        .text_size(theme.text(13.))
                        .font_family(theme.fonts.mono.clone())
                        .child(secret.clone()),
                )
                .child(
                    div()
                        .flex()
                        .mirror_row(theme.direction)
                        .justify_end()
                        .gap(theme.space(2.))
                        .child(
                            outline_sm("security.token.copy", t!("security-token-copy")).on_click(
                                move |_, _, cx| {
                                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                        secret.clone(),
                                    ));
                                },
                            ),
                        )
                        .child(
                            ghost_sm("security.token.dismiss", t!("security-token-copied"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(tokens) = this.tokens.as_mut() {
                                        tokens.created = None;
                                    }
                                    cx.notify();
                                })),
                        ),
                )
        });
        let now = crate::clock::now();
        let rows: Vec<_> = match &tokens.list {
            None => vec![note(t!("security-loading"), muted).into_any_element()],
            Some(list) if list.is_empty() => {
                vec![note(t!("security-tokens-none"), muted).into_any_element()]
            }
            Some(list) => list
                .iter()
                .enumerate()
                .map(|(index, token)| {
                    let id = token.id.clone();
                    let confirming = tokens.confirm_delete.as_deref() == Some(id.as_str());
                    let element = |name: &str| id!("security.token.{name}.{id}");
                    let actions = if confirming {
                        style::row(&theme, 2.)
                            .child(ghost_sm(element("keep"), t!("word-cancel")).on_click(
                                cx.listener(|this, _, _, cx| {
                                    if let Some(tokens) = this.tokens.as_mut() {
                                        tokens.confirm_delete = None;
                                    }
                                    cx.notify();
                                }),
                            ))
                            .child(
                                Button::new(element("confirm"))
                                    .variant(ButtonVariant::Destructive)
                                    .size(ButtonSize::Sm)
                                    .label(t!("word-delete"))
                                    .disabled(tokens.busy)
                                    .on_click(cx.listener({
                                        let id = id.clone();
                                        move |this, _, _, cx| {
                                            this.token_action(
                                                Request::RevokeAccessToken {
                                                    token_id: id.clone(),
                                                },
                                                cx,
                                            )
                                        }
                                    })),
                            )
                    } else {
                        let active = token.is_active;
                        style::row(&theme, 2.)
                            .when(active && self.token_rotation, |row| {
                                row.child(
                                    outline_sm(
                                        element("regenerate"),
                                        t!("security-token-regenerate"),
                                    )
                                    .disabled(tokens.busy)
                                    .on_click(cx.listener({
                                        let id = id.clone();
                                        move |this, _, window, cx| {
                                            let form = TokenForm::Again(id.clone());
                                            this.start_token(form, window, cx)
                                        }
                                    })),
                                )
                            })
                            .child(
                                outline_sm(
                                    element("toggle"),
                                    if active {
                                        t!("security-mfa-turn-off")
                                    } else {
                                        t!("security-mfa-turn-on")
                                    },
                                )
                                .disabled(tokens.busy)
                                .on_click(cx.listener({
                                    let id = id.clone();
                                    move |this, _, _, cx| {
                                        this.token_action(
                                            Request::SetAccessTokenActive {
                                                token_id: id.clone(),
                                                active: !active,
                                            },
                                            cx,
                                        )
                                    }
                                })),
                            )
                            .child(
                                ghost_sm(element("delete"), t!("word-delete"))
                                    .disabled(tokens.busy)
                                    .on_click(cx.listener({
                                        let id = id.clone();
                                        move |this, _, _, cx| {
                                            if let Some(tokens) = this.tokens.as_mut() {
                                                tokens.confirm_delete = Some(id.clone());
                                            }
                                            cx.notify();
                                        }
                                    })),
                            )
                    };
                    let description = token_name(token);
                    let status = tokens::status(token, &now);
                    let badge = match status {
                        tokens::Status::Active { .. } => None,
                        tokens::Status::Expired => Some(t!("security-token-expired")),
                        tokens::Status::Off => Some(t!("security-token-off")),
                    };
                    // Three actions leave no room for the words beside them.
                    col(&theme, 2.)
                        .py(theme.space(2.))
                        .when(index > 0, |row| {
                            row.border_t_1().border_color(theme.colors.border)
                        })
                        .child(
                            v_flex()
                                .fill_w()
                                .child(
                                    style::row(&theme, 2.)
                                        .child(
                                            div()
                                                .min_w_0()
                                                .text_size(theme.text(14.))
                                                .truncate()
                                                .child(description),
                                        )
                                        .when_some(badge, |line, badge| {
                                            line.child(
                                                div()
                                                    .flex_none()
                                                    .px(theme.space(1.5))
                                                    .rounded(theme.radius.sm)
                                                    .border_1()
                                                    .border_color(theme.colors.border)
                                                    .text_size(theme.text(11.))
                                                    .text_color(muted)
                                                    .child(badge),
                                            )
                                        }),
                                )
                                .children(token_expiry_line(token, status, &now).map(|line| {
                                    note(
                                        line,
                                        match status {
                                            tokens::Status::Active { days_left: None } => muted,
                                            _ => theme.colors.destructive,
                                        },
                                    )
                                }))
                                .child(div().text_size(theme.text(12.)).truncate().map(|line| {
                                    if confirming {
                                        line.text_color(theme.colors.destructive)
                                            .child(t!("security-token-delete-ask"))
                                    } else {
                                        line.text_color(muted)
                                            .child(t!("security-token-id", id = token.id.clone()))
                                    }
                                })),
                        )
                        .child(div().flex().mirror_row(theme.direction).child(actions))
                        .into_any_element()
                })
                .collect(),
        };
        let form = match &tokens.form {
            Some(form) => self.token_form(form, tokens, cx).into_any_element(),
            None => div()
                .flex()
                .pt(theme.space(1.))
                .child(
                    outline("security.token.new", t!("security-token-new")).on_click(cx.listener(
                        |this, _, window, cx| this.start_token(TokenForm::New, window, cx),
                    )),
                )
                .into_any_element(),
        };
        col(&theme, 1.)
            .child(section_heading(t!("security-tokens"), &theme))
            .child(note(t!("security-tokens-hint"), muted))
            .children(created)
            .child(v_flex().children(rows))
            .child(form)
            .children(
                tokens
                    .error
                    .clone()
                    .map(|error| note(error, theme.colors.destructive)),
            )
    }

    /// The form for a new token, or for a new secret of one there is.
    fn token_form(
        &self,
        form: &TokenForm,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let ready = self.token_request(cx).is_some();
        let (top, submit) = match form {
            TokenForm::New => (
                Field::new("security.token.description", &self.token_description)
                    .label(t!("security-token-description"))
                    .into_any_element(),
                primary("security.token.create", t!("security-token-create")),
            ),
            TokenForm::Again(id) => {
                let name = tokens
                    .list
                    .iter()
                    .flat_map(|list| list.iter())
                    .find(|token| token.id == *id)
                    .map_or_else(|| t!("security-token-untitled"), token_name);
                (
                    note(
                        t!("security-token-regenerate-ask", name = name.to_string()),
                        theme.colors.foreground,
                        &theme,
                    )
                    .into_any_element(),
                    Button::new("security.token.regenerate")
                        .variant(ButtonVariant::Destructive)
                        .label(t!("security-token-regenerate")),
                )
            }
        };
        col(&theme, 2.)
            .pt(theme.space(1.))
            .child(top)
            .when(self.token_days.is_some(), |form| {
                form.child(self.token_expiry.element(cx))
            })
            .child(
                div()
                    .flex()
                    .mirror_row(theme.direction)
                    .justify_end()
                    .gap(theme.space(2.))
                    .child(
                        ghost("security.token.cancel", t!("word-cancel")).on_click(
                            cx.listener(|this, _, window, cx| this.cancel_token(window, cx)),
                        ),
                    )
                    .child(
                        submit
                            .disabled(!ready)
                            .on_click(cx.listener(|this, _, _, cx| this.submit_token(cx))),
                    ),
            )
    }

    fn start_mfa(&mut self, cx: &mut Context<Self>) {
        self.mfa = Some(Mfa::Starting);
        self.mfa_error = None;
        self.mfa_busy = true;
        cx.emit(Request::MfaSecret);
        cx.notify();
    }

    fn turn_on_mfa(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let code = self.mfa_code.typed(cx);
        if self.mfa_busy || code.is_empty() || !matches!(self.mfa, Some(Mfa::SettingUp { .. })) {
            return;
        }
        self.mfa_busy = true;
        cx.emit(Request::SetMfa {
            activate: true,
            code,
        });
        cx.notify();
    }

    fn turn_off_mfa(&mut self, cx: &mut Context<Self>) {
        if self.mfa_busy || self.mfa_required {
            return;
        }
        self.mfa_busy = true;
        self.mfa_error = None;
        cx.emit(Request::SetMfa {
            activate: false,
            code: String::new(),
        });
        cx.notify();
    }

    fn cancel_mfa(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mfa = Some(Mfa::Off);
        self.mfa_error = None;
        self.mfa_busy = false;
        self.mfa_code.set_text("", window, cx);
        cx.notify();
    }

    fn mfa_section(&self, mfa: &Mfa, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let note = |text: SharedString, color| note(text, color, &theme);
        let error = self
            .mfa_error
            .clone()
            .map(|error| note(error, theme.colors.destructive));
        let body = match mfa {
            Mfa::Off | Mfa::Starting => style::row(&theme, 3.)
                .child(
                    div()
                        .fill_w()
                        .child(note(t!("security-mfa-off"), theme.colors.muted_foreground)),
                )
                .child(
                    div().flex_none().child(
                        outline("security.mfa.set-up", t!("security-mfa-set-up"))
                            .disabled(self.mfa_busy)
                            .on_click(cx.listener(|this, _, _, cx| this.start_mfa(cx))),
                    ),
                )
                .into_any_element(),
            Mfa::SettingUp { secret, qr } => {
                let size = gpui_kit::px(148.);
                let code_typed = !self.mfa_code.read(cx).value().trim().is_empty();
                div()
                    .flex()
                    .gap(theme.space(4.))
                    .child(
                        div()
                            .flex_none()
                            .size(size)
                            .p(theme.space(1.))
                            .rounded(theme.radius.md)
                            .bg(gpui_kit::white())
                            .children(qr.clone().map(|qr| {
                                gpui_kit::img(gpui_kit::ImageSource::Image(qr)).size_full()
                            })),
                    )
                    .child(
                        col(&theme, 2.)
                            .fill_w()
                            .child(note(t!("security-mfa-scan"), theme.colors.muted_foreground))
                            .child(
                                div()
                                    .id("security.mfa.key")
                                    .text_size(theme.text(13.))
                                    .font_family(theme.fonts.mono.clone())
                                    .child(t!("security-mfa-key", key = secret.secret.clone())),
                            )
                            .child(
                                Field::new("security.mfa.code", &self.mfa_code)
                                    .label(t!("security-mfa-code")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .mirror_row(theme.direction)
                                    .justify_end()
                                    .gap(theme.space(2.))
                                    .child(
                                        ghost("security.mfa.cancel", t!("word-cancel")).on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.cancel_mfa(window, cx)
                                            }),
                                        ),
                                    )
                                    .child(
                                        primary("security.mfa.turn-on", t!("security-mfa-turn-on"))
                                            .disabled(self.mfa_busy || !code_typed)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.turn_on_mfa(window, cx)
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element()
            }
            Mfa::On => style::row(&theme, 3.)
                .child(
                    v_flex()
                        .fill_w()
                        .child(note(t!("security-mfa-on"), theme.colors.muted_foreground))
                        .when(self.mfa_required, |column| {
                            column.child(note(
                                t!("security-mfa-required"),
                                theme.colors.muted_foreground,
                            ))
                        }),
                )
                .when(!self.mfa_required, |row| {
                    row.child(
                        div().flex_none().child(
                            outline("security.mfa.turn-off", t!("security-mfa-turn-off"))
                                .disabled(self.mfa_busy)
                                .on_click(cx.listener(|this, _, _, cx| this.turn_off_mfa(cx))),
                        ),
                    )
                })
                .into_any_element(),
        };
        col(&theme, 2.)
            .child(section_heading(t!("security-mfa"), &theme))
            .child(body)
            .children(error)
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [&self.current, &self.new, &self.confirm] {
            input.set_text("", window, cx);
        }
    }

    fn typed(&self, cx: &gpui_kit::App) -> (String, String, String) {
        let value = |input: &Entity<InputState>| input.read(cx).value().to_string();
        (value(&self.current), value(&self.new), value(&self.confirm))
    }

    fn can_change(&self, cx: &gpui_kit::App) -> bool {
        let (current, new, confirm) = self.typed(cx);
        !current.is_empty()
            && !new.is_empty()
            && password_problem(
                &current,
                &new,
                &confirm,
                &crate::priority::Features::read(cx).password_rules,
            )
            .is_none()
    }

    fn change_password(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.dialog.is_open() || !self.can_change(cx) {
            return;
        }
        let (current, new, _) = self.typed(cx);
        cx.emit(Request::ChangePassword { current, new });
    }

    fn password_section(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let (current, new, confirm) = self.typed(cx);
        let rules = crate::priority::Features::read(cx).password_rules;
        let problem = password_problem(&current, &new, &confirm, &rules);
        let status = match (&self.result, problem) {
            (_, Some(problem)) => Some((problem, theme.colors.destructive)),
            (Some(Ok(())), None) => Some((t!("security-changed"), theme.colors.muted_foreground)),
            (Some(Err(error)), None) => Some((error.clone(), theme.colors.destructive)),
            (None, None) => None,
        };
        col(&theme, 3.)
            .child(section_heading(t!("security-password"), &theme))
            .when(self.password_updated > 0, |section| {
                let when = crate::scheduled::when_label(
                    self.password_updated,
                    &crate::clock::now(),
                    crate::settings::ClockFormat::current(cx),
                );
                section.child(
                    div()
                        .text_size(theme.text(12.))
                        .text_color(theme.colors.muted_foreground)
                        .child(t!("security-password-updated", when = when.to_string())),
                )
            })
            .child(Field::new("security.current", &self.current).label(t!("security-current")))
            .child(
                div()
                    .flex()
                    .gap(theme.space(3.))
                    .child(
                        div()
                            .flex_1()
                            .child(Field::new("security.new", &self.new).label(t!("security-new"))),
                    )
                    .child(div().flex_1().child(
                        Field::new("security.confirm", &self.confirm).label(t!("security-confirm")),
                    )),
            )
            .child(note(
                rules_text(&rules),
                theme.colors.muted_foreground,
                &theme,
            ))
            .child(
                row(&theme, 3.)
                    .child(
                        div()
                            .fill_w()
                            .children(status.map(|(text, color)| note(text, color, &theme))),
                    )
                    .child(
                        div().flex_none().child(
                            primary("security.change", t!("security-change"))
                                .disabled(!self.can_change(cx))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.change_password(window, cx)
                                })),
                        ),
                    ),
            )
    }

    /// For single sign-on, where the password lives instead (#958).
    fn sign_in_section(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        col(&theme, 1.)
            .child(section_heading(t!("security-sign-in"), &theme))
            .child(note(
                t!(
                    "security-sign-in-sso",
                    service = matty_api::capabilities::service_name(&self.sign_in)
                ),
                theme.colors.muted_foreground,
                &theme,
            ))
    }

    fn apps_section(
        &self,
        apps: Option<&Arc<[OAuthApp]>>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let note = |text| note(text, theme.colors.muted_foreground, &theme).into_any_element();
        let rows: Vec<_> = match apps {
            None => vec![note(t!("security-loading"))],
            Some(apps) if apps.is_empty() => vec![note(t!("security-apps-none"))],
            Some(apps) => apps
                .iter()
                .enumerate()
                .map(|(index, app)| {
                    let client_id = app.id.clone();
                    style::row(&theme, 3.)
                        .py(theme.space(2.))
                        .when(index > 0, |row| {
                            row.border_t_1().border_color(theme.colors.border)
                        })
                        .child(
                            v_flex()
                                .fill_w()
                                .child(
                                    div()
                                        .text_size(theme.text(14.))
                                        .truncate()
                                        .child(app.name.clone()),
                                )
                                .when(!app.description.is_empty(), |text| {
                                    text.child(
                                        div()
                                            .text_size(theme.text(12.))
                                            .text_color(theme.colors.muted_foreground)
                                            .truncate()
                                            .child(app.description.clone()),
                                    )
                                }),
                        )
                        .child(
                            outline_sm(
                                id!("security.deauthorize.{}", app.id),
                                t!("security-app-deauthorize"),
                            )
                            .aria_label(t!(
                                "security-app-deauthorize-name",
                                name = app.name.clone()
                            ))
                            .on_click(cx.listener(
                                move |_, _, _, cx| {
                                    cx.emit(Request::DeauthorizeApp {
                                        client_id: client_id.clone(),
                                    });
                                },
                            )),
                        )
                        .into_any_element()
                })
                .collect(),
        };
        col(&theme, 1.)
            .child(section_heading(t!("security-apps"), &theme))
            .child(note(t!("security-apps-hint")))
            .children(rows)
    }

    fn sessions_section(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let now = crate::clock::now();
        let clock = crate::settings::ClockFormat::current(cx);
        let rows: Vec<_> = match &self.sessions {
            None => vec![
                note(
                    t!("security-loading"),
                    theme.colors.muted_foreground,
                    &theme,
                )
                .into_any_element(),
            ],
            Some(sessions) => sessions
                .iter()
                .enumerate()
                .map(|(index, session)| {
                    let session_id = session.id.clone();
                    let active =
                        crate::scheduled::when_label(session.last_activity_at, &now, clock);
                    style::row(&theme, 3.)
                        .py(theme.space(2.))
                        .when(index > 0, |row| {
                            row.border_t_1().border_color(theme.colors.border)
                        })
                        .child(
                            v_flex()
                                .fill_w()
                                .child(div().text_size(theme.text(14.)).child(device(session)))
                                .child(
                                    div()
                                        .text_size(theme.text(12.))
                                        .text_color(theme.colors.muted_foreground)
                                        .child(t!(
                                            "security-last-active",
                                            when = active.to_string()
                                        )),
                                ),
                        )
                        .child(
                            outline_sm(
                                id!("security.revoke.{}", session.id),
                                t!("security-sign-out"),
                            )
                            .on_click(cx.listener(
                                move |_, _, _, cx| {
                                    cx.emit(Request::RevokeSession {
                                        session_id: session_id.clone(),
                                    });
                                },
                            )),
                        )
                        .into_any_element()
                })
                .collect(),
        };
        col(&theme, 1.)
            .child(section_heading(t!("security-devices"), &theme))
            .child(note(
                t!("security-devices-hint"),
                theme.colors.muted_foreground,
                &theme,
            ))
            .child(
                div()
                    .id("security.sessions")
                    .max_h(gpui_kit::px(260.))
                    .overflow_y_scroll()
                    .children(rows),
            )
    }
}

fn section_heading(text: SharedString, theme: &UiTheme) -> impl IntoElement + use<> {
    div()
        .text_size(theme.text(14.))
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .child(text)
}

fn note(text: SharedString, color: Rgba, theme: &UiTheme) -> Div {
    div()
        .text_size(theme.text(13.))
        .text_color(color)
        .child(text)
}

/// How a session's device reads: "Mac OS · Chrome", or the platform alone.
fn device(session: &Session) -> SharedString {
    match session.device() {
        Some(device) => device.into(),
        None if session.is_mobile() => t!("security-mobile"),
        None => t!("security-unknown-device"),
    }
}

impl Render for SecurityView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let full = !self.mfa_only;
        let password =
            (full && self.password).then(|| self.password_section(cx).into_any_element());
        let password = password.or_else(|| {
            (full && !self.sign_in.is_empty()).then(|| self.sign_in_section(cx).into_any_element())
        });
        let mfa = self.mfa.clone().map(|mfa| self.mfa_section(&mfa, cx));
        let tokens = self
            .tokens
            .as_ref()
            .filter(|_| full)
            .map(|tokens| self.tokens_section(tokens, cx));
        let apps = self
            .apps
            .clone()
            .filter(|_| full)
            .map(|apps| self.apps_section(apps.as_ref(), cx));
        let sessions = full.then(|| self.sessions_section(cx));
        let deactivate = (full && crate::priority::Features::read(cx).deactivation)
            .then(|| self.deactivate_section(cx));
        let (title, hint) = if full {
            (t!("security-title"), t!("security-hint"))
        } else {
            (t!("mfa-setup-title"), t!("mfa-setup-hint"))
        };
        let popup =
            dialog_popup("security.popup", title.clone(), cx)
                .child(dialog_title("security.title", cx).child(title))
                .child(dialog_description("security.description", cx).child(hint))
                .child(
                    col(&theme, 5.)
                        .pt(theme.space(2.))
                        .children(password)
                        .children(mfa)
                        .children(tokens)
                        .children(apps)
                        .children(sessions)
                        .children(deactivate),
                )
                .child(div().flex().justify_end().pt(theme.space(2.)).child(
                    outline("security.done", t!("word-done")).on_click(closes(&self.dialog)),
                ));
        let element = dialog("security", &self.dialog, popup, window, cx);
        if self.focus_first && self.dialog.is_open() {
            self.focus_first = false;
            self.current.focus_soon(window, cx);
        }
        div().child(element)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1049: Set up asks for a secret, a code turns it on, and Turn off
    /// goes only when the server does not require it.
    #[gpui_kit::test]
    fn multi_factor_set_up_turns_on_with_a_code(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::init_for_tests);
        let (view, cx) = cx.add_window_view(SecurityView::new);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event| {
                Some(match event {
                    Request::MfaSecret => "secret".to_owned(),
                    Request::SetMfa { activate, code } => format!("{activate} {code}"),
                    _ => "other".to_owned(),
                })
            })
        });
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open(true, Some((false, false)), false, window, cx);
                view.start_mfa(cx);
                view.set_mfa_secret(
                    Arc::new(MfaSecret {
                        secret: "JBSWY3DPEHPK3PXP".into(),
                        qr_code: "not base64!".into(),
                    }),
                    window,
                    cx,
                );
                assert!(matches!(view.mfa, Some(Mfa::SettingUp { qr: None, .. })));
                view.turn_on_mfa(window, cx);
                view.mfa_code
                    .update(cx, |input, cx| input.set_value("123456", window, cx));
                view.turn_on_mfa(window, cx);
                view.mfa_changed(Err("Invalid code.".into()), window, cx);
                assert!(matches!(view.mfa, Some(Mfa::SettingUp { .. })));
                assert_eq!(view.mfa_error.as_deref(), Some("Invalid code."));
                view.mfa_changed(Ok(true), window, cx);
                assert!(matches!(view.mfa, Some(Mfa::On)));
                view.turn_off_mfa(cx);
                view.mfa_changed(Ok(false), window, cx);
                assert!(matches!(view.mfa, Some(Mfa::Off)));

                view.open(true, Some((true, true)), false, window, cx);
                view.turn_off_mfa(cx);
                view.open(false, Some((false, false)), false, window, cx);
                assert!(view.mfa.is_none(), "single sign-on has no MFA here");
            })
        });
        assert_eq!(
            *events.borrow(),
            ["secret", "true 123456", "false "],
            "no code sends nothing, and a required MFA stays on"
        );
    }

    /// Personal access tokens: Create sends the description, the new
    /// secret shows once, and Delete asks before it sends.
    #[gpui_kit::test]
    fn access_tokens_create_once_and_delete_on_confirm(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::init_for_tests);
        let (view, cx) = cx.add_window_view(SecurityView::new);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event| {
                Some(match event {
                    Request::CreateAccessToken {
                        description,
                        expires_at,
                    } => format!("create {description} {}", *expires_at > 0),
                    Request::RotateAccessToken {
                        token_id,
                        expires_at,
                    } => format!("regenerate {token_id} {}", *expires_at > 0),
                    Request::SetAccessTokenActive { token_id, active } => {
                        format!("active {token_id} {active}")
                    }
                    Request::RevokeAccessToken { token_id } => format!("delete {token_id}"),
                    _ => "other".to_owned(),
                })
            })
        });
        let token = |id: &str, token: &str| AccessToken {
            id: id.into(),
            token: token.into(),
            description: "deploy bot".into(),
            is_active: true,
            expires_at: 0,
        };
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open(true, None, true, window, cx);
                view.set_tokens(
                    Ok(crate::live::AccessTokens {
                        created: None,
                        tokens: Arc::from([]),
                    }),
                    window,
                    cx,
                );
                view.start_token(TokenForm::New, window, cx);
                view.submit_token(cx);
                view.token_description
                    .update(cx, |input, cx| input.set_value(" deploy bot ", window, cx));
                view.submit_token(cx);
                view.set_tokens(
                    Ok(crate::live::AccessTokens {
                        created: Some(Arc::new(token("t1", "secret"))),
                        tokens: Arc::from([token("t1", "")]),
                    }),
                    window,
                    cx,
                );
                let tokens = view.tokens.as_ref().unwrap();
                assert_eq!(tokens.created.as_ref().unwrap().token, "secret");
                assert_eq!(tokens.form, None);
                // Only the new one came with it: the others stay listed.
                view.set_tokens(
                    Ok(crate::live::AccessTokens {
                        created: Some(Arc::new(token("t2", "secret"))),
                        tokens: Arc::from([token("t2", "")]),
                    }),
                    window,
                    cx,
                );
                let list = view.tokens.as_ref().unwrap().list.as_ref().unwrap();
                let ids: Vec<_> = list.iter().map(|token| token.id.as_str()).collect();
                assert_eq!(ids, ["t2", "t1"]);
                view.token_action(
                    Request::SetAccessTokenActive {
                        token_id: "t1".into(),
                        active: false,
                    },
                    cx,
                );
                view.set_tokens(Err("No permission.".into()), window, cx);
                assert_eq!(
                    view.tokens.as_ref().unwrap().error.as_deref(),
                    Some("No permission.")
                );
                view.token_action(
                    Request::RevokeAccessToken {
                        token_id: "t1".into(),
                    },
                    cx,
                );

                view.set_tokens(Err("Gone.".into()), window, cx);
                // An admin who limits how long tokens last leaves no "never".
                view.set_token_rules(Some(30), true);
                view.start_token(TokenForm::Again("t1".into()), window, cx);
                view.submit_token(cx);

                view.open(true, None, false, window, cx);
                assert!(view.tokens.is_none(), "no tokens without the role");
            })
        });
        assert_eq!(
            *events.borrow(),
            [
                "create deploy bot false",
                "active t1 false",
                "delete t1",
                "regenerate t1 true"
            ],
            "an empty description sends nothing"
        );
    }

    #[test]
    fn devices_read_from_the_session_props() {
        let session = |props: &[(&str, &str)]| Session {
            props: props
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
            ..Session::default()
        };
        assert_eq!(
            device(&session(&[("os", "Mac OS"), ("browser", "Chrome/120.0")])),
            "Mac OS · Chrome"
        );
        assert_eq!(
            device(&session(&[
                ("os", ""),
                ("platform", "Linux"),
                ("browser", "Unknown/0.0")
            ])),
            "Linux"
        );
    }
}
