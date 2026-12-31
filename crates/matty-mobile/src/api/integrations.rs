//! What integrations put in a channel: buttons and menus on their cards, the
//! forms they open, and what they answer only the user. A press ends in
//! `CoreEvent::ActionDone`, a form comes as `CoreEvent::Form`, and an answer
//! is a `PostRow` that is `private`.

use super::rows::RichBlock;
use crate::session::{session, session_of, with_session};
use flutter_rust_bridge::frb;
use std::collections::HashMap;

/// A button or a menu on a card.
#[derive(Clone, Debug, PartialEq)]
pub struct CardAction {
    /// Its id, unique in the message.
    pub id: String,
    /// The button's label, or what the menu is for.
    pub name: String,
    /// How the button looks.
    pub look: ActionLook,
    /// The integration turned it off.
    pub off: bool,
    /// The choices of a menu. Null for a button.
    pub menu: Option<ChoiceList>,
    /// What `run_action` takes besides.
    pub query: Option<HashMap<String, String>>,
}

/// How an integration wants a button to look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionLook {
    /// Like any other.
    Plain,
    /// The one most people press.
    Main,
    /// It takes something away.
    Danger,
    /// It approves something.
    Good,
    /// It needs care.
    Warning,
    /// A color of its own.
    Color {
        /// As `0xRRGGBB`.
        rgb: u32,
    },
}

/// Something to choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// What the integration calls it.
    pub value: String,
    /// What the user reads.
    pub label: String,
}

/// What a menu offers.
#[derive(Clone, Debug, PartialEq)]
pub struct ChoiceList {
    /// Where its choices come from.
    pub source: ChoiceSource,
    /// Those the integration listed.
    pub listed: Vec<Choice>,
    /// The values chosen at the start.
    pub start: Vec<String>,
}

/// Where a menu's choices come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceSource {
    /// The integration listed them.
    Listed,
    /// Everyone the phone knows. `choices_of` lists them.
    People,
    /// The channels the user is in. `choices_of` lists them.
    Channels,
    /// The integration looks them up as the user types. `look_up` asks.
    Integration,
}

/// A form an integration asks the user to fill in.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    /// Tells it from the others, also from the next step of the same one.
    pub number: u32,
    /// How many forms are open below it.
    pub depth: u32,
    /// How many of those over it stay open. The others are closed.
    pub above: u32,
    /// Why it is there.
    pub came: FormCame,
    /// Its integration is asked for it again when one over it closes, so
    /// until `CoreEvent::FormAnswered` or the new one it waits.
    pub returns: bool,
    /// Its title.
    pub title: String,
    /// What it says above the fields.
    pub introduction: Vec<RichBlock>,
    /// The label of the button that sends it.
    pub submit: String,
    /// What to fill in.
    pub fields: Vec<FormField>,
    /// The buttons that send it in place of the one, when there are any. What
    /// the pressed one stands for goes along as `submit_field`.
    pub submit_choices: Vec<Choice>,
    /// See `submit_choices`.
    pub submit_field: String,
}

/// Something to fill in on a form.
#[derive(Clone, Debug, PartialEq)]
pub struct FormField {
    /// What the integration calls it.
    pub name: String,
    /// What the user reads.
    pub label: String,
    /// What it shows while it is empty.
    pub hint: String,
    /// Something to know about it, or empty.
    pub help: String,
    /// It cannot be left empty.
    pub required: bool,
    /// Changing it can change the form, so `form_changed` wants to know.
    pub refreshes: bool,
    /// What goes in it.
    pub kind: FieldKind,
}

/// What goes in a field.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldKind {
    /// Something to type.
    Text {
        /// What it starts with.
        start: String,
        /// What is typed there.
        input: TextInput,
        /// More than one line fits.
        long: bool,
    },
    /// A checkbox.
    Check {
        /// It starts checked.
        start: bool,
    },
    /// One of a few choices that all show.
    Radio {
        /// The choices.
        list: ChoiceList,
    },
    /// A menu.
    Menu {
        /// Its choices.
        list: ChoiceList,
        /// More than one can be chosen.
        many: bool,
    },
    /// A day, or a day and a time.
    Day {
        /// The time of the day too.
        with_time: bool,
        /// The day it starts with, which `day_from` reads.
        start: String,
        /// The first day it takes, or empty.
        first: String,
        /// The last day it takes, or empty.
        last: String,
        /// The minutes between the times it takes, counted from midnight.
        step: i32,
        /// The time zone its time is in, or empty for the user's own.
        zone: String,
    },
    /// Any number of a few choices that all show.
    Checks {
        /// The choices.
        list: ChoiceList,
    },
    /// The same choices for each of a few things.
    Matrix {
        /// The things, each with the values chosen at the start.
        rows: Vec<MatrixRow>,
        /// The choices.
        columns: Vec<Choice>,
        /// A row takes more than one.
        many: bool,
    },
    /// A part of the form that can be closed. Nothing goes in it by itself.
    Section {
        /// Its fields.
        fields: Vec<FormField>,
        /// It starts open.
        open: bool,
    },
    /// A button that opens another form over this one. `press_button` presses
    /// it.
    Button,
    /// Something only other apps can show.
    Unknown,
}

/// Why a form is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormCame {
    /// It was opened, or it is the next step.
    Opened,
    /// It is the one that was there, after the user changed a field.
    Changed,
    /// It is the one that was there, after the one over it closed.
    Returned,
}

