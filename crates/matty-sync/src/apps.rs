//! The Mattermost Apps framework (#226): installed Apps' bindings for a
//! channel, and the calls they make.
//!
//! Bindings are fetched whenever a channel opens and published as
//! [`ChangeSet::AppBindings`]. Choosing one runs [`AppCommand::Run`]: its
//! call goes to the Apps plugin with the context (App, location, team,
//! channel, post), and the answer comes back as [`ChangeSet::AppAnswered`]
//! for the window that asked. A form, given whole or answered, is shown as
//! an interactive dialog ([`ChangeSet::OpenDialog`]) whose URL starts with
//! [`DIALOG_URL`]; its submission comes back here instead of going to
//! `actions/dialogs/submit`, and the App's field errors show on the form.
//! An App's text after a call shows as an ephemeral message, as the web
//! app shows it. Servers without the Apps plugin answer 404, or 501 with
//! plugins turned off, which is remembered for a while so channels open
//! without asking again.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use matty_api::models::{
    AppBinding, AppCall, AppCallRequest, AppCallResponse, AppContext, AppField, AppForm,
    AppResponseKind, AppSelectOption, Dialog, DialogElement, OpenDialogRequest, Post,
    PostActionOption, SubmitDialogRequest, SubmitDialogResponse,
};
use matty_api::{ApiError, Client};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;
use web_time::{Duration, Instant};

use crate::change::ChangeSet;
use crate::load::Loaded;

/// How a dialog that shows an App's form is told apart: its URL starts
/// with this, followed by the App's id.
pub const DIALOG_URL: &str = "matty-apps:";

/// The `data_source` of a dialog select whose options an App looks up.
pub const DYNAMIC: &str = "app_lookup";

/// How long a server's missing Apps plugin is remembered.
const MISSING_FOR: Duration = Duration::from_secs(10 * 60);

/// A call that answers with another call is followed this many times.
const MAX_HOPS: usize = 3;

/// Servers without the Apps plugin, and when they said so.
static MISSING: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());

/// What the window asks of the Apps framework.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum AppCommand {
    /// Fetches the bindings for a channel;
    /// [`ChangeSet::AppBindings`] answers unless the server has no Apps.
    Bindings {
        /// The channel.
        channel_id: String,
        /// The team the user is in.
        team_id: String,
    },
    /// The user chose a binding: shows its form, or makes its call.
    /// [`ChangeSet::AppAnswered`] answers with `call_id`.
    Run {
        /// The caller's id for the call, echoed in the answer.
        call_id: String,
        /// The binding chosen.
        binding: Box<AppBinding>,
        /// Where it was chosen, with its full location.
        context: Box<AppContext>,
    },
    /// A dynamic select on an App's form wants options for what the user
    /// typed; [`ChangeSet::AppLookup`] answers.
    Lookup {
        /// The app's own number for the form, echoed in the answer: two forms
        /// can share a callback id.
        number: u64,
        /// The form's dialog callback id, echoed in the answer.
        callback_id: String,
        /// The form's dialog state, which carries its call and context.
        state: String,
        /// The field.
        field: String,
        /// What the user typed.
        query: String,
        /// The form's other values so far, by field name.
        values: HashMap<String, Value>,
    },
    /// A Mattermost 11 dialog's dynamic select wants options for what the
    /// user typed; the server asks the integration at `url`, and
    /// [`ChangeSet::AppLookup`] answers as for an App.
    DialogLookup {
        /// The app's own number for the form, echoed in the answer: two forms
        /// can share a callback id.
        number: u64,
        /// The field's `data_source_url`.
        url: String,
        /// The dialog's callback id, echoed in the answer.
        callback_id: String,
        /// The dialog's state.
        state: String,
        /// The field.
        field: String,
        /// What the user typed.
        query: String,
        /// The form's other values so far, by field name.
        values: HashMap<String, Value>,
        /// The channel the user is in.
        channel_id: String,
        /// That channel's team.
        team_id: String,
    },
}

