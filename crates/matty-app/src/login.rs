//! The sign-in screen (PLAN §4.5, DESIGN.md §4): the step's title beside
//! its card, laid out like the official desktop and web clients. First
//! the server URL with inline validation, then the sign-in methods the
//! server advertises. The view owns the fields; the window owns what
//! happens on submit, because reaching the server is sync's job.

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _,
};

use crate::settings::{RecentServer, SettingsStore};
use crate::style::{self, TypeStyleExt as _, scaled};
use crate::t;
use crate::ui::{
    alert::{Alert, AlertVariant},
    button::{Button, ButtonSize, ButtonVariant, style_button},
    field::{Field, field_title},
    input::{Input, InputEvent, InputState},
    input_group::{InputGroup, InputGroupAddon, InputGroupAddonAlignment, InputGroupButton},
    otp_field::{OtpEvent, OtpField, OtpState},
    spinner::Spinner,
    theme::UiTheme,
    toggle_group::{ToggleGroup, ToggleGroupItem},
};

/// How many digits an authenticator code has.
pub const MFA_CODE_LEN: usize = 6;

/// A single sign-on provider the server has enabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SsoProvider {
    GitLab,
    Google,
    Office365,
    OpenId,
    Saml,
}

impl SsoProvider {
    pub fn label(self) -> &'static str {
        match self {
            SsoProvider::GitLab => "GitLab",        // i18n-ignore: product names
            SsoProvider::Google => "Google",        // i18n-ignore
            SsoProvider::Office365 => "Office 365", // i18n-ignore
            SsoProvider::OpenId => "OpenID Connect", // i18n-ignore
            SsoProvider::Saml => "SAML",
        }
    }
}

/// What the server lets people sign in with, from `/api/v4/config/client`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignInMethods {
    /// Email or username and password.
    pub password: bool,
    /// LDAP/AD, which shares the password form and changes its wording.
    pub ldap: bool,
    pub sso: Vec<SsoProvider>,
    /// The names the server gives its sign-in buttons, where an admin
    /// renamed them (`SamlLoginButtonText` and the like).
    pub sso_names: Vec<(SsoProvider, SharedString)>,
    /// The admin's branding, shown in place of the welcome.
    pub brand: Option<Brand>,
    /// The admin's title for the sign-in card, in place of "Sign in".
    pub title: Option<SharedString>,
    /// Where "Forgot your password?" goes, when the server offers it.
    pub forgot_password: Option<SharedString>,
    /// Where "Create an account" goes, when the server lets anyone sign up.
    pub sign_up: Option<SharedString>,
}

/// A server's custom branding on the sign-in page (`EnableCustomBrand`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Brand {
    /// The brand image, when the admin uploaded one; without it the
    /// welcome title shows.
    pub image: Option<BrandImage>,
    /// The text under it.
    pub text: Option<SharedString>,
}

/// The brand image, compared by identity so the methods stay comparable.
#[derive(Clone, Debug)]
pub struct BrandImage(pub std::sync::Arc<gpui_kit::Image>);

impl PartialEq for BrandImage {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for BrandImage {}

impl SignInMethods {
    /// What the sign-in button and the waiting card call `provider`: the
    /// admin's name for it, else its own.
    pub fn sso_name(&self, provider: SsoProvider) -> SharedString {
        self.sso_names
            .iter()
            .find(|(named, _)| *named == provider)
            .map_or_else(|| provider.label().into(), |(_, name)| name.clone())
    }

    /// Whether the form offers a choice between the server's own accounts
    /// and AD/LDAP: only when both are on.
    pub fn ldap_choice(&self) -> bool {
        self.password && self.ldap
    }

    /// Whether a password sign-in goes to AD/LDAP only (`ldap_only`):
    /// always when LDAP is the only password method, otherwise when the
    /// person picked AD/LDAP.
    pub fn ldap_only(&self, picked_ldap: bool) -> bool {
        self.ldap && (!self.password || picked_ldap)
    }

    /// The login field's label for the method in use.
    pub fn login_label(&self, picked_ldap: bool) -> SharedString {
        if self.ldap_only(picked_ldap) {
            t!("login-ldap-username")
        } else {
            t!("login-email-or-username")
        }
    }
}

/// Which step the card shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginStep {
    /// Asking for the server URL.
    Server,
    /// The server answered; asking how to sign in.
    Methods {
        server_name: SharedString,
        methods: SignInMethods,
    },
    /// The password was right and the account uses multi-factor
    /// authentication: asking for the code. Back returns to `Methods`.
    Mfa {
        server_name: SharedString,
        methods: SignInMethods,
    },
    /// The browser is open at `provider`'s sign-in; Matty waits for the
    /// `mattermost://` hand-off (#75). An error here (a timeout or a
    /// failed hand-off) offers Retry.
    Browser {
        server_name: SharedString,
        methods: SignInMethods,
        provider: SsoProvider,
    },
}

/// Why a sign-in did not go through, as the card needs to know it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInFailure {
    /// The server wants an MFA code, or the code sent was wrong.
    MfaRequired,
    /// The login and password do not match: one sentence under the password.
    WrongPassword(SharedString),
    /// The server does not take the token: one sentence under it.
    BadToken(SharedString),
    /// Anything else, which no field can fix: one sentence under the form.
    Message(SharedString),
}

impl LoginStep {
    /// The methods step this one came from, for Cancel.
    pub fn back_to_methods(&self) -> LoginStep {
        match self {
            LoginStep::Browser {
                server_name,
                methods,
                ..
            } => LoginStep::Methods {
                server_name: server_name.clone(),
                methods: methods.clone(),
            },
            other => other.clone(),
        }
    }

    /// Waiting for `provider` in the browser, from the methods step (or
    /// from waiting already, for Retry). The server step stays put.
    pub fn to_browser(&self, provider: SsoProvider) -> LoginStep {
        match self.back_to_methods() {
            LoginStep::Methods {
                server_name,
                methods,
            } => LoginStep::Browser {
                server_name,
                methods,
                provider,
            },
            other => other,
        }
    }
}

/// Where the card shows an error: under the field to fix when the server
/// said that field is wrong, else above the button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ErrorAt {
    #[default]
    Form,
    Password,
    Token,
}

/// Everything the card draws besides what the person typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginModel {
    pub step: LoginStep,
    /// A request is in flight; the primary button shows a spinner.
    pub busy: bool,
    /// One specific sentence under the form, never a dialog.
    pub error: Option<SharedString>,
    /// Where `error` shows.
    pub error_at: ErrorAt,
    /// Why the card is up, over the form, when nothing is wrong with what
    /// is in it: the session ended.
    pub notice: Option<SharedString>,
    /// Signed in already and adding another server (#206): the card
    /// offers Cancel, back to the server shown before.
    pub adding: bool,
}

impl LoginModel {
    /// Applies a failed sign-in: a first MFA answer moves to the code step,
    /// one on the code step means the code was wrong, and anything else is
    /// shown where the person is.
    pub fn sign_in_failed(&mut self, failure: SignInFailure) {
        self.busy = false;
        self.error_at = match (&failure, &self.step) {
            (SignInFailure::WrongPassword(_), LoginStep::Methods { .. }) => ErrorAt::Password,
            (SignInFailure::BadToken(_), LoginStep::Methods { .. }) => ErrorAt::Token,
            _ => ErrorAt::Form,
        };
        self.error = match (failure, &self.step) {
            (
                SignInFailure::MfaRequired,
                LoginStep::Methods {
                    server_name,
                    methods,
                },
            ) => {
                self.step = LoginStep::Mfa {
                    server_name: server_name.clone(),
                    methods: methods.clone(),
                };
                None
            }
            (SignInFailure::MfaRequired, LoginStep::Mfa { .. }) => Some(t!("login-mfa-wrong")),
            (SignInFailure::MfaRequired, LoginStep::Server | LoginStep::Browser { .. }) => {
                Some(t!("login-mfa-needed"))
            }
            (
                SignInFailure::WrongPassword(message)
                | SignInFailure::BadToken(message)
                | SignInFailure::Message(message),
                _,
            ) => Some(message),
        };
    }

