//! What integrations put in a channel (#211): the buttons and menus on their
//! cards, the forms they open, and what they answer only this user. The
//! desktop app's `interactive.rs` and `interactive_dialog.rs` do the same.

use std::collections::HashMap;
use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::{Date, Time};
use matty_api::models::{
    Dialog, DialogElement, DialogPress, OpenDialogRequest, Post, PostAction, PostActionOption,
    SubmitDialogResponse,
};
use matty_model::colors;
use matty_model::dialogs::{self, FieldValue};
use matty_sync::{APP_DIALOG_URL, APP_LOOKUP_SOURCE, AppCommand, Command, Request};
use serde_json::Value;

use crate::api::integrations::{
    ActionLook, CardAction, Choice, ChoiceList, ChoiceSource, Day, FieldKind, Filled, FilledValue,
    Form, FormCame, FormField, FormProblem, MatrixRow, TextInput, WallTime,
};
use crate::api::rows::RichBlock;

/// The buttons and menus on a card.
pub fn actions(actions: &[PostAction]) -> Vec<CardAction> {
    actions
        .iter()
        .filter(|action| !action.id.is_empty() && !action.name.is_empty())
        .map(|action| CardAction {
            id: action.id.clone(),
            name: action.name.clone(),
            look: look(&action.style),
            off: action.disabled,
            menu: action.is_select().then(|| ChoiceList {
                source: source(&action.data_source, ""),
                listed: listed(&action.options),
                start: chosen(&action.default_option),
            }),
            query: None,
        })
        .collect()
}

pub fn look(style: &str) -> ActionLook {
    match style.trim().to_ascii_lowercase().as_str() {
        "primary" => ActionLook::Main,
        "danger" => ActionLook::Danger,
        "good" | "success" => ActionLook::Good,
        "warning" => ActionLook::Warning,
        style => colors::parse(style).map_or(ActionLook::Plain, |[red, green, blue, _]| {
            let part = |part: f32| (part * 255.0).round() as u32;
            let rgb = part(red) << 16 | part(green) << 8 | part(blue);
            ActionLook::Color { rgb }
        }),
    }
}

pub fn source(name: &str, look_up: &str) -> ChoiceSource {
    match name {
        "users" => ChoiceSource::People,
        "channels" => ChoiceSource::Channels,
        "dynamic" if !look_up.is_empty() => ChoiceSource::Integration,
        APP_LOOKUP_SOURCE => ChoiceSource::Integration,
        _ => ChoiceSource::Listed,
    }
}

pub fn listed(options: &[PostActionOption]) -> Vec<Choice> {
    options
        .iter()
        .map(|option| Choice {
            value: option.value.clone(),
            label: option.text.clone(),
        })
        .collect()
}

pub fn chosen(value: &str) -> Vec<String> {
    Vec::from_iter((!value.is_empty()).then(|| value.to_owned()))
}

/// What the open workspace knows about integrations.
#[derive(Default)]
pub struct Interactive {
    /// What was answered only the user. The server does not keep it.
    pub private: Vec<Post>,
    /// Buttons pressed and menus picked from that wait for the server, by
    /// message and action.
    waiting: Vec<(String, String)>,
    /// The presses that were this phone's, by the ids forms answer them with,
    /// and the number of the form the button was in. The server sends a form
    /// to every device of the user.
    pressed: Vec<(String, Option<u32>)>,
    /// The form the next one opens over: the one whose button was pressed.
    over: Option<u32>,
    /// Forms that came before the server had said whose they are.
    early: Vec<Arc<OpenDialogRequest>>,
    /// Where the user was then, and the team of that channel.
    place: (String, String),
    /// The forms on screen, each over the one before.
    open: Vec<Open>,
    last_number: u32,
}

/// How many forms wait for the server to say whose they are.
const MOST_EARLY: usize = 8;

/// How many forms can be open at once, as in the web app.
const MOST_FORMS: usize = 3;