/// How an App's call ended, for the window that made it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppAnswer {
    /// Done. Any text shows as an ephemeral message.
    Done,
    /// The App or the server refused; what to tell the user.
    Failed(String),
    /// Open this link, through Matty's link routing.
    Navigate {
        /// The link.
        url: String,
        /// The App asked for the browser even for a Mattermost link.
        external: bool,
    },
    /// A form is showing.
    Form,
}

/// Whether `url` is a dialog showing an App's form.
pub fn is_app_dialog(url: &str) -> bool {
    url.starts_with(DIALOG_URL)
}

/// Takes what only an App's form may have out of an integration's `dialog`.
/// Matty makes the dialogs of App forms itself, with the call to make in their
/// state. An integration that wrote one could make the user call any App.
pub(crate) fn keep_out(dialog: &mut Dialog) {
    if is_app_dialog(&dialog.source_url) {
        dialog.source_url.clear();
    }
    for element in &mut dialog.elements {
        if element.data_source == DYNAMIC {
            element.data_source.clear();
        }
    }
}

fn server_key(client: &Client) -> String {
    client.base_url().to_string()
}

fn is_missing(client: &Client) -> bool {
    let key = server_key(client);
    let mut missing = MISSING.lock().unwrap_or_else(|p| p.into_inner());
    missing.retain(|(_, at)| at.elapsed() < MISSING_FOR);
    missing.iter().any(|(server, _)| *server == key)
}

fn note_missing(client: &Client) {
    let mut missing = MISSING.lock().unwrap_or_else(|p| p.into_inner());
    missing.push((server_key(client), Instant::now()));
}

/// Runs a command on its own task.
pub(crate) fn command(
    client: Client,
    command: AppCommand,
    results: UnboundedSender<Loaded>,
    dirty: &mut crate::engine::Dirty,
) {
    match command {
        AppCommand::Bindings {
            channel_id,
            team_id,
        } => {
            if is_missing(&client) {
                return;
            }
            matty_api::rt::spawn(bindings(client, channel_id, team_id, results));
        }
        AppCommand::Run {
            call_id,
            binding,
            context,
        } => match plan(&binding, &context, &call_id) {
            Plan::Show(request) => dirty.direct.extend([
                ChangeSet::OpenDialog(Arc::new(request)),
                ChangeSet::AppAnswered {
                    call_id,
                    answer: AppAnswer::Form,
                },
            ]),
            Plan::Call(call) => {
                let request = AppCallRequest::new(&call, *context);
                matty_api::rt::spawn(async move {
                    let changes = call_app(&client, request, &call_id).await;
                    let _ = results.send(Loaded::Changes(changes));
                });
            }
            Plan::Nothing => dirty.direct.push(ChangeSet::AppAnswered {
                call_id,
                answer: AppAnswer::Failed("This App action has nothing to do.".into()),
            }),
        },
        AppCommand::Lookup {
            number,
            callback_id,
            state,
            field,
            query,
            values,
        } => {
            let request = lookup_call(&state, &field, &query, &values);
            matty_api::rt::spawn(async move {
                let options = match request {
                    Some(request) => app_options(&client, &request).await,
                    None => Vec::new(),
                };
                let _ = results.send(Loaded::Changes(vec![ChangeSet::AppLookup {
                    number,
                    callback_id,
                    field,
                    query,
                    options,
                }]));
            });
        }
        AppCommand::DialogLookup {
            number,
            url,
            callback_id,
            state,
            field,
            query,
            values,
            channel_id,
            team_id,
        } => {
            let request = SubmitDialogRequest {
                url,
                callback_id: callback_id.clone(),
                state,
                channel_id,
                team_id,
                submission: lookup_values(values, &field, &query),
                ..SubmitDialogRequest::default()
            };
            matty_api::rt::spawn(async move {
                let options = client.lookup_dialog(&request).await.map_or_else(
                    |error| {
                        tracing::warn!(%error, "a dialog lookup failed");
                        Vec::new()
                    },
                    |items| {
                        items
                            .into_iter()
                            .map(|PostActionOption { text, value }| AppSelectOption {
                                label: text,
                                value,
                            })
                            .collect()
                    },
                );
                let _ = results.send(Loaded::Changes(vec![ChangeSet::AppLookup {
                    number,
                    callback_id,
                    field,
                    query,
                    options,
                }]));
            });
        }
    }
}

