//! Interactive dialogs (#211). An integration answers a button press or a
//! slash command with a `trigger_id`, then opens a form with it: the server
//! sends `open_dialog`, and Matty shows the form as a modal dialog. Submit
//! checks what it can here (required fields, lengths, the shape of an email,
//! number or URL), then sync posts the values to `actions/dialogs/submit`;
//! the integration may answer with problems, by field or for the whole
//! form, which the dialog shows and the user can fix. Closing it tells the
//! integration when it asked to hear. An App form's dynamic selects look
//! their options up as the user types ([`lookup`]).

mod dates;
mod lookup;
mod parts;
mod stack;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui_kit::base::v_flex;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use matty_api::models::{DialogElement, OpenDialogRequest, SubmitDialogResponse};
use matty_model::dialogs::{self, Problem};
pub use matty_model::dialogs::{FieldValue, default_choices, problem, submitted};
use serde_json::Value;

use self::parts::Part;
use crate::style::{TypeStyleExt as _, col, id, link_xs, outline, row};
use crate::ui::theme::locale::DirectionalStyled as _;
use crate::ui::{
    alert::{Alert, AlertVariant},
    button::Button,
    checkbox::Checkbox,
    checkbox_group::{CheckboxGroup, CheckboxGroupItem},
    dialog::{
        DialogChangeReason, DialogHandle, dialog, dialog_close, dialog_footer, dialog_header,
        dialog_popup, dialog_title,
    },
    field::{Field, FieldControl, field_content, field_title},
    input::{InputState, Textarea, TextareaState},
    markdown::markdown,
    radio_group::{RadioGroup, RadioItem},
    select::{Select, SelectEvent, SelectItem, SelectState},
    spinner::Spinner,
    theme::UiTheme,
};

/// The people and channels a `users` or `channels` menu offers:
/// `(id, name)`, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuSources {
    pub people: Vec<(SharedString, SharedString)>,
    pub channels: Vec<(SharedString, SharedString)>,
}

/// What the dialog asks the window to send.
#[derive(Clone, Debug, PartialEq)]
pub struct DialogSubmit {
    /// Which form this is, echoed in the answer.
    pub number: u64,
    pub url: String,
    pub callback_id: String,
    pub state: String,
    /// The values by field name; empty when cancelled.
    pub submission: HashMap<String, Value>,
    pub cancelled: bool,
    /// (Mattermost 11) Asks for the form again after a field changed.
    pub refresh: bool,
}

impl DialogSubmit {
    /// The sync command, from the channel the user is in and its team.
    pub fn command(&self, channel_id: String, team_id: String) -> matty_sync::Command {
        matty_sync::Request::SubmitDialog {
            number: self.number,
            url: self.url.clone(),
            callback_id: self.callback_id.clone(),
            state: self.state.clone(),
            channel_id,
            team_id,
            submission: self.submission.clone(),
            cancelled: self.cancelled,
            refresh: self.refresh,
        }
        .into()
    }
}

pub use lookup::DialogLookup;
pub use stack::ButtonPress;

/// What the dialog emits.
#[derive(Clone, Debug, PartialEq)]
pub enum InteractiveDialogEvent {
    /// Send this to the integration.
    Submit(DialogSubmit),
    /// Ask an App for a dynamic select's options (#226).
    Lookup(DialogLookup),
    /// Tell an integration that a button in its form was pressed.
    Press(ButtonPress),
}

impl InteractiveDialogEvent {
    /// The sync command, from the channel the user is in and its team.
    pub fn command(&self, channel_id: String, team_id: String) -> matty_sync::Command {
        match self {
            Self::Submit(submit) => submit.command(channel_id, team_id),
            Self::Lookup(lookup) => lookup.command(channel_id, team_id),
            Self::Press(press) => press.command(channel_id, team_id),
        }
    }
}

/// What sync said that concerns dialogs.
#[derive(Clone, Debug, PartialEq)]
pub enum DialogChange {
    /// An integration opened one.
    Open(Arc<OpenDialogRequest>),
    /// The integration answered a submission.
    Answered {
        number: u64,
        cancelled: bool,
        answer: SubmitDialogResponse,
    },
    /// The integration heard of a press on a button in the form. It may open
    /// another one with this trigger, before or after this.
    Pressed { number: u64, trigger_id: String },
    /// What was sent did not reach it. Offline, nobody says which form's.
    Failed {
        number: Option<u64>,
        error: SharedString,
    },
    /// An App's options for a dynamic select, `(value, label)`, for what
    /// the user had typed.
    Options {
        number: u64,
        field: String,
        query: String,
        options: Vec<(SharedString, SharedString)>,
    },
}

fn problem_text(problem: Problem) -> SharedString {
    match problem {
        Problem::Required => crate::t!("integration-field-required"),
        Problem::TooShort(least) => crate::t!("integration-field-short", count = least),
        Problem::TooLong(most) => crate::t!("integration-field-long", count = most),
        Problem::NotEmail => crate::t!("integration-field-email"),
        Problem::NotNumber => crate::t!("integration-field-number"),
        Problem::NotLink => crate::t!("integration-field-link"),
        Problem::NotOption => crate::t!("integration-field-choice"),
    }
}

impl DialogChange {
    /// The dialog's part of a change from sync, if any.
    pub fn from_change(change: &matty_sync::ChangeSet) -> Option<Self> {
        use matty_sync::{ChangeSet, CommandError};
        Some(match change {
            ChangeSet::OpenDialog(request) => Self::Open(request.clone()),
            ChangeSet::DialogSubmitted {
                number,
                cancelled,
                answer,
                ..
            } => Self::Answered {
                number: *number,
                cancelled: *cancelled,
                answer: answer.clone(),
            },
            ChangeSet::DialogButtonPressed { number, trigger_id } => Self::Pressed {
                number: *number,
                trigger_id: trigger_id.clone(),
            },
            ChangeSet::Failed(CommandError::Server {
                action: "submit dialog" | "press dialog button",
                target,
                error,
            }) => Self::Failed {
                number: target.parse().ok(),
                error: crate::t!("notice-integration-refused", error = error.to_string()),
            },
            ChangeSet::Failed(CommandError::Offline {
                action: "submit dialog" | "press dialog button",
            }) => Self::Failed {
                number: None,
                error: crate::t!("integration-dialog-offline"),
            },
            ChangeSet::AppLookup {
                number,
                field,
                query,
                options,
                ..
            } => Self::Options {
                number: *number,
                field: field.clone(),
                query: query.clone(),
                options: options
                    .iter()
                    .map(|option| (option.value.clone().into(), option.label.clone().into()))
                    .collect(),
            },
            _ => return None,
        })
    }
}

