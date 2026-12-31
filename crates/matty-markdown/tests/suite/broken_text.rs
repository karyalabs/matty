//! Broken and hostile text made from the pieces messages are made of, and
//! a check that a pass over a text takes time in line with its length, for
//! the tests that throw it at the parser (`hostile.rs`) and at the rules
//! in `matty-model`, which reads this file too.

use std::time::{Duration, Instant};

/// A small deterministic generator, so a failure names a seed that gives
/// the same text again.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// What messages are made of, and what breaks parsers: Markdown's marks,
/// entities, addresses, character references, HTML, every kind of space
/// and line end, and text of more than one byte a character.
const PIECES: &[&str] = &[
    // Words.
    "a",
    "b",
    "word",
    "Ada",
    "x1",
    "é",
    "ñandú",
    "日本語",
    "שלום",
    "مرحبا",
    "ß",
    "İ",
    "ǆ",
    // Marks.
    "*",
    "**",
    "***",
    "_",
    "__",
    "~",
    "~~",
    "~~~",
    "`",
    "``",
    "```",
    "````",
    "[",
    "]",
    "(",
    ")",
    "](",
    "![",
    "<",
    ">",
    "!",
    "#",
    "##",
    "-",
    "+",
    "=",
    "|",
    "\\",
    "$",
    "$$",
    "&",
    ";",
    ":",
    "@",
    ".",
    ",",
    "?",
    "/",
    "'",
    "\"",
    "^",
    "{",
    "}",
    "1.",
    "1)",
    "- ",
    "* ",
    "> ",
    "- [ ] ",
    "- [x] ",
    "---",
    "***",
    "===",
    "|---|",
    "|:-:|",
    "| a | b |",
    "[^1]",
    "[^1]:",
    "[a]:",
    // Entities.
    "@ana",
    "@here",
    "@all",
    "@channel",
    "@ana.",
    "@a:b",
    "~town-square",
    "~12",
    ":tada:",
    ":+1:",
    ":custom_emoji:",
    ":)",
    ":-(",
    "<3",
    "</3",
    ":D",
    "x-d",
    "#release",
    "#ab",
    "PROJ-12",
    // Addresses.
    "http://",
    "https://",
    "https://example.com",
    "https://example.com/a_(b)",
    "www.",
    "www.example.com",
    "www1.a.b",
    "ftp://x.y",
    "mailto:",
    "mailto:a@b.co",
    "a@b.co",
    "@b.co",
    "mattermost://",
    "javascript:alert(1)",
    "data:text/html,x",
    "file:///etc",
    "matty://user/x",
    "](matty://channel/",
    "[~",
    "[~a](matty://channel/a)",
    "](mark:)",
    "](emoji:x)",
    "(x =10x20)",
    " =10",
    " =x9",
    "=0x0",
    "=99999999999x1",
    " \"t\"",
    // Character references.
    "&amp;",
    "&lt;",
    "&#0;",
    "&#x110000;",
    "&#xD800;",
    "&#99999999999999999999;",
    "&#x;",
    "&#;",
    "&nbsp;",
    "&unknown;",
    "&#65",
    "&#x1F600;",
    // HTML.
    "<b>",
    "</b>",
    "<!--",
    "-->",
    "<a href=\"",
    "<script>",
    "<![CDATA[",
    "]]>",
    "<?",
    "?>",
    "<div",
    "<br/>",
    "<https://x.y>",
    "<a@b.co>",
    "<!DOCTYPE",
    // Space and line ends.
    " ",
    " ",
    "  ",
    "    ",
    "\t",
    "\n",
    "\n",
    "\n\n",
    "\r",
    "\r\n",
    "  \n",
    "\\\n",
    "\u{2028}",
    "\u{2029}",
    "\u{a0}",
    "\u{3000}",
    "\u{85}",
    "\u{b}",
    "\u{c}",
    "\0",
    // Characters with their own rules.
    "\u{fffd}",
    "\u{200d}",
    "\u{200b}",
    "\u{200e}",
    "\u{200f}",
    "\u{202e}",
    "\u{2066}",
    "\u{feff}",
    "\u{301}",
    "e\u{301}",
    "\u{fe0f}",
    "👍",
    "👍🏽",
    "👨\u{200d}👩\u{200d}👧",
    "🏳\u{fe0f}\u{200d}🌈",
    "©",
    "™\u{fe0f}",
    "\u{1f1e9}\u{1f1ea}",
    "\u{10ffff}",
    "\u{7f}",
    "\u{1}",
    "\u{1b}[0m",
    "\u{2019}",
    ":\u{2019}(",
    "ǅ",
    "ﬃ",
    "Ω",
];