/// A form on screen.
struct Open {
    number: u32,
    /// The channel it was opened from, and its team.
    place: (String, String),
    request: OpenDialogRequest,
    /// What the user filled in on the steps before this one, which goes along
    /// with each step.
    carried: HashMap<String, Value>,
    /// What went with this step.
    sent: HashMap<String, Value>,
    waits: Option<Waits>,
    came: FormCame,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Waits {
    /// The user sent it.
    Sent,
    /// A form over it closed.
    Returned,
    /// A field changed.
    Changed,
    /// A button in it was pressed.
    Pressed,
}

/// What an integration made of a form.
pub enum Answer {
    /// It took it. `then` tells the other forms, if they want to know.
    Done { number: u32, then: Vec<Command> },
    /// It did not, or there is nothing new.
    Problems {
        number: u32,
        problems: Vec<FormProblem>,
    },
    /// There is a form to show.
    Next,
}

impl Interactive {
    /// Notes a press on this phone, in a channel of `team`.
    pub fn press(&mut self, post_id: &str, action_id: &str, channel: &str, team: &str) {
        self.waiting
            .push((post_id.to_owned(), action_id.to_owned()));
        self.at(channel, team);
    }

    /// Notes where the user is, for the form that opens next.
    pub fn at(&mut self, channel: &str, team: &str) {
        self.place = (channel.to_owned(), team.to_owned());
    }

    /// The server passed a press on. A form that waited for it can open.
    /// `form` is the one whose button it was.
    pub fn passed_on(
        &mut self,
        trigger_id: &str,
        form: Option<u32>,
    ) -> Option<Arc<OpenDialogRequest>> {
        if trigger_id.is_empty() {
            return None;
        }
        let at = (self.early.iter()).position(|form| form.trigger_id == trigger_id);
        let came = at.map(|at| self.early.remove(at));
        if came.is_none() {
            self.pressed.push((trigger_id.to_owned(), form));
        } else {
            self.over = form;
        }
        came
    }

    /// The presses on a message that no longer wait, or all of them.
    pub fn settle(
        &mut self,
        post_id: Option<&str>,
        action_id: Option<&str>,
    ) -> Vec<(String, String)> {
        let (done, waiting) =
            std::mem::take(&mut self.waiting)
                .into_iter()
                .partition(|(post, action)| {
                    post_id.is_none_or(|id| id == post) && action_id.is_none_or(|id| id == action)
                });
        self.waiting = waiting;
        done
    }

    /// Whether a form that came is for this phone. One that may be is kept
    /// until the server has said so.
    pub fn is_for_here(&mut self, form: &Arc<OpenDialogRequest>) -> bool {
        let id = &form.trigger_id;
        if let Some(at) = self.pressed.iter().position(|(pressed, _)| pressed == id) {
            self.over = self.pressed.remove(at).1;
            return true;
        }
        // An App's form answers a call this phone made itself.
        if form.url.starts_with(APP_DIALOG_URL) {
            return true;
        }
        if !id.is_empty() {
            // Most of them are for other devices, and nobody asks for those.
            self.early.push(form.clone());
            let old = self.early.len().saturating_sub(MOST_EARLY);
            self.early.drain(..old);
        }
        false
    }

    /// Shows a form: over the one whose button asked for it, or in place of
    /// those that are open. The integrations of those hear that they were
    /// closed, if they want to. None when there is no room for it.
    pub fn open(&mut self, request: OpenDialogRequest) -> Option<Vec<Command>> {
        let mut closed = Vec::new();
        let mut place = self.place.clone();
        match self.over.take() {
            Some(over) => {
                let top = self.open.last().filter(|open| open.number == over)?;
                if self.open.len() == MOST_FORMS {
                    return None;
                }
                place = top.place.clone();
            }
            None => {
                if let Some(first) = self.open.first() {
                    closed = self.close(first.number);
                }
            }
        }
        let form = self.next(request, HashMap::new(), place);
        self.open.push(form);
        Some(closed)
    }

    fn next(
        &mut self,
        request: OpenDialogRequest,
        carried: HashMap<String, Value>,
        place: (String, String),
    ) -> Open {
        self.last_number += 1;
        Open {
            number: self.last_number,
            place,
            request,
            carried,
            sent: HashMap::new(),
            waits: None,
            came: FormCame::Opened,
        }
    }

    /// The form with the last number, for the app to draw.
    pub fn form(&self, blocks: impl Fn(&str) -> Vec<RichBlock>) -> Option<Form> {
        let depth = (self.open.iter()).position(|open| open.number == self.last_number)?;
        let open = &self.open[depth];
        let dialog = &open.request.dialog;
        Some(Form {
            number: open.number,
            depth: depth as u32,
            above: (self.open.len() - depth - 1) as u32,
            came: open.came,
            returns: dialog.refresh_on_return && !dialog.source_url.is_empty(),
            title: or(&dialog.title, "Form"),
            introduction: blocks(&dialog.introduction_text),
            submit: or(&dialog.submit_label, "Submit"),
            fields: shown(dialog, &dialog.elements),
            submit_choices: submit_buttons(dialog)
                .map_or_else(Vec::new, |element| listed(&element.options)),
            submit_field: submit_buttons(dialog)
                .map_or_else(String::new, |element| element.name.clone()),
        })
    }

