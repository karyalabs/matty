//! What integrations put in a channel (#211): the buttons and menus on their
//! cards, the forms they open, and what they answer only this user. The
//! desktop app's `interactive.rs` and `interactive_dialog.rs` do the same.

use std::collections::HashMap;
use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::Date;
use matty_api::models::{
    Dialog, DialogElement, OpenDialogRequest, Post, PostAction, PostActionOption,
    SubmitDialogResponse,
};
use matty_sync::dialogs::{self, FieldValue};
use matty_sync::{APP_DIALOG_URL, APP_LOOKUP_SOURCE, AppCommand, Command, Request};
use serde_json::Value;

use crate::api::integrations::{
    ActionLook, CardAction, Choice, ChoiceList, ChoiceSource, Day, FieldKind, Filled, FilledValue,
    Form, FormField, FormProblem, TextInput,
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
        })
        .collect()
}

fn look(style: &str) -> ActionLook {
    match style.trim().to_ascii_lowercase().as_str() {
        "primary" => ActionLook::Main,
        "danger" => ActionLook::Danger,
        "good" | "success" => ActionLook::Good,
        "warning" => ActionLook::Warning,
        style => style
            .strip_prefix('#')
            .filter(|hex| hex.len() == 6)
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .map_or(ActionLook::Plain, |rgb| ActionLook::Color { rgb }),
    }
}

fn source(name: &str, look_up: &str) -> ChoiceSource {
    match name {
        "users" => ChoiceSource::People,
        "channels" => ChoiceSource::Channels,
        "dynamic" if !look_up.is_empty() => ChoiceSource::Integration,
        APP_LOOKUP_SOURCE => ChoiceSource::Integration,
        _ => ChoiceSource::Listed,
    }
}

fn listed(options: &[PostActionOption]) -> Vec<Choice> {
    options
        .iter()
        .map(|option| Choice {
            value: option.value.clone(),
            label: option.text.clone(),
        })
        .collect()
}

fn chosen(value: &str) -> Vec<String> {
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
    /// The presses that were this phone's, by the ids forms answer them with.
    /// The server sends a form to every device of the user.
    pressed: Vec<String>,
    /// Forms that came before the server had said whose they are.
    early: Vec<Arc<OpenDialogRequest>>,
    /// Where the user was then, and the team of that channel.
    place: (String, String),
    open: Option<Open>,
    last_number: u32,
}

/// The form on screen.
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
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Waits {
    /// The user sent it.
    Sent,
    /// A field changed.
    Changed,
}

/// What an integration made of a form.
pub enum Answer {
    /// It took it.
    Done { number: u32 },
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
    pub fn passed_on(&mut self, trigger_id: &str) -> Option<Arc<OpenDialogRequest>> {
        if trigger_id.is_empty() {
            return None;
        }
        let early = std::mem::take(&mut self.early);
        let form = early.into_iter().find(|form| form.trigger_id == trigger_id);
        if form.is_none() {
            self.pressed.push(trigger_id.to_owned());
        }
        form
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
        let before = self.pressed.len();
        self.pressed.retain(|pressed| pressed != id);
        // An App's form answers a call this phone made itself.
        if form.url.starts_with(APP_DIALOG_URL) || self.pressed.len() != before {
            return true;
        }
        if !id.is_empty() {
            self.early = vec![form.clone()];
        }
        false
    }

    /// Shows a form in place of the one that is open. The integration of that
    /// one hears that it was closed, if it wants to.
    pub fn open(&mut self, request: OpenDialogRequest) -> Option<Command> {
        let closed = self.close(self.last_number);
        self.show(request, HashMap::new(), self.place.clone());
        closed
    }

    fn show(
        &mut self,
        request: OpenDialogRequest,
        carried: HashMap<String, Value>,
        place: (String, String),
    ) {
        self.last_number += 1;
        self.open = Some(Open {
            number: self.last_number,
            place,
            request,
            carried,
            sent: HashMap::new(),
            waits: None,
        });
    }

    /// The form on screen, for the app to draw.
    pub fn form(&self, blocks: impl Fn(&str) -> Vec<RichBlock>) -> Option<Form> {
        let open = self.open.as_ref()?;
        let dialog = &open.request.dialog;
        let or = |text: &str, other: &str| if text.is_empty() { other } else { text }.to_owned();
        Some(Form {
            number: open.number,
            title: or(&dialog.title, "Form"),
            introduction: blocks(&dialog.introduction_text),
            submit: or(&dialog.submit_label, "Submit"),
            fields: fields(dialog)
                .map(|element| FormField {
                    name: element.name.clone(),
                    label: or(&element.display_name, &element.name),
                    hint: element.placeholder.clone(),
                    help: element.help_text.clone(),
                    required: !element.optional,
                    refreshes: element.refresh && !dialog.source_url.is_empty(),
                    kind: kind(element),
                })
                .collect(),
        })
    }

    fn open_as(&mut self, number: u32) -> Option<&mut Open> {
        self.open.as_mut().filter(|open| open.number == number)
    }