/// What an App offers for a dynamic select; nothing when it refuses.
async fn app_options(client: &Client, request: &AppCallRequest) -> Vec<AppSelectOption> {
    match client.app_call(request).await {
        Ok(response) if response.kind == AppResponseKind::Ok => return response.lookup_items(),
        Ok(response) => tracing::warn!(text = ?response.text, "an App lookup was refused"),
        Err(error) => tracing::warn!(%error, "an App lookup failed"),
    }
    Vec::new()
}

/// A dialog's `values` for the lookup of its dynamic select `field`, with
/// the query and the field among them as the web app sends them.
fn lookup_values(
    mut values: HashMap<String, Value>,
    field: &str,
    query: &str,
) -> HashMap<String, Value> {
    values.retain(|_, value| !value.is_null());
    if !query.is_empty() {
        values.insert("query".to_owned(), query.into());
    }
    values.insert("selected_field".to_owned(), field.into());
    values
}

/// What the dialog of an App's form keeps in its state, so a submission
/// can be sent back to the App as it expects.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct FormState {
    call_id: String,
    call: AppCall,
    context: AppContext,
    fields: Vec<FieldState>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct FieldState {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    options: Vec<AppSelectOption>,
    readonly: bool,
    value: Value,
    lookup: Option<AppCall>,
}

/// The lookup call for `field` of the form whose dialog state is `state`:
/// the field's own lookup call, or the form's submit call at its path plus
/// `/lookup`, with the form's values, the field and the query. `None` when
/// the state is not an App form's or has no such field.
fn lookup_call(
    state: &str,
    field: &str,
    query: &str,
    values: &HashMap<String, Value>,
) -> Option<AppCallRequest> {
    let state: FormState = serde_json::from_str(state).ok()?;
    let spec = state.fields.into_iter().find(|spec| spec.name == field)?;
    let call = spec.lookup.unwrap_or_else(|| AppCall {
        path: format!("{}/lookup", state.call.path.trim_end_matches('/')),
        ..state.call
    });
    let mut request = AppCallRequest::new(&call, state.context);
    request.values = values
        .iter()
        .filter(|(_, value)| !value.is_null())
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    request.selected_field = field.to_owned();
    request.query = query.to_owned();
    Some(request)
}

async fn bindings(
    client: Client,
    channel_id: String,
    team_id: String,
    results: UnboundedSender<Loaded>,
) {
    match client.app_bindings(&channel_id, &team_id).await {
        Ok(bindings) => {
            let _ = results.send(Loaded::Changes(vec![ChangeSet::AppBindings {
                channel_id,
                bindings: Arc::from(bindings),
            }]));
        }
        // No Apps plugin, or plugins turned off altogether (501): nothing
        // to show, and nothing to say.
        Err(ApiError::Server {
            status: 404 | 501, ..
        }) => note_missing(&client),
        Err(error) => tracing::warn!(%error, "could not load App bindings"),
    }
}

/// What choosing a binding does.
enum Plan {
    Show(OpenDialogRequest),
    Call(AppCall),
    Nothing,
}

fn plan(binding: &AppBinding, context: &AppContext, call_id: &str) -> Plan {
    if let Some(form) = &binding.form {
        if let (false, Some(submit)) = (form.fields.is_empty(), &form.submit) {
            return Plan::Show(form_dialog(form, submit, context, call_id, &binding.label));
        }
        if let Some(source) = &form.source {
            return Plan::Call(source.clone());
        }
        if let Some(submit) = &form.submit {
            return Plan::Call(submit.clone());
        }
    }
    binding.submit.clone().map_or(Plan::Nothing, Plan::Call)
}

/// Makes a call and turns the App's answer into change sets.
async fn call_app(client: &Client, mut request: AppCallRequest, call_id: &str) -> Vec<ChangeSet> {
    for _ in 0..MAX_HOPS {
        let response = match client.app_call(&request).await {
            Ok(response) => response,
            Err(error) => {
                tracing::warn!(%error, "an App call failed");
                return vec![failed(call_id, error.user_reason())];
            }
        };
        match response.kind {
            AppResponseKind::Call => match &response.call {
                Some(next) => request = AppCallRequest::new(next, request.context),
                None => return vec![answered(call_id, AppAnswer::Done)],
            },
            _ => return answer(&request, response, call_id),
        }
    }
    vec![failed(call_id, "The App kept asking for more calls.")]
}

