//! "Edit profile" (#212): the user's own names, nickname, position,
//! username and email, saved with `PUT users/{id}/patch`. Only changed
//! fields are sent, and a new email goes with the current password. The picture changes at once, apart from Save.

use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Window, div, prelude::FluentBuilder as _,
};
use std::collections::HashMap;

use matty_api::ProfilePatch;
use matty_api::models::ProfileField;
use matty_model::usernames::{self, UsernameProblem};
use serde_json::Value;

use crate::fields::{FocusSoon as _, TextEntity as _, save_on_enter};
use crate::style::{
    self, TypeStyleExt as _, actions_row, cancel, col, ghost_sm, outline_sm, primary, row,
};
use crate::t;
use matty_sync::Request;

use crate::ui::{
    avatar::{Avatar, AvatarSize},
    dialog::{DialogHandle, dialog, dialog_description, dialog_popup, dialog_title},
    field::Field,
    input::InputState,
    select::{Select, SelectEvent, SelectItem, SelectState},
    theme::UiTheme,
};

/// The editable fields, as the server has them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileFields {
    pub first_name: String,
    pub last_name: String,
    pub nickname: String,
    pub position: String,
    pub username: String,
    pub email: String,
    /// Whether the user signs in with email and password, the only users
    /// whose email Matty may change; SSO and LDAP keep it in sync.
    pub email_editable: bool,
    /// How the user signs in when not with a password: Mattermost's
    /// `auth_service`, such as `gitlab` or `ldap`.
    pub sign_in: String,
    /// Whose profile it is, for the picture.
    pub user_id: String,
    /// True when the user uploaded a picture, rather than the generated one.
    pub custom_picture: bool,
    /// The fields the sign-in service owns: shown, not editable.
    pub locks: matty_api::capabilities::ProfileLocks,
}

impl ProfileFields {
    pub fn of(user: &matty_api::models::User) -> Self {
        Self {
            user_id: user.id.clone(),
            // Mattermost marks a reset picture with a negative time.
            custom_picture: user.last_picture_update > 0,
            first_name: user.first_name.clone(),
            last_name: user.last_name.clone(),
            nickname: user.nickname.clone(),
            position: user.position.clone(),
            username: user.username.clone(),
            email: user.email.clone(),
            email_editable: user.signs_in_with_password(),
            sign_in: user.auth_service.clone(),
            locks: Default::default(),
        }
    }

    /// What changed from `before`, each field trimmed.
    pub fn patch_from(&self, before: &Self) -> ProfilePatch {
        let changed = |now: &str, then: &str| {
            let now = now.trim();
            (now != then).then(|| now.to_string())
        };
        let locks = before.locks;
        ProfilePatch {
            first_name: changed(&self.first_name, &before.first_name).filter(|_| !locks.name),
            last_name: changed(&self.last_name, &before.last_name).filter(|_| !locks.name),
            nickname: changed(&self.nickname, &before.nickname).filter(|_| !locks.nickname),
            position: changed(&self.position, &before.position).filter(|_| !locks.position),
            username: changed(&self.username, &before.username).filter(|_| !locks.username),
            email: changed(&self.email, &before.email)
                .filter(|_| before.email_editable)
                .map(|email| email.to_lowercase()),
            ..ProfilePatch::default()
        }
    }
}