    /// Sends the form, or says what is wrong with it.
    pub fn send(&mut self, number: u32, filled: &[Filled]) -> Result<Command, Vec<FormProblem>> {
        let Some(open) = self.open_as(number).filter(|open| open.waits.is_none()) else {
            return Err(Vec::new());
        };
        let problems: Vec<FormProblem> = fields(&open.request.dialog)
            .filter_map(|element| {
                let text = dialogs::problem(element, &value(element, filled))?;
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
        let refreshes = fields(dialog).any(|element| element.name == name && element.refresh);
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
        let element = fields(dialog).find(|element| element.name == field)?;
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

    /// Closes the form, and tells its integration if it wants to know.
    pub fn close(&mut self, number: u32) -> Option<Command> {
        self.open_as(number)?;
        let open = self.open.take()?;
        let wants = open.request.dialog.notify_on_cancel;
        wants.then(|| open.submit(HashMap::new(), true, false))
    }

    /// The number of the open form, when it is the one that `asked`.
    pub fn number_of(&self, asked: u64) -> Option<u32> {
        let open = self.open.as_ref()?;
        (u64::from(open.number) == asked).then_some(open.number)
    }

    /// The integration answered what was sent.
    pub fn answered(&mut self, asked: u64, answer: SubmitDialogResponse) -> Option<Answer> {
        let number = self.number_of(asked)?;
        let open = self.open.as_mut()?;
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
            self.show(request, carried, place);
            return Some(Answer::Next);
        }
        if waited == Waits::Sent && answer.accepted() {
            self.open = None;
            return Some(Answer::Done { number });
        }
        let known = |name: &str| fields(&open.request.dialog).any(|field| field.name == name);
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
        let open = self.open.as_mut()?;
        if asked.is_some_and(|asked| asked != u64::from(open.number)) {
            return None;
        }
        open.waits.take()?;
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

/// A form's fields. One without a name could not be sent.
fn fields(dialog: &Dialog) -> impl Iterator<Item = &DialogElement> {
    let named = |element: &&DialogElement| !element.name.is_empty();
    dialog.elements.iter().filter(named)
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
        "date" | "datetime" => FieldKind::Day {
            with_time: element.kind == "datetime",
            start,
            first: element.min_date.clone(),
            last: element.max_date.clone(),
        },
        // `text`, and any kind this Matty does not know yet.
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
            if element.multiselect {
                FieldValue::Choices(values.collect())
            } else {
                FieldValue::Choice(values.next())
            }
        }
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

pub fn moment_from(text: &str) -> Option<i64> {
    let at: Timestamp = text.trim().parse().ok()?;
    Some(at.as_millisecond())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request(trigger_id: &str, dialog: Value) -> Arc<OpenDialogRequest> {
        Arc::new(OpenDialogRequest {
            trigger_id: trigger_id.to_owned(),
            url: "https://ci.example.com/plan".to_owned(),
            dialog: serde_json::from_value(dialog).unwrap(),
        })
    }

    fn filled(name: &str, value: FilledValue) -> Filled {
        let name = name.to_owned();
        Filled { name, value }
    }

    fn typed(name: &str, text: &str) -> Filled {
        let text = text.to_owned();
        filled(name, FilledValue::Text { text })
    }

    fn sent(command: Command) -> (String, String, HashMap<String, Value>, bool) {
        let Command::Request(Request::SubmitDialog {
            url,
            state,
            submission,
            cancelled,
            ..
        }) = command
        else {
            panic!("not a form");
        };
        (url, state, submission, cancelled)
    }

    #[test]
    fn a_form_opens_on_the_phone_that_pressed() {
        let form = |trigger: &str| request(trigger, json!({}));
        let mut here = Interactive::default();
        // Before the server has said which press it answers, or after.
        assert!(!here.is_for_here(&form("one")));
        assert!(here.passed_on("one").is_some());
        assert!(here.passed_on("two").is_none());
        assert!(here.is_for_here(&form("two")));
        // Each press opens one form.
        assert!(!here.is_for_here(&form("two")));
        // Those of another device, and one that does not say.
        assert!(!here.is_for_here(&form("three")));
        assert!(here.passed_on("").is_none());
        assert!(!here.is_for_here(&form("")));
        assert!(here.passed_on("").is_none());
        // An App answers a call this phone made itself.
        let app = OpenDialogRequest {
            url: format!("{APP_DIALOG_URL}call"),
            ..OpenDialogRequest::default()
        };
        assert!(here.is_for_here(&Arc::new(app)));
    }

    #[test]
    fn presses_wait_for_their_own_answer() {
        let mut here = Interactive::default();
        here.press("post", "yes", "town", "team");
        here.press("post", "no", "town", "team");
        here.press("other", "yes", "town", "team");
        assert_eq!(here.settle(Some("post"), Some("yes")).len(), 1);
        // A refusal only says which message.
        assert_eq!(here.settle(Some("post"), None).len(), 1);
        assert_eq!(here.settle(None, None).len(), 1);
        assert!(here.settle(None, None).is_empty());
    }

    #[test]
    fn a_form_carries_its_steps() {
        let mut here = Interactive::default();
        let step = |state: &str, name: &str| {
            json!({
                "callback_id": "plan",
                "state": state,
                "source_url": "https://ci.example.com/form",
                "notify_on_cancel": true,
                "elements": [
                    { "name": name, "type": "text", "refresh": true },
                    { "name": "", "type": "text" },
                ],
            })
        };
        let next = |state: &str, name: &str| -> SubmitDialogResponse {
            serde_json::from_value(json!({ "type": "form", "form": step(state, name) })).unwrap()
        };
        assert!(
            here.open((*request("", step("1", "build"))).clone())
                .is_none()
        );
        let form = here.form(|_| Vec::new()).unwrap();
        assert_eq!(
            (form.title.as_str(), form.submit.as_str()),
            ("Form", "Submit")
        );
        // A field without a name could not be sent.
        assert_eq!(form.fields.len(), 1);
        assert_eq!(form.fields[0].label, "build");

        let problems = here.send(form.number, &[]).err().unwrap();
        assert_eq!(problems[0].name, "build");
        let (url, state, values, _) = sent(here.send(form.number, &[typed("build", "7")]).unwrap());
        assert_eq!(
            (url.as_str(), state.as_str()),
            ("https://ci.example.com/plan", "1")
        );
        assert_eq!(values, HashMap::from([("build".into(), json!("7"))]));
        // It waits for the answer.
        assert!(here.send(form.number, &[typed("build", "7")]).is_err());
        assert!(matches!(
            here.answered(form.number.into(), next("2", "notes")),
            Some(Answer::Next)
        ));

        // One for the step before comes too late.
        assert!(
            here.answered(form.number.into(), next("9", "stale"))
                .is_none()
        );
        let form = here.form(|_| Vec::new()).unwrap();
        let command = here.changed(form.number, "notes".into(), &[typed("notes", "a")]);
        let (url, state, values, _) = sent(command.unwrap());
        assert_eq!(
            (url.as_str(), state.as_str()),
            ("https://ci.example.com/form", "2")
        );
        assert_eq!(values["build"], json!("7"));
        assert_eq!(values["selected_field"], json!("notes"));
        // A change is not a step, so what was in the fields does not stay.
        assert!(matches!(
            here.answered(form.number.into(), next("3", "last")),
            Some(Answer::Next)
        ));
        let form = here.form(|_| Vec::new()).unwrap();
        let (.., values, _) = sent(here.send(form.number, &[typed("last", "b")]).unwrap());
        assert_eq!(values.len(), 2);

        // What is wrong with a field that is not there still shows.
        let refused = json!({ "errors": { "gone": "Too late." } });
        let answer = here.answered(form.number.into(), serde_json::from_value(refused).unwrap());
        let Some(Answer::Problems { problems, .. }) = answer else {
            panic!("it was refused");
        };
        assert_eq!(
            (problems[0].name.as_str(), problems[0].text.as_str()),
            ("", "Too late.")
        );
        let (.., cancelled) = sent(here.close(form.number).unwrap());
        assert!(cancelled);
        assert!(here.close(form.number).is_none());
        assert!(
            here.answered(form.number.into(), SubmitDialogResponse::default())
                .is_none()
        );
    }

    #[test]
    fn values_go_as_the_integration_reads_them() {
        let field = |name: &str, kind: &str| json!({ "name": name, "type": kind });
        let request = request(
            "",
            json!({ "elements": [
                field("day", "date"),
                field("start", "datetime"),
                field("sure", "bool"),
                { "name": "one", "type": "select" },
                { "name": "many", "type": "select", "multiselect": true },
                { "name": "app", "type": "select", "data_source": APP_LOOKUP_SOURCE },
                field("left", "text"),
            ] }),
        );
        let choice = |value: &str| Choice {
            value: value.to_owned(),
            label: value.to_uppercase(),
        };
        let day = Day {
            year: 2026,
            month: 12,
            day: 2,
        };
        let values = submission(
            &request.dialog,
            &[
                filled("day", FilledValue::Day { day: Some(day) }),
                filled(
                    "start",
                    FilledValue::Time {
                        at: moment_from("2026-12-02T14:30:00Z"),
                    },
                ),
                filled("sure", FilledValue::Check { checked: true }),
                filled(
                    "one",
                    FilledValue::Chosen {
                        choices: vec![choice("a")],
                    },
                ),
                filled(
                    "many",
                    FilledValue::Chosen {
                        choices: vec![choice("a"), choice("b")],
                    },
                ),
                filled(
                    "app",
                    FilledValue::Chosen {
                        choices: vec![choice("a")],
                    },
                ),
            ],
        );
        let expected = json!({
            "day": "2026-12-02",
            "start": "2026-12-02T14:30:00Z",
            "sure": true,
            "one": "a",
            "many": ["a", "b"],
            "app": { "label": "A", "value": "a" },
            "left": null,
        });
        assert_eq!(serde_json::to_value(values).unwrap(), expected);
        let tomorrow = day_from("tomorrow", day).unwrap();
        assert_eq!((tomorrow.month, tomorrow.day), (12, 3));
    }
}