    fn open_as(&mut self, number: u32) -> Option<&mut Open> {
        self.open.iter_mut().find(|open| open.number == number)
    }

    /// Presses a button in the form.
    pub fn press_button(&mut self, number: u32, name: &str, filled: &[Filled]) -> Option<Command> {
        let open = self.open_as(number).filter(|open| open.waits.is_none())?;
        let dialog = &open.request.dialog;
        let button = button(&dialog.elements, name)?;
        let (channel_id, team_id) = open.place.clone();
        let press = DialogPress {
            url: button.action_button.url.clone(),
            context: button.action_button.context.clone(),
            channel_id,
            team_id,
        };
        open.sent = submission(dialog, filled);
        open.waits = Some(Waits::Pressed);
        let number = number.into();
        Some(Request::PressDialogButton { number, press }.into())
    }

    /// What is in the form as another one covers it, for when that closes.
    pub fn covered(&mut self, number: u32, filled: &[Filled]) {
        if let Some(open) = self.open_as(number) {
            open.sent = submission(&open.request.dialog, filled);
        }
    }

    /// The integration heard of the press. Answers the number of the form.
    pub fn button_pressed(&mut self, asked: u64) -> Option<u32> {
        let number = self.number_of(asked)?;
        let open = self.open_as(number)?;
        if open.waits == Some(Waits::Pressed) {
            open.waits = None;
        }
        Some(number)
    }

    /// Takes a form away, and those over it. Answers what to tell the others,
    /// and the form itself too when it was `cancelled`.
    fn take(&mut self, number: u32, cancelled: bool) -> Vec<Command> {
        let at = self.open.iter().position(|open| open.number == number);
        let taken = at.map_or_else(Vec::new, |at| self.open.split_off(at));
        let below = self.open.last_mut().filter(|_| !taken.is_empty());
        let then = below.and_then(|open| {
            let dialog = &open.request.dialog;
            if !dialog.refresh_on_return || dialog.source_url.is_empty() || open.waits.is_some() {
                return None;
            }
            let mut all = open.carried.clone();
            all.extend(open.sent.clone());
            open.waits = Some(Waits::Returned);
            Some(open.submit(all, false, true))
        });
        let mut told: Vec<Command> = taken
            .iter()
            .skip(usize::from(!cancelled))
            .rev()
            .filter(|open| open.request.dialog.notify_on_cancel)
            .map(|open| open.submit(HashMap::new(), true, false))
            .collect();
        told.extend(then);
        told
    }

    /// Sends the form, or says what is wrong with it.
    pub fn send(&mut self, number: u32, filled: &[Filled]) -> Result<Command, Vec<FormProblem>> {
        let Some(open) = self.open_as(number).filter(|open| open.waits.is_none()) else {
            return Err(Vec::new());
        };
        let problems: Vec<FormProblem> = fields(&open.request.dialog)
            .into_iter()
            .filter_map(|element| {
                let text = dialogs::problem(element, &value(element, filled))?.to_string();
                let name = element.name.clone();
                Some(FormProblem { name, text })
            })
            .collect();
        if !problems.is_empty() {
            return Err(problems);
        }
        open.sent = submission(&open.request.dialog, filled);
        open.waits = Some(Waits::Sent);
        let mut all = open.carried.clone();
        all.extend(open.sent.clone());
        Ok(open.submit(all, false, false))
    }

    /// Tells the integration that a field changed, if it wants to know.
    pub fn changed(&mut self, number: u32, name: String, filled: &[Filled]) -> Option<Command> {
        let open = self.open_as(number).filter(|open| open.waits.is_none())?;
        let dialog = &open.request.dialog;
        let refreshes = fields(dialog)
            .iter()
            .any(|element| element.name == name && element.refresh);
        if !refreshes || dialog.source_url.is_empty() {
            return None;
        }
        let mut all = open.carried.clone();
        all.extend(submission(dialog, filled));
        all.insert("selected_field".to_owned(), Value::String(name));
        open.waits = Some(Waits::Changed);
        Some(open.submit(all, false, true))
    }