    /// Leaves the code step for the password form, keeping what was typed.
    pub fn back_to_methods(&mut self) {
        if let LoginStep::Mfa {
            server_name,
            methods,
        } = &self.step
        {
            self.step = LoginStep::Methods {
                server_name: server_name.clone(),
                methods: methods.clone(),
            };
            self.error = None;
        }
    }
}

impl Default for LoginModel {
    fn default() -> Self {
        Self {
            step: LoginStep::Server,
            busy: false,
            error: None,
            error_at: ErrorAt::Form,
            notice: None,
            adding: false,
        }
    }
}

/// A password sign-in, as `POST /users/login` takes it.
#[derive(Clone, PartialEq, Eq)]
pub struct PasswordSignIn {
    pub login_id: String,
    pub password: String,
    /// Check the password against AD/LDAP only.
    pub ldap_only: bool,
    /// The authenticator code, once the server has asked for one.
    pub mfa_token: Option<String>,
}

impl std::fmt::Debug for PasswordSignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordSignIn")
            .field("login_id", &self.login_id)
            .field("password", &"[redacted]")
            .field("ldap_only", &self.ldap_only)
            .field("mfa_token", &self.mfa_token.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}

/// What the card asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginEvent {
    /// Check `url` with `/api/v4/system/ping` and fetch its client config.
    CheckServer(String),
    /// Sign in with a login id and password (also LDAP and MFA).
    SignIn(PasswordSignIn),
    /// Start (or restart) the browser flow for `provider`.
    Sso(SsoProvider),
    /// Stop waiting for the browser and go back to the methods.
    CancelSso,
    /// Make Matty the app that opens `mattermost://` links, so the
    /// browser's hand-off comes back here (#489).
    ClaimLinks,
    /// Stop waiting for the browser and show the access token field.
    UseToken,
    /// Sign in with a personal access token.
    Token(String),
    /// Back to the server step.
    ChangeServer,
    /// Stop adding a server and go back to the one shown before (#206).
    Cancel,
}

