//! Interactive dialogs (#211): the form an integration opens with the
//! `trigger_id` a button press or slash command gave it, and what the user
//! sends back.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{PostActionOption, null_as_default, only_true, text_or_default};

/// What the `open_dialog` event carries: the dialog and where it goes.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct OpenDialogRequest {
    /// That of the button press or slash command it answers, which the
    /// server told whoever sent it.
    pub trigger_id: String,
    /// The integration's URL; the server posts the submission there.
    pub url: String,
    /// The form.
    pub dialog: Dialog,
}

/// An interactive dialog's form.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Dialog {
    /// Sent back with the submission, for the integration to tell its
    /// dialogs apart.
    pub callback_id: String,
    /// The heading.
    pub title: String,
    /// Markdown shown above the fields.
    pub introduction_text: String,
    /// The fields, in order.
    #[serde(deserialize_with = "null_as_default")]
    pub elements: Vec<DialogElement>,
    /// The submit button's label; `Submit` when empty.
    pub submit_label: String,
    /// Whether the integration hears when the user cancels.
    pub notify_on_cancel: bool,
    /// The integration's own data, sent back unchanged.
    pub state: String,
    /// (Mattermost 11) Where a field with [`DialogElement::refresh`] asks
    /// for the form again when it changes.
    pub source_url: String,
    /// (Mattermost 12.2) The `select` whose options are the buttons that send
    /// the form, in place of the one. It is not shown itself.
    #[serde(deserialize_with = "text_or_default")]
    pub submit_buttons: String,
    /// (Mattermost 12.2) When a form opened over this one closes, the one at
    /// [`source_url`](Self::source_url) is asked for this one again.
    #[serde(deserialize_with = "only_true")]
    pub refresh_on_return: bool,
}

/// One field of a [`Dialog`].
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct DialogElement {
    /// The label.
    pub display_name: String,
    /// The key its value is submitted under.
    pub name: String,
    /// `text`, `textarea`, `select`, `bool`, `radio`, or (Mattermost 11)
    /// `date` or `datetime`, or (Mattermost 12) `checkbox_group`,
    /// `checkbox_matrix` or `collapsible`, or an `action_button`.
    #[serde(rename = "type")]
    pub kind: String,
    /// For `text` and `textarea`: `email`, `number`, `password`, `tel`,
    /// `url` or `text`.
    pub subtype: String,
    /// The value it starts with; `true` or `false` for `bool`.
    #[serde(deserialize_with = "text_or_default")]
    pub default: String,
    /// Shown while empty; for `bool`, the checkbox's own label.
    pub placeholder: String,
    /// Shown under the field.
    pub help_text: String,
    /// Whether it may be left empty.
    pub optional: bool,
    /// Text length limits; 0 for none.
    pub min_length: i64,
    /// See [`min_length`](Self::min_length).
    pub max_length: i64,
    /// For `select`: empty for [`options`](Self::options), `users` or
    /// `channels` for the server's own lists, or (Mattermost 11) `dynamic`
    /// for options the integration looks up at
    /// [`data_source_url`](Self::data_source_url) as the user types.
    pub data_source: String,
    /// For a `dynamic` select: where the server asks for its options.
    pub data_source_url: String,
    /// (Mattermost 11) Changing it asks the integration at the dialog's
    /// [`source_url`](Dialog::source_url) for the form again.
    pub refresh: bool,
    /// For `select` and `radio`.
    #[serde(deserialize_with = "null_as_default")]
    pub options: Vec<PostActionOption>,
    /// For `select` (Mattermost 11): any number of options may be picked.
    /// The `default` is then the values joined by commas, and the
    /// submission is a list of values.
    pub multiselect: bool,
    /// For `date` and `datetime`: the earliest day that may be picked, as
    /// `2026-12-02`, `today`, `tomorrow`, `yesterday`, or days, weeks or
    /// months from today such as `+3d`, `-1w` or `+2m`.
    #[serde(deserialize_with = "text_or_default")]
    pub min_date: String,
    /// See [`min_date`](Self::min_date): the latest day.
    #[serde(deserialize_with = "text_or_default")]
    pub max_date: String,
    /// For `datetime`: the minutes between the times that may be picked.
    #[serde(deserialize_with = "null_as_default")]
    pub time_interval: i64,
    /// For `date` and `datetime` (Mattermost 11.6): the same and more. Since
    /// Mattermost 12 the server drops the three above, and only sends this.
    #[serde(deserialize_with = "null_as_default")]
    pub datetime_config: DatetimeConfig,
    /// For `checkbox_matrix`.
    #[serde(deserialize_with = "null_as_default")]
    pub matrix_config: MatrixConfig,
    /// For `collapsible`, which has no value of its own.
    #[serde(deserialize_with = "null_as_default")]
    pub collapsible_config: CollapsibleConfig,
    /// For `action_button`, which has no value.
    #[serde(deserialize_with = "null_as_default")]
    pub action_button: DialogButton,
}