/// A row of `FieldKind::Matrix`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatrixRow {
    /// What it is called for its integration.
    pub value: String,
    /// What the user reads.
    pub label: String,
    /// The values chosen at the start.
    pub start: Vec<String>,
}

/// What is typed in a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextInput {
    /// Words.
    Words,
    /// A name that does not start with a capital by itself.
    Name,
    /// An email address.
    Email,
    /// A number.
    Number,
    /// Something others should not see.
    Password,
    /// A phone number.
    Phone,
    /// A web address.
    Link,
}

/// A day on the calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    /// The year.
    pub year: i32,
    /// 1 to 12.
    pub month: i32,
    /// 1 to 31.
    pub day: i32,
}

/// What a clock shows on a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WallTime {
    /// The day.
    pub day: Day,
    /// 0 to 23.
    pub hour: i32,
    /// 0 to 59.
    pub minute: i32,
}

/// What the user filled in.
#[derive(Clone, Debug)]
pub struct Filled {
    /// The field.
    pub name: String,
    /// What is in it.
    pub value: FilledValue,
}

/// What is in a field.
#[derive(Clone, Debug)]
pub enum FilledValue {
    /// What was typed.
    Text {
        /// The text.
        text: String,
    },
    /// A checkbox.
    Check {
        /// It is checked.
        checked: bool,
    },
    /// What was chosen.
    Chosen {
        /// The choices, in the order they were made.
        choices: Vec<Choice>,
    },
    /// A day.
    Day {
        /// The day, or null for none.
        day: Option<Day>,
    },
    /// A day and a time.
    Time {
        /// In milliseconds since 1970, or null for none.
        at: Option<i64>,
    },
    /// What was chosen in each row.
    Rows {
        /// The values, in the order of the rows.
        rows: Vec<Vec<String>>,
    },
}

/// What is wrong with a form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormProblem {
    /// The field, or empty for the form as a whole.
    pub name: String,
    /// What is wrong.
    pub text: String,
}

/// Presses a button on a message's card, or picks `value` from a menu there.
/// A button in the message's text has a `query`. False when the message is not
/// there any more.
pub fn run_action(
    post_id: String,
    action_id: String,
    value: Option<String>,
    query: Option<HashMap<String, String>>,
) -> bool {
    session().run_action(post_id, action_id, value, query)
}

/// The people or the channels a menu offers, by name.
#[frb(sync)]
pub fn choices_of(source: ChoiceSource) -> Vec<Choice> {
    session().choices_of(source)
}

/// Forgets a message only the user can see.
pub fn dismiss(post_id: String) {
    with_session(|session| session.dismiss(&post_id));
}

/// Sends a form, unless something is wrong that the phone can tell. What the
/// integration says comes as `CoreEvent::FormAnswered`, or as the next form.
/// Nothing is sent when the open account is not the one with the key
/// `account`.
#[frb(sync)]
pub fn send_form(account: String, number: u32, filled: Vec<Filled>) -> Vec<FormProblem> {
    session_of(&account).map_or_else(Vec::new, |session| session.send_form(number, &filled))
}

/// Tells the integration that a field that `refreshes` has another value. It
/// may answer with another form. False when there is nothing to wait for, or
/// the open account is not the one with the key `account`.
#[frb(sync)]
pub fn form_changed(account: String, number: u32, name: String, filled: Vec<Filled>) -> bool {
    session_of(&account).is_some_and(|session| session.form_changed(number, name, &filled))
}

/// Presses a button in a form. Its integration may answer with another form,
/// and `CoreEvent::FormAnswered` says that it heard. False when there is
/// nothing to wait for, or the open account is not the one with the key
/// `account`.
#[frb(sync)]
pub fn press_button(account: String, number: u32, name: String, filled: Vec<Filled>) -> bool {
    session_of(&account).is_some_and(|session| session.press_button(number, &name, &filled))
}

/// Notes what is in a form as another one opens over it.
#[frb(sync)]
pub fn form_covered(account: String, number: u32, filled: Vec<Filled>) {
    if let Some(session) = session_of(&account) {
        session.form_covered(number, &filled);
    }
}

/// Asks the integration for the choices that go with what was typed, which
/// come as `CoreEvent::FormChoices`.
pub fn look_up(number: u32, name: String, typed: String, filled: Vec<Filled>) {
    with_session(|session| session.look_up(number, name, typed, &filled));
}

/// The user closed a form without sending it.
pub fn close_form(number: u32) {
    with_session(|session| session.close_form(number));
}

/// The day an integration means with `text`, such as `2026-12-02`, `tomorrow`
/// or `+3d`.
#[frb(sync)]
pub fn day_from(text: String, today: Day) -> Option<Day> {
    crate::interactive::day_from(&text, today)
}

/// The moment an integration means with `text`, such as
/// `2026-12-02T14:30:00Z`, in milliseconds since 1970.
#[frb(sync)]
pub fn moment_from(text: String) -> Option<i64> {
    crate::interactive::moment_from(&text)
}

/// What the clocks in a time zone, such as `America/Denver`, show at `at`, in
/// milliseconds since 1970.
#[frb(sync)]
pub fn clock_in(zone: String, at: i64) -> Option<WallTime> {
    crate::interactive::clock_in(&zone, at)
}

/// When the clocks in a time zone show `clock`, in milliseconds since 1970.
#[frb(sync)]
pub fn moment_in(zone: String, clock: WallTime) -> Option<i64> {
    crate::interactive::moment_in(&zone, clock)
}
