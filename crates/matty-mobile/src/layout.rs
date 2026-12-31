//! Mattermost Blocks as the phone shows them.

use matty_model::blocks::{self, Block};
use matty_model::links;

use crate::api::integrations::{CardAction, ChoiceList, ChoiceSource};
use crate::api::layout::{Part, PartColumn, PartFact, Side};
use crate::api::rows::{ImageTile, RichBlock};
use crate::interactive::{chosen, listed, look, source};

/// What the parts of a message are made with.
pub struct Maker<'a> {
    /// Reads Markdown.
    pub read: &'a dyn Fn(&str) -> Vec<RichBlock>,
    /// The picture at an address, if the server could see it.
    pub picture: &'a dyn Fn(&str) -> Option<ImageTile>,
    /// The server's address.
    pub server: &'a str,
}

impl Maker<'_> {
    pub fn all(&self, blocks: Vec<Block>) -> Vec<Part> {
        blocks.into_iter().map(|block| self.one(block)).collect()
    }

    fn one(&self, block: Block) -> Part {
        match block {
            Block::Text { text, quiet, small } => Part::Text {
                blocks: (self.read)(&text),
                quiet,
                small,
            },
            Block::Facts(facts) => Part::Facts {
                facts: facts.into_iter().map(|fact| self.fact(&fact)).collect(),
            },
            Block::Picture {
                url,
                about,
                most: (width, height),
                person,
                side,
            } => Part::Picture {
                image: (self.picture)(&url).map(|image| ImageTile {
                    name: Some(&about)
                        .filter(|about| !about.is_empty())
                        .unwrap_or(&image.name)
                        .clone(),
                    ..image
                }),
                about,
                width,
                height,
                person,
                side: match side {
                    blocks::Side::Start => Side::Start,
                    blocks::Side::Center => Side::Center,
                    blocks::Side::End => Side::End,
                },
            },
            Block::Line => Part::Line,
            Block::Action(action) => Part::Action {
                action: CardAction {
                    name: self.words(&action.name),
                    look: look(&action.style),
                    off: action.off,
                    menu: action.options.map(|options| {
                        let source = source(&action.source, "");
                        let listed = listed(&options);
                        let mut start = chosen(&action.chosen);
                        if source == ChoiceSource::Listed {
                            start.retain(|start| listed.iter().any(|one| one.value == *start));
                        }
                        ChoiceList {
                            source,
                            listed,
                            start,
                        }
                    }),
                    query: Some(action.query),
                    id: action.id,
                },
            },
            Block::Group(group) => Part::Group {
                parts: self.all(group.parts),
                across: group.across,
                gap: group.gap,
                border: group.border,
                gray: group.gray,
                accent: group.accent.map(|color| look(&color)),
                most: group.most,
            },
            Block::Fold {
                heading,
                parts,
                closed,
            } => Part::Fold {
                heading: self.all(heading),
                parts: self.all(parts),
                closed,
            },
            Block::Columns { columns, gap } => Part::Columns {
                columns: (columns.into_iter())
                    .map(|column| PartColumn {
                        parts: self.all(column.parts),
                        gap: column.gap,
                        wide: column.wide,
                    })
                    .collect(),
                gap,
            },
        }
    }

    fn fact(&self, fact: &blocks::Fact) -> PartFact {
        PartFact {
            label: fact.label.clone(),
            value: (self.read)(&fact.value),
            short: fact.short,
            url: (fact.url.as_deref()).and_then(|url| links::sent_to(url, self.server)),
            look: look(match fact.tone.as_str() {
                "critical" => "danger",
                tone => tone,
            }),
        }
    }

    /// `text` without its Markdown, for a button.
    fn words(&self, text: &str) -> String {
        match (self.read)(text).as_slice() {
            [RichBlock::Paragraph { spans }] => {
                spans.iter().map(|span| span.text.as_str()).collect()
            }
            _ => text.to_owned(),
        }
    }
}