/// A field's control and its retained state.
enum Control {
    Text(Entity<InputState>),
    Textarea(Entity<TextareaState>),
    /// A menu; `true` when it is searchable, for people and channels.
    Select(Entity<SelectState>, bool),
    Bool(bool),
    Radio(Option<SharedString>),
    /// The checked options of a `checkbox_group` (Mattermost 12).
    Checks(Vec<SharedString>),
    /// The checked columns of each row of a `checkbox_matrix` (Mattermost 12).
    Matrix(Vec<Vec<String>>),
    /// The menu whose choices are the form's Submit buttons (Mattermost 12):
    /// the one that was pressed.
    Buttons(Option<String>),
    /// A dynamic select, whose options an App looks up (#226).
    Lookup(lookup::Lookup),
    /// A day on a calendar (Mattermost 11).
    Date(Entity<crate::ui::calendar::CalendarState>),
    /// A day and a time (Mattermost 11).
    DateTime(Entity<crate::ui::date_time_picker::DateTimeState>),
}

struct DialogField {
    element: DialogElement,
    control: Control,
    /// The sections it is in, the outermost first.
    within: Vec<String>,
    /// What the integration started it with, or `None` when it has what the
    /// user entered before the form came again.
    start: Option<FieldValue>,
}

impl DialogField {
    /// What takes focus for this field: `None` for checkboxes or radios,
    /// whose focus their group keeps.
    fn focus_handle(&self, cx: &App) -> Option<gpui_kit::FocusHandle> {
        match &self.control {
            Control::Text(state) => Some(state.read(cx).focus_handle(cx)),
            Control::Textarea(state) => Some(state.read(cx).focus_handle(cx)),
            // Its state knows that it is searchable only once it has been drawn.
            Control::Select(state, true) | Control::Lookup(lookup::Lookup { state, .. }) => {
                Some(state.read(cx).input().read(cx).focus_handle(cx))
            }
            Control::Select(state, false) => Some(state.read(cx).focus_handle(cx)),
            Control::Date(state) => Some(state.read(cx).focus_handle(cx)),
            Control::DateTime(state) => Some(state.read(cx).focus_handle(cx)),
            Control::Bool(_)
            | Control::Radio(_)
            | Control::Checks(_)
            | Control::Matrix(_)
            | Control::Buttons(_) => None,
        }
    }

    fn new(
        element: DialogElement,
        within: Vec<String>,
        sources: &MenuSources,
        window: &mut Window,
        cx: &mut Context<InteractiveDialogView>,
    ) -> Self {
        let default: SharedString = element.default.clone().into();
        let control = match element.kind.as_str() {
            "textarea" => Control::Textarea(cx.new(|cx| {
                TextareaState::new(window, cx)
                    .placeholder(element.placeholder.clone())
                    .default_value(default)
                    .rows(4)
            })),
            "select" if lookup::is_dynamic(&element) => {
                Control::Lookup(lookup::Lookup::new(&element, window, cx))
            }
            "select" => {
                let (options, searchable) = match element.data_source.as_str() {
                    "users" => (sources.people.clone(), true),
                    "channels" => (sources.channels.clone(), true),
                    _ => (
                        element
                            .options
                            .iter()
                            .map(|option| (option.value.clone().into(), option.text.clone().into()))
                            .collect(),
                        false,
                    ),
                };
                let items: Vec<SelectItem> = options
                    .into_iter()
                    .map(|(value, label)| SelectItem::new(value, label))
                    .collect();
                let multiple = element.multiselect;
                let state = cx.new(|cx| {
                    let mut state = SelectState::new(items, window, cx).multiple(multiple);
                    if multiple {
                        state.set_values(
                            default_choices(&element.default)
                                .into_iter()
                                .map(SharedString::from),
                            cx,
                        );
                    } else if !default.is_empty() {
                        state.set_value(Some(default.clone()), window, cx);
                    }
                    state
                });
                cx.observe(&state, |_, _, cx| cx.notify()).detach();
                if element.refresh {
                    let name = element.name.clone();
                    cx.subscribe(&state, move |this, _, _: &SelectEvent, cx| {
                        this.field_changed(&name, cx)
                    })
                    .detach();
                }
                // Picks show as chips beside a search, so a multiselect is
                // always the searchable kind.
                Control::Select(state, searchable || multiple)
            }
            "bool" => Control::Bool(matches!(
                element.default.trim().to_lowercase().as_str(),
                "true" | "1" | "yes" | "on"
            )),
            "radio" => Control::Radio((!default.is_empty()).then_some(default)),
            "checkbox_group" => Control::Checks(
                dialogs::group_start(&element)
                    .into_iter()
                    .map(Into::into)
                    .collect(),
            ),
            "checkbox_matrix" => Control::Matrix(dialogs::matrix_start(&element)),
            "date" => Control::Date(dates::date_state(&element, &crate::clock::now(), cx)),
            "datetime" => Control::DateTime(dates::datetime_state(
                &element,
                &crate::clock::now(),
                crate::settings::ClockFormat::current(cx),
                cx,
            )),
            _ => Control::Text(cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(element.placeholder.clone())
                    .masked(element.subtype == "password")
                    .default_value(default)
            })),
        };
        let mut field = Self {
            element,
            control,
            within,
            start: None,
        };
        field.start = Some(field.value(cx));
        field
    }

    fn value(&self, cx: &App) -> FieldValue {
        match &self.control {
            Control::Text(state) => FieldValue::Text(state.read(cx).value().to_string()),
            Control::Textarea(state) => FieldValue::Text(state.read(cx).value().to_string()),
            Control::Select(state, _) if self.element.multiselect => FieldValue::Choices(
                state
                    .read(cx)
                    .values()
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
            ),
            Control::Select(state, _) => {
                FieldValue::Choice(state.read(cx).value().map(ToString::to_string))
            }
            Control::Bool(checked) => FieldValue::Bool(*checked),
            Control::Radio(choice) => FieldValue::Choice(choice.as_ref().map(ToString::to_string)),
            Control::Checks(checked) => {
                FieldValue::Choices(checked.iter().map(ToString::to_string).collect())
            }
            Control::Matrix(rows) => dialogs::matrix_value(&self.element, rows),
            Control::Buttons(pressed) => FieldValue::Choice(pressed.clone()),
            Control::Lookup(lookup) => {
                FieldValue::Choice(lookup.state.read(cx).value().map(ToString::to_string))
            }
            Control::Date(state) => FieldValue::Text(dates::date_text(state, cx)),
            Control::DateTime(state) => FieldValue::Text(dates::datetime_text(
                &self.element,
                state,
                crate::clock::now().time_zone(),
                cx,
            )),
        }
    }

    /// The value as the integration reads it.
    fn submitted(&self, cx: &App) -> Value {
        match &self.control {
            Control::Lookup(lookup) => lookup.submitted(cx),
            _ => submitted(&self.element, &self.value(cx)),
        }
    }
}

