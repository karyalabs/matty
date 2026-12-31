//! Mattermost Blocks (Mattermost 11.10): the parts an integration lays a
//! message out in, from `props.mm_blocks`. A part that makes no sense is left
//! out, and those around it stay, as in Mattermost's own apps.

use matty_api::models::{Post, PostActionOption};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// The most parts of a message that are shown, and how deep they go.
const MOST: usize = 100;
const DEEPEST: usize = 32;

/// A part of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// Markdown.
    Text {
        /// What it says.
        text: String,
        /// It is less important than the rest.
        quiet: bool,
        /// Its letters are smaller.
        small: bool,
    },
    /// Labels, each with a value.
    Facts(Vec<Fact>),
    /// A picture on the web.
    Picture {
        /// Its address.
        url: String,
        /// What it shows.
        about: String,
        /// The most it takes, in width and height.
        most: (u32, u32),
        /// It is of a person, and is shown round.
        person: bool,
        /// Where it goes.
        side: Side,
    },
    /// A line.
    Line,
    /// A button, or a menu.
    Action(Action),
    /// Parts that belong together.
    Group(Group),
    /// Parts under a heading that opens and closes them.
    Fold {
        /// The heading.
        heading: Vec<Block>,
        /// The parts.
        parts: Vec<Block>,
        /// It starts closed.
        closed: bool,
    },
    /// Parts next to each other.
    Columns {
        /// Each with its parts.
        columns: Vec<Column>,
        /// The space between them.
        gap: u32,
    },
}

/// A label with its value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fact {
    /// The label.
    pub label: String,
    /// The value, in Markdown.
    pub value: String,
    /// It takes half of the width, if the next one does too.
    pub short: bool,
    /// Where the value leads.
    pub url: Option<String>,
    /// How the value looks: `good`, `warning`, `danger` or `critical`.
    pub tone: String,
}

/// Where something goes in its row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    /// At the start.
    #[default]
    Start,
    /// In the middle.
    Center,
    /// At the end.
    End,
}

/// A button, or a menu when it has `options` or a `source`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Action {
    /// What the server knows it by.
    pub id: String,
    /// Its label, or what the menu says before something is chosen.
    pub name: String,
    /// `primary`, `danger`, `good`, `success`, `warning` or a color.
    pub style: String,
    /// It can't be used.
    pub off: bool,
    /// It adds these to its integration's address.
    pub query: HashMap<String, String>,
    /// The choices of a menu.
    pub options: Option<Vec<PostActionOption>>,
    /// `users` or `channels`, for a menu of those.
    pub source: String,
    /// The value a menu starts with, or empty.
    pub chosen: String,
}

/// Parts that belong together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    /// The parts.
    pub parts: Vec<Block>,
    /// They go next to each other as long as there is room.
    pub across: bool,
    /// The space between them.
    pub gap: u32,
    /// A line goes around it.
    pub border: bool,
    /// It is gray.
    pub gray: bool,
    /// The color of the line at its side, a name or a CSS color.
    pub accent: Option<String>,
    /// The most height it takes until it is opened.
    pub most: Option<u32>,
}

/// A column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// Its parts.
    pub parts: Vec<Block>,
    /// The space between them.
    pub gap: u32,
    /// It takes the width that is left. Others take what they need.
    pub wide: bool,
}

/// The parts of `post`, or none for one that has only text.
pub fn blocks(post: &Post) -> Vec<Block> {
    let Some(parts) = post.props.get("mm_blocks") else {
        return Vec::new();
    };
    Reader { left: MOST }.all(parts, 0)
}

struct Reader {
    left: usize,
}

impl Reader {
    fn all(&mut self, parts: &Value, depth: usize) -> Vec<Block> {
        let parts = parts.as_array().map(Vec::as_slice).unwrap_or_default();
        (parts.iter())
            .filter_map(|part| self.one(part.as_object()?, depth))
            .collect()
    }