/// The option ids a select's value holds: one id, or a list of them.
fn chosen_options(value: &Value) -> Vec<String> {
    match value {
        Value::String(id) if !id.is_empty() => vec![id.clone()],
        Value::Array(ids) => ids
            .iter()
            .filter_map(|id| id.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

/// A value the user can't change, as text: a select's option names, or
/// the text itself.
fn shown_value(field: &ProfileField, value: &Value) -> String {
    let ids = chosen_options(value);
    if field.attrs.options.is_empty() {
        return ids.join(", ");
    }
    ids.iter()
        .filter_map(|id| field.attrs.options.iter().find(|option| &option.id == id))
        .map(|option| option.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Whether two values mean the same: nothing set and an empty value do.
fn same_value(now: &Value, before: &Value) -> bool {
    let empty = |value: &Value| match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        _ => false,
    };
    now == before || (empty(now) && empty(before))
}

/// Why `email` is not an address, or `None` when it looks like one.
pub fn email_problem(email: &str) -> Option<SharedString> {
    let email = email.trim();
    let looks_right = email.split_once('@').is_some_and(|(name, domain)| {
        !name.is_empty() && !domain.is_empty() && !domain.contains('@')
    }) && !email.contains(char::is_whitespace);
    (!looks_right).then(|| t!("profile-email-invalid"))
}

/// Mattermost's limits.
pub const MAX_NAME: usize = 64;
pub const MAX_NICKNAME: usize = 64;
pub const MAX_POSITION: usize = 128;

/// Why `username` is not one the server takes, or `None` when it is.
pub fn username_problem(username: &str) -> Option<SharedString> {
    Some(match usernames::username_problem(username.trim())? {
        UsernameProblem::Length => t!("profile-username-length"),
        UsernameProblem::Start => t!("profile-username-start"),
        UsernameProblem::Characters => t!("profile-username-characters"),
    })
}

/// The user changed custom profile attributes: the new values by field id.
#[derive(Clone, Debug, PartialEq)]
pub struct AttributesSaved(pub HashMap<String, Value>);

/// How one custom profile attribute is edited.
enum AttributeControl {
    Text(Entity<InputState>),
    /// A select, or a multiselect when the state takes several.
    Choice(Entity<SelectState>),
    /// Shown, not editable: an admin manages it, the sign-in service syncs
    /// it, or Matty can't edit its kind.
    Shown {
        value: String,
        synced: bool,
    },
}

/// A custom profile attribute (Enterprise) in the dialog.
struct Attribute {
    field_id: String,
    label: SharedString,
    /// The value when the dialog opened, as the server sends it.
    before: Value,
    multiple: bool,
    control: AttributeControl,
}

/// The image types the server takes for a profile picture.
const PICTURE_TYPES: [&str; 5] = ["jpg", "jpeg", "png", "gif", "bmp"];

/// Why `path` can't be a profile picture, or `None` when it can.
pub fn picture_problem(path: &std::path::Path) -> Option<SharedString> {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    (!PICTURE_TYPES.contains(&extension.as_str())).then(|| t!("profile-picture-type"))
}

/// Asks for an image file and hands `done` its bytes and name, or why it
/// can't be used: `wrong_type` for one the server doesn't take.
pub(crate) fn pick_image<V: 'static>(
    prompt: SharedString,
    wrong_type: SharedString,
    done: impl FnOnce(&mut V, Result<(Vec<u8>, String), SharedString>, &mut Context<V>) + 'static,
    window: &mut Window,
    cx: &mut Context<V>,
) {
    let chosen = crate::attachments::choose_files(false, Some(prompt), cx);
    cx.spawn_in(window, async move |this, cx| {
        let Some(file) = chosen.await.into_iter().next() else {
            return;
        };
        let name = file.file_name().unwrap_or_else(|| "picture".into());
        let picked = if picture_problem(std::path::Path::new(&name)).is_some() {
            Err(wrong_type)
        } else {
            cx.background_executor()
                .spawn(async move { file.read() })
                .await
                .map(|bytes| (bytes, name))
                .map_err(|_| t!("profile-picture-unreadable"))
        };
        this.update(cx, |this, cx| {
            done(this, picked, cx);
            cx.notify();
        })
        .ok();
    })
    .detach();
}

struct Inputs {
    first_name: Entity<InputState>,
    last_name: Entity<InputState>,
    nickname: Entity<InputState>,
    position: Entity<InputState>,
    username: Entity<InputState>,
    email: Entity<InputState>,
    /// The current password, asked for once the email changes.
    password: Entity<InputState>,
}

pub struct ProfileEditor {
    dialog: DialogHandle,
    inputs: Inputs,
    /// The fields when the dialog opened.
    before: ProfileFields,
    focus_first: bool,
    /// Why the last picked picture was refused.
    picture_error: Option<SharedString>,
    /// The admin's custom profile attributes, once the server sent them.
    attributes: Vec<Attribute>,
    _attribute_subscriptions: Vec<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Request> for ProfileEditor {}
impl EventEmitter<AttributesSaved> for ProfileEditor {}

impl ProfileEditor {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = || cx.new(|cx| InputState::new(window, cx));
        let inputs = Inputs {
            first_name: input(),
            last_name: input(),
            nickname: input(),
            position: input(),
            username: input(),
            email: input(),
            password: cx.new(|cx| InputState::new(window, cx).masked(true)),
        };
        let subscriptions = [
            &inputs.first_name,
            &inputs.last_name,
            &inputs.nickname,
            &inputs.position,
            &inputs.username,
            &inputs.email,
            &inputs.password,
        ]
        .map(|input| save_on_enter(input, Self::save, window, cx))
        .into();
        Self {
            dialog: DialogHandle::new(false),
            inputs,
            before: ProfileFields::default(),
            focus_first: false,
            picture_error: None,
            attributes: Vec::new(),
            _attribute_subscriptions: Vec::new(),
            _subscriptions: subscriptions,
        }
    }

    /// Whether the dialog is open.
    pub fn is_open(&self) -> bool {
        self.dialog.is_open()
    }

    pub fn open(&mut self, fields: ProfileFields, window: &mut Window, cx: &mut Context<Self>) {
        for (input, value) in [
            (&self.inputs.first_name, &fields.first_name),
            (&self.inputs.last_name, &fields.last_name),
            (&self.inputs.nickname, &fields.nickname),
            (&self.inputs.position, &fields.position),
            (&self.inputs.username, &fields.username),
            (&self.inputs.email, &fields.email),
            (&self.inputs.password, &String::new()),
        ] {
            input.set_text(value.clone(), window, cx);
        }
        self.before = fields;
        self.picture_error = None;
        // The user's own come again from the server.
        self.attributes.clear();
        self._attribute_subscriptions.clear();
        self.dialog.open(window, cx);
        self.focus_first = true;
        cx.notify();
    }

    /// Shows the admin's custom profile attributes with the user's values,
    /// in the admin's order: as text boxes, selects and multiselects, or
    /// as plain values for what the user can't change.
    pub fn set_attributes(
        &mut self,
        fields: &[ProfileField],
        values: &HashMap<String, Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut fields: Vec<&ProfileField> = fields
            .iter()
            .filter(|field| field.delete_at == 0 && field.attrs.visibility != "hidden")
            .collect();
        fields.sort_by(|a, b| a.attrs.sort_order.total_cmp(&b.attrs.sort_order));
        self.attributes.clear();
        self._attribute_subscriptions.clear();
        for field in fields {
            let before = values.get(&field.id).cloned().unwrap_or(Value::Null);
            let label: SharedString = if field.attrs.display_name.is_empty() {
                field.name.clone().into()
            } else {
                field.attrs.display_name.clone().into()
            };
            let attrs = &field.attrs;
            let synced =
                !attrs.ldap.is_empty() || !attrs.saml.is_empty() || !attrs.openid.is_empty();
            let locked = synced
                || !attrs.managed.is_empty()
                || attrs.protected
                || attrs.options_omitted
                || attrs.access_mode == "source_only";
            let multiple = field.kind == "multiselect";
            let control = match field.kind.as_str() {
                "text" if !locked => {
                    let input = cx.new(|cx| InputState::new(window, cx));
                    let text = before.as_str().unwrap_or_default().to_string();
                    input.set_text(text, window, cx);
                    self._attribute_subscriptions.push(save_on_enter(
                        &input,
                        Self::save,
                        window,
                        cx,
                    ));
                    AttributeControl::Text(input)
                }
                "select" | "multiselect" if !locked => {
                    let items = field
                        .attrs
                        .options
                        .iter()
                        .map(|option| SelectItem::new(option.id.clone(), option.name.clone()));
                    let chosen = chosen_options(&before);
                    let state = cx.new(|cx| {
                        let mut state = SelectState::new(items, window, cx).multiple(multiple);
                        if multiple {
                            state.set_values(chosen.into_iter().map(Into::into), cx);
                        } else {
                            state.set_value(chosen.into_iter().next().map(Into::into), window, cx);
                        }
                        state
                    });
                    self._attribute_subscriptions
                        .push(cx.subscribe(&state, |_, _, _: &SelectEvent, cx| cx.notify()));
                    AttributeControl::Choice(state)
                }
                _ => AttributeControl::Shown {
                    value: shown_value(field, &before),
                    synced,
                },
            };
            self.attributes.push(Attribute {
                field_id: field.id.clone(),
                label,
                before,
                multiple,
                control,
            });
        }
        cx.notify();
    }

    /// The attributes the user changed, by field id.
    fn attribute_changes(&self, cx: &gpui_kit::App) -> HashMap<String, Value> {
        self.attributes
            .iter()
            .filter_map(|attribute| {
                let now = match &attribute.control {
                    AttributeControl::Text(input) => Value::String(input.typed(cx)),
                    AttributeControl::Choice(state) if attribute.multiple => Value::Array(
                        state
                            .read(cx)
                            .values()
                            .into_iter()
                            .map(|id| Value::String(id.to_string()))
                            .collect(),
                    ),
                    AttributeControl::Choice(state) => Value::String(
                        state
                            .read(cx)
                            .value()
                            .map(ToString::to_string)
                            .unwrap_or_default(),
                    ),
                    AttributeControl::Shown { .. } => return None,
                };
                (!same_value(&now, &attribute.before)).then(|| (attribute.field_id.clone(), now))
            })
            .collect()
    }

    /// Asks for an image file and sends it as the new picture.
    fn pick_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        pick_image(
            t!("profile-picture-prompt"),
            t!("profile-picture-type"),
            |this: &mut Self, picked, cx| match picked {
                Ok(picture) => {
                    this.picture_error = None;
                    this.before.custom_picture = true;
                    cx.emit(Request::SetPicture {
                        picture: Some(picture),
                    });
                }
                Err(problem) => this.picture_error = Some(problem),
            },
            window,
            cx,
        );
    }

    fn remove_picture(&mut self, cx: &mut Context<Self>) {
        self.before.custom_picture = false;
        self.picture_error = None;
        cx.emit(Request::SetPicture { picture: None });
        cx.notify();
    }

    fn picture_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let typed = self.typed(cx);
        let name = format!("{} {}", typed.first_name.trim(), typed.last_name.trim());
        let initial = match name.trim() {
            "" => typed.username.to_string(),
            name => name.to_owned(),
        };
        let avatar = crate::avatars::with_picture(
            Avatar::new("profile.edit.avatar")
                .size(AvatarSize::Lg)
                .initials(initial)
                .aria_label(t!("profile-picture")),
            &self.before.user_id,
            cx,
        );
        if self.before.locks.picture {
            return row(&theme, 3.)
                .child(avatar)
                .child(div().muted(&theme).child(self.managed_by()));
        }
        row(&theme, 3.).child(avatar).child(
            col(&theme, 1.)
                .child(
                    div()
                        .flex()
                        .gap(theme.space(2.))
                        .child(
                            outline_sm("profile.edit.picture", t!("profile-picture-upload"))
                                .on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.pick_picture(window, cx)
                                    }),
                                ),
                        )
                        .children(self.before.custom_picture.then(|| {
                            ghost_sm("profile.edit.picture.remove", t!("word-remove"))
                                .on_click(cx.listener(|this, _, _, cx| this.remove_picture(cx)))
                        })),
                )
                .child(
                    div()
                        .text(
                            crate::style::META,
                            match self.picture_error {
                                Some(_) => theme.colors.destructive,
                                None => theme.colors.muted_foreground,
                            },
                            &theme,
                        )
                        .child(
                            self.picture_error
                                .clone()
                                .unwrap_or_else(|| t!("profile-picture-hint")),
                        ),
                ),
        )
    }

    fn typed(&self, cx: &gpui_kit::App) -> ProfileFields {
        let value = |input: &Entity<InputState>| input.read(cx).value().to_string();
        ProfileFields {
            first_name: value(&self.inputs.first_name),
            last_name: value(&self.inputs.last_name),
            nickname: value(&self.inputs.nickname),
            position: value(&self.inputs.position),
            username: value(&self.inputs.username),
            email: value(&self.inputs.email),
            ..self.before.clone()
        }
    }

    /// Whether the typed email differs from the saved one, so the
    /// password is needed.
    fn email_changed(&self, cx: &gpui_kit::App) -> bool {
        self.before.email_editable && self.inputs.email.read(cx).value().trim() != self.before.email
    }

    /// Why `typed` cannot be saved as the username. The one they have may
    /// stay, though older accounts have names Matty would refuse.
    fn new_username_problem(&self, typed: &str) -> Option<SharedString> {
        (typed.trim() != self.before.username)
            .then(|| username_problem(typed))
            .flatten()
    }

    /// The patch to send when the typed fields change something; `Err`
    /// while one is invalid.
    fn patch(&self, cx: &gpui_kit::App) -> Result<Option<ProfilePatch>, ()> {
        let typed = self.typed(cx);
        let too_long = typed.first_name.trim().chars().count() > MAX_NAME
            || typed.last_name.trim().chars().count() > MAX_NAME
            || typed.nickname.trim().chars().count() > MAX_NICKNAME
            || typed.position.trim().chars().count() > MAX_POSITION;
        let bad_username =
            !self.before.locks.username && self.new_username_problem(&typed.username).is_some();
        if too_long || bad_username {
            return Err(());
        }
        let mut patch = typed.patch_from(&self.before);
        if patch.email.is_some() {
            let password = self.inputs.password.read(cx).value().to_string();
            if email_problem(&typed.email).is_some() || password.is_empty() {
                return Err(());
            }
            patch.password = Some(password);
        }
        Ok((!patch.is_empty()).then_some(patch))
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dialog.is_open() {
            return;
        }
        let Ok(patch) = self.patch(cx) else {
            return;
        };
        let attributes = self.attribute_changes(cx);
        if patch.is_none() && attributes.is_empty() {
            return;
        }
        self.dialog.close(window, cx);
        // Not kept around once sent.
        self.inputs.password.set_text("", window, cx);
        if let Some(patch) = patch {
            cx.emit(Request::UpdateProfile { patch });
        }
        if !attributes.is_empty() {
            cx.emit(AttributesSaved(attributes));
        }
    }

    /// Who keeps a field that can't be edited, and so where to ask.
    fn managed_by(&self) -> SharedString {
        if self.before.sign_in.is_empty() {
            t!("profile-managed-by-admin")
        } else {
            t!("profile-handled-externally")
        }
    }

    /// A field the sign-in service owns: its value, and why it can't be
    /// changed here when `note`.
    fn locked(
        &self,
        label: SharedString,
        value: String,
        note: bool,
        theme: &UiTheme,
    ) -> gpui_kit::Div {
        col(theme, 1.)
            .child(
                div()
                    .text(style::LABEL, theme.colors.foreground, theme)
                    .child(label),
            )
            .child(
                div()
                    .text(style::UI, theme.colors.foreground, theme)
                    .child(value),
            )
            .when(note, |locked| {
                locked.child(div().muted(theme).child(self.managed_by()))
            })
    }

    /// `field`, or [`Self::locked`] with `saved` when `locked`.
    fn unless_locked(
        &self,
        locked: bool,
        label: SharedString,
        saved: &str,
        field: Field,
        theme: &UiTheme,
    ) -> gpui_kit::AnyElement {
        if locked {
            self.locked(label, saved.to_owned(), true, theme)
                .into_any_element()
        } else {
            field.into_any_element()
        }
    }

    fn field(
        id: &'static str,
        input: &Entity<InputState>,
        label: SharedString,
        description: Option<SharedString>,
    ) -> Field {
        let field = Field::new(id, input).label(label);
        match description {
            Some(description) => field.description(description),
            None => field,
        }
    }
}