fn answered(call_id: &str, answer: AppAnswer) -> ChangeSet {
    ChangeSet::AppAnswered {
        call_id: call_id.to_owned(),
        answer,
    }
}

fn failed(call_id: &str, reason: impl Into<String>) -> ChangeSet {
    answered(call_id, AppAnswer::Failed(reason.into()))
}

/// The change sets for an App's answer other than `call`.
fn answer(request: &AppCallRequest, response: AppCallResponse, call_id: &str) -> Vec<ChangeSet> {
    match response.kind {
        AppResponseKind::Ok | AppResponseKind::Call => {
            let mut changes = Vec::new();
            if !response.text.trim().is_empty() {
                changes.push(ChangeSet::Ephemeral(Arc::new(ephemeral(
                    &request.context,
                    &response,
                    call_id,
                ))));
            }
            changes.push(answered(call_id, AppAnswer::Done));
            changes
        }
        AppResponseKind::Error if response.text.trim().is_empty() => {
            vec![failed(call_id, "The App could not do that.")]
        }
        AppResponseKind::Error => vec![failed(call_id, response.text)],
        AppResponseKind::Form => {
            let Some(form) = response.form else {
                return vec![answered(call_id, AppAnswer::Done)];
            };
            let Some(submit) = &form.submit else {
                return vec![failed(call_id, "The App's form cannot be sent.")];
            };
            let dialog = form_dialog(&form, submit, &request.context, call_id, "");
            vec![
                ChangeSet::OpenDialog(Arc::new(dialog)),
                answered(call_id, AppAnswer::Form),
            ]
        }
        AppResponseKind::Navigate => {
            let link = AppAnswer::Navigate {
                url: response.navigate_to_url,
                external: response.use_external_browser,
            };
            vec![answered(call_id, link)]
        }
    }
}

/// The App's text as an ephemeral message where the call came from, from
/// the App's bot when the App names it.
fn ephemeral(context: &AppContext, response: &AppCallResponse, call_id: &str) -> Post {
    let bot = response.app_metadata.clone().unwrap_or_default();
    let mut props = HashMap::new();
    props.insert("from_bot".to_owned(), json!("true"));
    if !bot.bot_username.is_empty() {
        props.insert("override_username".to_owned(), json!(bot.bot_username));
    }
    Post {
        id: format!("app-{call_id}"),
        create_at: 0,
        user_id: bot.bot_user_id,
        channel_id: context.channel_id.clone(),
        root_id: context.root_id.clone(),
        message: response.text.clone(),
        kind: "system_ephemeral".into(),
        props,
        ..Post::default()
    }
}

/// An App form as an interactive dialog. The dialog's state carries the
/// call, the context and the fields' types, so the submission can be sent
/// back to the App as it expects.
pub fn form_dialog(
    form: &AppForm,
    submit: &AppCall,
    context: &AppContext,
    call_id: &str,
    fallback_title: &str,
) -> OpenDialogRequest {
    let markdown = |field: &&AppField| field.kind == "markdown";
    let introduction = std::iter::once(&form.header)
        .chain(form.fields.iter().filter(markdown).map(|f| &f.description))
        .chain([&form.footer])
        .map(|text| text.trim())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    let elements = form
        .fields
        .iter()
        .filter(|field| !markdown(field) && !field.readonly)
        .map(element)
        .collect();
    let state = json!(FormState {
        call_id: call_id.to_owned(),
        call: submit.clone(),
        context: context.clone(),
        fields: form
            .fields
            .iter()
            .map(|field| FieldState {
                name: field.name.clone(),
                kind: field.kind.clone(),
                options: field.options.clone(),
                readonly: field.readonly,
                value: field.value.clone(),
                lookup: field.lookup.clone(),
            })
            .collect(),
    });
    let title = if form.title.trim().is_empty() {
        fallback_title.to_owned()
    } else {
        form.title.clone()
    };
    OpenDialogRequest {
        trigger_id: String::new(),
        url: format!("{DIALOG_URL}{}", context.app_id),
        dialog: Dialog {
            callback_id: call_id.to_owned(),
            title,
            introduction_text: introduction,
            elements,
            state: state.to_string(),
            ..Dialog::default()
        },
    }
}

