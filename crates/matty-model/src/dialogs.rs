//! What an interactive dialog's fields hold (#211): what they start with,
//! what is wrong with them, and how the integration reads them. The forms
//! themselves are the apps'.

use std::fmt;

use jiff::{Span, civil::Date, tz::TimeZone};
use matty_api::models::{Dialog, DialogElement};
use serde_json::Value;

/// A field's value as the user has it.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    /// What was typed, or a day or a time as its field sends it.
    Text(String),
    /// A checkbox.
    Bool(bool),
    /// A select or radio choice; `None` for none.
    Choice(Option<String>),
    /// A multiselect's picks, in the order they were picked.
    Choices(Vec<String>),
}

/// A multiselect's `default`: values joined by commas, or a JSON list.
pub fn default_choices(default: &str) -> Vec<String> {
    let default = default.trim();
    if default.starts_with('[')
        && let Ok(values) = serde_json::from_str::<Vec<Value>>(default)
    {
        return values
            .into_iter()
            .filter_map(|value| match value {
                Value::String(text) => Some(text),
                Value::Object(option) => option
                    .get("value")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                Value::Null => None,
                other => Some(other.to_string()),
            })
            .filter(|value| !value.is_empty())
            .collect();
    }
    default
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}

/// What is wrong with a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// It is empty and may not be.
    Required,
    /// The fewest characters it takes.
    TooShort(i64),
    /// The most characters it takes.
    TooLong(i64),
    /// An email address without an `@`.
    NotEmail,
    /// Not a number.
    NotNumber,
    /// No `http://` or `https://` at its start.
    NotLink,
    /// Not one of the options it offers.
    NotOption,
}

/// In English, in the web app's words.
impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Required => f.write_str("This field is required."),
            Self::TooShort(least) => write!(f, "Must be at least {least} characters."),
            Self::TooLong(most) => write!(f, "Must be at most {most} characters."),
            Self::NotEmail => f.write_str("Must be a valid email address."),
            Self::NotNumber => f.write_str("Must be a number."),
            Self::NotLink => f.write_str("Must be a link starting with http:// or https://."),
            Self::NotOption => f.write_str("Choose one of the options."),
        }
    }
}

/// Every element of a form that holds a value, also those in its sections.
pub fn inputs(elements: &[DialogElement]) -> Vec<&DialogElement> {
    let mut found = Vec::new();
    for element in elements {
        if element.kind == "collapsible" {
            found.extend(inputs(&element.collapsible_config.elements));
        } else if is_input(element) {
            found.push(element);
        }
    }
    found
}

/// Whether `element` holds a value. Others only show something, or are newer
/// than this Matty.
pub fn is_input(element: &DialogElement) -> bool {
    matches!(
        element.kind.as_str(),
        "" | "text"
            | "textarea"
            | "select"
            | "bool"
            | "radio"
            | "date"
            | "datetime"
            | "checkbox_group"
            | "checkbox_matrix"
    ) && !element.name.is_empty()
}

/// The menu whose choices are the buttons that send `dialog`, in place of the
/// one Submit button.
pub fn submit_buttons(dialog: &Dialog) -> Option<&DialogElement> {
    let name = &dialog.submit_buttons;
    inputs(&dialog.elements).into_iter().find(|element| {
        element.name == *name && element.kind == "select" && !element.options.is_empty()
    })
}

/// What a `checkbox_group` starts with, in the order of its options.
pub fn group_start(element: &DialogElement) -> Vec<String> {
    let start = default_choices(&element.default);
    let values = element.options.iter().map(|option| &option.value);
    values
        .filter(|value| start.contains(value))
        .cloned()
        .collect()
}

