//! Mattermost Markdown flavor (CommonMark, GFM tables and strikethrough,
//! autolinks, @mentions, ~channels, :emoji:, hashtags) parsed into an AST that
//! the view renders through the gpuicn rich text view (PLAN §6.8).
//!
//! Plain Rust: this crate must never depend on GPUI.

mod ast;
mod autolink;
mod blocks;
mod diff;
mod entities;
mod fence;
mod flavor;
mod from_html;
mod html;
mod line;
mod parse;
mod plain;
mod rules;
mod source;

pub use ast::{Alignment, Block, Document, Inline, ListItem};
pub use diff::{Change, DIFF_MAX_TOKENS, word_diff};
pub use entities::{SPECIAL_MENTIONS, link_entities};
pub use fence::{Fences, code_fence};
pub use flavor::{
    ImageDimensions, close_fences_with_trailing_text, image_dimensions, mattermost_strong,
};
pub use from_html::{Pasted, markdown_from_html};
pub use html::to_html;
pub use line::{LineSpan, Marks, first_line};
pub use parse::{MAX_DEPTH, parse, parse_source, parse_with};
pub use plain::{link_labels, tables, tables_tsv, to_plain, web_links};
pub use rules::{TextRules, set_text_rules, text_rules};
pub use source::{
    code_blocks, emoticons_as_emoji_codes, escape_inline, link_entities_in_source,
    mark_words_in_source, resolve_channel_links, rewrite_source, wide_blocks,
};