    /// Asks the integration for a menu's choices.
    pub fn look_up(
        &mut self,
        number: u32,
        field: String,
        query: String,
        filled: &[Filled],
    ) -> Option<Command> {
        let open = self.open_as(number)?;
        let (channel_id, team_id) = open.place.clone();
        let dialog = &open.request.dialog;
        let element = fields(dialog)
            .into_iter()
            .find(|element| element.name == field)?;
        let (callback_id, state) = (dialog.callback_id.clone(), dialog.state.clone());
        let mut values = submission(dialog, filled);
        values.remove(&field);
        Some(Command::App(if element.data_source == APP_LOOKUP_SOURCE {
            AppCommand::Lookup {
                number: number.into(),
                callback_id,
                state,
                field,
                query,
                values,
            }
        } else {
            AppCommand::DialogLookup {
                number: number.into(),
                url: element.data_source_url.clone(),
                callback_id,
                state,
                field,
                query,
                values,
                channel_id,
                team_id,
            }
        }))
    }

    /// Closes the form and those over it, and tells the integrations that want
    /// to know.
    pub fn close(&mut self, number: u32) -> Vec<Command> {
        self.take(number, true)
    }

    /// The number of the open form that `asked`.
    pub fn number_of(&self, asked: u64) -> Option<u32> {
        let mut numbers = self.open.iter().map(|open| open.number);
        numbers.find(|number| u64::from(*number) == asked)
    }

    /// The integration answered what was sent.
    pub fn answered(&mut self, asked: u64, answer: SubmitDialogResponse) -> Option<Answer> {
        let number = self.number_of(asked)?;
        let at = (self.open.iter()).position(|open| open.number == number)?;
        let open = &mut self.open[at];
        let waited = open.waits.take()?;
        if let Some(form) = answer.next_form() {
            let mut carried = std::mem::take(&mut open.carried);
            if waited == Waits::Sent {
                carried.extend(std::mem::take(&mut open.sent));
            }
            let request = OpenDialogRequest {
                dialog: form.clone(),
                ..open.request.clone()
            };
            let place = open.place.clone();
            let mut next = self.next(request, carried, place);
            next.came = match waited {
                Waits::Changed => FormCame::Changed,
                Waits::Returned => FormCame::Returned,
                Waits::Sent | Waits::Pressed => FormCame::Opened,
            };
            // A form that a button here asked for can still come.
            let asked = self.pressed.iter_mut().map(|(_, form)| form);
            for form in asked.chain([&mut self.over]) {
                if *form == Some(number) {
                    *form = Some(next.number);
                }
            }
            self.open[at] = next;
            return Some(Answer::Next);
        }
        if waited == Waits::Sent && answer.accepted() {
            let then = self.take(number, false);
            return Some(Answer::Done { number, then });
        }
        let dialog = &open.request.dialog;
        let hidden = submit_buttons(dialog);
        let known = |name: &str| {
            hidden.is_none_or(|menu| menu.name != name)
                && fields(dialog).iter().any(|field| field.name == name)
        };
        let whole = (!answer.error.is_empty()).then(|| FormProblem {
            name: String::new(),
            text: answer.error.clone(),
        });
        let problems = answer.errors.into_iter().map(|(name, text)| FormProblem {
            // One for a field the form does not have still shows.
            name: if known(&name) { name } else { String::new() },
            text,
        });
        Some(Answer::Problems {
            number,
            problems: whole.into_iter().chain(problems).collect(),
        })
    }

    /// What was sent did not reach the integration. Without a connection
    /// nobody says which form `asked`.
    pub fn not_sent(&mut self, asked: Option<u64>, reason: String) -> Option<Answer> {
        let mut waiting = self.open.iter_mut().filter(|open| open.waits.is_some());
        let open =
            waiting.find(|open| asked.is_none_or(|asked| asked == u64::from(open.number)))?;
        open.waits = None;
        Some(Answer::Problems {
            number: open.number,
            problems: vec![FormProblem {
                name: String::new(),
                text: reason,
            }],
        })
    }
}

impl Open {
    fn submit(
        &self,
        submission: HashMap<String, Value>,
        cancelled: bool,
        refresh: bool,
    ) -> Command {
        let (channel_id, team_id) = self.place.clone();
        let dialog = &self.request.dialog;
        let url = if refresh {
            &dialog.source_url
        } else {
            &self.request.url
        };
        Request::SubmitDialog {
            number: self.number.into(),
            url: url.clone(),
            callback_id: dialog.callback_id.clone(),
            state: dialog.state.clone(),
            channel_id,
            team_id,
            submission,
            cancelled,
            refresh,
        }
        .into()
    }
}

fn or(text: &str, other: &str) -> String {
    if text.is_empty() { other } else { text }.to_owned()
}

/// What a form sends.
fn fields(dialog: &Dialog) -> Vec<&DialogElement> {
    dialogs::inputs(&dialog.elements)
}

/// The button with a name.
fn button<'a>(elements: &'a [DialogElement], name: &str) -> Option<&'a DialogElement> {
    elements.iter().find_map(|element| match &*element.kind {
        "collapsible" => button(&element.collapsible_config.elements, name),
        "action_button" => (element.name == name).then_some(element),
        _ => None,
    })
}