/// Turns what someone typed into the server URL to check, assuming
/// `https://` and dropping a trailing slash. `Err` is the sentence to show.
pub fn normalize_server_url(input: &str) -> Result<String, SharedString> {
    // Browser query parameters and fragments don't belong in recent servers.
    let trimmed = input
        .split_once(['?', '#'])
        .map_or(input, |(base, _)| base)
        .trim();
    if trimmed.is_empty() {
        return Err(t!("login-address-empty"));
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let Some((scheme, rest)) = with_scheme.split_once("://") else {
        return Err(t!("login-address-invalid"));
    };
    if scheme != "https" && scheme != "http" {
        return Err(t!("login-address-scheme"));
    }
    let host = rest.split('/').next().unwrap_or("");
    let host_only = host.rsplit_once(':').map_or(host, |(h, _)| h);
    if host_only.is_empty()
        || host_only.contains(char::is_whitespace)
        || (!host_only.contains('.') && host_only != "localhost")
    {
        return Err(t!("login-address-invalid"));
    }
    let address = with_scheme.trim_end_matches('/');
    // Only strip a recognized /team/kind/value suffix. Everything before
    // the team belongs to the installation, including any reverse-proxy path.
    let base = address
        .rsplitn(4, '/')
        .nth(3)
        .filter(|base| crate::links::opens_on(address, base))
        .unwrap_or(address);
    Ok(base.to_string())
}

/// `chat.example.com` from `https://chat.example.com/sub`.
fn server_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

pub struct LoginView {
    model: LoginModel,
    server: Entity<InputState>,
    login_id: Entity<InputState>,
    password: Entity<InputState>,
    token: Entity<InputState>,
    code: Entity<OtpState>,
    /// The password shows as typed (#2172).
    show_password: bool,
    show_token: bool,
    /// Another app that opens `mattermost://` links, named while the
    /// browser step waits, so the hand-off may never reach Matty (#489).
    scheme_owner: Option<SharedString>,
    /// The browser step has waited long enough to offer a token instead.
    offer_token: bool,
    /// The person picked AD/LDAP where the server offers both.
    picked_ldap: bool,
    /// Servers whose check went through before, newest first.
    recent: Vec<RecentServer>,
    /// The URL last sent to be checked, remembered once it goes through.
    checking: Option<String>,
    focus: FocusHandle,
    first_provider: FocusHandle,
    _subscriptions: Vec<gpui_kit::Subscription>,
}

impl EventEmitter<LoginEvent> for LoginView {}

impl Focusable for LoginView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl LoginView {
    pub fn new(model: LoginModel, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let server = cx.new(|cx| InputState::new(window, cx).placeholder("chat.example.com"));
        let login_id = cx.new(|cx| InputState::new(window, cx).placeholder("you@example.com"));
        let password = cx.new(|cx| InputState::new(window, cx).masked(true));
        let token = cx.new(|cx| InputState::new(window, cx).masked(true));
        let code = cx.new(|cx| OtpState::new(MFA_CODE_LEN, window, cx));
        let mut subscriptions = Vec::new();
        // The last digit submits, as the code step has nothing else to fill.
        subscriptions.push(cx.subscribe_in(
            &code,
            window,
            |this, _, event: &OtpEvent, window, cx| {
                if let OtpEvent::Complete = event {
                    this.submit(Submit::Code, window, cx);
                }
            },
        ));
        for (state, submit) in [
            (&server, Submit::Server),
            (&login_id, Submit::Password),
            (&password, Submit::Password),
            (&token, Submit::Token),
        ] {
            subscriptions.push(cx.subscribe_in(
                state,
                window,
                move |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.submit(submit, window, cx);
                    }
                },
            ));
        }
        // Typing a new password or token takes back its complaint (#2172).
        for (field, at) in [(&password, ErrorAt::Password), (&token, ErrorAt::Token)] {
            subscriptions.push(cx.subscribe_in(
                field,
                window,
                move |this, _, event: &InputEvent, _, cx| {
                    if let InputEvent::Change = event
                        && this.model.error_at == at
                        && this.model.error.take().is_some()
                    {
                        cx.notify();
                    }
                },
            ));
        }
        // Typing clears a complaint about the address; leaving the field
        // says what is wrong with it before anything is sent.
        subscriptions.push(cx.subscribe_in(
            &server,
            window,
            |this, _, event: &InputEvent, _, cx| match event {
                InputEvent::Change => this.server_edited(cx),
                InputEvent::Blur => this.server_left(cx),
                _ => {}
            },
        ));
        let recent = SettingsStore::try_global(cx)
            .map(|store| store.read(cx).get().recent_servers.clone())
            .unwrap_or_default();
        let view = Self {
            model,
            server,
            login_id,
            password,
            token,
            code,
            show_token: false,
            show_password: false,
            scheme_owner: None,
            offer_token: false,
            picked_ldap: false,
            recent,
            checking: None,
            focus: cx.focus_handle(),
            first_provider: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        view.focus_step(window, cx);
        view
    }

    pub fn model(&self) -> &LoginModel {
        &self.model
    }

    /// Replaces the model; moving to the methods step focuses its first
    /// control, moving back focuses the URL. The code step starts empty, and
    /// a wrong code is cleared for the next one.
    pub fn set_model(
        &mut self,
        mut model: LoginModel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.model.step == LoginStep::Server
            && !model.busy
            && let Some(url) = self.checking.take()
        {
            // The address stays editable during a check. Neither its methods
            // nor its error apply if the person has since changed servers.
            if normalize_server_url(&self.server_url(cx)).as_deref() != Ok(url.as_str()) {
                model.step = LoginStep::Server;
                model.error = None;
            } else if let LoginStep::Methods { server_name, .. } = &model.step {
                self.remember_server(&url, server_name, cx);
            }
        }
        let step_changed = model.step != self.model.step;
        // The server said the password or the token is wrong: that field is
        // what to fix, so it is selected for typing again (#2172).
        let wrong = match model.error_at {
            _ if model.busy || step_changed || model.error.is_none() => None,
            ErrorAt::Form => None,
            ErrorAt::Password => Some(self.password.clone()),
            ErrorAt::Token => Some(self.token.clone()),
        };
        self.model = model;
        if let Some(field) = wrong {
            window.on_next_frame(move |window, cx| {
                field.update(cx, |field, cx| {
                    window.focus(&field.focus_handle(cx), cx);
                    field.select_all(window, cx);
                });
            });
        }
        if step_changed && self.model.step == LoginStep::Server {
            // Keep credentials for MFA retries, never across server changes.
            // set_value also clears each field's undo history.
            for field in [&self.login_id, &self.password, &self.token] {
                field.update(cx, |input, cx| input.set_value("", window, cx));
            }
            self.picked_ldap = false;
        }
        let on_code = matches!(self.model.step, LoginStep::Mfa { .. });
        if on_code && (step_changed || (self.model.error.is_some() && !self.model.busy)) {
            self.code
                .update(cx, |code, cx| code.set_value("", window, cx));
        }
        if step_changed {
            self.show_token = false;
            self.show_password = false;
            self.scheme_owner = None;
            self.offer_token = false;
            self.focus_step(window, cx);
        }
        cx.notify();
    }

    /// Names another app that opens `mattermost://` links, or `None` once
    /// Matty does; the browser step warns while one is set.
    pub fn set_scheme_owner(&mut self, owner: Option<SharedString>, cx: &mut Context<Self>) {
        self.scheme_owner = owner;
        cx.notify();
    }

    /// Offers "Use a personal access token instead" on the browser step.
    pub fn offer_token(&mut self, cx: &mut Context<Self>) {
        self.offer_token = true;
        cx.notify();
    }

    /// Opens the access token field on the methods step.
    pub fn show_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_token = true;
        let token = self.token.read(cx).focus_handle(cx);
        window.on_next_frame(move |window, cx| window.focus(&token, cx));
        cx.notify();
    }

    fn focus_step(&self, window: &mut Window, cx: &App) {
        let focus = self.step_focus(cx);
        window.on_next_frame(move |window, cx| window.focus(&focus, cx));
    }

    /// What the current step focuses when it opens.
    fn step_focus(&self, cx: &App) -> FocusHandle {
        match &self.model.step {
            LoginStep::Server => self.server.read(cx).focus_handle(cx),
            LoginStep::Methods { methods, .. } if methods.password || methods.ldap => {
                self.login_id.read(cx).focus_handle(cx)
            }
            LoginStep::Methods { methods, .. } if !methods.sso.is_empty() && !self.model.busy => {
                self.first_provider.clone()
            }
            LoginStep::Mfa { .. } => self.code.read(cx).focus_handle(cx),
            LoginStep::Methods { .. } | LoginStep::Browser { .. } => self.focus.clone(),
        }
    }

    /// The password sign-in for what is typed, with `mfa_token` if given.
    fn password_sign_in(&self, mfa_token: Option<String>, cx: &App) -> PasswordSignIn {
        let ldap_only = match &self.model.step {
            LoginStep::Methods { methods, .. } | LoginStep::Mfa { methods, .. } => {
                methods.ldap_only(self.picked_ldap)
            }
            LoginStep::Server | LoginStep::Browser { .. } => false,
        };
        PasswordSignIn {
            login_id: self.login_id.read(cx).value().trim().to_string(),
            password: self.password.read(cx).value().to_string(),
            ldap_only,
            mfa_token,
        }
    }

    /// Puts `url` first among the recent servers, here and in settings.
    fn remember_server(&mut self, url: &str, name: &str, cx: &mut Context<Self>) {
        let Some(store) = SettingsStore::try_global(cx) else {
            return;
        };
        store.update(cx, |store, cx| {
            store.update(cx, |settings| settings.remember_server(url, name))
        });
        self.recent = store.read(cx).get().recent_servers.clone();
    }

    /// The server step's address changed: a complaint about the old one
    /// no longer applies.
    fn server_edited(&mut self, cx: &mut Context<Self>) {
        if self.model.step == LoginStep::Server && !self.model.busy && self.model.error.is_some() {
            self.model.error = None;
            cx.notify();
        }
    }

    /// Focus left the address: say now if it cannot be a server address.
    /// An empty field waits for Continue.
    fn server_left(&mut self, cx: &mut Context<Self>) {
        if self.model.step != LoginStep::Server || self.model.busy {
            return;
        }
        let typed = self.server.read(cx).value().to_string();
        if typed.trim().is_empty() {
            return;
        }
        if let Err(message) = normalize_server_url(&typed) {
            self.model.error = Some(message);
            cx.notify();
        }
    }

    /// Fills the address field with `address`, from a link to a server not
    /// saved yet (#206), for the person to check and continue.
    pub fn prefill_server(&mut self, address: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.step == LoginStep::Server {
            self.server.update(cx, |field, cx| {
                field.set_value(address.to_owned(), window, cx)
            });
        }
    }

    /// Fills in `address` and checks it, as Continue does.
    pub fn check_server(&mut self, address: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.prefill_server(address, window, cx);
        self.submit(Submit::Server, window, cx);
    }

    /// The URL as typed, for the window to keep across steps.
    pub fn server_url(&self, cx: &App) -> String {
        self.server.read(cx).value().to_string()
    }

    fn submit(&mut self, submit: Submit, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.busy {
            return;
        }
        self.model.error_at = ErrorAt::Form;
        match submit {
            Submit::Server => {
                let typed = self.server.read(cx).value().to_string();
                match normalize_server_url(&typed) {
                    Ok(url) => {
                        self.model.error = None;
                        self.checking = Some(url.clone());
                        cx.emit(LoginEvent::CheckServer(url));
                    }
                    Err(message) => self.model.error = Some(message),
                }
            }
            Submit::Password => {
                let sign_in = self.password_sign_in(None, cx);
                if sign_in.login_id.is_empty() || sign_in.password.is_empty() {
                    self.model.error = Some(t!("login-password-missing"));
                } else {
                    self.model.error = None;
                    cx.emit(LoginEvent::SignIn(sign_in));
                }
            }
            Submit::Code => {
                let code = self.code.read(cx).value().to_string();
                if code.len() < MFA_CODE_LEN {
                    self.model.error = Some(t!("login-code-short", digits = MFA_CODE_LEN));
                } else {
                    self.model.error = None;
                    cx.emit(LoginEvent::SignIn(self.password_sign_in(Some(code), cx)));
                }
            }
            Submit::Token => {
                let token = self.token.read(cx).value().trim().to_string();
                if token.is_empty() {
                    self.model.error = Some(t!("login-token-missing"));
                    self.model.error_at = ErrorAt::Token;
                } else {
                    self.model.error = None;
                    cx.emit(LoginEvent::Token(token));
                }
            }
        }
        let _ = window;
        cx.notify();
    }

    fn primary(
        &self,
        id: &'static str,
        label: SharedString,
        submit: Submit,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let busy = self.model.busy;
        Button::new(id)
            .variant(ButtonVariant::Default)
            .size(ButtonSize::Lg)
            .w_full()
            .disabled(busy)
            .aria_label(label.clone())
            .on_click(cx.listener(move |this, _, window, cx| this.submit(submit, window, cx)))
            .when(busy, |button| {
                button.child(
                    Spinner::new(gpui_kit::ElementId::Name(format!("{id}.spinner").into()))
                        .color(theme.colors.primary_foreground),
                )
            })
            .child(label)
    }

    /// The password, with Show and Hide at its end (#2172).
    fn password_input(&self, cx: &mut Context<Self>) -> InputGroup {
        let theme = UiTheme::read(cx).clone();
        let shown = self.show_password;
        let (icon, label) = if shown {
            (LucideIcon::EyeOff, t!("login-password-hide"))
        } else {
            (LucideIcon::Eye, t!("login-password-show"))
        };
        InputGroup::new("login.password.group", Input::new(&self.password))
            .invalid(self.error_for(ErrorAt::Password).is_some())
            .addon(
                InputGroupAddon::new("login.password.addon")
                    .align(InputGroupAddonAlignment::InlineEnd)
                    .button(
                        InputGroupButton::new("login.password.reveal")
                            .aria_label(label)
                            .child(
                                lucide(icon)
                                    .size(scaled(&theme, 14.))
                                    .text_color(theme.colors.muted_foreground),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.show_password = !shown;
                                this.password
                                    .update(cx, |field, cx| field.set_masked(shown, window, cx));
                                cx.notify();
                            })),
                    ),
            )
    }

    /// The error, if it shows at `at`.
    fn error_for(&self, at: ErrorAt) -> Option<SharedString> {
        let here = self.model.error_at == at;
        self.model.error.clone().filter(|_| here)
    }

    fn error_line(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let theme = UiTheme::read(cx).clone();
        self.error_for(ErrorAt::Form).map(|error| {
            div()
                .flex()
                .items_start()
                .gap(theme.space(2.))
                .type_style(style::META, &theme)
                .text_color(theme.colors.destructive)
                .child(
                    lucide(LucideIcon::CircleExclamationPoint)
                        .size(scaled(&theme, 14.))
                        .text_color(theme.colors.destructive)
                        .flex_shrink_0()
                        .mt(theme.space(0.5)),
                )
                // Wraps inside the card instead of running past it.
                .child(div().flex_1().min_w_0().child(error))
        })
    }

    /// Nothing says this person has a server: none checked before, none
    /// that just signed them out, and not adding a second.
    fn may_need_demo(&self) -> bool {
        self.recent.is_empty() && self.model.notice.is_none() && !self.model.adding
    }

    fn server_step(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        div()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .child(Field::new("login.server", &self.server).label(t!("login-address")))
            // Keep Continue and Cancel in place for a one-line URL error.
            // Longer errors still wrap and grow with the card.
            .child(
                div()
                    .min_h(theme.text(style::META.line))
                    .children(self.error_line(cx)),
            )
            .child(self.primary("login.continue", t!("login-continue"), Submit::Server, cx))
            .when(!self.recent.is_empty(), |step| {
                step.child(self.recent_servers(cx))
            })
            // A first look, only for someone who has no server yet.
            .when(self.may_need_demo(), |step| {
                step.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_center()
                        .gap_x(theme.space(1.))
                        .type_style(style::UI, &theme)
                        .text_color(theme.colors.muted_foreground)
                        .child(t!("login-no-server"))
                        .child(
                            Button::new("login.demo")
                                .variant(ButtonVariant::Link)
                                .px(gpui_kit::px(0.))
                                .label(t!("login-try-demo"))
                                .on_click(|_, _, cx| cx.open_url(DEMO_URL)),
                        ),
                )
            })
    }

    /// The servers checked before, after Continue in tab order: one press
    /// checks that server again.
    fn recent_servers(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let rows = self.recent.iter().enumerate().map(|(index, server)| {
            let host = server_host(&server.url).to_string();
            let url = server.url.clone();
            Button::new(gpui_kit::ElementId::NamedInteger(
                "login.recent".into(),
                index as u64,
            ))
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Lg)
            .w_full()
            .justify_start()
            .disabled(self.model.busy)
            .aria_label(t!("login-connect-to", server = server.name.to_string()))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.server
                    .update(cx, |field, cx| field.set_value(url.clone(), window, cx));
                this.submit(Submit::Server, window, cx);
            }))
            .child(
                lucide(LucideIcon::Server)
                    .size(scaled(&theme, 14.))
                    .text_color(muted)
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.colors.foreground)
                    .child(server.name.clone()),
            )
            .when(host != server.name, |row| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .type_style(style::META, &theme)
                        .text_color(muted)
                        .child(host),
                )
            })
        });
        div()
            .flex()
            .flex_col()
            .gap(theme.space(2.))
            .child(
                div()
                    .type_style(style::LABEL, &theme)
                    .text_color(muted)
                    .child(t!("login-recent")),
            )
            .children(rows)
    }

    fn methods_step(
        &self,
        server_name: &SharedString,
        methods: &SignInMethods,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let server_row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(theme.space(2.))
            .px(theme.space(3.))
            .h(theme.space(9.))
            .rounded(theme.radius.md)
            .bg(theme.colors.muted)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(2.))
                    .min_w_0()
                    .child(
                        lucide(LucideIcon::Server)
                            .size(scaled(&theme, 14.))
                            .text_color(muted),
                    )
                    .child(
                        div()
                            .truncate()
                            .type_style(style::UI_STRONG, &theme)
                            .text_color(theme.colors.foreground)
                            .child(server_name.clone()),
                    ),
            )
            .child(
                Button::new("login.change-server")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .aria_label(t!("login-change-server"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.model.error = None;
                        cx.emit(LoginEvent::ChangeServer);
                    }))
                    .child(t!("login-change")),
            );
        let password_form = methods.password || methods.ldap;
        let login_label = methods.login_label(self.picked_ldap);
        let mut card = div()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .child(server_row);
        if password_form {
            card = card
                .when(methods.ldap_choice(), |card| {
                    card.child(self.method_choice(cx))
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme.space(3.))
                        .child(Field::new("login.login-id", &self.login_id).label(login_label))
                        .child({
                            let field =
                                Field::from_control("login.password", self.password_input(cx))
                                    .label(t!("login-password"));
                            match self.error_for(ErrorAt::Password) {
                                Some(error) => field.error(error),
                                None => field,
                            }
                        })
                        .children(
                            methods
                                .forgot_password
                                .clone()
                                .filter(|_| !methods.ldap_only(self.picked_ldap))
                                .map(|url| {
                                    div().flex().justify_end().child(
                                        Button::new("login.forgot-password")
                                            .variant(ButtonVariant::Link)
                                            .size(ButtonSize::Xs)
                                            .on_click(move |_, _, cx| cx.open_url(&url))
                                            .child(t!("login-forgot-password")),
                                    )
                                }),
                        ),
                )
                .children(self.error_line(cx))
                .child(self.primary("login.sign-in", t!("login-sign-in"), Submit::Password, cx));
        } else {
            card = card.children(self.error_line(cx));
        }
        if !methods.sso.is_empty() {
            if password_form {
                card = card.child(Self::or_rule(&theme));
            }
            let buttons = methods.sso.iter().enumerate().map(|(index, provider)| {
                let provider = *provider;
                let name = methods.sso_name(provider).to_string();
                Button::new(gpui_kit::ElementId::Name(
                    format!("login.sso.{}", provider.label()).into(),
                ))
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Lg)
                .when(index == 0 && !password_form, |button| {
                    let focus = self.first_provider.clone();
                    let theme = theme.clone();
                    let busy = self.model.busy;
                    button.style_with(move |base| {
                        style_button(
                            base.track_focus(&focus),
                            busy,
                            ButtonVariant::Outline,
                            ButtonSize::Lg,
                            &theme,
                        )
                    })
                })
                .w_full()
                .disabled(self.model.busy)
                .aria_label(t!("login-continue-with", provider = name.clone()))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(LoginEvent::Sso(provider))))
                .child(
                    lucide(LucideIcon::ExternalLink)
                        .size(scaled(&theme, 14.))
                        .text_color(muted),
                )
                .child(t!("login-continue-with", provider = name))
            });
            card = card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(2.))
                    .children(buttons),
            );
        }
        if let Some(url) = methods.sign_up.clone() {
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(theme.space(1.))
                    .text_size(theme.text(13.))
                    .text_color(muted)
                    .child(t!("login-no-account"))
                    .flex_wrap()
                    .child(
                        Button::new("login.sign-up")
                            .variant(ButtonVariant::Link)
                            .size(ButtonSize::Xs)
                            .on_click(move |_, _, cx| cx.open_url(&url))
                            .child(t!("login-sign-up")),
                    ),
            );
        }
        let token_toggle = Button::new("login.token-toggle")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .aria_label(t!("login-token-show"))
            .text_color(muted)
            .on_click(cx.listener(|this, _, window, cx| {
                this.show_token = !this.show_token;
                if this.show_token {
                    let focus = this.token.read(cx).focus_handle(cx);
                    window.on_next_frame(move |window, cx| window.focus(&focus, cx));
                }
                cx.notify();
            }))
            .child(if self.show_token {
                t!("login-token-hide-toggle")
            } else {
                t!("login-token-show-toggle")
            });
        card = card.child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(theme.space(3.))
                .pt(theme.space(1.))
                .child(token_toggle)
                .when(self.show_token, |col| {
                    col.child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(theme.space(3.))
                            .child({
                                let field = Field::new("login.token", &self.token)
                                    .label(t!("login-token"))
                                    .description(t!("login-token-hint"));
                                match self.error_for(ErrorAt::Token) {
                                    Some(error) => field.error(error),
                                    None => field,
                                }
                            })
                            .child(self.primary(
                                "login.token-sign-in",
                                t!("login-token-sign-in"),
                                Submit::Token,
                                cx,
                            )),
                    )
                }),
        );
        card
    }

    /// Email or username against AD/LDAP, where the server offers both.
    fn method_choice(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        let item = |id: &'static str, value: &'static str, text: SharedString| {
            ToggleGroupItem::new(id, value)
                .aria_label(text.clone())
                .flex_1()
                .child(text)
        };
        ToggleGroup::new("login.method")
            .aria_label(t!("login-method"))
            .segmented(true)
            .w_full()
            .disabled(self.model.busy)
            .value([if self.picked_ldap { "ldap" } else { "password" }])
            .item(item(
                "login.method.password",
                "password",
                t!("login-email-or-username"),
            ))
            .item(item("login.method.ldap", "ldap", t!("login-method-ldap")))
            .on_change(move |next, _, cx| {
                let ldap = next.first().is_some_and(|value| value == "ldap");
                view.update(cx, |this, cx| {
                    this.picked_ldap = ldap;
                    cx.notify();
                })
                .ok();
            })
    }

    /// The code step: six digit cells that submit when full, the error,
    /// Verify, and Back to the password form.
    fn mfa_step(
        &self,
        server_name: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        div()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(2.))
                    .child(field_title(cx).child(t!(
                        "login-mfa-code-for",
                        digits = MFA_CODE_LEN,
                        server = server_name.to_string()
                    )))
                    .child(
                        // gpuicn's field takes a pasted code too, digits
                        // only (#616, gpuicn#147).
                        OtpField::new(&self.code)
                            .aria_label(t!("login-mfa-code"))
                            .disabled(self.model.busy),
                    ),
            )
            .children(self.error_line(cx))
            .child(self.primary("login.verify", t!("login-verify"), Submit::Code, cx))
            .child(
                div().flex().justify_center().child(
                    Button::new("login.mfa-back")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .aria_label(t!("login-back-to-sign-in"))
                        .text_color(theme.colors.muted_foreground)
                        .disabled(self.model.busy)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.model.back_to_methods();
                            this.focus_step(window, cx);
                            cx.notify();
                        }))
                        .child(t!("login-back")),
                ),
            )
    }

    /// Waiting for the browser: what is happening, a spinner while it
    /// does, and Cancel; after a timeout or a failed hand-off, the error
    /// and Retry.
    fn browser_step(
        &self,
        server_name: &SharedString,
        (provider, name): (SsoProvider, SharedString),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let failed = self.model.error.is_some();
        let status = if self.model.busy {
            t!("login-signing-in")
        } else {
            t!("login-waiting-for", provider = name.to_string())
        };
        let status_row = div()
            .flex()
            .items_center()
            .gap(theme.space(2.))
            .px(theme.space(3.))
            .h(theme.space(9.))
            .rounded(theme.radius.md)
            .bg(theme.colors.muted)
            .child(if failed {
                lucide(LucideIcon::Server)
                    .size(scaled(&theme, 14.))
                    .text_color(muted)
                    .into_any_element()
            } else {
                Spinner::new("login.browser.spinner")
                    .color(muted)
                    .into_any_element()
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .type_style(style::UI_STRONG, &theme)
                    .text_color(theme.colors.foreground)
                    .child(server_name.clone()),
            )
            .when(!failed, |row| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .type_style(style::META, &theme)
                        .text_color(muted)
                        .child(status),
                )
            });
        let cancel = Button::new("login.browser.cancel")
            .variant(if failed {
                ButtonVariant::Ghost
            } else {
                ButtonVariant::Outline
            })
            .size(ButtonSize::Lg)
            .w_full()
            .disabled(self.model.busy)
            .aria_label(t!("login-browser-cancel"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.model.error = None;
                cx.emit(LoginEvent::CancelSso);
            }))
            .child(t!("login-cancel"));
        let retry = Button::new("login.browser.retry")
            .variant(ButtonVariant::Default)
            .size(ButtonSize::Lg)
            .w_full()
            .aria_label(t!("login-retry-label", provider = name.to_string()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.model.error = None;
                cx.emit(LoginEvent::Sso(provider));
            }))
            .child(
                lucide(LucideIcon::ExternalLink)
                    .size(scaled(&theme, 14.))
                    .text_color(theme.colors.primary_foreground),
            )
            .child(t!("login-retry"));
        div()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .children(self.scheme_notice(cx))
            .child(status_row)
            .children(self.error_line(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(2.))
                    .when(failed, |col| col.child(retry))
                    .child(cancel)
                    .when(self.offer_token, |col| {
                        col.child(
                            Button::new("login.browser.use-token")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Lg)
                                .w_full()
                                .disabled(self.model.busy)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.model.error = None;
                                    cx.emit(LoginEvent::UseToken);
                                }))
                                .aria_label(t!("login-use-token"))
                                .child(t!("login-use-token")),
                        )
                    }),
            )
    }

    /// The warning that another app opens `mattermost://` links, so the
    /// browser may hand the sign-in to it, with the two ways on (#489).
    fn scheme_notice(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let app = self.scheme_owner.clone()?;
        let theme = UiTheme::read(cx).clone();
        let claim = Button::new("login.browser.claim-links")
            .variant(ButtonVariant::Default)
            .size(ButtonSize::Sm)
            .disabled(self.model.busy)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(LoginEvent::ClaimLinks)))
            .aria_label(t!("login-claim-links"))
            .child(t!("login-claim-links"));
        let dismiss = Button::new("login.browser.keep-links")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .on_click(cx.listener(|this, _, _, cx| {
                this.scheme_owner = None;
                cx.notify();
            }))
            .aria_label(t!("login-continue-anyway"))
            .child(t!("login-continue-anyway"));
        Some(
            Alert::new("login.browser.scheme")
                .variant(AlertVariant::Info)
                .title(t!("login-scheme-title", app = app.as_ref()))
                .description(t!("login-scheme-hint", app = app.as_ref()))
                .child(
                    div()
                        .pt(theme.space(2.))
                        .flex()
                        .gap(theme.space(2.))
                        .child(claim)
                        .child(dismiss),
                ),
        )
    }

    /// Why the card is up, on the steps where the person starts.
    fn notice(&self) -> Option<impl IntoElement + use<>> {
        let starting = matches!(
            self.model.step,
            LoginStep::Server | LoginStep::Methods { .. }
        );
        self.model
            .notice
            .clone()
            .filter(|_| starting)
            .map(|notice| Alert::new("login.notice").description(notice))
    }

    /// A single heading for the current step, including a server-provided title.
    fn hero_text(&self) -> (SharedString, SharedString) {
        match &self.model.step {
            LoginStep::Server if self.model.adding => {
                (t!("login-add-title"), t!("login-address-hint"))
            }
            LoginStep::Server => (t!("login-connect-title"), t!("login-address-hint")),
            LoginStep::Methods { methods, .. } => (
                methods
                    .title
                    .clone()
                    .unwrap_or_else(|| t!("login-sign-in-title")),
                SharedString::default(),
            ),
            LoginStep::Mfa { .. } => (t!("login-mfa-title"), t!("login-mfa-hint")),
            LoginStep::Browser { .. } if self.model.error.is_some() => (
                t!("login-browser-failed-title"),
                t!("login-browser-failed-hint"),
            ),
            LoginStep::Browser { .. } => (
                t!("login-browser-waiting-title"),
                t!("login-browser-waiting-hint"),
            ),
        }
    }

    fn or_rule(theme: &UiTheme) -> impl IntoElement + use<> {
        let rule = || div().flex_1().h(style::hairline()).bg(theme.colors.border);
        div()
            .flex()
            .items_center()
            .gap(theme.space(3.))
            .child(rule())
            .child(
                div()
                    .type_style(style::LABEL, theme)
                    .text_color(theme.colors.muted_foreground)
                    .child("OR"),
            )
            .child(rule())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Submit {
    Server,
    Password,
    Code,
    Token,
}

impl Render for LoginView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let body = match self.model.step.clone() {
            LoginStep::Server => self.server_step(cx).into_any_element(),
            LoginStep::Methods {
                server_name,
                methods,
            } => self
                .methods_step(&server_name, &methods, cx)
                .into_any_element(),
            LoginStep::Mfa { server_name, .. } => {
                self.mfa_step(&server_name, cx).into_any_element()
            }
            LoginStep::Browser {
                server_name,
                provider,
                methods,
            } => self
                .browser_step(&server_name, (provider, methods.sso_name(provider)), cx)
                .into_any_element(),
        };
        let narrow = window.viewport_size().width < scaled(&theme, 520.);
        let (title, hint) = self.hero_text();
        let brand = match &self.model.step {
            LoginStep::Methods { methods, .. } | LoginStep::Mfa { methods, .. } => {
                methods.brand.clone()
            }
            _ => None,
        };
        let (image, description) = match brand {
            Some(brand) => (brand.image, brand.text.unwrap_or(hint)),
            None => (None, hint),
        };
        let form = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(theme.space(5.))
            .when(!narrow, |card| {
                card.p(theme.space(7.))
                    .rounded(theme.radius.xl)
                    .bg(theme.colors.card)
                    .border(style::hairline())
                    .border_color(theme.colors.border)
            })
            .children(image.map(|image| {
                use gpui_kit::StyledImage as _;
                gpui_kit::img(gpui_kit::ImageSource::Image(image.0))
                    .max_w_full()
                    .max_h(scaled(&theme, 116.))
                    .object_fit(gpui_kit::ObjectFit::Contain)
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(2.))
                    .child(
                        div()
                            .text_size(theme.text(if narrow { 23. } else { 26. }))
                            .line_height(theme.text(32.))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(theme.colors.foreground)
                            .child(title),
                    )
                    .when(!description.is_empty(), |heading| {
                        heading.child(
                            div()
                                .type_style(style::BODY, &theme)
                                .text_color(theme.colors.muted_foreground)
                                .child(description),
                        )
                    }),
            )
            .children(self.notice())
            .child(body);
        let card = div()
            .w_full()
            .max_w(scaled(&theme, CARD_WIDTH))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(theme.space(5.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(2.))
                    .child(style::mark(theme.space(7.)))
                    .child(
                        div()
                            .text_size(theme.text(18.))
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(theme.colors.foreground)
                            .child("Matty"), // i18n-ignore: product name
                    ),
            )
            .child(form)
            .when(self.model.adding, |column| {
                column.child(
                    div().flex().justify_center().child(
                        Button::new("login.cancel")
                            .variant(ButtonVariant::Ghost)
                            .label(t!("login-cancel"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(LoginEvent::Cancel))),
                    ),
                )
            })
            .child(
                div()
                    .type_style(style::META, &theme)
                    .text_color(theme.colors.muted_foreground)
                    .child(t!("login-footer")),
            );
        // Keep the brand and footer in the same scroll area as the form.
        // Short windows can then scroll all the way to the last provider.
        div()
            .id("login.page")
            .track_focus(&self.focus)
            .when(self.model.adding, |page| {
                page.key_context(crate::actions::ADD_SERVER)
                    .on_action(
                        cx.listener(|_, _: &crate::actions::CancelAddServer, _, cx| {
                            cx.emit(LoginEvent::Cancel);
                        }),
                    )
            })
            .size_full()
            .overflow_y_scroll()
            .bg(theme.colors.background)
            .child(
                div()
                    .min_h_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .p(theme.space(if narrow { 5. } else { 8. }))
                    .child(card),
            )
    }
}