/// The text of a field's starting value: a string, a bool, or an option's
/// value.
fn value_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Object(option) => option
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        Value::Array(values) => values
            .iter()
            .map(value_text)
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join(","),
        other => other.to_string(),
    }
}

/// A dialog field for an App field. A dynamic select is a select whose
/// options come from [`AppCommand::Lookup`] as the user types.
fn element(field: &AppField) -> DialogElement {
    let label = [&field.modal_label, &field.label]
        .into_iter()
        .find(|label| !label.is_empty())
        .unwrap_or(&field.name);
    let options: Vec<PostActionOption> = field
        .options
        .iter()
        .map(|option| PostActionOption {
            text: option.label.clone(),
            value: option.value.clone(),
        })
        .collect();
    let (kind, subtype, data_source) = match field.kind.as_str() {
        "static_select" => ("select", "", ""),
        "radio" => ("radio", "", ""),
        "user" => ("select", "", "users"),
        "channel" => ("select", "", "channels"),
        "dynamic_select" => ("select", "", DYNAMIC),
        "bool" => ("bool", "", ""),
        "date" => ("date", "", ""),
        "datetime" => ("datetime", "", ""),
        _ => match field.subtype.as_str() {
            "textarea" => ("textarea", "", ""),
            "email" | "number" | "password" | "tel" | "url" => ("text", field.subtype.as_str(), ""),
            _ => ("text", "", ""),
        },
    };
    DialogElement {
        display_name: label.clone(),
        name: field.name.clone(),
        kind: kind.to_owned(),
        subtype: subtype.to_owned(),
        default: value_text(&field.value),
        placeholder: field.hint.clone(),
        help_text: field.description.clone(),
        optional: !field.is_required,
        min_length: field.min_length,
        max_length: field.max_length,
        data_source: data_source.to_owned(),
        options,
        min_date: field.min_date.clone(),
        max_date: field.max_date.clone(),
        multiselect: field.multiselect && kind == "select" && data_source != DYNAMIC,
        ..DialogElement::default()
    }
}