/// An open dialog.
struct Shown {
    /// Its own number. Two forms, or two steps of one, can share a callback
    /// id, so an answer names this instead.
    number: u64,
    request: Arc<OpenDialogRequest>,
    /// Everything that holds a value, also in sections.
    fields: Vec<DialogField>,
    /// What shows, in order.
    parts: Vec<Part>,
    /// The focus of each button in it that opens another form, by its name.
    buttons: HashMap<String, gpui_kit::FocusHandle>,
    /// The one pressed last.
    pressed: Option<String>,
    /// The one whose form went over this one. It gets the focus back.
    opener: Option<String>,
    /// Which sections are open, by their paths.
    open: HashMap<String, bool>,
    /// Problems by field name, ours or the integration's.
    errors: HashMap<String, SharedString>,
    /// The integration's problem with the whole form, or why it did not
    /// get there.
    error: Option<SharedString>,
    /// What it waits for the integration with.
    waits: Option<Waits>,
    /// The values of earlier steps of a multi-step dialog, sent again with
    /// each step as the web app does.
    carried: HashMap<String, Value>,
    /// What went with the last submission, carried into a next step.
    sent: HashMap<String, Value>,
}

/// Why a form waits for its integration. It can't be changed meanwhile.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Waits {
    /// The user sent it.
    Sent,
    /// A field changed (Mattermost 11).
    Changed,
    /// The form over it closed (Mattermost 12).
    Returned,
    /// A button in it was pressed (Mattermost 12), by its name.
    Pressed(String),
}

/// The form a new one takes the place of.
#[derive(Default)]
struct Before {
    /// What the steps before it sent.
    carried: HashMap<String, Value>,
    /// The sections the user opened or closed.
    open: HashMap<String, bool>,
    /// What was in it, when it is the same form again.
    fields: Vec<DialogField>,
    /// Its button whose form went over it.
    opener: Option<String>,
    /// What the user entered goes over what the integration has now.
    entered_first: bool,
}

/// The modal that shows an integration's dialog. Each window keeps one.
pub struct InteractiveDialogView {
    handle: DialogHandle,
    /// The form on top.
    shown: Option<Shown>,
    /// Those under it, the first one first (Mattermost 12).
    below: Vec<Shown>,
    /// Presses the integration heard of: the triggers its forms come with,
    /// and the numbers of the forms the buttons are in.
    pressed: Vec<(String, u64)>,
    /// Forms that came while the one on top waits, which may be what its button
    /// asked for, and whether this was the window the user was in.
    early: Vec<(Arc<OpenDialogRequest>, bool)>,
    /// The dialog itself, which holds the focus when no field does.
    focus: Option<gpui_kit::FocusHandle>,
    focus_first: bool,
    /// The field that had the focus before the form came again, by its name.
    focus_field: Option<String>,
    /// The fields came back with errors: the first wrong one takes focus
    /// on the next render (#2173).
    focus_invalid: bool,
}

impl Shown {
    /// Whether nothing around `field` is folded.
    fn in_sight(&self, field: &DialogField) -> bool {
        !matches!(field.control, Control::Buttons(_))
            && (field.within.iter()).all(|section| self.open.get(section) == Some(&true))
    }

    /// Shows what is wrong, by field, and opens the sections it is in.
    fn set_errors(&mut self, errors: HashMap<String, SharedString>) {
        for field in &self.fields {
            if errors.contains_key(&field.element.name) {
                for section in &field.within {
                    self.open.insert(section.clone(), true);
                }
            }
        }
        self.errors = errors;
    }
}

impl EventEmitter<InteractiveDialogEvent> for InteractiveDialogView {}

impl Default for InteractiveDialogView {
    fn default() -> Self {
        Self::new()
    }
}

impl InteractiveDialogView {
    pub fn new() -> Self {
        Self {
            handle: DialogHandle::new(false),
            shown: None,
            below: Vec::new(),
            pressed: Vec::new(),
            early: Vec::new(),
            focus: None,
            focus_first: false,
            focus_field: None,
            focus_invalid: false,
        }
    }

    /// Whether a dialog is open.
    pub fn is_open(&self) -> bool {
        self.shown.is_some()
    }

    /// Takes a change from sync. `here` says this window opens a new
    /// dialog; `sources` lists the people and channels its menus offer.
    pub fn apply(
        &mut self,
        change: DialogChange,
        here: bool,
        sources: impl FnOnce() -> MenuSources,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match change {
            DialogChange::Open(request) => self.came(request, here, sources, window, cx),
            DialogChange::Pressed { number, trigger_id } => {
                self.heard(number, trigger_id, sources, window, cx)
            }
            DialogChange::Answered {
                number,
                cancelled: false,
                answer,
            } => self.answered(number, answer, sources, window, cx),
            DialogChange::Answered { .. } => {}
            DialogChange::Failed { number, error } => {
                if let Some(shown) = self.shown.as_mut().filter(|shown| {
                    shown.waits.is_some() && number.is_none_or(|number| number == shown.number)
                }) {
                    shown.waits = None;
                    shown.error = Some(error);
                    cx.notify();
                    self.open_early(sources, window, cx);
                }
            }
            DialogChange::Options {
                number,
                field,
                query,
                options,
            } => self.lookup_options(number, &field, &query, options, cx),
        }
    }

    /// Shows `request`, in place of the dialogs already open.
    pub fn open(
        &mut self,
        request: Arc<OpenDialogRequest>,
        sources: &MenuSources,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_all(cx);
        self.show(request, Before::default(), sources, window, cx);
        self.handle.open(window, cx);
        cx.notify();
    }