const CARD_WIDTH: f32 = 460.;

/// Matty on the web with made-up channels: no server, no account.
const DEMO_URL: &str = "https://demo.karyalabs.dev/matty/";

#[cfg(test)]
mod tests {
    use super::*;

    fn methods(password: bool, ldap: bool) -> SignInMethods {
        SignInMethods {
            sso_names: Vec::new(),
            brand: None,
            title: None,
            password,
            ldap,
            sso: Vec::new(),
            forgot_password: None,
            sign_up: None,
        }
    }

    fn at_methods() -> LoginModel {
        LoginModel {
            step: LoginStep::Methods {
                server_name: "chat.example.com".into(),
                methods: methods(true, false),
            },
            busy: true,
            error: None,
            error_at: ErrorAt::Form,
            notice: None,
            adding: false,
        }
    }

    #[test]
    fn the_ldap_choice_shows_only_when_the_server_offers_both() {
        assert!(methods(true, true).ldap_choice());
        assert!(!methods(true, false).ldap_choice());
        assert!(!methods(false, true).ldap_choice());
    }

    #[test]
    fn ldap_only_is_sent_for_an_ldap_only_server_or_when_picked() {
        assert!(methods(false, true).ldap_only(false));
        assert!(methods(true, true).ldap_only(true));
        assert!(!methods(true, true).ldap_only(false));
        // Without LDAP on the server, a stale pick never sends it.
        assert!(!methods(true, false).ldap_only(true));
        assert_eq!(methods(false, true).login_label(false), "AD/LDAP username");
        assert_eq!(methods(true, true).login_label(false), "Email or username");
        assert_eq!(methods(true, true).login_label(true), "AD/LDAP username");
    }

