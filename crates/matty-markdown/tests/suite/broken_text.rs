//! Broken and hostile text made from the pieces messages are made of, and
//! a check that a pass over a text takes time in line with its length, for
//! the tests that throw it at the parser (`hostile.rs`) and at the rules
//! in `matty-model`, which reads this file too.

use std::time::Duration;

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

/// The longest post a server can be set to allow.
pub const LONGEST_POST: usize = 65_535;

/// Whether to run the long table of worst cases too: in a release build,
/// or with `HOSTILE_LONG=1`. A debug build runs the guards alone, to stay
/// a second or two long.
pub fn thorough() -> bool {
    !cfg!(debug_assertions) || std::env::var_os("HOSTILE_LONG").is_some()
}

/// The time this thread has had a processor for, where the system tells:
/// what other work on the machine takes from the thread is not in it, so a
/// starved test machine measures the same as an idle one. Elsewhere, the
/// time on the clock.
pub fn processor_time() -> Duration {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let time = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
        Duration::new(
            u64::try_from(time.tv_sec).unwrap_or_default(),
            u32::try_from(time.tv_nsec).unwrap_or_default(),
        )
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        use std::time::Instant;
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        START.get_or_init(Instant::now).elapsed()
    }
}

/// How a pass's time grew from a text to a longer one.
#[derive(Clone, Copy, Debug)]
pub struct Growth {
    /// The best time for the shorter text.
    pub small: Duration,
    /// The best time for the longer text.
    pub large: Duration,
    /// How many times longer the longer text is.
    pub step: f64,
}

impl Growth {
    /// How many times longer the longer text took.
    pub fn ratio(&self) -> f64 {
        self.large.as_secs_f64() / self.small.as_secs_f64().max(1e-9)
    }

    /// Whether the time grew nearer to the square of the length than to
    /// the length: for a text sixteen times as long, past 48 times the
    /// time. Reading it once takes 16 times (9 to 19 were measured over
    /// the guards) and a quadratic pass up to 256 (103 to 240 were, for
    /// the code before each fix). A pass too quick to tell is let through.
    /// There is no bound on the time itself: a slow machine breaks any.
    pub fn squares(&self) -> bool {
        self.large > Duration::from_micros(500) && self.ratio() > 3.0 * self.step
    }
}

/// Times `pass` over `small` and `large` in processor time, the best of
/// at least three takes each. A growth that looks wrong is taken again,
/// eight takes in all: other work only ever adds time, so the best take is
/// the truest. `HOSTILE_REPORT=1` prints every time.
pub fn growth(name: &str, pass: &dyn Fn(&str), small: &str, large: &str) -> Growth {
    let time = |text: &str| {
        let started = processor_time();
        pass(text);
        processor_time().saturating_sub(started)
    };
    let mut growth = Growth {
        small: Duration::MAX,
        large: Duration::MAX,
        step: large.len() as f64 / small.len().max(1) as f64,
    };
    for take in 0..8 {
        if take >= 3 && !growth.squares() {
            break;
        }
        growth.small = growth.small.min(time(small));
        growth.large = growth.large.min(time(large));
    }
    if std::env::var_os("HOSTILE_REPORT").is_some() {
        #[allow(clippy::print_stdout, reason = "the times are what was asked for")]
        {
            println!(
                "{:>10.2?} {:>10.2?} x{:<6.1} {name}",
                growth.small,
                growth.large,
                growth.ratio()
            );
        }
    }
    growth
}

/// [`growth`] as an error that names the pass when its time
/// [squares](Growth::squares).
pub fn in_line_with_length(
    name: &str,
    pass: &dyn Fn(&str),
    small: &str,
    large: &str,
) -> Result<(), String> {
    let growth = growth(name, pass, small, large);
    if growth.squares() {
        return Err(format!(
            "{name}: {:.2?} for {} bytes, {:.2?} for {}, {:.0} times as long",
            growth.small,
            small.len(),
            growth.large,
            large.len(),
            growth.ratio()
        ));
    }
    Ok(())
}