    /// Lays out `request`'s fields, with what stays of the form `before` it.
    fn show(
        &mut self,
        request: Arc<OpenDialogRequest>,
        before: Before,
        sources: &MenuSources,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Before {
            carried,
            mut open,
            fields: mut had,
            opener,
            entered_first,
        } = before;
        let dialog = &request.dialog;
        let mut laid = parts::Laid::new(dialog, &mut open);
        let parts = laid.parts(&dialog.elements, &[]);
        let named = std::mem::take(&mut laid.openers);
        let openers = named.into_iter().map(|name| (name, cx.focus_handle()));
        let openers = openers.collect();
        let buttons = dialogs::submit_buttons(dialog);
        let fields = (laid.fields.into_iter())
            .map(|(element, within)| {
                if buttons.is_some_and(|buttons| std::ptr::eq(buttons, element)) {
                    DialogField {
                        element: element.clone(),
                        control: Control::Buttons(None),
                        within,
                        start: None,
                    }
                } else {
                    let had = (had.iter())
                        .position(|had| {
                            had.element.name == element.name && had.element.kind == element.kind
                        })
                        .map(|at| had.swap_remove(at));
                    let had = (had, entered_first);
                    DialogField::again(element.clone(), within, had, sources, window, cx)
                }
            })
            .collect();
        // Every window's forms count on the same numbers, since each hears
        // the answers to all.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.shown = Some(Shown {
            number: NEXT.fetch_add(1, Ordering::Relaxed),
            request,
            fields,
            parts,
            buttons: openers,
            pressed: None,
            opener,
            open,
            errors: HashMap::new(),
            error: None,
            waits: None,
            carried,
            sent: HashMap::new(),
        });
        // Dynamic selects show the App's first options when opened.
        let dynamic: Vec<String> = self
            .shown
            .iter()
            .flat_map(|shown| &shown.fields)
            .filter(|field| matches!(field.control, Control::Lookup(_)))
            .map(|field| field.element.name.clone())
            .collect();
        for field in dynamic {
            self.ask_lookup(&field, String::new(), cx);
        }
        self.focus_first = true;
    }

    /// The integration's answer to the submission.
    fn answered(
        &mut self,
        number: u64,
        answer: SubmitDialogResponse,
        sources: impl FnOnce() -> MenuSources,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shown) = self
            .shown
            .as_mut()
            .filter(|shown| shown.waits.is_some() && shown.number == number)
        else {
            return;
        };
        let sources = sources();
        let waited = shown.waits.take();
        if waited != Some(Waits::Sent) {
            // A refresh's form replaces this one, values from earlier steps
            // still carried; a plain answer leaves the form as it is.
            if let Some(form) = answer.next_form() {
                let before = Before {
                    carried: std::mem::take(&mut shown.carried),
                    open: std::mem::take(&mut shown.open),
                    fields: std::mem::take(&mut shown.fields),
                    opener: shown.opener.take(),
                    entered_first: waited == Some(Waits::Returned),
                };
                let request = Arc::new(OpenDialogRequest {
                    trigger_id: String::new(),
                    url: shown.request.url.clone(),
                    dialog: form.clone(),
                });
                // The field the user is in keeps the focus.
                let focused = before.fields.iter().find(|field| {
                    (field.focus_handle(cx)).is_some_and(|focus| focus.contains_focused(window, cx))
                });
                self.focus_field = focused.map(|field| field.element.name.clone());
                self.show(request, before, &sources, window, cx);
                self.focus_first = false;
                self.renumbered(number);
            } else if !answer.accepted() {
                let errors = answer.errors.into_iter();
                shown.set_errors(errors.map(|(name, error)| (name, error.into())).collect());
                shown.error =
                    (!answer.error.is_empty()).then(|| crate::offline::reason(&answer.error));
            }
        } else if let Some(form) = answer.next_form() {
            // A multi-step dialog (Mattermost 11): the next step goes to the
            // same integration, with this step's values sent along again.
            let mut carried = std::mem::take(&mut shown.carried);
            carried.extend(std::mem::take(&mut shown.sent));
            let request = Arc::new(OpenDialogRequest {
                trigger_id: String::new(),
                url: shown.request.url.clone(),
                dialog: form.clone(),
            });
            let before = Before {
                carried,
                ..Before::default()
            };
            self.show(request, before, &sources, window, cx);
            self.renumbered(number);
        } else if answer.accepted() {
            self.shown = None;
            if !self.go_back(cx) {
                self.handle.close(window, cx);
            }
        } else {
            let errors = answer.errors.into_iter();
            shown.set_errors(errors.map(|(name, error)| (name, error.into())).collect());
            shown.error = (!answer.error.is_empty()).then(|| crate::offline::reason(&answer.error));
            self.focus_invalid = true;
        }
        self.open_early(|| sources, window, cx);
        cx.notify();
    }

    /// Checks the fields and, when they can go, sends them. `pressed` is which
    /// of the form's own Submit buttons it was, if it has them.
    fn submit(&mut self, pressed: Option<String>, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.as_mut() else {
            return;
        };
        if shown.waits.is_some() {
            return;
        }
        for field in &mut shown.fields {
            if let Control::Buttons(button) = &mut field.control {
                button.clone_from(&pressed);
            }
        }
        let errors: HashMap<String, SharedString> = shown
            .fields
            .iter()
            .filter_map(|field| {
                problem(&field.element, &field.value(cx))
                    .map(|problem| (field.element.name.clone(), problem_text(problem)))
            })
            .collect();
        let step: HashMap<String, Value> = shown
            .fields
            .iter()
            .map(|field| (field.element.name.clone(), field.submitted(cx)))
            .collect();
        let mut submission = shown.carried.clone();
        submission.extend(step.clone());
        shown.error = None;
        shown.set_errors(errors);
        self.focus_invalid = !shown.errors.is_empty();
        if shown.errors.is_empty() {
            shown.waits = Some(Waits::Sent);
            shown.sent = step;
            let dialog = &shown.request.dialog;
            cx.emit(InteractiveDialogEvent::Submit(DialogSubmit {
                number: shown.number,
                url: shown.request.url.clone(),
                callback_id: dialog.callback_id.clone(),
                state: dialog.state.clone(),
                submission,
                cancelled: false,
                refresh: false,
            }));
        }
        cx.notify();
    }

    /// The user closed the form on top: forget it, and tell the integration
    /// when it asked.
    fn cancelled(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.take() else {
            return;
        };
        let dialog = &shown.request.dialog;
        if dialog.notify_on_cancel {
            cx.emit(InteractiveDialogEvent::Submit(DialogSubmit {
                number: shown.number,
                url: shown.request.url.clone(),
                callback_id: dialog.callback_id.clone(),
                state: dialog.state.clone(),
                submission: HashMap::new(),
                cancelled: true,
                refresh: false,
            }));
        }
        cx.notify();
    }

    pub(crate) fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancelled(cx);
        if !self.go_back(cx) {
            self.handle.close(window, cx);
        }
    }

    fn field(
        &self,
        index: usize,
        field: &DialogField,
        error: Option<SharedString>,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        let element = &field.element;
        let id = |part: &str| id!("interactive-dialog.field.{index}.{part}");
        let or = |text: &str, other: SharedString| -> SharedString {
            if text.is_empty() {
                other
            } else {
                text.to_string().into()
            }
        };
        let label = or(&element.display_name, element.name.clone().into());
        let required = !element.optional;
        let selector = format!("interactive-dialog-field-{}", element.name);
        let frame = Frame {
            error,
            help: Some(dialogs::help(element))
                .filter(|help| !help.is_empty())
                .map(Into::into),
            disabled,
        };
        let placeholder = |other| or(&element.placeholder, other);
        let field_element = match &field.control {
            Control::Text(state) => frame.around(Field::new(id("input"), state), label, required),
            Control::Textarea(state) => {
                // gpuicn's focus ring shows through a textarea's
                // see-through fill; the same colour, made opaque, keeps it
                // to the edge as on a single-line field.
                let fill = theme.colors.popover.blend(theme.control().background);
                let input = Field::from_control(id("input"), Textarea::new(state).bg(fill));
                frame.around(input, label, required)
            }
            Control::Lookup(lookup) => {
                let combobox = crate::ui::combobox::combobox(&lookup.state)
                    .placeholder(placeholder(crate::t!("integration-search")));
                frame.around(Field::from_control(id("select"), combobox), label, required)
            }
            Control::Select(state, searchable) => {
                let select = if *searchable {
                    crate::ui::combobox::combobox(state)
                } else {
                    Select::new(state)
                };
                let select = select.placeholder(placeholder(if element.multiselect {
                    crate::t!("dialog-multiselect-placeholder")
                } else {
                    crate::t!("integration-choose")
                }));
                frame.around(Field::from_control(id("select"), select), label, required)
            }
            Control::Date(state) => {
                let picker = crate::ui::date_picker::DatePicker::new(id("date"), state)
                    .placeholder(placeholder(crate::t!("dialog-date-placeholder")))
                    .aria_label(label.clone());
                let field = Field::from_control(id("date-field"), picker);
                frame.around(field, label, required)
            }
            Control::DateTime(state) => {
                let picker =
                    crate::ui::date_time_picker::DateTimePicker::new(id("datetime"), state)
                        .placeholder(placeholder(crate::t!("dialog-datetime-placeholder")))
                        .aria_label(label.clone());
                let field = Field::from_control(id("datetime-field"), picker);
                frame.around(field, label, required)
            }
            Control::Bool(checked) => {
                let name = element.name.clone();
                let checkbox =
                    Checkbox::new(id("checkbox"))
                        .checked(*checked)
                        .on_change(cx.listener(move |this, &next, _, cx| {
                            let name = name.clone();
                            this.set_bool(&name, next, cx)
                        }));
                // The placeholder is the text beside the box; with one, the
                // field's name heads it.
                let beside: Option<SharedString> =
                    (!element.placeholder.is_empty()).then(|| element.placeholder.clone().into());
                let field = frame.around(
                    Field::from_control(id("bool"), checkbox),
                    beside.clone().unwrap_or_else(|| label.clone()),
                    required && beside.is_none(),
                );
                match beside {
                    None => field,
                    Some(_) => field_content(cx)
                        .child(
                            field_title(cx)
                                .child(label)
                                .when(required, |title| title.child(" *")),
                        )
                        .child(field)
                        .into_any_element(),
                }
            }
            Control::Checks(checked) => {
                let mut group = CheckboxGroup::new(id("checks"))
                    .aria_label(label.clone())
                    .value(checked.clone());
                for (option_index, option) in element.options.iter().enumerate() {
                    group = group.item(
                        CheckboxGroupItem::new(
                            id(&format!("checks.{option_index}")),
                            option.value.clone(),
                        )
                        .label(option.text.clone()),
                    );
                }
                let name = element.name.clone();
                let group =
                    group.on_change(cx.listener(move |this, next: &[SharedString], _, cx| {
                        this.set_checks(&name, next, cx)
                    }));
                let boxes = parts::Boxes(move |disabled| group.disabled(disabled));
                frame.around(
                    Field::from_control(id("checks-field"), boxes),
                    label,
                    required,
                )
            }
            Control::Matrix(rows) => {
                let matrix = self.matrix(index, element, &label, rows, cx);
                frame.around(
                    Field::from_control(id("matrix-field"), matrix),
                    label,
                    required,
                )
            }
            Control::Buttons(_) => div().into_any_element(),
            Control::Radio(choice) => {
                let name = element.name.clone();
                // An optional choice can be taken back, as in the official
                // client; a radio group alone can't be emptied.
                let clear = (!required && !disabled && choice.is_some()).then(|| {
                    let name = name.clone();
                    link_xs(id("radio-clear"), crate::t!("dialog-radio-clear"))
                        .px_0()
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.set_choice(&name, None, cx)),
                        )
                });
                let mut group = RadioGroup::new(id("radio"));
                if let Some(choice) = choice {
                    group = group.value(choice.clone());
                }
                for (option_index, option) in element.options.iter().enumerate() {
                    group = group.item(
                        RadioItem::new(id(&format!("radio.{option_index}")), option.value.clone())
                            .label(option.text.clone()),
                    );
                }
                let group =
                    group.on_change(cx.listener(move |this, next: &SharedString, _, cx| {
                        this.set_choice(&name, Some(next.clone()), cx)
                    }));
                let field = frame.around(
                    Field::from_control(id("radio-field"), group),
                    label,
                    required,
                );
                v_flex()
                    .items_reading_start(&theme)
                    .gap_1()
                    .child(field)
                    .children(clear)
                    .into_any_element()
            }
        };
        self::selected(selector)
            .child(field_element)
            .into_any_element()
    }

    fn set_bool(&mut self, name: &str, checked: bool, cx: &mut Context<Self>) {
        if let Some(field) = self.field_named(name) {
            field.control = Control::Bool(checked);
            cx.notify();
        }
        self.field_changed(name, cx);
    }

    /// Keeps what is checked, in the order of the options.
    fn set_checks(&mut self, name: &str, checked: &[SharedString], cx: &mut Context<Self>) {
        if let Some(field) = self.field_named(name) {
            let options = field.element.options.iter();
            let values = options.map(|option| SharedString::from(option.value.clone()));
            field.control = Control::Checks(values.filter(|v| checked.contains(v)).collect());
            cx.notify();
        }
        self.field_changed(name, cx);
    }

    fn set_choice(&mut self, name: &str, choice: Option<SharedString>, cx: &mut Context<Self>) {
        if let Some(field) = self.field_named(name) {
            field.control = Control::Radio(choice);
            cx.notify();
        }
        self.field_changed(name, cx);
    }

    /// A choice changed. When its field asks for a refresh (Mattermost 11),
    /// the integration gets the form's values so far, with the field's name
    /// as `selected_field`, at the dialog's `source_url`, and may answer
    /// with a new form.
    fn field_changed(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(shown) = self.shown.as_ref() else {
            return;
        };
        let dialog = &shown.request.dialog;
        let refresh = shown
            .fields
            .iter()
            .any(|field| field.element.name == name && field.element.refresh);
        if !refresh || dialog.source_url.is_empty() || shown.waits.is_some() {
            return;
        }
        let mut submission = shown.carried.clone();
        submission.extend(
            shown
                .fields
                .iter()
                .map(|field| (field.element.name.clone(), field.submitted(cx))),
        );
        submission.insert("selected_field".to_owned(), Value::String(name.to_owned()));
        let submit = DialogSubmit {
            number: shown.number,
            url: dialog.source_url.clone(),
            callback_id: dialog.callback_id.clone(),
            state: dialog.state.clone(),
            submission,
            cancelled: false,
            refresh: true,
        };
        if let Some(shown) = self.shown.as_mut() {
            shown.waits = Some(Waits::Changed);
            shown.error = None;
        }
        cx.emit(InteractiveDialogEvent::Submit(submit));
        cx.notify();
    }

    fn field_named(&mut self, name: &str) -> Option<&mut DialogField> {
        self.shown
            .as_mut()?
            .fields
            .iter_mut()
            .find(|field| field.element.name == name)
    }

    /// Focuses, once it is on screen, the dialog's first control as it
    /// opens, or after a submission came back with errors, the first
    /// field that has one (#2173). Menus, dates and text take focus; a
    /// checkbox or radio first leaves it on the dialog, so Tab reaches it
    /// before anything after it.
    fn focus_first_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = std::mem::take(&mut self.focus_first);
        let invalid = std::mem::take(&mut self.focus_invalid);
        let again = self.focus_field.take();
        let Some(shown) = &mut self.shown else {
            return;
        };
        // Back from a form that went over this one: to the button that asked
        // for it, once that can be pressed again, unless the user moved on.
        let dialog = self.focus.clone();
        if shown.opener.is_some() {
            let stayed = first || (dialog.as_ref()).is_some_and(|dialog| dialog.is_focused(window));
            let button = if shown.waits.is_some() {
                dialog.filter(|_| first)
            } else {
                let button = shown.opener.take();
                (button.filter(|_| stayed)).and_then(|name| shown.buttons.get(&name).cloned())
            };
            if let Some(focus) = button {
                window.on_next_frame(move |window, cx| window.focus(&focus, cx));
            }
            return;
        }
        let again = again.and_then(|name| {
            let mut fields = shown.fields.iter();
            fields.find(|field| field.element.name == name && shown.in_sight(field))
        });
        let target = again.or_else(|| focus_target(shown, first, invalid));
        let focus = target.and_then(|field| field.focus_handle(cx));
        // What had the focus in the form before this one is gone.
        let focus = focus.or_else(|| self.focus.clone().filter(|_| first));
        if let Some(focus) = focus {
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
    }
}

