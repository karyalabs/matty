//! What an admin added to everyone's profile, such as a department, for reading
//! someone's and changing one's own.

use std::collections::HashMap;

use flutter_rust_bridge::frb;
use matty_api::models::{ProfileAttribute, ProfileField, ProfileValueKind};
use matty_sync::Request;
use serde_json::Value;

use super::integrations::Choice;
use crate::session;

/// One of someone's details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    /// What the admin calls it.
    pub label: String,
    /// What it says, or nothing.
    pub value: String,
    /// Where a tap on it goes: a page, a number to call or who to write to.
    pub link: Option<String>,
}

/// One of the user's own details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnDetail {
    /// Its id.
    pub id: String,
    /// What the admin calls it.
    pub label: String,
    /// How it changes.
    pub input: DetailInput,
    /// What it says, unless it is chosen from `choices`.
    pub text: String,
    /// What there is to choose from.
    pub choices: Vec<Choice>,
    /// Which of them are chosen.
    pub chosen: Vec<Choice>,
}

/// How one of the user's own details changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailInput {
    /// Typed.
    Text,
    /// A phone number.
    Phone,
    /// The address of a page.
    Url,
    /// An email address.
    Email,
    /// One of the choices.
    One,
    /// Any of the choices.
    Many,
    /// Only by an admin.
    Admin,
    /// Only where the user signs in.
    SignIn,
}

/// What one of the user's own details becomes: the text, or the ids of what is
/// chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailChange {
    /// Its id.
    pub id: String,
    /// The text, or the one choice. Empty clears it.
    pub text: String,
    /// All that is chosen, when it can be more than one.
    pub many: Option<Vec<String>>,
}

/// Asks for someone's details, which arrive as `CoreEvent::Details`.
pub fn load_details(user_id: String) {
    session::send(Request::ProfileAttributes { user_id });
}

/// Asks for the user's own details, which arrive as `CoreEvent::OwnDetails`.
pub fn load_own_details() {
    session::send(Request::OwnProfileAttributes { values: None });
}

/// Changes the user's own details, which then arrive as
/// `CoreEvent::OwnDetails`. False when the open account is not the one with the
/// key `account`.
#[frb(sync)]
pub fn set_own_details(account: String, changes: Vec<DetailChange>) -> bool {
    let values = changes
        .into_iter()
        .map(|change| {
            let value = match change.many {
                Some(ids) => Value::from(ids),
                None => Value::from(change.text),
            };
            (change.id, value)
        })
        .collect();
    let values = Some(values);
    session::act_on(&account, |session| {
        session.send(Request::OwnProfileAttributes { values });
    })
}

pub(crate) fn detail(attribute: &ProfileAttribute) -> Detail {
    let value = attribute.value.clone();
    let link = match attribute.kind {
        _ if value.is_empty() => None,
        ProfileValueKind::Text => None,
        ProfileValueKind::Phone => Some(format!("tel:{value}")),
        ProfileValueKind::Email => Some(format!("mailto:{value}")),
        // Only text unless it is a page.
        ProfileValueKind::Url if value.contains("://") => {
            matty_model::links::opens_directly(&value).then(|| value.clone())
        }
        ProfileValueKind::Url => Some(format!("https://{value}")),
    };
    Detail {
        label: attribute.label.clone(),
        value,
        link,
    }
}

/// The user's own details in the admin's order, as the desktop app lists them.
pub(crate) fn own_details(
    fields: &[ProfileField],
    values: &HashMap<String, Value>,
) -> Vec<OwnDetail> {
    let mut fields: Vec<&ProfileField> = fields
        .iter()
        .filter(|field| field.delete_at == 0 && field.attrs.visibility != "hidden")
        .collect();
    fields.sort_by(|a, b| a.attrs.sort_order.total_cmp(&b.attrs.sort_order));
    fields
        .into_iter()
        .map(|field| own_detail(field, values.get(&field.id)))
        .collect()
}

fn own_detail(field: &ProfileField, value: Option<&Value>) -> OwnDetail {
    let attrs = &field.attrs;
    let synced = !attrs.ldap.is_empty() || !attrs.saml.is_empty() || !attrs.openid.is_empty();
    let locked = !attrs.managed.is_empty()
        || attrs.protected
        || attrs.options_omitted
        || attrs.access_mode == "source_only";
    let input = match (field.kind.as_str(), attrs.value_type.as_str()) {
        _ if synced => DetailInput::SignIn,
        _ if locked => DetailInput::Admin,
        ("text", "phone") => DetailInput::Phone,
        ("text", "url") => DetailInput::Url,
        ("text", "email") => DetailInput::Email,
        ("text", _) => DetailInput::Text,
        ("select", _) => DetailInput::One,
        ("multiselect", _) => DetailInput::Many,
        _ => DetailInput::Admin,
    };
    let set: Vec<&str> = match value {
        Some(Value::String(one)) if !one.is_empty() => vec![one],
        Some(Value::Array(all)) => all.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let choices: Vec<Choice> = attrs
        .options
        .iter()
        .map(|option| Choice {
            value: option.id.clone(),
            label: option.name.clone(),
        })
        .collect();
    let chosen: Vec<Choice> = set
        .iter()
        .filter_map(|id| choices.iter().find(|choice| choice.value == *id))
        .cloned()
        .collect();
    let text = if choices.is_empty() {
        set.join(", ")
    } else {
        let names: Vec<&str> = chosen.iter().map(|choice| choice.label.as_str()).collect();
        names.join(", ")
    };
    OwnDetail {
        id: field.id.clone(),
        label: match attrs.display_name.trim() {
            "" => field.name.clone(),
            name => name.to_owned(),
        },
        input,
        text,
        choices,
        chosen,
    }
}
