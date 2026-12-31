//! What an integration lays a message out in: Mattermost Blocks, below the
//! message's text. A press on a button there is `run_action`.

use super::integrations::{ActionLook, CardAction};
use super::rows::{ImageTile, RichBlock};

/// A part of a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// Text.
    Text {
        /// What it says.
        blocks: Vec<RichBlock>,
        /// It is less important than the rest.
        quiet: bool,
        /// Its letters are smaller.
        small: bool,
    },
    /// Labels, each with a value.
    Facts {
        /// They are never none.
        facts: Vec<PartFact>,
    },
    /// A picture.
    Picture {
        /// Null when the server could not see it.
        image: Option<ImageTile>,
        /// What it shows, or empty.
        about: String,
        /// The most width it takes.
        width: u32,
        /// The most height it takes.
        height: u32,
        /// It is of a person, and is round.
        person: bool,
        /// Where it goes in its row.
        side: Side,
    },
    /// A line.
    Line,
    /// A button or a menu.
    Action {
        /// It has a `query`.
        action: CardAction,
    },
    /// Parts that belong together.
    Group {
        /// The parts.
        parts: Vec<Part>,
        /// They go next to each other as long as there is room.
        across: bool,
        /// The space between them.
        gap: u32,
        /// A line goes around it.
        border: bool,
        /// It is gray.
        gray: bool,
        /// How the line at its side looks.
        accent: Option<ActionLook>,
        /// The most height it takes until the user opens it.
        most: Option<u32>,
    },
    /// Parts under a heading that opens and closes them.
    Fold {
        /// The heading.
        heading: Vec<Part>,
        /// The parts.
        parts: Vec<Part>,
        /// It starts closed.
        closed: bool,
    },
    /// Parts next to each other.
    Columns {
        /// The columns.
        columns: Vec<PartColumn>,
        /// The space between them.
        gap: u32,
    },
}

/// A label with its value.
#[derive(Clone, Debug, PartialEq)]
pub struct PartFact {
    /// The label, or empty.
    pub label: String,
    /// The value.
    pub value: Vec<RichBlock>,
    /// It takes half of the width, if the next one does too.
    pub short: bool,
    /// Where the value leads, for `follow_link`.
    pub url: Option<String>,
    /// How the value looks.
    pub look: ActionLook,
}

/// One of `Part::Columns`.
#[derive(Clone, Debug, PartialEq)]
pub struct PartColumn {
    /// Its parts.
    pub parts: Vec<Part>,
    /// The space between them.
    pub gap: u32,
    /// It takes the width that is left. Others take what they need.
    pub wide: bool,
}

/// Where something goes in its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// At the start.
    Start,
    /// In the middle.
    Center,
    /// At the end.
    End,
}