    #[test]
    fn an_mfa_answer_moves_to_the_code_step_and_back_keeps_the_server() {
        let mut model = at_methods();
        model.sign_in_failed(SignInFailure::MfaRequired);
        assert_eq!(
            model.step,
            LoginStep::Mfa {
                server_name: "chat.example.com".into(),
                methods: methods(true, false),
            }
        );
        assert!(!model.busy);
        assert_eq!(model.error, None);

        model.back_to_methods();
        assert_eq!(
            model,
            LoginModel {
                busy: false,
                ..at_methods()
            }
        );
    }

    #[test]
    fn a_wrong_code_stays_on_the_code_step_with_an_error() {
        let mut model = at_methods();
        model.sign_in_failed(SignInFailure::MfaRequired);
        model.busy = true;
        model.sign_in_failed(SignInFailure::MfaRequired);
        assert!(matches!(model.step, LoginStep::Mfa { .. }));
        assert!(!model.busy);
        assert!(
            model
                .error
                .as_ref()
                .is_some_and(|e| e.contains("code is not right"))
        );

        model.sign_in_failed(SignInFailure::Message("Locked.".into()));
        assert!(matches!(model.step, LoginStep::Mfa { .. }));
        assert_eq!(model.error, Some("Locked.".into()));
    }

    #[test]
    fn other_failures_stay_on_the_password_form() {
        let mut model = at_methods();
        model.sign_in_failed(SignInFailure::Message("Wrong password.".into()));
        assert!(matches!(model.step, LoginStep::Methods { .. }));
        assert_eq!(model.error, Some("Wrong password.".into()));
    }

