//! Text as anyone can post it: half a link, a fence nobody closed, letters
//! that change their length in lowercase. A panic while reading one would
//! leave the conversation it is in empty. `ROUNDS=300000` looks further.

use std::panic::catch_unwind;

use matty_model::{
    dialogs, emoji, file_text, invites, links, meetings, mentions, outgoing, search_terms, writing,
};
use matty_notify::MentionKeys;

use crate::api::writing::{Selected, TextFormat, format_text};
use crate::text::{self, Known};

#[rustfmt::skip]
const PIECES: &[&str] = &[
    // Markdown.
    "*", "**", "_", "~~", "`", "```", "```rust\n", "\n", "\r", "\t", "    ", "> ", "- ", "1. ",
    "99999999999999999999. ", "- [ ] ", "# ", "|", "| --- |\n", "---\n", "[", "](", ")", "![",
    "![a](http://x.y/z =100x)", "![a](u =99999999999999999999x)", "[a]: b\n", "<", "<!--", "&#0;",
    "\\", "$$",
    // What Mattermost adds.
    "@", "@ada", "@all", "~town-square", "#tag", ":", ":+1:", ":)", "from:", "on:", "/msg ",
    // Letters.
    "a", "A", " ", "1", "é", "e\u{301}", "ß", "İ", "ŉ", "👨‍👩‍👧", "👍🏽", "🇮", "\u{fe0f}", "\u{200d}",
    "\u{20e3}", "\u{202e}", "\u{0}", "\u{feff}", "日本語", "٣", "\u{2028}", "\u{3000}",
    // Links.
    "/", ".", "?", "=", "%", "%zz", "https://", "https://a.b/", "www.a.b", "http://[", ":99999/",
    "https://chat.example.com/team/pl/", "/signup_user_complete/?id=", "mailto:", "matty://user/",
    "](matty://channel/", "mattermost://", "ftp://x@y:z@w/", "https://xn--", "https://例え.jp/",
    "https://meet.google.com/",
    // Days and data.
    "2026-13-45", "+9223372036854775807d", "{\"a\":", "[{", "1e999", "\"", ",",
];

/// Numbers that are the same every time.
struct Chance(u64);

impl Chance {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % end
    }

    fn text(&mut self) -> String {
        let pieces = 1 + self.below(14);
        (0..pieces)
            .map(|_| PIECES[self.below(PIECES.len())])
            .collect()
    }

    /// A place in `text` where a cursor can be.
    fn place(&mut self, text: &str) -> usize {
        let at = self.below(text.len() + 1);
        text.floor_char_boundary(at)
    }
}

/// Reads `text`, with some of it selected, in every way the app does.
fn read(text: &str, from: usize, to: usize) {
    let known = Known {
        keys: &MentionKeys::default(),
        is_custom: &|name| name.len() == 3,
        channel: &|_| Some("A ](x) `b".into()),
        emoticons: true,
    };
    let blocks = text::blocks(text, &known, &|_, _| None);
    text::linked_line(blocks);
    matty_markdown::first_line(text);
    matty_markdown::word_diff(&text[..to], &text[from..]);
    matty_markdown::mark_words_in_source(text, &["ß*".into(), "İ".into(), "@ada".into()]);
    if let Some(pieces) = crate::code::pieces("markdown", text) {
        let again: String = pieces.into_iter().map(|piece| piece.text).collect();
        assert_eq!(again, text);
    }

    let server = "https://chat.example.com/sub";
    links::route(text, Some(server), &["team"]);
    links::opens_on(text, server);
    links::mismatch(&text[..to], &text[from..]);
    invites::invite_link(text, server, Some(text));
    meetings::in_message(text);
    // What opens is what was checked.
    if let Some(url) = text::openable(text) {
        assert_eq!(links::web_host(&text::address(&url)), links::web_host(text));
    }

    mentions::complete(&text[..from], &text[to..], "@ada");
    mentions::mentioned_handles(text);
    outgoing::mistyped_mention(text, &["ada", "éa"], &["town"]);
    search_terms::typed(text);
    search_terms::tidy(text, |_| Some("ada".into()));
    writing::continue_list(text, from);
    dialogs::resolve(text, jiff::civil::date(9999, 12, 31));
    emoji::with_glyphs(text);
    file_text::table(text, ',');
    file_text::pretty_json(text);
    for format in [
        TextFormat::Bold,
        TextFormat::Code,
        TextFormat::Quote,
        TextFormat::Bullets,
        TextFormat::Numbers,
    ] {
        let written = Selected {
            before: text[..from].into(),
            selected: text[from..to].into(),
            after: text[to..].into(),
        };
        format_text(written, format);
    }
}

#[test]
fn no_text_is_too_broken_to_read() {
    let rounds = std::env::var("ROUNDS").map_or(500, |rounds| rounds.parse().unwrap());
    let mut chance = Chance(0x9E37_79B9);
    for _ in 0..rounds {
        let text = chance.text();
        let (one, other) = (chance.place(&text), chance.place(&text));
        let (from, to) = (one.min(other), one.max(other));
        let reads = catch_unwind(|| read(&text, from, to));
        assert!(reads.is_ok(), "{text:?} with {from}..{to} selected");
    }
}