/// What tests find by `selector`.
fn selected(selector: String) -> gpui_kit::Div {
    div().debug_selector(move || selector.clone())
}

/// What goes around a field's control: its error, or else its help.
struct Frame {
    error: Option<SharedString>,
    help: Option<SharedString>,
    disabled: bool,
}

impl Frame {
    fn around<C: FieldControl>(
        self,
        field: Field<C>,
        label: SharedString,
        required: bool,
    ) -> gpui_kit::AnyElement {
        let field = field
            .label(label)
            .required(required)
            .disabled(self.disabled);
        let field = match (self.error, self.help) {
            (Some(error), _) => field.error(error),
            (None, Some(help)) => field.description(help),
            (None, None) => field,
        };
        field.into_any_element()
    }
}

/// The field to focus: the first with an error after a refused
/// submission, else, as the dialog opens, its first field.
fn focus_target(shown: &Shown, first: bool, invalid: bool) -> Option<&DialogField> {
    let shows = |field: &&DialogField| shown.in_sight(field);
    if invalid {
        (shown.fields.iter())
            .find(|field| shows(field) && shown.errors.contains_key(&field.element.name))
    } else if first {
        // A field that is folded away can't take it.
        let mut fields = shown.fields.iter();
        fields
            .find(|field| !matches!(field.control, Control::Buttons(_)))
            .filter(shows)
    } else {
        None
    }
}