/// What an `action_button` does: its integration opens another form over the
/// one it is in.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct DialogButton {
    /// The integration's URL; the server tells it about the press.
    #[serde(deserialize_with = "text_or_default")]
    pub url: String,
    /// What the integration wants to hear with it.
    #[serde(deserialize_with = "null_as_default")]
    pub context: HashMap<String, String>,
}

/// `POST actions/dialogs/execute`'s body: a press on an `action_button`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct DialogPress {
    /// The button's [`DialogButton::url`].
    pub url: String,
    /// The button's [`DialogButton::context`].
    pub context: HashMap<String, String>,
    /// Where the user was.
    pub channel_id: String,
    /// The team of that channel.
    pub team_id: String,
}

/// The checkboxes of a `checkbox_matrix`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct MatrixConfig {
    /// What each row is about.
    #[serde(deserialize_with = "null_as_default")]
    pub rows: Vec<PostActionOption>,
    /// What can be checked in each row.
    #[serde(deserialize_with = "null_as_default")]
    pub columns: Vec<PostActionOption>,
    /// `single` when a row takes no more than one.
    #[serde(deserialize_with = "text_or_default")]
    pub row_selection: String,
}

/// The part of a form in a `collapsible`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct CollapsibleConfig {
    /// Its fields, of which some may be such parts themselves.
    #[serde(deserialize_with = "null_as_default")]
    pub elements: Vec<DialogElement>,
    /// Whether it starts closed.
    #[serde(deserialize_with = "only_true")]
    pub collapsed: bool,
}

/// How the days and times of a [`DialogElement`] are picked.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct DatetimeConfig {
    /// The earliest day, written as [`DialogElement::min_date`] is.
    #[serde(deserialize_with = "text_or_default")]
    pub min_date: String,
    /// The latest day.
    #[serde(deserialize_with = "text_or_default")]
    pub max_date: String,
    /// The minutes between the times that may be picked: a divisor of 1440.
    #[serde(deserialize_with = "null_as_default")]
    pub time_interval: i64,
    /// The time zone everyone sees and picks the time in, such as
    /// `America/Denver`. The user's own when empty.
    #[serde(deserialize_with = "text_or_default")]
    pub location_timezone: String,
    /// Any time may be typed, not only those [`time_interval`](Self::time_interval)
    /// apart.
    #[serde(deserialize_with = "only_true")]
    pub manual_time_entry: bool,
    /// What [`manual_time_entry`](Self::manual_time_entry) was called before
    /// Mattermost 12.
    #[serde(deserialize_with = "only_true")]
    pub allow_manual_time_entry: bool,
}

/// `POST actions/dialogs/submit`'s body.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct SubmitDialogRequest {
    /// Always `dialog_submission`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The dialog's [`OpenDialogRequest::url`].
    pub url: String,
    /// The dialog's [`Dialog::callback_id`].
    pub callback_id: String,
    /// The dialog's [`Dialog::state`].
    pub state: String,
    /// Who submits.
    pub user_id: String,
    /// Where the user was.
    pub channel_id: String,
    /// The team of that channel.
    pub team_id: String,
    /// The values by field name: text, or a bool for a `bool` field, or a
    /// number for a `number` field.
    pub submission: HashMap<String, Value>,
    /// Set, with no submission, when the user cancelled.
    pub cancelled: bool,
}

/// What `actions/dialogs/submit` answers: problems the integration found.
/// Both empty means it took the submission.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct SubmitDialogResponse {
    /// A problem with the whole form.
    pub error: String,
    /// Problems by field name.
    #[serde(deserialize_with = "null_as_default")]
    pub errors: HashMap<String, String>,
    /// `form` (Mattermost 11) when [`form`](Self::form) is the next step.
    #[serde(rename = "type")]
    pub kind: String,
    /// The next step of a multi-step dialog, shown in place of the one
    /// just submitted.
    pub form: Option<Box<Dialog>>,
}

impl SubmitDialogResponse {
    /// Whether the integration took the submission.
    pub fn accepted(&self) -> bool {
        self.error.is_empty() && self.errors.is_empty()
    }

    /// The next step to show, when the integration took the submission and
    /// answered with another form.
    pub fn next_form(&self) -> Option<&Dialog> {
        self.form
            .as_deref()
            .filter(|_| self.accepted() && self.kind == "form")
    }
}

/// A press on an interactive message's button, or a choice from its menu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionPress {
    /// The menu option picked; `None` for a button.
    pub selected_option: Option<String>,
    /// The action's [`cookie`](crate::models::PostAction::cookie), which an
    /// ephemeral post needs. Empty leaves it out.
    pub cookie: String,
    /// For one that `props.mm_blocks_actions` describes (Mattermost 11.10):
    /// what the message adds to its integration's address.
    pub query: Option<HashMap<String, String>>,
}

/// What the server answers a press.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ActionPressed {
    /// That of a dialog the integration may open.
    pub trigger_id: String,
    /// Where the integration sends the user: a web page, or a path on the
    /// server.
    pub goto_location: String,
}