    /// Only a refused password marks the password (#2172); a server that
    /// could not be reached leaves it alone.
    #[gpui_kit::test]
    fn only_wrong_credentials_mark_their_field(cx: &mut gpui_kit::TestAppContext) {
        let failed = |failure: SignInFailure| {
            let mut model = at_methods();
            model.sign_in_failed(failure);
            model
        };
        let mut card = Card::open(
            cx,
            LoginModel {
                busy: false,
                ..at_methods()
            },
        );
        let view = card.view.clone();
        let marked = |card: &mut Card, at: ErrorAt| {
            card.cx
                .update(|_, cx| view.read(cx).error_for(at).is_some())
        };
        card.set_model(failed(SignInFailure::Message(
            "Can't reach chat.example.com.".into(),
        )));
        assert!(marked(&mut card, ErrorAt::Form), "it still says so");
        assert!(!marked(&mut card, ErrorAt::Password));
        assert!(!marked(&mut card, ErrorAt::Token));

        // Straight to the view: the harness's `set_model` puts focus back on
        // the step's first field, and where it goes is the point.
        let fail = |card: &mut Card, failure| {
            let model = failed(failure);
            card.cx
                .update(|window, cx| view.update(cx, |view, cx| view.set_model(model, window, cx)));
            // Focus moves on the next frame.
            card.redraw();
            card.cx.update(|window, cx| window.simulate_next_frame(cx));
            card.redraw();
        };
        fail(&mut card, SignInFailure::WrongPassword("Wrong.".into()));
        assert!(marked(&mut card, ErrorAt::Password));
        assert!(!marked(&mut card, ErrorAt::Form), "said once");
        // The password has focus, and typing takes the complaint back.
        card.type_text("x");
        assert_eq!(card.error(), None);

        card.cx.update(|window, cx| {
            view.update(cx, |view, cx| view.show_token(window, cx));
        });
        card.redraw();
        fail(&mut card, SignInFailure::BadToken("Not that one.".into()));
        assert!(marked(&mut card, ErrorAt::Token));
        assert!(!marked(&mut card, ErrorAt::Password));
        card.type_text("x");
        assert_eq!(card.error(), None);
    }