/// The menu whose choices are the buttons that send the form.
fn submit_buttons(dialog: &Dialog) -> Option<&DialogElement> {
    let name = &dialog.submit_buttons;
    fields(dialog).into_iter().find(|element| {
        element.name == *name && element.kind == "select" && !element.options.is_empty()
    })
}

/// What a form or a section of it shows.
fn shown(dialog: &Dialog, elements: &[DialogElement]) -> Vec<FormField> {
    let hidden = submit_buttons(dialog);
    elements
        .iter()
        .filter(|element| !hidden.is_some_and(|menu| std::ptr::eq(menu, *element)))
        // One without a name could not be sent.
        .filter(|element| !element.name.is_empty() || element.kind == "collapsible")
        .map(|element| FormField {
            name: element.name.clone(),
            label: or(&element.display_name, &element.name),
            hint: element.placeholder.clone(),
            help: dialogs::help(element),
            required: dialogs::is_input(element) && !element.optional,
            refreshes: element.refresh && !dialog.source_url.is_empty(),
            kind: match element.kind.as_str() {
                "collapsible" => FieldKind::Section {
                    fields: shown(dialog, &element.collapsible_config.elements),
                    open: !element.collapsible_config.collapsed,
                },
                "action_button" => FieldKind::Button,
                _ if !dialogs::is_input(element) => FieldKind::Unknown,
                _ => kind(element),
            },
        })
        .collect()
}

fn kind(element: &DialogElement) -> FieldKind {
    let start = element.default.clone();
    let list = |start| ChoiceList {
        source: source(&element.data_source, &element.data_source_url),
        listed: listed(&element.options),
        start,
    };
    match element.kind.as_str() {
        "bool" => FieldKind::Check {
            start: matches!(
                start.trim().to_lowercase().as_str(),
                "true" | "1" | "yes" | "on"
            ),
        },
        "radio" => FieldKind::Radio {
            list: list(chosen(&start)),
        },
        "select" if element.multiselect => FieldKind::Menu {
            list: list(dialogs::default_choices(&start)),
            many: true,
        },
        "select" => FieldKind::Menu {
            list: list(chosen(&start)),
            many: false,
        },
        "checkbox_group" => FieldKind::Checks {
            list: list({
                let start = dialogs::default_choices(&start);
                let values = element.options.iter().map(|option| option.value.clone());
                values.filter(|value| start.contains(value)).collect()
            }),
        },
        "checkbox_matrix" => FieldKind::Matrix {
            rows: (element.matrix_config.rows.iter())
                .zip(dialogs::matrix_start(element))
                .map(|(row, start)| MatrixRow {
                    value: row.value.clone(),
                    label: row.text.clone(),
                    start,
                })
                .collect(),
            columns: listed(&element.matrix_config.columns),
            many: element.matrix_config.row_selection != "single",
        },
        "date" | "datetime" => FieldKind::Day {
            with_time: element.kind == "datetime",
            start,
            first: dialogs::limits(element).0.to_owned(),
            last: dialogs::limits(element).1.to_owned(),
            step: dialogs::minutes_apart(element) as i32,
            zone: dialogs::time_zone(element)
                .map_or("", |(name, _)| name)
                .to_owned(),
        },
        kind => FieldKind::Text {
            start,
            input: match element.subtype.as_str() {
                "email" => TextInput::Email,
                "number" => TextInput::Number,
                "password" => TextInput::Password,
                "tel" => TextInput::Phone,
                "url" => TextInput::Link,
                _ => TextInput::Words,
            },
            long: kind == "textarea",
        },
    }
}