/// What each row of a `checkbox_matrix` starts with, in the order of its rows:
/// `alice:mon,tue;bob:wed`.
pub fn matrix_start(element: &DialogElement) -> Vec<Vec<String>> {
    let rows: Vec<(&str, &str)> = element
        .default
        .split(';')
        .filter_map(|row| row.split_once(':'))
        .map(|(row, columns)| (row.trim(), columns))
        .collect();
    let start = |row: &str| rows.iter().find(|(name, _)| *name == row);
    let single = element.matrix_config.row_selection == "single";
    let most = if single { 1 } else { usize::MAX };
    element
        .matrix_config
        .rows
        .iter()
        .map(|row| {
            let columns = start(&row.value).map_or_else(Vec::new, |row| default_choices(row.1));
            let known = columns.into_iter().filter(|value| {
                let mut columns = element.matrix_config.columns.iter();
                columns.any(|column| column.value == *value)
            });
            known.take(most).collect()
        })
        .collect()
}

/// What is checked in a `checkbox_matrix`, as it is sent: `alice:mon,tue` for
/// each row that has something. `checked` has the columns of each row.
pub fn matrix_value(element: &DialogElement, checked: &[Vec<String>]) -> FieldValue {
    let config = &element.matrix_config;
    let columns = |checked: &Vec<String>| -> Vec<&str> {
        let all = config.columns.iter().map(|column| column.value.as_str());
        all.filter(|column| checked.iter().any(|checked| checked == column))
            .collect()
    };
    let rows = config.rows.iter().zip(checked);
    FieldValue::Choices(
        rows.map(|(row, checked)| (&row.value, columns(checked)))
            .filter(|(_, columns)| !columns.is_empty())
            .map(|(row, columns)| format!("{row}:{}", columns.join(",")))
            .collect(),
    )
}

/// What is wrong with `value` for `element`, or
/// `None` when it can go.
pub fn problem(element: &DialogElement, value: &FieldValue) -> Option<Problem> {
    let empty = match value {
        FieldValue::Text(text) => text.trim().is_empty(),
        FieldValue::Bool(checked) => !checked,
        FieldValue::Choice(choice) => choice.as_ref().is_none_or(|value| value.is_empty()),
        FieldValue::Choices(choices) => choices.is_empty(),
    };
    if empty {
        return (!element.optional).then_some(Problem::Required);
    }
    match value {
        FieldValue::Text(text) => {
            let length = i64::try_from(text.chars().count()).unwrap_or(i64::MAX);
            if element.min_length > 0 && length < element.min_length {
                return Some(Problem::TooShort(element.min_length));
            }
            if element.max_length > 0 && length > element.max_length {
                return Some(Problem::TooLong(element.max_length));
            }
            let text = text.trim();
            match element.subtype.as_str() {
                "email" if !text.contains('@') => Some(Problem::NotEmail),
                "number" if text.parse::<f64>().is_err() => Some(Problem::NotNumber),
                "url" if !(text.starts_with("http://") || text.starts_with("https://")) => {
                    Some(Problem::NotLink)
                }
                _ => None,
            }
        }
        FieldValue::Choice(Some(choice)) if element.kind == "radio" => {
            (!element.options.iter().any(|option| option.value == *choice))
                .then_some(Problem::NotOption)
        }
        _ => None,
    }
}

/// The first and the last day `element` takes, written as [`resolve`] reads
/// them, or empty.
pub fn limits(element: &DialogElement) -> (&str, &str) {
    let config = &element.datetime_config;
    fn either<'a>(new: &'a str, old: &'a str) -> &'a str {
        if new.is_empty() { old } else { new }
    }
    (
        either(&config.min_date, &element.min_date),
        either(&config.max_date, &element.max_date),
    )
}

/// The minutes between the times `element` takes, counted from midnight: 1
/// when it takes every time.
pub fn minutes_apart(element: &DialogElement) -> i64 {
    let config = &element.datetime_config;
    let step = match config.time_interval {
        0 => element.time_interval,
        step => step,
    };
    let fits = (1..=1440).contains(&step) && 1440 % step == 0;
    let any = config.manual_time_entry || config.allow_manual_time_entry;
    if fits && !any { step } else { 1 }
}