/// A submitted value as the App reads it: options as `{label, value}`,
/// bools as bools, everything else as text. A dynamic select's choice
/// comes as `{label, value}` already, since only the dialog knows its
/// label.
fn app_value(kind: &str, options: &[AppSelectOption], value: &Value) -> Option<Value> {
    let text = match value {
        Value::Null => return None,
        Value::Array(values) => {
            return Some(Value::Array(
                values
                    .iter()
                    .filter_map(|value| app_value(kind, options, value))
                    .collect(),
            ));
        }
        Value::Object(option) if kind == "dynamic_select" => {
            return Some(Value::Object(option.clone()));
        }
        Value::Bool(checked) => return Some(Value::Bool(*checked)),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    Some(match kind {
        "static_select" | "radio" | "user" | "channel" | "dynamic_select" => {
            let label = options
                .iter()
                .find(|option| option.value == text)
                .map_or_else(|| text.clone(), |option| option.label.clone());
            json!({ "label": label, "value": text })
        }
        "bool" => Value::Bool(matches!(text.as_str(), "true" | "1" | "yes" | "on")),
        _ => Value::String(text),
    })
}

/// The call a submitted App form makes, from its dialog's state.
fn submission_call(submit: &SubmitDialogRequest) -> Option<(String, AppCallRequest)> {
    let state: FormState = serde_json::from_str(&submit.state).ok()?;
    let mut request = AppCallRequest::new(&state.call, state.context);
    for field in state.fields {
        let value = if field.readonly {
            Some(field.value).filter(|value| !value.is_null())
        } else {
            let given = submit.submission.get(&field.name);
            given.and_then(|value| app_value(&field.kind, &field.options, value))
        };
        if let Some(value) = value {
            request.values.insert(field.name, value);
        }
    }
    Some((state.call_id, request))
}

/// Sends a submitted App form to the App. Its field errors come back to
/// the form; anything else closes it and answers like a call.
pub(crate) async fn submitted(
    client: &Client,
    number: u64,
    submit: &SubmitDialogRequest,
) -> Vec<ChangeSet> {
    let closed = |error: String, errors| ChangeSet::DialogSubmitted {
        number,
        callback_id: submit.callback_id.clone(),
        cancelled: submit.cancelled,
        answer: SubmitDialogResponse {
            error,
            errors,
            ..SubmitDialogResponse::default()
        },
    };
    if submit.cancelled {
        return vec![closed(String::new(), HashMap::new())];
    }
    let Some((call_id, request)) = submission_call(submit) else {
        let unreadable = "Matty could not read this form.".into();
        return vec![closed(unreadable, HashMap::new())];
    };
    let response = match client.app_call(&request).await {
        Ok(response) => response,
        Err(error) => {
            tracing::warn!(%error, "an App form failed");
            return vec![closed(error.user_reason(), HashMap::new())];
        }
    };
    if response.kind == AppResponseKind::Error {
        let errors = response.field_errors();
        let error = if response.text.trim().is_empty() && errors.is_empty() {
            "The App could not take that.".to_owned()
        } else {
            response.text
        };
        return vec![closed(error, errors)];
    }
    let mut changes = vec![closed(String::new(), HashMap::new())];
    changes.extend(match (response.kind, &response.call) {
        (AppResponseKind::Call, Some(next)) => {
            let next = AppCallRequest::new(next, request.context);
            call_app(client, next, &call_id).await
        }
        _ => answer(&request, response, &call_id),
    });
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> AppForm {
        serde_json::from_value(json!({
            "title": "Send a message",
            "header": "Pick who gets it.",
            "submit": {"path": "/send", "expand": {"post": "all"}},
            "fields": [
                {"name": "text", "type": "text", "label": "Text", "is_required": true},
                {"name": "notes", "type": "text", "subtype": "textarea"},
                {"name": "level", "type": "static_select", "options": [
                    {"label": "High", "value": "high"}, {"label": "Low", "value": "low"}
                ], "value": {"label": "Low", "value": "low"}},
                {"name": "who", "type": "user"},
                {"name": "loud", "type": "bool", "value": true},
                {"name": "info", "type": "markdown", "description": "**Read this**"},
                {"name": "fixed", "type": "text", "readonly": true, "value": "kept"}
            ]
        }))
        .unwrap()
    }

    fn context() -> AppContext {
        AppContext {
            app_id: "hello".into(),
            location: "/post_menu/send".into(),
            user_agent: "desktop".into(),
            channel_id: "c".into(),
            team_id: "t".into(),
            post_id: "p".into(),
            ..AppContext::default()
        }
    }

    #[test]
    fn a_form_becomes_a_dialog_and_its_values_go_back_as_the_app_reads_them() {
        let form = form();
        let request = form_dialog(&form, form.submit.as_ref().unwrap(), &context(), "1", "");
        assert!(is_app_dialog(&request.url));
        assert_eq!(request.dialog.title, "Send a message");
        assert_eq!(
            request.dialog.introduction_text,
            "Pick who gets it.\n\n**Read this**"
        );
        let kinds: Vec<_> = request
            .dialog
            .elements
            .iter()
            .map(|e| (e.name.as_str(), e.kind.as_str(), e.data_source.as_str()))
            .collect();
        assert_eq!(
            kinds,
            [
                ("text", "text", ""),
                ("notes", "textarea", ""),
                ("level", "select", ""),
                ("who", "select", "users"),
                ("loud", "bool", ""),
            ]
        );
        assert_eq!(request.dialog.elements[2].default, "low");
        assert_eq!(request.dialog.elements[4].default, "true");
        assert!(!request.dialog.elements[0].optional);

        let submit = SubmitDialogRequest {
            url: request.url.clone(),
            callback_id: request.dialog.callback_id.clone(),
            state: request.dialog.state.clone(),
            submission: HashMap::from([
                ("text".to_owned(), json!("hi")),
                ("level".to_owned(), json!("high")),
                ("who".to_owned(), json!("u1")),
                ("loud".to_owned(), json!(false)),
                ("notes".to_owned(), Value::Null),
            ]),
            ..SubmitDialogRequest::default()
        };
        let (call_id, call) = submission_call(&submit).unwrap();
        assert_eq!(call_id, "1");
        assert_eq!(call.path, "/send");
        assert_eq!(call.expand, Some(json!({"post": "all"})));
        assert_eq!(call.context, context());
        assert_eq!(call.values["text"], json!("hi"));
        assert_eq!(
            call.values["level"],
            json!({"label": "High", "value": "high"})
        );
        assert_eq!(call.values["who"], json!({"label": "u1", "value": "u1"}));
        assert_eq!(call.values["loud"], json!(false));
        assert_eq!(call.values["fixed"], json!("kept"));
        assert!(!call.values.contains_key("notes"));
    }

    /// A dialog lookup sends the form's values with the query and the
    /// field, as the web app does, and drops empty values.
    #[test]
    fn a_dialog_lookup_sends_the_query_and_the_field() {
        let submission = lookup_values(
            HashMap::from([
                ("build".to_owned(), json!("1482")),
                ("notes".to_owned(), Value::Null),
            ]),
            "region",
            "eu",
        );
        assert_eq!(
            submission,
            HashMap::from([
                ("build".to_owned(), json!("1482")),
                ("query".to_owned(), json!("eu")),
                ("selected_field".to_owned(), json!("region")),
            ])
        );
    }

    /// A multiselect field starts with its picks joined by commas and goes
    /// back as a list of `{label, value}`.
    #[test]
    fn a_multiselect_field_sends_a_list_of_options() {
        let field: AppField = serde_json::from_value(json!({
            "name": "regions", "type": "static_select", "multiselect": true,
            "options": [
                {"label": "Frankfurt", "value": "eu"}, {"label": "Oregon", "value": "us"}
            ],
            "value": [{"label": "Frankfurt", "value": "eu"}, {"label": "Oregon", "value": "us"}]
        }))
        .unwrap();
        let element = element(&field);
        assert!(element.multiselect);
        assert_eq!(element.default, "eu,us");
        assert_eq!(
            app_value(&field.kind, &field.options, &json!(["us", "eu"])),
            Some(json!([
                {"label": "Oregon", "value": "us"}, {"label": "Frankfurt", "value": "eu"}
            ]))
        );
    }

    /// A dynamic select becomes a looked-up select; its lookup goes to the
    /// field's own call, or the submit call's path plus `/lookup`, with the
    /// query, and its chosen `{label, value}` goes back as it is.
    #[test]
    fn a_dynamic_select_looks_its_options_up() {
        let mut form = form();
        form.fields.push(
            serde_json::from_value(json!({
                "name": "issue", "type": "dynamic_select", "label": "Issue",
                "lookup": {"path": "/issues/lookup", "expand": {"user": "summary"}}
            }))
            .unwrap(),
        );
        form.fields.push(
            serde_json::from_value(json!({"name": "project", "type": "dynamic_select"})).unwrap(),
        );
        let request = form_dialog(&form, form.submit.as_ref().unwrap(), &context(), "1", "");
        let issue = request
            .dialog
            .elements
            .iter()
            .find(|e| e.name == "issue")
            .unwrap();
        assert_eq!(
            (issue.kind.as_str(), issue.data_source.as_str()),
            ("select", DYNAMIC)
        );

        let values = HashMap::from([
            ("text".to_owned(), json!("hi")),
            ("notes".to_owned(), Value::Null),
        ]);
        let own = lookup_call(&request.dialog.state, "issue", "MM-1", &values).unwrap();
        assert_eq!(own.path, "/issues/lookup");
        assert_eq!(own.expand, Some(json!({"user": "summary"})));
        assert_eq!(
            (own.selected_field.as_str(), own.query.as_str()),
            ("issue", "MM-1")
        );
        assert_eq!(own.context, context());
        assert_eq!(
            own.values,
            HashMap::from([("text".to_owned(), json!("hi"))])
        );
        let body = serde_json::to_value(&own).unwrap();
        assert_eq!(body["selected_field"], "issue");
        assert_eq!(body["query"], "MM-1");

        let fallback = lookup_call(&request.dialog.state, "project", "", &values).unwrap();
        assert_eq!(fallback.path, "/send/lookup");
        assert!(lookup_call(&request.dialog.state, "nope", "", &values).is_none());
        assert!(lookup_call("not json", "issue", "", &values).is_none());

        let submit = SubmitDialogRequest {
            state: request.dialog.state.clone(),
            submission: HashMap::from([(
                "issue".to_owned(),
                json!({"label": "MM-1 Crash", "value": "MM-1"}),
            )]),
            ..SubmitDialogRequest::default()
        };
        let (_, call) = submission_call(&submit).unwrap();
        assert_eq!(
            call.values["issue"],
            json!({"label": "MM-1 Crash", "value": "MM-1"})
        );
    }

    #[test]
    fn a_binding_shows_its_form_or_makes_its_call() {
        let mut binding = AppBinding {
            label: "Send".into(),
            submit: Some(AppCall {
                path: "/go".into(),
                ..AppCall::default()
            }),
            ..AppBinding::default()
        };
        assert!(matches!(plan(&binding, &context(), "1"), Plan::Call(call) if call.path == "/go"));
        binding.submit = None;
        binding.form = Some(form());
        assert!(matches!(plan(&binding, &context(), "1"), Plan::Show(_)));
        binding.form = Some(AppForm {
            source: Some(AppCall {
                path: "/form".into(),
                ..AppCall::default()
            }),
            ..AppForm::default()
        });
        assert!(
            matches!(plan(&binding, &context(), "1"), Plan::Call(call) if call.path == "/form")
        );
        binding.form = None;
        assert!(matches!(plan(&binding, &context(), "1"), Plan::Nothing));
    }

    #[test]
    fn answers_become_change_sets() {
        let request = AppCallRequest::new(&AppCall::default(), context());
        let ok: AppCallResponse = serde_json::from_value(json!({
            "type": "ok", "text": "Sent!",
            "app_metadata": {"bot_user_id": "bot", "bot_username": "hello-bot"}
        }))
        .unwrap();
        let changes = answer(&request, ok, "7");
        let ChangeSet::Ephemeral(post) = &changes[0] else {
            panic!("{changes:?}")
        };
        assert_eq!(post.message, "Sent!");
        assert_eq!(post.user_id, "bot");
        assert_eq!(post.channel_id, "c");
        assert_eq!(changes[1], answered("7", AppAnswer::Done));

        let error: AppCallResponse =
            serde_json::from_value(json!({"type": "error", "text": "Nope"})).unwrap();
        assert_eq!(
            answer(&request, error, "7"),
            [ChangeSet::AppAnswered {
                call_id: "7".into(),
                answer: AppAnswer::Failed("Nope".into())
            }]
        );
        let go: AppCallResponse = serde_json::from_value(
            json!({"type": "navigate", "navigate_to_url": "https://example.com"}),
        )
        .unwrap();
        assert_eq!(
            answer(&request, go, "7"),
            [ChangeSet::AppAnswered {
                call_id: "7".into(),
                answer: AppAnswer::Navigate {
                    url: "https://example.com".into(),
                    external: false
                }
            }]
        );
    }

    /// Only Matty makes the dialogs of App forms.
    #[test]
    fn an_integration_cannot_pass_for_an_app() {
        let mut dialog = Dialog {
            source_url: format!("{DIALOG_URL}call"),
            elements: vec![
                DialogElement {
                    data_source: DYNAMIC.into(),
                    ..DialogElement::default()
                },
                DialogElement {
                    data_source: "users".into(),
                    ..DialogElement::default()
                },
            ],
            ..Dialog::default()
        };
        keep_out(&mut dialog);
        assert!(dialog.source_url.is_empty());
        assert!(dialog.elements[0].data_source.is_empty());
        assert_eq!(dialog.elements[1].data_source, "users");
    }
}