/// What the user filled in for a field, as the rules for forms take it.
fn value(element: &DialogElement, filled: &[Filled]) -> FieldValue {
    let text = |text: Option<String>| FieldValue::Text(text.unwrap_or_default());
    let filled = filled.iter().find(|filled| filled.name == element.name);
    match filled.map(|filled| &filled.value) {
        None => text(None),
        Some(FilledValue::Text { text: typed }) => text(Some(typed.clone())),
        Some(FilledValue::Check { checked }) => FieldValue::Bool(*checked),
        Some(FilledValue::Chosen { choices }) => {
            let mut values = choices.iter().map(|choice| choice.value.clone());
            if element.multiselect || element.kind == "checkbox_group" {
                FieldValue::Choices(values.collect())
            } else {
                FieldValue::Choice(values.next())
            }
        }
        Some(FilledValue::Rows { rows }) => dialogs::matrix_value(element, rows),
        Some(FilledValue::Day { day }) => text(day.and_then(date).map(|day| day.to_string())),
        Some(FilledValue::Time { at }) => text(
            at.and_then(|at| Timestamp::from_second(at.div_euclid(1000)).ok())
                .map(|at| at.to_string()),
        ),
    }
}

/// The values of a form as its integration reads them.
fn submission(dialog: &Dialog, filled: &[Filled]) -> HashMap<String, Value> {
    fields(dialog)
        .into_iter()
        .map(|element| {
            let mut value = dialogs::submitted(element, &value(element, filled));
            // An App wants the label too.
            if element.data_source == APP_LOOKUP_SOURCE
                && let Some(Filled {
                    value: FilledValue::Chosen { choices },
                    ..
                }) = filled.iter().find(|filled| filled.name == element.name)
                && let Some(choice) = choices.first()
            {
                value = serde_json::json!({ "label": choice.label, "value": choice.value });
            }
            (element.name.clone(), value)
        })
        .collect()
}

fn date(day: Day) -> Option<Date> {
    let part = |number: i32| i8::try_from(number).ok();
    Date::new(
        i16::try_from(day.year).ok()?,
        part(day.month)?,
        part(day.day)?,
    )
    .ok()
}

pub fn day_from(text: &str, today: Day) -> Option<Day> {
    let day = dialogs::resolve(text, date(today)?)?;
    Some(Day {
        year: day.year().into(),
        month: day.month().into(),
        day: day.day().into(),
    })
}

/// What the clocks in `zone` show at `at`.
pub fn clock_in(zone: &str, at: i64) -> Option<WallTime> {
    let at = Timestamp::from_millisecond(at).ok()?.in_tz(zone).ok()?;
    Some(WallTime {
        day: Day {
            year: at.year().into(),
            month: at.month().into(),
            day: at.day().into(),
        },
        hour: at.hour().into(),
        minute: at.minute().into(),
    })
}

/// When the clocks in `zone` show `clock`.
pub fn moment_in(zone: &str, clock: WallTime) -> Option<i64> {
    let part = |number: i32| i8::try_from(number).ok();
    let time = Time::new(part(clock.hour)?, part(clock.minute)?, 0, 0).ok()?;
    let at = date(clock.day)?.to_datetime(time).in_tz(zone).ok()?;
    Some(at.timestamp().as_millisecond())
}