/// The time zone `element` shows and takes its time in, when it is not the
/// user's own.
pub fn time_zone(element: &DialogElement) -> Option<(&str, TimeZone)> {
    let name = element.datetime_config.location_timezone.trim();
    if element.kind != "datetime" || name.is_empty() {
        return None;
    }
    Some((name, TimeZone::get(name).ok()?))
}

/// What to know about `element`, under it: its help, and the time zone of a
/// time that is not in the user's own.
pub fn help(element: &DialogElement) -> String {
    let zone = time_zone(element)
        .map(|(name, _)| format!("Times are shown in {} time.", name.replace('_', " ")));
    [Some(element.help_text.clone()), zone]
        .into_iter()
        .flatten()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `value` as the integration reads it: a number for a `number` field, a
/// bool for a checkbox, `null` for nothing.
pub fn submitted(element: &DialogElement, value: &FieldValue) -> Value {
    match value {
        FieldValue::Bool(checked) => Value::Bool(*checked),
        FieldValue::Text(text) if text.trim().is_empty() => Value::Null,
        FieldValue::Text(text) if element.subtype == "number" => text
            .trim()
            .parse::<f64>()
            .ok()
            .and_then(|number| {
                if number.fract() == 0.0 && number.abs() < 9e15 {
                    #[allow(clippy::cast_possible_truncation)]
                    Some(Value::from(number as i64))
                } else {
                    serde_json::Number::from_f64(number).map(Value::Number)
                }
            })
            .unwrap_or_else(|| Value::String(text.clone())),
        FieldValue::Text(text) => Value::String(text.clone()),
        FieldValue::Choice(Some(choice)) if !choice.is_empty() => Value::String(choice.clone()),
        FieldValue::Choice(_) => Value::Null,
        FieldValue::Choices(choices) if choices.is_empty() => Value::Null,
        FieldValue::Choices(choices) => Value::Array(
            choices
                .iter()
                .map(|choice| Value::String(choice.clone()))
                .collect(),
        ),
    }
}

/// The day `text` names, counted from `today`: `today`, `tomorrow`,
/// `yesterday`, `+3d`, `-1w`, `+2m`, `+1y`, or a date such as `2026-12-02` (a
/// datetime's date part counts too).
pub fn resolve(text: &str, today: Date) -> Option<Date> {
    let text = text.trim().to_lowercase();
    match text.as_str() {
        "" => return None,
        "today" => return Some(today),
        "tomorrow" => return today.tomorrow().ok(),
        "yesterday" => return today.yesterday().ok(),
        _ => {}
    }
    if let Some(unit) = text.chars().last().filter(|unit| "dwmy".contains(*unit))
        && let Some(count) = text
            .strip_suffix(unit)
            .filter(|count| count.starts_with(['+', '-']) && count.len() <= 5)
            .and_then(|count| count.parse::<i64>().ok())
    {
        let span = match unit {
            'd' => Span::new().try_days(count),
            'w' => Span::new().try_weeks(count),
            'm' => Span::new().try_months(count),
            _ => Span::new().try_years(count),
        };
        return span.ok().and_then(|span| today.checked_add(span).ok());
    }
    text.get(..10)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(kind: &str) -> DialogElement {
        DialogElement {
            name: "f".into(),
            display_name: "F".into(),
            kind: kind.into(),
            ..DialogElement::default()
        }
    }

    #[test]
    fn required_fields_and_lengths_are_checked() {
        let text = DialogElement {
            min_length: 3,
            max_length: 5,
            ..element("text")
        };
        let check = |value: &str| {
            problem(&text, &FieldValue::Text(value.into())).map(|problem| problem.to_string())
        };
        assert_eq!(check("  ").as_deref(), Some("This field is required."));
        assert_eq!(
            check("ab").as_deref(),
            Some("Must be at least 3 characters.")
        );
        assert_eq!(
            check("abcdef").as_deref(),
            Some("Must be at most 5 characters.")
        );
        assert_eq!(check("abcd"), None);
        let optional = DialogElement {
            optional: true,
            ..text.clone()
        };
        assert_eq!(problem(&optional, &FieldValue::Text(String::new())), None);
        // A required checkbox must be ticked, as in the web app.
        assert!(problem(&element("bool"), &FieldValue::Bool(false)).is_some());
        assert!(problem(&element("select"), &FieldValue::Choice(None)).is_some());
    }

    #[test]
    fn subtypes_and_options_are_checked() {
        let of = |subtype: &str, value: &str| {
            let element = DialogElement {
                subtype: subtype.into(),
                ..element("text")
            };
            problem(&element, &FieldValue::Text(value.into()))
        };
        assert!(of("email", "ada").is_some());
        assert!(of("email", "ada@example.com").is_none());
        assert!(of("number", "12a").is_some());
        assert!(of("number", "12.5").is_none());
        assert!(of("url", "example.com").is_some());
        assert!(of("url", "https://example.com").is_none());
        let radio = DialogElement {
            options: vec![matty_api::models::PostActionOption {
                text: "Now".into(),
                value: "now".into(),
            }],
            ..element("radio")
        };
        assert!(problem(&radio, &FieldValue::Choice(Some("later".into()))).is_some());
        assert!(problem(&radio, &FieldValue::Choice(Some("now".into()))).is_none());
    }

    #[test]
    fn a_multiselect_starts_with_its_defaults_and_sends_a_list() {
        assert_eq!(default_choices(" a, b ,,c"), vec!["a", "b", "c"]);
        assert_eq!(
            default_choices(r#"["a", {"label": "B", "value": "b"}]"#),
            vec!["a", "b"]
        );
        assert!(default_choices("").is_empty());
        let multiselect = DialogElement {
            multiselect: true,
            ..element("select")
        };
        assert!(problem(&multiselect, &FieldValue::Choices(Vec::new())).is_some());
        let picks = FieldValue::Choices(vec!["b".into(), "a".into()]);
        assert!(problem(&multiselect, &picks).is_none());
        assert_eq!(
            submitted(&multiselect, &picks),
            Value::Array(vec![Value::from("b"), Value::from("a")])
        );
    }

    #[test]
    fn values_go_as_the_integration_reads_them() {
        let number = DialogElement {
            subtype: "number".into(),
            ..element("text")
        };
        assert_eq!(
            submitted(&number, &FieldValue::Text("42".into())),
            Value::from(42)
        );
        assert_eq!(
            submitted(&number, &FieldValue::Text("1.5".into())),
            Value::from(1.5)
        );
        assert_eq!(
            submitted(&element("text"), &FieldValue::Text(" ".into())),
            Value::Null
        );
        assert_eq!(
            submitted(&element("bool"), &FieldValue::Bool(false)),
            Value::Bool(false)
        );
        assert_eq!(
            submitted(&element("select"), &FieldValue::Choice(Some("u1".into()))),
            Value::from("u1")
        );
    }

    fn day(text: &str) -> Date {
        text.parse().unwrap()
    }

    #[test]
    fn days_read_like_the_web_app() {
        let today = day("2026-12-02");
        let read = |text: &str| resolve(text, today);
        assert_eq!(read("today"), Some(today));
        assert_eq!(read(" Tomorrow "), Some(day("2026-12-03")));
        assert_eq!(read("yesterday"), Some(day("2026-12-01")));
        assert_eq!(read("+3d"), Some(day("2026-12-05")));
        assert_eq!(read("-1w"), Some(day("2026-11-25")));
        assert_eq!(read("+2m"), Some(day("2027-02-02")));
        assert_eq!(read("+1M"), Some(day("2027-01-02")));
        assert_eq!(read("+1y"), Some(day("2027-12-02")));
        assert_eq!(read("2027-01-15"), Some(day("2027-01-15")));
        assert_eq!(read("2027-01-15T10:00:00Z"), Some(day("2027-01-15")));
        assert_eq!(read(""), None);
        assert_eq!(read("3d"), None);
        assert_eq!(read("+99999d"), None);
        assert_eq!(read("soon"), None);
    }

    #[test]
    fn a_form_has_sections_and_checkboxes_in_rows() {
        let elements: Vec<DialogElement> = serde_json::from_str(
            r#"[{"type": "text", "name": "name"},
            {"type": "collapsible", "name": "more", "collapsible_config": {"elements": [
                {"type": "collapsible", "name": "row", "collapsible_config": {"elements": [
                    {"type": "checkbox_group", "name": "places"}]}},
                {"type": "text"},
                {"type": "preview", "name": "plan"},
                {"type": "checkbox_matrix", "name": "free",
                 "default": "ada:gone,tue,mon;bea:;cyd:mon",
                 "matrix_config": {"rows": [{"text": "Ada", "value": "ada"},
                    {"text": "Bea", "value": "bea"}, {"text": "Dan", "value": "dan"}],
                  "columns": [{"text": "Mon", "value": "mon"},
                    {"text": "Tue", "value": "tue"}]}}]}},
            {"type": "collapsible", "name": "empty", "collapsible_config": null}]"#,
        )
        .unwrap();
        let inputs = inputs(&elements);
        let names: Vec<&str> = inputs.iter().map(|element| &*element.name).collect();
        assert_eq!(names, ["name", "places", "free"]);

        let mut free = inputs[2].clone();
        let start = matrix_start(&free);
        assert_eq!(start, [vec!["tue", "mon"], vec![], vec![]]);
        let sent = matrix_value(&free, &start);
        assert_eq!(sent, FieldValue::Choices(vec!["ada:mon,tue".into()]));
        assert!(problem(&free, &matrix_value(&free, &[])).is_some());
        free.matrix_config.row_selection = "single".into();
        assert_eq!(matrix_start(&free)[0], ["tue"]);
    }

    /// As Mattermost 12.2 sends them. It drops `min_date` and its like when
    /// they stand on their own, which is how older servers have them.
    #[test]
    fn a_time_keeps_to_what_the_integration_asks() {
        let read = |json: &str| -> DialogElement { serde_json::from_str(json).unwrap() };
        let new = read(
            r#"{"type": "datetime", "help_text": "For all.", "datetime_config":
            {"min_date": "today", "max_date": "+1y", "time_interval": 30,
             "location_timezone": "Asia/Kolkata"}}"#,
        );
        assert_eq!(limits(&new), ("today", "+1y"));
        assert_eq!(help(&new), "For all.\nTimes are shown in Asia/Kolkata time.");
        assert_eq!(minutes_apart(&new), 30);

        let old = read(
            r#"{"type": "datetime", "min_date": "tomorrow", "time_interval": 15,
            "datetime_config": null}"#,
        );
        assert_eq!(limits(&old), ("tomorrow", ""));
        assert_eq!(minutes_apart(&old), 15);
        assert_eq!(help(&old), "");

        // One the day cannot be cut into, and one the user may type over.
        let odd = r#"{"datetime_config": {"time_interval": 7}}"#;
        assert_eq!(minutes_apart(&read(odd)), 1);
        for name in ["manual_time_entry", "allow_manual_time_entry"] {
            let typed =
                format!(r#"{{"datetime_config": {{"time_interval": 30, "{name}": true}}}}"#);
            assert_eq!(minutes_apart(&read(&typed)), 1, "{name}");
        }
        let nowhere = r#"{"type": "datetime", "datetime_config": {"location_timezone": "Moon"}}"#;
        assert_eq!(help(&read(nowhere)), "");
    }
}