/// A text of up to `pieces` pieces. Now and then a piece repeats many
/// times, or the text so far nests in itself, as hostile text does.
pub fn generate(rng: &mut Rng, pieces: usize) -> String {
    let mut text = String::new();
    for _ in 0..rng.below(pieces) + 1 {
        let piece = PIECES[rng.below(PIECES.len())];
        match rng.below(40) {
            0 => {
                for _ in 0..rng.below(40) {
                    text.push_str(piece);
                }
            }
            1 => {
                let again = text.clone();
                text.push_str(piece);
                text.push_str(&again);
            }
            2 => {
                // A random character of any plane.
                let c = char::from_u32((rng.next() % 0x11_0000) as u32).unwrap_or('\u{fffd}');
                text.push(c);
            }
            _ => text.push_str(piece),
        }
        if text.len() > 4096 {
            break;
        }
    }
    text
}

/// Mattermost's default longest post, in characters.
pub const POST: usize = 16_383;
/// The longest post a server can be set to allow.
pub const LONGEST_POST: usize = 65_535;

/// Whether to time the longest post a server allows, each pass three
/// times: in a release build, or with `HOSTILE_LONG=1`. A debug build
/// times the default longest post once, to stay a few seconds long.
pub fn thorough() -> bool {
    !cfg!(debug_assertions) || std::env::var_os("HOSTILE_LONG").is_some()
}

/// The sizes to time a worst case at: the second four times the first.
pub fn sizes() -> (usize, usize) {
    if thorough() {
        (POST, LONGEST_POST)
    } else {
        (POST / 4, POST)
    }
}

/// Times `pass` over `small` and over `large`, a text four times as long,
/// and says what is wrong when the longer one takes seconds, or more than
/// nine times as long: four times the text may take four times the time,
/// not sixteen. The bounds are loose enough for a debug build on a slow,
/// busy machine: a time that looks wrong is taken again, twice, and the
/// best counts, since other work only ever adds time. A pass too quick to
/// tell is let through. `HOSTILE_REPORT=1` prints every time.
pub fn in_line_with_length(
    name: &str,
    pass: fn(&str),
    small: &str,
    large: &str,
) -> Result<(), String> {
    let debug = cfg!(debug_assertions);
    let ceiling = Duration::from_secs(if debug { 20 } else { 2 });
    let floor = Duration::from_millis(if debug { 150 } else { 30 });
    let time = |text: &str| {
        let started = Instant::now();
        pass(text);
        started.elapsed()
    };
    let ratio =
        |quarter: Duration, full: Duration| full.as_secs_f64() / quarter.as_secs_f64().max(1e-9);
    let wrong = |quarter, full| full > ceiling || (full > floor && ratio(quarter, full) > 9.0);
    let (mut quarter, mut full) = (time(small), time(large));
    for _ in 0..2 {
        if thorough() || wrong(quarter, full) {
            quarter = quarter.min(time(small));
            full = full.min(time(large));
        }
    }
    if std::env::var_os("HOSTILE_REPORT").is_some() {
        let ratio = ratio(quarter, full);
        #[allow(clippy::print_stdout, reason = "the times are what was asked for")]
        {
            println!("{quarter:>10.2?} {full:>10.2?} x{ratio:<5.1} {name}");
        }
    }
    if wrong(quarter, full) {
        return Err(format!(
            "{name}: {quarter:.2?} for {} bytes, {full:.2?} for {}",
            small.len(),
            large.len()
        ));
    }
    Ok(())
}