    #[test]
    fn a_sign_in_never_prints_its_password_or_code() {
        let sign_in = PasswordSignIn {
            login_id: "arya".into(),
            password: "hunter2".into(),
            ldap_only: false,
            mfa_token: Some("123456".into()),
        };
        let printed = format!("{:?}", LoginEvent::SignIn(sign_in));
        assert!(printed.contains("arya"));
        assert!(!printed.contains("hunter2"));
        assert!(!printed.contains("123456"));
    }

    #[test]
    fn browser_step_goes_back_to_the_same_methods() {
        let methods = LoginStep::Methods {
            server_name: "chat.example.com".into(),
            methods: SignInMethods {
                sso_names: Vec::new(),
                brand: None,
                title: None,
                password: true,
                ldap: false,
                sso: vec![SsoProvider::GitLab, SsoProvider::Saml],
                forgot_password: None,
                sign_up: None,
            },
        };
        let waiting = methods.to_browser(SsoProvider::Saml);
        assert!(matches!(
            waiting,
            LoginStep::Browser {
                provider: SsoProvider::Saml,
                ..
            }
        ));
        assert_eq!(waiting.back_to_methods(), methods);
        // Retry keeps waiting on the provider asked for.
        assert!(matches!(
            waiting.to_browser(SsoProvider::GitLab),
            LoginStep::Browser {
                provider: SsoProvider::GitLab,
                ..
            }
        ));
        assert_eq!(
            LoginStep::Server.to_browser(SsoProvider::GitLab),
            LoginStep::Server
        );
    }

    /// The sign-in card alone in a window, with the events it sends.
    struct Card {
        view: Entity<LoginView>,
        cx: gpui_kit::VisualTestContext,
        events: std::rc::Rc<std::cell::RefCell<Vec<LoginEvent>>>,
    }

    impl Card {
        fn open(cx: &mut gpui_kit::TestAppContext, model: LoginModel) -> Self {
            cx.update(|cx| {
                crate::ui::theme::init(cx);
                crate::settings::SettingsStore::init(None, cx);
            });
            let window = cx.add_window(|window, cx| {
                window.activate_window();
                LoginView::new(model, window, cx)
            });
            let view = window.root(cx).unwrap();
            let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let sent = events.clone();
            cx.update(|cx| {
                cx.subscribe(&view, move |_, event: &LoginEvent, _| {
                    sent.borrow_mut().push(event.clone())
                })
                .detach()
            });
            let cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
            let mut card = Self { view, cx, events };
            card.focus_step();
            card
        }