    fn one(&mut self, part: &Map<String, Value>, depth: usize) -> Option<Block> {
        if depth > DEEPEST || self.left == 0 {
            return None;
        }
        self.left -= 1;
        match text(part, "type") {
            "text" => {
                let text = Some(text(part, "text")).filter(|text| !text.trim().is_empty())?;
                Some(Block::Text {
                    text: text.to_owned(),
                    quiet: is(part, "is_subtle"),
                    small: self::text(part, "size") == "small",
                })
            }
            "fields" => {
                let facts = part.get("fields")?.as_array()?.iter();
                let facts: Vec<Fact> = facts
                    .filter_map(Value::as_object)
                    .map(fact)
                    .filter(|fact| !fact.label.is_empty() || !fact.value.is_empty())
                    .collect();
                (!facts.is_empty()).then_some(Block::Facts(facts))
            }
            "image" => picture(part),
            "divider" => Some(Block::Line),
            "button" => action(part, "text").map(Block::Action),
            "static_select" => {
                let mut menu = action(part, "placeholder")?;
                let options = part.get("options").and_then(Value::as_array);
                menu.options = Some(
                    (options.into_iter().flatten())
                        .filter_map(|option| serde_json::from_value(option.clone()).ok())
                        .collect(),
                );
                menu.source = text(part, "data_source").to_owned();
                menu.chosen = text(part, "initial_option").to_owned();
                Some(Block::Action(menu))
            }
            "container" => {
                let parts = self.all(part.get("content")?, depth + 1);
                (!parts.is_empty()).then(|| {
                    Block::Group(Group {
                        parts,
                        across: text(part, "flow") == "horizontal",
                        gap: gap(part, 0),
                        border: is(part, "border"),
                        gray: text(part, "background") == "gray",
                        accent: Some(text(part, "accent_color"))
                            .filter(|color| !color.is_empty())
                            .map(str::to_owned),
                        most: match text(part, "max_height") {
                            "small" => Some(160),
                            "medium" => Some(280),
                            "large" => Some(420),
                            _ => None,
                        },
                    })
                })
            }
            "collapsible" => {
                let heading = self.all(part.get("header")?, depth + 1);
                let parts = self.all(part.get("content")?, depth + 1);
                (!heading.is_empty() && !parts.is_empty()).then(|| Block::Fold {
                    heading,
                    parts,
                    closed: is(part, "collapsed"),
                })
            }
            "column_set" => {
                let columns = part.get("columns")?.as_array()?.iter();
                let columns: Vec<Column> = columns
                    .filter_map(Value::as_object)
                    .filter(|column| text(column, "type") == "column")
                    .map(|column| Column {
                        parts: column
                            .get("items")
                            .map_or_else(Vec::new, |items| self.all(items, depth + 1)),
                        gap: gap(column, 12),
                        wide: text(column, "width") == "stretch",
                    })
                    .filter(|column| !column.parts.is_empty())
                    .collect();
                (!columns.is_empty()).then(|| Block::Columns {
                    columns,
                    gap: gap(part, 12),
                })
            }
            _ => None,
        }
    }
}

fn text<'a>(part: &'a Map<String, Value>, name: &str) -> &'a str {
    part.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn is(part: &Map<String, Value>, name: &str) -> bool {
    part.get(name).and_then(Value::as_bool).unwrap_or_default()
}

fn gap(part: &Map<String, Value>, usual: u32) -> u32 {
    match text(part, "gap") {
        "none" => 0,
        "small" => 8,
        "medium" => 12,
        "large" => 16,
        "xlarge" => 24,
        _ => usual,
    }
}

fn fact(fact: &Map<String, Value>) -> Fact {
    Fact {
        label: text(fact, "label").trim().to_owned(),
        value: text(fact, "value").trim().to_owned(),
        short: is(fact, "short"),
        url: Some(text(fact, "url"))
            .filter(|url| !url.is_empty())
            .map(str::to_owned),
        tone: text(fact, "tone").to_owned(),
    }
}