pub fn moment_from(text: &str) -> Option<i64> {
    let at: Timestamp = text.trim().parse().ok()?;
    Some(at.as_millisecond())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(dialog: serde_json::Value) -> Interactive {
        let mut forms = Interactive::default();
        let dialog = serde_json::from_value(dialog).unwrap();
        forms.open(OpenDialogRequest {
            dialog,
            ..Default::default()
        });
        forms
    }

    /// The field a problem with `name` is shown at, once the form was sent.
    fn told(mut forms: Interactive, name: &str) -> String {
        forms.open[0].waits = Some(Waits::Sent);
        let errors = [(name.to_owned(), "No.".to_owned())].into();
        let answer = SubmitDialogResponse {
            errors,
            ..Default::default()
        };
        match forms.answered(1, answer) {
            Some(Answer::Problems { problems, .. }) => problems[0].name.clone(),
            _ => panic!("no problems"),
        }
    }

    #[test]
    fn only_a_menu_with_choices_becomes_the_buttons_that_send() {
        let menu = |options: Value| {
            form(serde_json::json!({"submit_buttons": "when", "elements": [
                {"type": "select", "name": "when", "options": options},
                {"type": "collapsible", "name": "when", "collapsible_config": null}]}))
        };
        let forms = menu(serde_json::json!([{"text": "Now", "value": "now"}]));
        let shown = forms.form(|_| Vec::new()).unwrap();
        assert_eq!((shown.submit_choices.len(), shown.fields.len()), (1, 1));
        assert_eq!(told(forms, "when"), "");

        let forms = menu(serde_json::json!([]));
        let shown = forms.form(|_| Vec::new()).unwrap();
        assert_eq!((shown.submit_choices.len(), shown.fields.len()), (0, 2));
        assert_eq!(told(forms, "when"), "when");
    }

    #[test]
    fn a_checkbox_that_is_not_there_is_not_sent() {
        let forms = form(serde_json::json!({"elements": [
            {"type": "checkbox_group", "name": "places", "default": "gone,web,web",
             "options": [{"text": "Web", "value": "web"}]}]}));
        let field = &forms.form(|_| Vec::new()).unwrap().fields[0];
        let FieldKind::Checks { list } = &field.kind else {
            panic!("no checkboxes");
        };
        assert_eq!(list.start, ["web"]);
    }

    /// One whose integration is asked for it again when another closes.
    fn returning(trigger: &str) -> Arc<OpenDialogRequest> {
        let dialog = serde_json::json!({"source_url": "/again", "refresh_on_return": true,
            "notify_on_cancel": true, "elements": [
                {"type": "text", "name": "name"},
                {"type": "action_button", "name": "more", "url": "/more"}]});
        Arc::new(OpenDialogRequest {
            trigger_id: trigger.to_owned(),
            dialog: serde_json::from_value(dialog).unwrap(),
            ..Default::default()
        })
    }

    fn typed(text: &str) -> [Filled; 1] {
        let value = FilledValue::Text {
            text: text.to_owned(),
        };
        [Filled {
            name: "name".to_owned(),
            value,
        }]
    }

    /// The form again, as an integration answers it.
    fn again() -> SubmitDialogResponse {
        SubmitDialogResponse {
            kind: "form".to_owned(),
            form: Some(Box::new(returning("").dialog.clone())),
            ..Default::default()
        }
    }

    fn sent(commands: &[Command]) -> Vec<(bool, Option<Value>)> {
        let sent = |command: &Command| match command {
            Command::Request(Request::SubmitDialog {
                submission,
                cancelled,
                ..
            }) => (*cancelled, submission.get("name").cloned()),
            _ => panic!("not a form"),
        };
        commands.iter().map(sent).collect()
    }

    #[test]
    fn a_form_that_comes_again_stays_under_the_one_its_button_opens() {
        let mut forms = Interactive::default();
        forms.open((*returning("a")).clone());
        forms.passed_on("b", Some(1));
        assert!(forms.is_for_here(&returning("b")));
        forms.open((*returning("b")).clone());

        // It is asked for with what was in it as it was covered.
        forms.covered(1, &typed("Winter"));
        let told = sent(&forms.close(2));
        assert_eq!(told, [(true, None), (false, Some("Winter".into()))]);

        // The next one its button asks for is slower than the answer.
        forms.passed_on("c", Some(1));
        assert!(matches!(forms.answered(1, again()), Some(Answer::Next)));
        let shown = forms.form(|_| Vec::new()).unwrap();
        assert_eq!((shown.number, shown.came), (3, FormCame::Returned));
        assert!(forms.is_for_here(&returning("c")));
        assert!(forms.open((*returning("c")).clone()).unwrap().is_empty());
        assert_eq!(forms.form(|_| Vec::new()).unwrap().depth, 1);

        // And one that comes again under another leaves that open.
        forms.open[0].waits = Some(Waits::Changed);
        assert!(matches!(forms.answered(3, again()), Some(Answer::Next)));
        let shown = forms.form(|_| Vec::new()).unwrap();
        assert_eq!((shown.depth, shown.above), (0, 1));
        assert_eq!(shown.came, FormCame::Changed);
    }

    #[test]
    fn a_form_waits_for_the_server_to_say_whose_it_is() {
        let mut forms = Interactive::default();
        assert!(!forms.is_for_here(&returning("mine")));
        assert!(!forms.is_for_here(&returning("other")));
        assert!(forms.passed_on("mine", None).is_some());
        assert!(forms.passed_on("mine", None).is_none());
    }
}