        /// What the view's next frame does: focus the step's first control.
        fn focus_step(&mut self) {
            let view = self.view.clone();
            self.cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                view.read(cx).step_focus(cx).focus(window, cx);
                window.draw(cx).clear(cx);
            });
        }

        fn press(&mut self, keys: &'static str) {
            for key in keys.split(' ') {
                let keystroke = gpui_kit::Keystroke::parse(key).unwrap();
                self.cx.simulate_event(gpui_kit::KeyDownEvent {
                    keystroke: keystroke.clone(),
                    is_held: false,
                    prefer_character_input: false,
                });
                self.cx.simulate_event(gpui_kit::KeyUpEvent { keystroke });
                self.redraw();
            }
        }

        fn type_text(&mut self, text: &str) {
            self.cx.simulate_input(text);
            self.redraw();
        }

        fn redraw(&mut self) {
            self.cx.update(|window, cx| window.draw(cx).clear(cx));
        }

        fn sent(&self) -> Vec<LoginEvent> {
            self.events.borrow().clone()
        }

        fn error(&mut self) -> Option<SharedString> {
            let view = self.view.clone();
            self.cx.update(|_, cx| view.read(cx).model().error.clone())
        }

        fn typed(&mut self) -> String {
            let view = self.view.clone();
            self.cx.update(|_, cx| view.read(cx).server_url(cx))
        }

        fn set_model(&mut self, model: LoginModel) {
            let view = self.view.clone();
            self.cx
                .update(|window, cx| view.update(cx, |view, cx| view.set_model(model, window, cx)));
            self.focus_step();
        }
    }

    impl Card {
        /// Whether anything on screen is labelled `label`.
        fn shows(&mut self, label: &str) -> bool {
            self.redraw();
            self.cx.update(|window, _| {
                use gpui_kit::test::TestQueryExt as _;
                window
                    .elements()
                    .into_iter()
                    .any(|element| element.label().is_some_and(|l| l == label))
            })
        }

        fn click(&mut self, label: &str) {
            self.redraw();
            let at = self.cx.update(|window, _| {
                use gpui_kit::test::TestQueryExt as _;
                window
                    .elements()
                    .into_iter()
                    .find(|element| element.label().is_some_and(|l| l == label))
                    .unwrap_or_else(|| panic!("nothing is labelled {label:?}"))
                    .bounds()
                    .center()
            });
            self.cx.simulate_click(at, gpui_kit::Modifiers::none());
            self.redraw();
        }
    }

    fn waiting_for_gitlab() -> LoginModel {
        LoginModel {
            step: LoginStep::Browser {
                server_name: "chat.example.com".into(),
                methods: SignInMethods {
                    sso_names: Vec::new(),
                    brand: None,
                    title: None,
                    password: true,
                    ldap: false,
                    sso: vec![SsoProvider::GitLab],
                    forgot_password: None,
                    sign_up: None,
                },
                provider: SsoProvider::GitLab,
            },
            busy: false,
            error: None,
            error_at: ErrorAt::Form,
            notice: None,
            adding: false,
        }
    }

    #[gpui_kit::test]
    fn another_app_holding_mattermost_links_is_named_with_a_way_out(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let mut card = Card::open(cx, waiting_for_gitlab());
        assert!(!card.shows("Make Matty open them"), "no notice until asked");

        let view = card.view.clone();
        card.cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.set_scheme_owner(Some("Mattermost".into()), cx)
            })
        });
        assert!(card.shows("Make Matty open them"));
        card.click("Make Matty open them");
        assert_eq!(card.sent(), [LoginEvent::ClaimLinks]);

        card.click("Continue anyway");
        assert!(
            !card.shows("Make Matty open them"),
            "Continue anyway hides it"
        );
    }

    #[gpui_kit::test]
    fn a_long_wait_offers_an_access_token(cx: &mut gpui_kit::TestAppContext) {
        let mut card = Card::open(cx, waiting_for_gitlab());
        assert!(!card.shows("Use a personal access token instead"));
        let view = card.view.clone();
        card.cx
            .update(|_, cx| view.update(cx, |view, cx| view.offer_token(cx)));
        card.click("Use a personal access token instead");
        assert_eq!(card.sent(), [LoginEvent::UseToken]);

        // Leaving the step forgets the offer.
        let mut methods = waiting_for_gitlab();
        methods.step = methods.step.back_to_methods();
        card.set_model(methods);
        card.set_model(waiting_for_gitlab());
        assert!(!card.shows("Use a personal access token instead"));
    }

    #[gpui_kit::test]
    fn escape_cancels_only_when_adding_a_server(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::actions::bind);
        let mut card = Card::open(cx, LoginModel::default());
        card.press("escape");
        assert!(card.sent().is_empty());
        card.set_model(LoginModel {
            adding: true,
            ..LoginModel::default()
        });
        card.press("enter escape");
        assert_eq!(card.sent(), [LoginEvent::Cancel]);
    }

    #[gpui_kit::test]
    fn enter_in_the_address_checks_it_with_https(cx: &mut gpui_kit::TestAppContext) {
        let mut card = Card::open(cx, LoginModel::default());
        card.type_text("chat.example.com");
        card.press("enter");
        assert_eq!(
            card.sent(),
            [LoginEvent::CheckServer("https://chat.example.com".into())]
        );
    }

    #[gpui_kit::test]
    fn enter_chooses_the_first_provider_on_an_sso_only_server(cx: &mut gpui_kit::TestAppContext) {
        let mut card = Card::open(cx, LoginModel::default());
        let mut sso = methods(false, false);
        sso.sso = vec![SsoProvider::Google, SsoProvider::GitLab];
        card.set_model(LoginModel {
            step: LoginStep::Methods {
                server_name: "chat.example.com".into(),
                methods: sso,
            },
            ..LoginModel::default()
        });
        card.press("enter");
        assert_eq!(card.sent(), [LoginEvent::Sso(SsoProvider::Google)]);
    }

    #[gpui_kit::test]
    fn tab_goes_from_the_address_to_continue(cx: &mut gpui_kit::TestAppContext) {
        let mut card = Card::open(cx, LoginModel::default());
        card.type_text("chat.example.com");
        // Enter on the focused Continue button submits too.
        card.press("tab enter");
        assert_eq!(
            card.sent(),
            [LoginEvent::CheckServer("https://chat.example.com".into())]
        );
    }

    #[gpui_kit::test]
    fn leaving_a_bad_address_says_why_and_typing_clears_it(cx: &mut gpui_kit::TestAppContext) {
        let mut card = Card::open(cx, LoginModel::default());
        // Leaving the empty field says nothing yet.
        card.press("tab");
        assert_eq!(card.error(), None);
        card.press("shift-tab");
        card.type_text("justaword");
        card.press("tab");
        assert_eq!(
            card.error(),
            Some("That does not look like a server address.".into())
        );
        assert!(card.sent().is_empty());
        card.press("shift-tab");
        card.type_text(".com");
        assert_eq!(card.error(), None);
    }

    #[gpui_kit::test]
    fn the_address_stays_editable_while_a_check_runs(cx: &mut gpui_kit::TestAppContext) {
        let mut card = Card::open(cx, LoginModel::default());
        card.type_text("chat.example.com");
        card.press("enter");
        card.set_model(LoginModel {
            busy: true,
            ..LoginModel::default()
        });
        card.type_text("/x");
        assert_eq!(card.typed(), "chat.example.com/x");
        // A second Enter waits for the first check.
        card.press("enter");
        assert_eq!(card.sent().len(), 1);
        // The reply for the original address cannot advance the edited form.
        card.set_model(LoginModel {
            busy: false,
            ..at_methods()
        });
        assert!(card.shows("Continue"));
        let view = card.view.clone();
        card.cx
            .update(|_, cx| assert!(view.read(cx).recent.is_empty()));
        card.press("enter");
        assert_eq!(
            card.sent().last(),
            Some(&LoginEvent::CheckServer(
                "https://chat.example.com/x".into()
            ))
        );
    }

    #[gpui_kit::test]
    fn changing_servers_clears_credentials(cx: &mut gpui_kit::TestAppContext) {
        let mut card = Card::open(
            cx,
            LoginModel {
                busy: false,
                ..at_methods()
            },
        );
        let view = card.view.clone();
        card.cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                for field in [&view.login_id, &view.password, &view.token] {
                    field.update(cx, |input, cx| input.set_value("test", window, cx));
                }
                view.picked_ldap = true;
            });
        });
        card.set_model(LoginModel::default());
        card.cx.update(|_, cx| {
            let view = view.read(cx);
            for field in [&view.login_id, &view.password, &view.token] {
                assert!(field.read(cx).value().is_empty());
            }
            assert!(!view.picked_ldap);
        });
    }

    #[gpui_kit::test]
    fn a_server_that_answers_is_remembered_and_offered_again(cx: &mut gpui_kit::TestAppContext) {
        let mut card = Card::open(cx, LoginModel::default());
        assert!(card.shows("Try the demo"));
        card.set_model(LoginModel {
            notice: Some("You were signed out.".into()),
            ..LoginModel::default()
        });
        assert!(!card.shows("Try the demo"), "they have a server");
        card.set_model(LoginModel::default());
        card.type_text("chat.example.com");
        card.press("enter");
        card.set_model(LoginModel {
            step: LoginStep::Methods {
                server_name: "Example Chat".into(),
                methods: methods(true, false),
            },
            ..LoginModel::default()
        });
        let recent = card.cx.update(|_, cx| {
            crate::settings::SettingsStore::global(cx)
                .read(cx)
                .get()
                .recent_servers
                .clone()
        });
        assert_eq!(
            recent,
            [RecentServer {
                url: "https://chat.example.com".into(),
                name: "Example Chat".into(),
            }]
        );

        // Back on the server step, Tab passes Continue to the recent
        // server, and Enter checks it again.
        card.set_model(LoginModel::default());
        assert!(!card.shows("Try the demo"));
        card.press("tab tab enter");
        assert_eq!(
            card.sent().last(),
            Some(&LoginEvent::CheckServer("https://chat.example.com".into()))
        );
    }

    #[test]
    fn a_host_drops_the_scheme_and_path() {
        assert_eq!(
            server_host("https://chat.example.com/sub"),
            "chat.example.com"
        );
        assert_eq!(server_host("http://localhost:8065"), "localhost:8065");
    }

    #[test]
    fn assumes_https_and_trims() {
        assert_eq!(
            normalize_server_url("  chat.example.com/ "),
            Ok("https://chat.example.com".to_string())
        );
        assert_eq!(
            normalize_server_url("http://localhost:8065"),
            Ok("http://localhost:8065".to_string())
        );
        assert_eq!(
            normalize_server_url("https://mm.example.com/subpath/"),
            Ok("https://mm.example.com/subpath".to_string())
        );
    }

    #[test]
    fn copied_mattermost_pages_keep_the_server_mount() {
        for page in [
            "channels/town-square?from=chat#latest",
            "pl/abc123/",
            "messages/@ada.lovelace",
        ] {
            assert_eq!(
                normalize_server_url(&format!("chat.example.com:8443/mm/tech/{page}")),
                Ok("https://chat.example.com:8443/mm".into())
            );
        }
        assert_eq!(
            normalize_server_url("http://localhost:8065/tech/channels/general"),
            Ok("http://localhost:8065".into())
        );
        assert_eq!(
            normalize_server_url("chat.example.com/apps/messages/team?next=https://example.com"),
            Ok("https://chat.example.com/apps/messages/team".into())
        );
    }

    #[test]
    fn rejects_what_is_not_an_address() {
        assert!(normalize_server_url("").is_err());
        assert!(normalize_server_url("ftp://files.example.com").is_err());
        assert!(normalize_server_url("not an address").is_err());
        assert!(normalize_server_url("justaword").is_err());
    }
}