impl Render for InteractiveDialogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        self.focus_first_field(window, cx);
        let theme = UiTheme::read(cx).clone();
        let view = cx.weak_entity();
        let popup = match &self.shown {
            None => div().into_any_element(),
            Some(shown) => {
                let dialog = &shown.request.dialog;
                let title: SharedString = if dialog.title.is_empty() {
                    crate::t!("integration-dialog-title")
                } else {
                    dialog.title.clone().into()
                };
                let submit_label: SharedString = if dialog.submit_label.is_empty() {
                    crate::t!("integration-dialog-submit")
                } else {
                    dialog.submit_label.clone().into()
                };
                let fields = self.parts(shown, &shown.parts, true, window, cx);
                let wide = shown
                    .fields
                    .iter()
                    .any(|field| matches!(field.control, Control::Matrix(_)));
                let buttons = self.submit_buttons(shown, submit_label, cx);
                // An error for a field that does not show still does.
                let stray: Vec<SharedString> = shown
                    .errors
                    .iter()
                    .filter(|(name, _)| {
                        !(shown.fields.iter())
                            .any(|field| field.element.name == **name && shown.in_sight(field))
                    })
                    .map(|(_, error)| error.clone())
                    .collect();
                let error = shown.error.iter().cloned().chain(stray);
                dialog_popup("interactive-dialog.popup", title.clone(), cx)
                    .track_focus(&focus)
                    // A grid needs the room.
                    .when(wide, |popup| popup.max_w(theme.space(128.)))
                    .child(
                        dialog_header(cx)
                            .padding_end(theme.direction, theme.space(8.))
                            .child(dialog_title("interactive-dialog.title", cx).child(title))
                            .when(!dialog.introduction_text.is_empty(), |header| {
                                header.child(
                                    Alert::new("interactive-dialog.introduction")
                                        .variant(AlertVariant::Info)
                                        .child(markdown(
                                            "interactive-dialog.introduction.text",
                                            dialog.introduction_text.clone(),
                                            cx,
                                        )),
                                )
                            }),
                    )
                    // One alert, however many errors stand outside the
                    // fields (#2173).
                    .children({
                        let errors: Vec<SharedString> = error.collect();
                        (!errors.is_empty()).then(|| {
                            div()
                                .debug_selector(|| "interactive-dialog-error".into())
                                .child(
                                    Alert::new("interactive-dialog.error")
                                        .variant(AlertVariant::Destructive)
                                        .description(errors.join("\n")),
                                )
                        })
                    })
                    .child(fields)
                    .child(
                        dialog_footer(cx)
                            .child(
                                outline(
                                    "interactive-dialog.cancel",
                                    crate::t!("integration-dialog-cancel"),
                                )
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.cancel(window, cx)),
                                ),
                            )
                            .children(buttons),
                    )
                    .child(dialog_close("interactive-dialog.close", cx))
                    .into_any_element()
            }
        };
        let top = view.clone();
        dialog("interactive-dialog", &self.handle, popup, window, cx)
            // Closing a form that is over another one goes back to that.
            .on_cancel(move |_, _, cx| {
                let back = top.update(cx, |this, cx| {
                    let back = !this.below.is_empty();
                    if back {
                        this.cancelled(cx);
                        this.go_back(cx);
                    }
                    back
                });
                !back.unwrap_or_default()
            })
            .on_open_change(move |open, reason, _, cx| {
                // Our own closing has already dealt with the dialog.
                if !open && reason != DialogChangeReason::Imperative {
                    view.update(cx, |this, cx| this.cancel_all(cx)).ok();
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    #[test]
    fn sync_changes_reach_the_dialog() {
        use matty_sync::{ChangeSet, CommandError};
        let failed = ChangeSet::Failed(CommandError::Server {
            action: "submit dialog",
            target: "deploy".into(),
            error: "Bad gateway".into(),
        });
        assert!(matches!(
            DialogChange::from_change(&failed),
            Some(DialogChange::Failed { error, .. }) if error.contains("Bad gateway")
        ));
        let other = ChangeSet::Failed(CommandError::Offline {
            action: "run action",
        });
        assert_eq!(DialogChange::from_change(&other), None);
    }

    /// A window's root with the dialog under test in it.
    pub(super) struct Host {
        pub(super) dialog: Entity<InteractiveDialogView>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(self.dialog.clone())
        }
    }

    /// A window with `request`'s dialog open, and what it sends.
    pub(super) fn open(
        request: Arc<OpenDialogRequest>,
        cx: &mut gpui_kit::TestAppContext,
    ) -> (
        Entity<InteractiveDialogView>,
        Rc<RefCell<Vec<DialogSubmit>>>,
        gpui_kit::VisualTestContext,
    ) {
        cx.update(crate::init_for_tests);
        let sent = Rc::new(RefCell::new(Vec::new()));
        let record = sent.clone();
        let window = cx.add_window(move |window, cx| {
            let dialog = cx.new(|_| InteractiveDialogView::new());
            cx.subscribe(&dialog, move |_, _, event: &InteractiveDialogEvent, _| {
                if let InteractiveDialogEvent::Submit(submit) = event {
                    record.borrow_mut().push(submit.clone());
                }
            })
            .detach();
            dialog.update(cx, |dialog, cx| {
                dialog.open(request, &MenuSources::default(), window, cx)
            });
            Host { dialog }
        });
        let cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let dialog = window
            .read_with(&cx, |host, _| host.dialog.clone())
            .unwrap();
        (dialog, sent, cx)
    }

    fn request() -> Arc<OpenDialogRequest> {
        Arc::new(OpenDialogRequest {
            trigger_id: String::new(),
            url: "https://hook.example.com".into(),
            dialog: matty_api::models::Dialog {
                callback_id: "deploy".into(),
                title: "Approve deploy".into(),
                elements: vec![
                    DialogElement {
                        name: "reason".into(),
                        display_name: "Reason".into(),
                        kind: "text".into(),
                        min_length: 3,
                        ..DialogElement::default()
                    },
                    DialogElement {
                        name: "notify".into(),
                        display_name: "Notify".into(),
                        kind: "bool".into(),
                        default: "true".into(),
                        optional: true,
                        ..DialogElement::default()
                    },
                ],
                notify_on_cancel: true,
                state: "s".into(),
                ..Default::default()
            },
        })
    }

    /// #2173: a menu first takes focus as the dialog opens, not the text
    /// field after it; a refused submission goes to the first wrong field.
    #[gpui_kit::test]
    fn focus_goes_to_the_first_control_then_the_first_error(cx: &mut gpui_kit::TestAppContext) {
        let mut ask = (*request()).clone();
        ask.dialog.elements.insert(
            0,
            DialogElement {
                name: "env".into(),
                display_name: "Environment".into(),
                kind: "select".into(),
                options: vec![matty_api::models::PostActionOption {
                    text: "Production".into(),
                    value: "prod".into(),
                }],
                ..DialogElement::default()
            },
        );
        let (dialog, _sent, mut cx) = open(Arc::new(ask), cx);
        dialog.read_with(&cx, |dialog, _| {
            let shown = dialog.shown.as_ref().unwrap();
            let target = focus_target(shown, true, false).map(|f| f.element.name.as_str());
            assert_eq!(target, Some("env"));
            assert!(matches!(shown.fields[0].control, Control::Select(..)));
        });
        dialog.update(&mut cx, |dialog, _| {
            let shown = dialog.shown.as_mut().unwrap();
            shown
                .errors
                .insert("reason".into(), "This field is required.".into());
            let target = focus_target(shown, false, true).map(|f| f.element.name.as_str());
            assert_eq!(target, Some("reason"));
            assert!(focus_target(shown, false, false).is_none());
        });
    }

    /// Submit checks the fields first; the integration's own complaint
    /// about a field shows under it, and its yes closes the dialog.
    #[gpui_kit::test]
    fn submitting_shows_field_errors_and_closes_when_taken(cx: &mut gpui_kit::TestAppContext) {
        let (dialog, sent, mut cx) = open(request(), cx);
        let press_submit = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let bounds = cx
                .debug_bounds("interactive-dialog-submit")
                .expect("submit drawn");
            cx.simulate_click(bounds.center(), Default::default());
        };
        // Empty and required: nothing goes, and the field says why.
        press_submit(&mut cx);
        assert!(sent.borrow().is_empty());
        dialog.read_with(&cx, |dialog, _| {
            let shown = dialog.shown.as_ref().unwrap();
            assert_eq!(
                shown.errors.get("reason").map(SharedString::as_ref),
                Some("This field is required.")
            );
        });
        let reason = dialog.read_with(&cx, |dialog, _| {
            match &dialog.shown.as_ref().unwrap().fields[0].control {
                Control::Text(state) => state.clone(),
                _ => panic!("a text field"),
            }
        });
        cx.update(|window, cx| {
            reason.update(cx, |state, cx| state.set_value("ok", window, cx));
        });
        // Too short is the integration's to hear about only once it fits.
        press_submit(&mut cx);
        assert!(sent.borrow().is_empty());
        cx.update(|window, cx| {
            reason.update(cx, |state, cx| state.set_value("ship it", window, cx));
        });
        press_submit(&mut cx);
        {
            let sent = sent.borrow();
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0].callback_id, "deploy");
            assert_eq!(sent[0].submission["reason"], Value::from("ship it"));
            assert_eq!(sent[0].submission["notify"], Value::Bool(true));
            assert!(!sent[0].cancelled);
        }
        // The integration refuses the reason: it shows under the field, and
        // the form can go again.
        cx.update(|window, cx| {
            dialog.update(cx, |dialog, cx| {
                let answer = SubmitDialogResponse {
                    error: String::new(),
                    errors: [("reason".to_owned(), "Name the ticket.".to_owned())].into(),
                    ..SubmitDialogResponse::default()
                };
                let change = DialogChange::Answered {
                    number: sent.borrow().last().unwrap().number,
                    cancelled: false,
                    answer,
                };
                dialog.apply(change, true, MenuSources::default, window, cx);
            })
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        dialog.read_with(&cx, |dialog, _| {
            let shown = dialog.shown.as_ref().unwrap();
            assert!(shown.waits.is_none());
            assert_eq!(
                shown.errors.get("reason").map(SharedString::as_ref),
                Some("Name the ticket.")
            );
        });
        press_submit(&mut cx);
        assert_eq!(sent.borrow().len(), 2);
        // Mattermost 11: the integration answers with the next step, which
        // replaces the form, and its submission carries the first step's
        // values along.
        cx.update(|window, cx| {
            dialog.update(cx, |dialog, cx| {
                let next = matty_api::models::Dialog {
                    callback_id: "deploy".into(),
                    title: "Pick a window".into(),
                    elements: vec![DialogElement {
                        name: "window".into(),
                        display_name: "Window".into(),
                        kind: "text".into(),
                        default: "tonight".into(),
                        ..DialogElement::default()
                    }],
                    state: "step-2".into(),
                    ..Default::default()
                };
                let change = DialogChange::Answered {
                    number: sent.borrow().last().unwrap().number,
                    cancelled: false,
                    answer: SubmitDialogResponse {
                        kind: "form".into(),
                        form: Some(Box::new(next)),
                        ..SubmitDialogResponse::default()
                    },
                };
                dialog.apply(change, true, MenuSources::default, window, cx);
            })
        });
        dialog.read_with(&cx, |dialog, _| {
            let shown = dialog.shown.as_ref().expect("the next step shows");
            assert_eq!(shown.request.dialog.title, "Pick a window");
            assert_eq!(shown.request.url, "https://hook.example.com");
        });
        press_submit(&mut cx);
        {
            let sent = sent.borrow();
            assert_eq!(sent.len(), 3);
            assert_eq!(sent[2].state, "step-2");
            assert_eq!(sent[2].submission["window"], Value::from("tonight"));
            assert_eq!(sent[2].submission["reason"], Value::from("ship it"));
        }
        // A late answer to the first step, of the same callback id, is not
        // this step's.
        let late = sent.borrow()[1].number;
        cx.update(|window, cx| {
            dialog.update(cx, |dialog, cx| {
                let change = DialogChange::Answered {
                    number: late,
                    cancelled: false,
                    answer: SubmitDialogResponse::default(),
                };
                dialog.apply(change, true, MenuSources::default, window, cx);
            })
        });
        dialog.read_with(&cx, |dialog, _| assert!(dialog.is_open()));
        cx.update(|window, cx| {
            dialog.update(cx, |dialog, cx| {
                let change = DialogChange::Answered {
                    number: sent.borrow().last().unwrap().number,
                    cancelled: false,
                    answer: SubmitDialogResponse::default(),
                };
                dialog.apply(change, true, MenuSources::default, window, cx);
            })
        });
        dialog.read_with(&cx, |dialog, _| assert!(!dialog.is_open()));
        // Closed after it was taken: no cancellation goes.
        assert_eq!(sent.borrow().len(), 3);
    }

    /// Mattermost 11: changing a field marked `refresh` asks the dialog's
    /// `source_url` for the form again; a new form replaces it, and a plain
    /// answer leaves it open.
    #[gpui_kit::test]
    fn a_refresh_field_asks_for_the_form_again(cx: &mut gpui_kit::TestAppContext) {
        let option = |value: &str| matty_api::models::PostActionOption {
            text: value.into(),
            value: value.into(),
        };
        let request = Arc::new(OpenDialogRequest {
            trigger_id: String::new(),
            url: "https://hook.example.com/submit".into(),
            dialog: matty_api::models::Dialog {
                callback_id: "plan".into(),
                source_url: "https://hook.example.com/form".into(),
                elements: vec![
                    DialogElement {
                        name: "kind".into(),
                        display_name: "Kind".into(),
                        kind: "radio".into(),
                        options: vec![option("bug"), option("idea")],
                        refresh: true,
                        ..DialogElement::default()
                    },
                    DialogElement {
                        name: "title".into(),
                        display_name: "Title".into(),
                        kind: "text".into(),
                        default: "Crash".into(),
                        ..DialogElement::default()
                    },
                ],
                ..Default::default()
            },
        });
        let (dialog, sent, mut cx) = open(request, cx);
        let answer = |cx: &mut gpui_kit::VisualTestContext, answer: SubmitDialogResponse| {
            cx.update(|window, cx| {
                dialog.update(cx, |dialog, cx| {
                    let change = DialogChange::Answered {
                        number: sent.borrow().last().unwrap().number,
                        cancelled: false,
                        answer,
                    };
                    dialog.apply(change, true, MenuSources::default, window, cx);
                })
            })
        };
        dialog.update(&mut cx, |dialog, cx| {
            dialog.set_choice("kind", Some("bug".into()), cx)
        });
        {
            let sent = sent.borrow();
            assert_eq!(sent.len(), 1);
            assert!(sent[0].refresh);
            assert_eq!(sent[0].url, "https://hook.example.com/form");
            assert_eq!(sent[0].submission["selected_field"], Value::from("kind"));
            assert_eq!(sent[0].submission["kind"], Value::from("bug"));
            assert_eq!(sent[0].submission["title"], Value::from("Crash"));
        }
        answer(&mut cx, SubmitDialogResponse::default());
        dialog.read_with(&cx, |dialog, _| {
            let shown = dialog.shown.as_ref().expect("a plain answer keeps it open");
            assert!(shown.waits.is_none());
        });
        dialog.update(&mut cx, |dialog, cx| {
            dialog.set_choice("kind", Some("idea".into()), cx)
        });
        let next = matty_api::models::Dialog {
            callback_id: "plan".into(),
            title: "Share an idea".into(),
            source_url: "https://hook.example.com/form".into(),
            ..Default::default()
        };
        answer(
            &mut cx,
            SubmitDialogResponse {
                kind: "form".into(),
                form: Some(Box::new(next)),
                ..SubmitDialogResponse::default()
            },
        );
        dialog.read_with(&cx, |dialog, _| {
            let shown = dialog.shown.as_ref().expect("the refreshed form shows");
            assert_eq!(shown.request.dialog.title, "Share an idea");
            assert_eq!(shown.request.url, "https://hook.example.com/submit");
        });
        assert_eq!(sent.borrow().len(), 2);
    }

    /// A refresh that failed is over: the form still submits and closes.
    #[gpui_kit::test]
    fn a_form_submits_after_a_failed_refresh(cx: &mut gpui_kit::TestAppContext) {
        let request = Arc::new(OpenDialogRequest {
            trigger_id: String::new(),
            url: "https://hook.example.com/submit".into(),
            dialog: matty_api::models::Dialog {
                callback_id: "plan".into(),
                source_url: "https://hook.example.com/form".into(),
                elements: vec![DialogElement {
                    name: "kind".into(),
                    display_name: "Kind".into(),
                    kind: "radio".into(),
                    options: vec![matty_api::models::PostActionOption {
                        text: "bug".into(),
                        value: "bug".into(),
                    }],
                    refresh: true,
                    ..DialogElement::default()
                }],
                ..Default::default()
            },
        });
        let (dialog, sent, mut cx) = open(request, cx);
        cx.update(|window, cx| {
            dialog.update(cx, |dialog, cx| {
                dialog.set_choice("kind", Some("bug".into()), cx);
                let number = dialog.shown.as_ref().unwrap().number;
                let failed = DialogChange::Failed {
                    number: Some(number),
                    error: "Bad gateway".into(),
                };
                dialog.apply(failed, true, MenuSources::default, window, cx);
                dialog.submit(None, cx);
                let taken = DialogChange::Answered {
                    number,
                    cancelled: false,
                    answer: SubmitDialogResponse::default(),
                };
                dialog.apply(taken, true, MenuSources::default, window, cx);
                assert!(!dialog.is_open());
            })
        });
        let refreshes: Vec<bool> = sent.borrow().iter().map(|sent| sent.refresh).collect();
        assert_eq!(refreshes, [true, false]);
    }

    /// Cancel tells an integration that asked to hear.
    #[gpui_kit::test]
    fn cancel_notifies_when_asked(cx: &mut gpui_kit::TestAppContext) {
        let (dialog, sent, mut cx) = open(request(), cx);
        cx.update(|window, cx| dialog.update(cx, |dialog, cx| dialog.cancel(window, cx)));
        let sent = sent.borrow();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].cancelled);
        assert!(sent[0].submission.is_empty());
        assert_eq!(sent[0].state, "s");
    }
}