impl Render for ProfileEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let username = self.inputs.username.read(cx).value().to_string();
        let username_hint: SharedString = self
            .new_username_problem(&username)
            .unwrap_or_else(|| t!("profile-username-hint"));
        let usable = match self.patch(cx) {
            Ok(patch) => patch.is_some() || !self.attribute_changes(cx).is_empty(),
            Err(()) => false,
        };
        let email_changed = self.email_changed(cx);
        let email = self.inputs.email.read(cx).value().to_string();
        let email_hint: SharedString = if email_changed {
            email_problem(&email).unwrap_or_else(|| t!("profile-email-confirm"))
        } else {
            t!("profile-email-hint")
        };
        let picture = self.picture_row(cx);
        let locks = self.before.locks;
        let popup = dialog_popup("profile.edit.popup", t!("profile-edit-title"), cx)
            .child(dialog_title("profile.edit.title", cx).child(t!("profile-edit-title")))
            .child(
                dialog_description("profile.edit.description", cx).child(t!("profile-edit-hint")),
            )
            .child(
                col(&theme, 3.)
                    .pt(theme.space(2.))
                    .child(picture)
                    .child(if locks.name {
                        col(&theme, 1.)
                            .child(
                                div()
                                    .flex()
                                    .gap(theme.space(3.))
                                    .child(div().flex_1().child(self.locked(
                                        t!("profile-first-name"),
                                        self.before.first_name.clone(),
                                        false,
                                        &theme,
                                    )))
                                    .child(div().flex_1().child(self.locked(
                                        t!("profile-last-name"),
                                        self.before.last_name.clone(),
                                        false,
                                        &theme,
                                    ))),
                            )
                            .child(div().muted(&theme).child(self.managed_by()))
                    } else {
                        div()
                            .flex()
                            .gap(theme.space(3.))
                            .child(div().flex_1().child(Self::field(
                                "profile.edit.first",
                                &self.inputs.first_name,
                                t!("profile-first-name"),
                                None,
                            )))
                            .child(div().flex_1().child(Self::field(
                                "profile.edit.last",
                                &self.inputs.last_name,
                                t!("profile-last-name"),
                                None,
                            )))
                    })
                    .child(self.unless_locked(
                        locks.nickname,
                        t!("profile-nickname"),
                        &self.before.nickname,
                        Self::field(
                            "profile.edit.nickname",
                            &self.inputs.nickname,
                            t!("profile-nickname"),
                            None,
                        ),
                        &theme,
                    ))
                    .child(self.unless_locked(
                        locks.position,
                        t!("profile-position"),
                        &self.before.position,
                        Self::field(
                            "profile.edit.position",
                            &self.inputs.position,
                            t!("profile-position"),
                            Some(t!("profile-position-hint")),
                        ),
                        &theme,
                    ))
                    .child(self.unless_locked(
                        locks.username,
                        t!("profile-username"),
                        &self.before.username,
                        Self::field(
                            "profile.edit.username",
                            &self.inputs.username,
                            t!("profile-username"),
                            Some(username_hint),
                        ),
                        &theme,
                    ))
                    .when(self.before.email_editable, |fields| {
                        fields.child(Self::field(
                            "profile.edit.email",
                            &self.inputs.email,
                            t!("profile-email"),
                            Some(email_hint),
                        ))
                    })
                    // As Mattermost says it: the email comes from the
                    // sign-in service, and notifications still go there.
                    .when(!self.before.email_editable, |fields| {
                        fields.child(
                            self.locked(
                                t!("profile-email"),
                                self.before.email.clone(),
                                false,
                                &theme,
                            )
                            .child(div().muted(&theme).child(t!(
                                "profile-email-sso",
                                service =
                                    matty_api::capabilities::service_name(&self.before.sign_in)
                            ))),
                        )
                    })
                    .when(email_changed, |fields| {
                        fields.child(Self::field(
                            "profile.edit.password",
                            &self.inputs.password,
                            t!("profile-current-password"),
                            None,
                        ))
                    })
                    .children(self.attributes.iter().map(|attribute| {
                        match &attribute.control {
                            AttributeControl::Text(input) => Field::new(
                                SharedString::from(format!(
                                    "profile.edit.attribute.{}",
                                    attribute.field_id
                                )),
                                input,
                            )
                            .label(attribute.label.clone())
                            .into_any_element(),
                            AttributeControl::Choice(state) => Field::from_control(
                                SharedString::from(format!(
                                    "profile.edit.attribute.{}",
                                    attribute.field_id
                                )),
                                Select::new(state).placeholder(t!("profile-attribute-none")),
                            )
                            .label(attribute.label.clone())
                            .into_any_element(),
                            AttributeControl::Shown { value, synced } => self
                                .locked(attribute.label.clone(), value.clone(), *synced, &theme)
                                .when(!synced, |shown| {
                                    shown.child(
                                        div().muted(&theme).child(t!("profile-attribute-managed")),
                                    )
                                })
                                .into_any_element(),
                        }
                    })),
            )
            .child(
                actions_row(&theme)
                    .child(cancel("profile.edit.cancel", &self.dialog))
                    .child(
                        primary("profile.edit.save", t!("word-save"))
                            .disabled(!usable)
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            );
        let element = dialog("profile.edit", &self.dialog, popup, window, cx);
        if self.focus_first && self.dialog.is_open() {
            self.focus_first = false;
            // The first field drawn: focusing one a lock hides would leave
            // Escape with nowhere to go (matty#941).
            let locks = self.before.locks;
            let first = [
                (!locks.name).then_some(&self.inputs.first_name),
                (!locks.nickname).then_some(&self.inputs.nickname),
                (!locks.position).then_some(&self.inputs.position),
                (!locks.username).then_some(&self.inputs.username),
                self.before.email_editable.then_some(&self.inputs.email),
            ]
            .into_iter()
            .flatten()
            .next();
            if let Some(input) = first {
                input.focus_soon(window, cx);
            }
        }
        div().child(element)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribute_values_read_as_the_server_keeps_them() {
        use matty_api::models::{ProfileFieldAttrs, ProfileFieldOption};
        let option = |id: &str, name: &str| ProfileFieldOption {
            id: id.into(),
            name: name.into(),
        };
        let skills = ProfileField {
            id: "f4".into(),
            kind: "multiselect".into(),
            attrs: ProfileFieldAttrs {
                options: vec![option("s1", "Rust"), option("s2", "Design")],
                ..Default::default()
            },
            ..Default::default()
        };
        let both = serde_json::json!(["s2", "s1"]);
        assert_eq!(chosen_options(&both), ["s2", "s1"]);
        assert_eq!(chosen_options(&serde_json::json!("o1")), ["o1"]);
        assert!(chosen_options(&serde_json::json!("")).is_empty());
        assert_eq!(shown_value(&skills, &both), "Design, Rust");
        // Clearing a value the user never set is no change.
        assert!(same_value(&serde_json::json!(""), &Value::Null));
        assert!(same_value(&serde_json::json!([]), &Value::Null));
        assert!(!same_value(&serde_json::json!("Berlin"), &Value::Null));
    }

    #[test]
    fn pictures_are_images_the_server_takes() {
        use std::path::Path;
        assert_eq!(picture_problem(Path::new("me.PNG")), None);
        assert_eq!(picture_problem(Path::new("/a/b/me.jpeg")), None);
        assert!(picture_problem(Path::new("me.svg")).is_some());
        assert!(picture_problem(Path::new("me")).is_some());
    }

    #[test]
    fn usernames_follow_the_server_rules() {
        assert_eq!(username_problem("ada.l"), None);
        assert_eq!(username_problem(" ada "), None);
        assert!(username_problem("ab").is_some());
        assert!(username_problem("1ada").is_some());
        assert!(username_problem("Ada").is_some());
        assert!(username_problem("ada lovelace").is_some());
        assert!(username_problem(&"a".repeat(23)).is_some());
    }

    #[test]
    fn only_changed_fields_are_sent() {
        let before = ProfileFields {
            first_name: "Ada".into(),
            last_name: "Lovelace".into(),
            nickname: String::new(),
            position: String::new(),
            username: "ada".into(),
            email: "ada@example.com".into(),
            email_editable: true,
            ..Default::default()
        };
        let mut after = before.clone();
        assert!(after.patch_from(&before).is_empty());
        after.position = " Engineer ".into();
        after.first_name = "Ada ".into();
        assert_eq!(
            after.patch_from(&before),
            ProfilePatch {
                position: Some("Engineer".into()),
                ..Default::default()
            }
        );
    }

    #[test]
    fn a_new_email_is_sent_lowercase_and_only_where_matty_owns_it() {
        let before = ProfileFields {
            email: "ada@example.com".into(),
            email_editable: true,
            ..Default::default()
        };
        let mut after = before.clone();
        after.email = " Ada@Lovelace.dev ".into();
        assert_eq!(
            after.patch_from(&before).email.as_deref(),
            Some("ada@lovelace.dev")
        );
        let sso = ProfileFields {
            email_editable: false,
            ..before.clone()
        };
        let mut after = sso.clone();
        after.email = "ada@lovelace.dev".into();
        assert!(after.patch_from(&sso).is_empty());
    }

    #[test]
    fn emails_need_a_name_and_a_domain() {
        assert!(email_problem("ada@example.com").is_none());
        assert!(email_problem("ada").is_some());
        assert!(email_problem("@example.com").is_some());
        assert!(email_problem("ada@").is_some());
        assert!(email_problem("ada@x@y").is_some());
        assert!(email_problem("ada lovelace@example.com").is_some());
    }

    #[test]
    fn the_password_never_reaches_a_log() {
        let patch = ProfilePatch {
            email: Some("ada@lovelace.dev".into()),
            password: Some("hunter2".into()),
            ..Default::default()
        };
        assert!(!format!("{patch:?}").contains("hunter2"));
    }

    #[test]
    fn fields_the_sign_in_service_owns_are_never_sent() {
        let synced = matty_api::capabilities::SyncedProfile::default();
        let by = |service: &str| matty_api::models::User {
            auth_service: service.into(),
            first_name: "Ada".into(),
            ..Default::default()
        };
        let gitlab = synced.locks(&by("gitlab"));
        assert!(gitlab.name && gitlab.username);
        assert!(!gitlab.nickname && !gitlab.position);
        assert_eq!(
            synced.locks(&by("")),
            matty_api::capabilities::ProfileLocks::default()
        );
        // An admin may keep them for an email sign-in, but a last name that
        // is missing can be filled in.
        let kept = matty_api::capabilities::SyncedProfile {
            email: matty_api::capabilities::EmailLocks::All,
            ..synced
        };
        let locks = kept.locks(&by(""));
        assert!(locks.username && locks.nickname && locks.picture && !locks.name);
        let before = ProfileFields {
            first_name: "Ada".into(),
            username: "ada".into(),
            locks: gitlab,
            ..Default::default()
        };
        let mut after = before.clone();
        after.first_name = "Augusta".into();
        after.username = "augusta".into();
        after.nickname = "Countess".into();
        let patch = after.patch_from(&before);
        assert_eq!(patch.first_name, None);
        assert_eq!(patch.username, None);
        assert_eq!(patch.nickname.as_deref(), Some("Countess"));
    }

    #[gpui_kit::test]
    fn a_username_matty_would_refuse_can_stay_as_it_is(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::init_for_tests);
        let window = cx.add_window(ProfileEditor::new);
        let fields = ProfileFields {
            username: "1ada.lovelace.of.the.analytical.engine".into(),
            ..Default::default()
        };
        window
            .update(cx, |editor, window, cx| {
                editor.open(fields, window, cx);
                editor.inputs.nickname.set_text("Countess", window, cx);
                let patch = editor.patch(cx).expect("nothing is wrong");
                assert_eq!(patch.unwrap().nickname.as_deref(), Some("Countess"));
                editor.inputs.username.set_text("2ada", window, cx);
                assert!(editor.patch(cx).is_err(), "a new one follows the rules");
            })
            .unwrap();
    }
}