fn picture(part: &Map<String, Value>) -> Option<Block> {
    let url = Some(text(part, "url")).filter(|url| !url.is_empty())?;
    let usual = match text(part, "size") {
        "xsmall" => (108, 64),
        "small" => (204, 120),
        "medium" => (320, 184),
        "large" => (428, 240),
        _ => (500, 350),
    };
    let most = |name, usual| {
        let asked = part.get(name).and_then(Value::as_f64);
        // A picture nobody could see or tap is no use.
        asked.map_or(usual, |asked| asked.clamp(16.0, 2000.0) as u32)
    };
    Some(Block::Picture {
        url: url.to_owned(),
        about: text(part, "alt_text").to_owned(),
        most: (most("max_width", usual.0), most("max_height", usual.1)),
        person: text(part, "image_style") == "person",
        side: match text(part, "horizontal_alignment") {
            "center" => Side::Center,
            "right" => Side::End,
            _ => Side::Start,
        },
    })
}

/// The button or menu `part` is, called what it has under `name`.
fn action(part: &Map<String, Value>, name: &str) -> Option<Action> {
    let (id, name) = (text(part, "action_id").trim(), text(part, name).trim());
    if id.is_empty() || name.is_empty() {
        return None;
    }
    let query = part.get("query").and_then(Value::as_object);
    Some(Action {
        id: id.to_owned(),
        name: name.to_owned(),
        style: text(part, "style").to_owned(),
        off: is(part, "disabled"),
        query: (query.into_iter().flatten())
            .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
            .collect(),
        ..Action::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(parts: Value) -> Vec<Block> {
        let props = HashMap::from([("mm_blocks".to_owned(), parts)]);
        blocks(&Post {
            props,
            ..Default::default()
        })
    }

    fn said(text: &str) -> Block {
        Block::Text {
            text: text.to_owned(),
            quiet: false,
            small: false,
        }
    }

    #[test]
    fn a_part_that_makes_no_sense_leaves_the_others() {
        let parts = read(json!([
            {"type": "text", "text": "One"},
            {"type": "text"},
            {"type": "poll", "text": "New"},
            "no",
            {"type": "button", "text": "No id"},
            {"type": "container", "content": [{"type": "text", "text": " "}]},
            {"type": "column", "items": [{"type": "text", "text": "Alone"}]},
            {"type": "column_set", "columns": [
                {"type": "column", "items": [{"type": "text", "text": "Two"}]},
                {"type": "column", "items": []}]}
        ]));
        let column = Column {
            parts: vec![said("Two")],
            gap: 12,
            wide: false,
        };
        let columns = Block::Columns {
            columns: vec![column],
            gap: 12,
        };
        assert_eq!(parts, [said("One"), columns]);
        assert_eq!(read(json!({"type": "text", "text": "Alone"})), []);
    }

    #[test]
    fn a_menu_differs_from_a_button_by_its_options() {
        let parts = read(json!([
            {"type": "button", "text": "Go", "action_id": "go", "style": "primary",
             "query": {"a": "b", "n": 1}},
            {"type": "static_select", "placeholder": "Who", "action_id": "who",
             "data_source": "users"},
            {"type": "static_select", "placeholder": "Where", "action_id": "where",
             "options": [{"text": "Here", "value": "here"}], "initial_option": "here"}
        ]));
        let [Block::Action(go), Block::Action(who), Block::Action(place)] = parts.as_slice() else {
            panic!("{parts:?}");
        };
        assert_eq!((go.name.as_str(), go.options.is_none()), ("Go", true));
        assert_eq!(go.query, HashMap::from([("a".to_owned(), "b".to_owned())]));
        assert_eq!(
            (who.source.as_str(), who.options.as_deref()),
            ("users", Some(&[][..]))
        );
        assert_eq!(place.options.as_ref().unwrap()[0].value, "here");
        assert_eq!(place.chosen, "here");
    }

    #[test]
    fn there_is_an_end_to_what_is_shown() {
        let many = vec![json!({"type": "divider"}); 150];
        assert_eq!(read(Value::Array(many)).len(), 100);
        let mut deep = json!({"type": "text", "text": "Deep"});
        for _ in 0..40 {
            deep = json!({"type": "container", "content": [deep]});
        }
        assert_eq!(read(json!([deep, {"type": "divider"}])), [Block::Line]);
    }
}
