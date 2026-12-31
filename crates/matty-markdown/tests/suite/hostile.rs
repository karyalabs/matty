//! Hostile and broken message text: no message may crash the parser, hang
//! it, or take seconds to read.
//!
//! Three parts: texts generated from the pieces Markdown is made of
//! (`ROUNDS=2000000 cargo test --release -p matty-markdown --test suite
//! hostile::generated` for a long run), the worst cases known for each
//! pass at growing sizes, and the inputs that once broke something.

use crate::broken_text::{LONGEST_POST, Rng, generate, in_line_with_length, thorough};

use matty_markdown::{
    Block, Change, Document, Fences, Inline, close_fences_with_trailing_text, code_blocks,
    code_fence, emoticons_as_emoji_codes, escape_inline, first_line, image_dimensions,
    link_entities_in_source, link_labels, mark_words_in_source, mattermost_strong, parse,
    parse_source, parse_with, resolve_channel_links, rewrite_source, tables, tables_tsv, to_html,
    to_plain, web_links, wide_blocks, word_diff,
};

fn known_emoji(name: &str) -> bool {
    matches!(name, "+1" | "tada" | "custom_emoji" | "smile" | "heart")
}

fn glyph(name: &str) -> Option<String> {
    match name {
        "+1" => Some("👍".into()),
        "tada" => Some("🎉".into()),
        "heart" => Some("❤\u{fe0f}".into()),
        _ => None,
    }
}

fn glyph_name(glyph: &str) -> Option<String> {
    match glyph {
        "👍" => Some("+1".into()),
        "👍🏽" => Some("+1_medium_skin_tone".into()),
        "👨\u{200d}👩\u{200d}👧" => Some("family".into()),
        "🏳\u{fe0f}\u{200d}🌈" => Some("rainbow_flag".into()),
        "™\u{fe0f}" => Some("tm".into()),
        "©" => Some("copyright".into()),
        _ => None,
    }
}

fn display_name(name: &str) -> Option<String> {
    (name == "town-square" || name == "a").then(|| "Town *Square* [x] ~".into())
}

const KEY_RULES: &[(&str, &str)] = &[("PROJ-", "https://t.example/{id}"), ("a", "x:{key}")];

/// The rewrite a message goes through before the view parses it.
fn rewritten(text: &str) -> String {
    rewrite_source(text, true, &known_emoji, &glyph, &glyph_name, KEY_RULES)
}

/// How deep `blocks` nest.
fn depth(blocks: &[Block]) -> usize {
    fn inline_depth(inlines: &[Inline]) -> usize {
        inlines
            .iter()
            .map(|inline| match inline {
                Inline::Emphasis(children)
                | Inline::Strong(children)
                | Inline::Strikethrough(children)
                | Inline::Link { children, .. } => 1 + inline_depth(children),
                _ => 1,
            })
            .max()
            .unwrap_or(0)
    }
    blocks
        .iter()
        .map(|block| match block {
            Block::Paragraph(inlines)
            | Block::Heading {
                content: inlines, ..
            } => 1 + inline_depth(inlines),
            Block::BlockQuote(blocks) => 1 + depth(blocks),
            Block::List { items, .. } => {
                1 + items
                    .iter()
                    .map(|item| depth(&item.blocks))
                    .max()
                    .unwrap_or(0)
            }
            Block::Table { header, rows, .. } => {
                1 + header
                    .iter()
                    .chain(rows.iter().flatten())
                    .map(|cell| inline_depth(cell))
                    .max()
                    .unwrap_or(0)
            }
            Block::CodeBlock { .. } | Block::ThematicBreak => 1,
        })
        .max()
        .unwrap_or(0)
}

/// The addresses of the links autolinking and entities made: a link whose
/// label is one text.
fn each_link(document: &Document, found: &mut dyn FnMut(&str, &[Inline])) {
    fn inlines(items: &[Inline], found: &mut dyn FnMut(&str, &[Inline])) {
        for inline in items {
            match inline {
                Inline::Link { url, children, .. } => {
                    found(url, children);
                    inlines(children, found);
                }
                Inline::Emphasis(children)
                | Inline::Strong(children)
                | Inline::Strikethrough(children) => inlines(children, found),
                _ => {}
            }
        }
    }
    fn blocks(items: &[Block], found: &mut dyn FnMut(&str, &[Inline])) {
        for block in items {
            match block {
                Block::Paragraph(content) | Block::Heading { content, .. } => {
                    inlines(content, found);
                }
                Block::BlockQuote(children) => blocks(children, found),
                Block::List { items, .. } => {
                    for item in items {
                        blocks(&item.blocks, found);
                    }
                }
                Block::Table { header, rows, .. } => {
                    for cell in header.iter().chain(rows.iter().flatten()) {
                        inlines(cell, found);
                    }
                }
                Block::CodeBlock { .. } | Block::ThematicBreak => {}
            }
        }
    }
    blocks(&document.blocks, found);
}

/// Runs every pass over `text` and checks what each must keep true. The
/// passes panic by themselves on a slice off a character's boundary.
pub(crate) fn exercise(text: &str) {
    let source = parse_source(text);
    let document = parse_with(text, &known_emoji);
    // The tree is shallow enough to walk and drop by recursion.
    let deepest = depth(&document.blocks);
    assert!(
        deepest <= 2 * matty_markdown::MAX_DEPTH + 4,
        "depth {deepest}"
    );
    // Entities become links over the same words.
    let plain = to_plain(&document);
    assert_eq!(plain, to_plain(&source), "entity links changed the words");
    // An address found in text links where it says, to the web or the app.
    each_link(&document, &mut |url, children| {
        let [Inline::Text(label)] = children else {
            return;
        };
        if url.strip_prefix("http://").unwrap_or(url) == label || url == label {
            let schemes = ["http://", "https://", "ftp://", "mailto:", "mattermost://"];
            let written = schemes.iter().any(|scheme| {
                url.get(..scheme.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(scheme))
            });
            // `<scheme:…>` is an address by CommonMark whatever the scheme.
            assert!(written || text.contains('<'), "{label:?} links to {url:?}");
        }
    });
    let _ = (to_html(&document), tables(&document), tables_tsv(&document));
    for url in web_links(&document) {
        assert!(
            ["http://", "https://", "mailto:"]
                .iter()
                .any(|scheme| url.starts_with(scheme)),
            "{url:?} is not a web address"
        );
    }
    let _ = link_labels(&document);

    // One line: its marks lie in it, in order, on whole characters.
    let (line, spans) = first_line(text);
    assert!(
        !line.contains('\n'),
        "a line break in the first line {line:?}"
    );
    let mut end = 0;
    for span in &spans {
        assert!(
            span.range.start >= end && span.range.start < span.range.end,
            "{spans:?}"
        );
        assert!(
            line.get(span.range.clone()).is_some(),
            "{:?} of {line:?}",
            span.range
        );
        end = span.range.end;
    }

    // The source rewrites, each alone and then as the app chains them.
    let strong = mattermost_strong(text);
    let closed = close_fences_with_trailing_text(text);
    let (unsized_text, sizes) = image_dimensions(text);
    assert!(
        unsized_text.len() <= text.len(),
        "taking sizes out made the text longer"
    );
    for size in &sizes {
        assert!(size.width.is_some() || size.height.is_some());
    }
    let _ = (parse_source(&strong), parse_source(&closed));
    let _ = emoticons_as_emoji_codes(text);
    let linked = link_entities_in_source(text, &known_emoji);
    let _ = parse_source(&linked);
    let marked = mark_words_in_source(text, &["a".into(), "wor*".into(), "é".into(), "x y".into()]);
    let _ = parse_source(&marked);
    let rewritten = rewritten(text);
    let resolved = resolve_channel_links(&rewritten, &display_name);
    let shown = parse_source(&resolved);
    assert!(depth(&shown.blocks) <= 2 * matty_markdown::MAX_DEPTH + 4);
    let marked = mark_words_in_source(&resolved, &["ada".into(), "日本*".into()]);
    let _ = to_plain(&parse_source(&marked));
    let _ = (wide_blocks(text), code_blocks(text), wide_blocks(&resolved));

    // Escaped, a text is words and nothing else.
    let escaped = escape_inline(text);
    let _ = parse(&escaped);

    // A fence made for a text holds it.
    let fence = code_fence(text);
    let mut fences = Fences::new();
    for line in text.lines() {
        fences.code_line(line);
    }
    assert_eq!(fences.is_open(), Fences::open_at_end(text));
    if !text.contains('\r') {
        let fenced = format!("{fence}\n{text}\n{fence}\nafter");
        assert!(
            !Fences::open_at_end(&fenced),
            "{fence} does not hold {text:?}"
        );
    }

    // A comparison gives both versions back.
    let (old, new) = (
        &text[..floor(text, text.len() / 2)],
        &text[floor(text, text.len() / 4)..],
    );
    if let Some(pieces) = word_diff(old, new) {
        let side = |skip: Change| -> String {
            pieces
                .iter()
                .filter(|(change, _)| *change != skip)
                .map(|(_, text)| text.as_str())
                .collect()
        };
        assert_eq!(side(Change::Added), old);
        assert_eq!(side(Change::Removed), new);
    }
}

/// The last character boundary of `text` at or before `at`.
fn floor(text: &str, at: usize) -> usize {
    (0..=at.min(text.len()))
        .rev()
        .find(|&at| text.is_char_boundary(at))
        .unwrap_or(0)
}

fn rounds(default: usize) -> usize {
    std::env::var("ROUNDS")
        .ok()
        .and_then(|rounds| rounds.parse().ok())
        .unwrap_or(default)
}

/// `ROUNDS` sets how many texts; `SEED` where to start, to see one again.
#[test]
fn generated_text_breaks_nothing() {
    let first: u64 = std::env::var("SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(1);
    for seed in first..first + rounds(500) as u64 {
        let mut rng = Rng::new(seed);
        let text = generate(&mut rng, 60);
        if let Err(panic) = std::panic::catch_unwind(|| exercise(&text)) {
            eprintln!("SEED={seed} breaks on {text:?}");
            std::panic::resume_unwind(panic);
        }
    }
}

/// Words, spaces and nothing that Markdown reads: they come out as written.
#[test]
fn plain_words_come_out_as_written() {
    const WORDS: &[&str] = &[
        "a",
        "word",
        "Ada",
        "é",
        "日本語",
        "שלום",
        "x1",
        "e\u{301}",
        "ß",
        "Ω",
    ];
    for seed in 1..=rounds(500) as u64 {
        let mut rng = Rng::new(seed);
        let words: Vec<&str> = (0..rng.below(30) + 1)
            .map(|_| WORDS[rng.below(WORDS.len())])
            .collect();
        let text = words.join(" ");
        assert_eq!(to_plain(&parse(&text)), text);
        assert_eq!(first_line(&text).0, text);
        assert_eq!(
            rewrite_source(&text, true, &|_| false, &|_| None, &|_| None, &[]),
            text
        );
        assert_eq!(mattermost_strong(&text), text);
        assert_eq!(to_plain(&parse(&escape_inline(&text))), text);
    }
}

/// One input that could cost a pass more than its length: `unit` repeated
/// to `len` bytes, between `head` and `tail`.
struct Worst {
    name: &'static str,
    head: &'static str,
    unit: &'static str,
    tail: &'static str,
}

const fn worst(name: &'static str, unit: &'static str) -> Worst {
    Worst {
        name,
        head: "",
        unit,
        tail: "",
    }
}

const WORST: &[Worst] = &[
    worst("open brackets", "["),
    worst("open parentheses", "("),
    worst("close parentheses", ")"),
    worst("brackets pairs", "[]"),
    worst("links never closed", "[a](b"),
    worst("link in link", "[a]("),
    worst("images", "!["),
    worst("images never closed", "![a](b =1x1 "),
    worst("sized images in code", "`a` ![a](b =1x1) "),
    worst("code then images", "`a`![](="),
    worst("stars and underscores", "*_"),
    worst("stars spaced", "* a "),
    worst("strong never closed", "**a "),
    worst("strong spaced", "** a ** b "),
    worst("strong underscores", "__ a "),
    worst("backslashes then strong", "\\\\**"),
    worst("emphasis nest", "*a **b "),
    worst("underscore words", "_a_b"),
    worst("tildes", "~"),
    worst("tilde pairs", "~~a ~b "),
    worst("backticks", "`"),
    worst("backtick runs of growing length", "` `` ``` ```` "),
    worst("backtick words", "`a"),
    worst("angle brackets", "<"),
    worst("tags never closed", "<a "),
    worst("tags", "<b>"),
    worst("comments never closed", "<!--"),
    worst("declarations", "<!a"),
    worst("processing instructions", "<?"),
    worst("cdata", "<![CDATA["),
    worst("ampersands", "&"),
    worst("references", "&amp;"),
    worst("numeric references", "&#x110000;&#0;"),
    worst("references never closed", "&#1234567"),
    worst("colons", ":"),
    worst("emoji codes", ":tada:"),
    worst("unknown emoji codes", ":a:b"),
    worst("emoticons", ":) "),
    worst("emoticons in words", "x-d"),
    worst("ats", "@"),
    worst("mentions", "@a "),
    worst("mention with dots", "@a."),
    worst("mention with colons", "@.a:"),
    worst("emails", "a@b.c "),
    worst("email chain", "a@b."),
    worst("email locals", "a.b-c+d@"),
    worst("hashes", "#"),
    worst("hashtags", "#abc "),
    worst("channels", "~a-"),
    worst("dollars", "$"),
    worst("math", "$a$ $$b "),
    worst("quotes nested", ">"),
    worst("quotes nested and spaced", "> "),
    worst("quote lines", "> a\n"),
    // `- - - ` alone is a rule, so the marks take turns.
    worst("list nest", "- + "),
    worst("list nest of three marks", "* - + "),
    worst("list nest numbered", "1. "),
    worst("list items", "- a\n"),
    worst("list deeper each line", "- a\n  "),
    worst("numbered lines", "a\n3. b\n"),
    worst("numbered lines in quotes", "> a\n> 3. b\n"),
    worst("headings", "# a\n"),
    worst("setext", "a\n=\n"),
    worst("rules", "---\n"),
    worst("pipes", "|"),
    worst("fences opened", "```\n"),
    worst("fences with text after", "``` a\n"),
    worst("tilde fences with text after", "~~~ a\n~~~~ b\n"),
    worst("fences alternate", "```\na\n~~~\n"),
    worst("line ends", "\n"),
    worst("carriage returns", "\r"),
    worst("hard breaks", "a  \n"),
    worst("backslash breaks", "a\\\n"),
    worst("spaces", " "),
    worst("tabs", "\t"),
    worst("urls", "http://a.b "),
    worst("url of dots", "http://a."),
    worst("url schemes", "http://"),
    worst("url parentheses", "http://a(b)) "),
    worst("www", "www."),
    worst("www no host", "\"www.a/"),
    worst("www words", "www.a "),
    worst("mailto", "mailto:"),
    worst("mailto addresses", "\"mailto:a"),
    worst("autolinks in angle brackets", "<http://a>"),
    worst("link references", "[a][b]"),
    worst("link definitions", "[a]: b\n"),
    worst("footnotes", "[^a]"),
    worst("footnote definitions", "[^a]: b\n"),
    worst("task items", "- [ ] a\n"),
    worst("emoji glyphs", "👍🏽"),
    worst("joiners", "👨\u{200d}"),
    worst("symbols no emoji", "™"),
    worst("combining marks", "\u{301}"),
    worst("right to left marks", "\u{202e}a"),
    worst("line separators", "a\u{2028}"),
    worst("nul", "\0"),
    worst("issue keys", "PROJ-1 "),
    worst("issue key prefixes", "PROJ-"),
    worst("key letters", "a"),
    worst("channel links unlabeled", "](matty://channel/a)"),
    worst("channel links", "[~a](matty://channel/a)"),
    worst("channel link labels", "[~"),
    Worst {
        name: "channel targets, one close",
        head: "",
        unit: "](matty://channel/",
        tail: ")",
    },
    Worst {
        name: "www dot then close",
        head: "",
        unit: "\"www.a.?",
        tail: "",
    },
    Worst {
        name: "www dots",
        head: "",
        unit: "'www.a.",
        tail: "",
    },
    worst("marked words", "ada "),
    worst("words", "word "),
    Worst {
        name: "url then parentheses",
        head: "http://a",
        unit: ")",
        tail: "",
    },
    Worst {
        name: "url in parentheses",
        head: "",
        unit: "(",
        tail: "http://a",
    },
    Worst {
        name: "url then references",
        head: "http://a",
        unit: "&a;",
        tail: "",
    },
    Worst {
        name: "url then punctuation",
        head: "http://a",
        unit: ".",
        tail: "",
    },
    Worst {
        name: "one link, many closes",
        head: "[a",
        unit: "]",
        tail: "(b)",
    },
    Worst {
        name: "image then closes",
        head: "![a](b",
        unit: "(",
        tail: ")",
    },
    Worst {
        name: "table row of cells",
        head: "",
        unit: "|a",
        tail: "\n|-|-|\n|b|c|",
    },
    Worst {
        name: "table of many columns",
        head: "|a|b|\n",
        unit: "|-",
        tail: "\n|c|d|",
    },
    Worst {
        name: "table cells with strong",
        head: "|a|\n|-|\n",
        unit: "|** b **",
        tail: "",
    },
    Worst {
        name: "table rows",
        head: "|a|b|\n|-|-|\n",
        unit: "|c|d|\n",
        tail: "",
    },
    Worst {
        name: "one fence, many closes with text",
        head: "```\n",
        unit: "``` a\n",
        tail: "",
    },
    Worst {
        name: "one long fence",
        head: "",
        unit: "`",
        tail: "\na",
    },
    Worst {
        name: "code span never closed",
        head: "`",
        unit: "a ",
        tail: "",
    },
    Worst {
        name: "mention after dashes",
        head: "@",
        unit: "-",
        tail: "",
    },
    Worst {
        name: "html block",
        head: "<div>\n",
        unit: "<b",
        tail: "",
    },
    Worst {
        name: "link title never closed",
        head: "[a](b \"",
        unit: "c ",
        tail: "",
    },
    Worst {
        name: "link destination in angles",
        head: "[a](<",
        unit: "b",
        tail: "",
    },
    Worst {
        name: "definition then uses",
        head: "[a]: b\n\n",
        unit: "[a]",
        tail: "",
    },
    worst("urls and mentions", "http://a.b @a "),
    worst("urls and emoticons", "http://a.b :) "),
    worst("urls and issue keys", "http://a.b PROJ-1 "),
    worst("urls and marked words", "http://a.b ada "),
    worst("emails and channels", "a@b.co ~a "),
    worst("glyphs and mentions", "👍@a "),
    worst("glyphs and emoji codes", "©:tada:"),
    worst("numbered lines, some code", "a\n3. b\nc\n    3. d\n"),
    worst("stars in words", "a**b"),
    worst("stars and words", "a ** b"),
    worst("underscores in words", "a__b"),
    worst("strong in strong", "**a __b "),
    worst("three stars", "***a "),
    worst("link labels in labels", "[a]("),
    worst("images in images", "![a]("),
    worst("link text never closed", "[a"),
    worst("reference labels", "[a]["),
    worst("definitions unfinished", "[a]:"),
    worst("titles never closed", "[a](b \""),
    worst("angle destinations", "[a](<b"),
    worst("escapes", "\\["),
    worst("angle pairs", "<>"),
    worst("closing tags", "</a"),
    worst("tag attributes", "<a b=\"c\" "),
    worst("tildes and words", "~a~~b"),
    worst("math never closed", "$a "),
    worst("braces in math", "${"),
    worst("task boxes", "[ ] "),
    worst("pipes and backticks", "|`"),
    worst("pipes and escapes", "\\|"),
    Worst {
        name: "stars, a word, stars",
        head: "",
        unit: "*",
        tail: "a",
    },
    Worst {
        name: "table rows of one cell",
        head: "|a|b|c|d|e|f|g|h|\n|-|-|-|-|-|-|-|-|\n",
        unit: "|\n",
        tail: "",
    },
    Worst {
        name: "table in a quote",
        head: "> |a|b|\n> |-|-|\n",
        unit: "> |c|d|\n",
        tail: "",
    },
    Worst {
        name: "table in a list",
        head: "- |a|b|\n  |-|-|\n",
        unit: "  |c|d|\n",
        tail: "",
    },
    Worst {
        name: "quote in list in quote",
        head: "",
        unit: "> - ",
        tail: "a",
    },
    Worst {
        name: "list lines indented more",
        head: "",
        unit: " - a\n ",
        tail: "",
    },
    Worst {
        name: "quotes of growing depth",
        head: "",
        unit: ">>>>>>>> a\n",
        tail: "",
    },
    Worst {
        name: "html comment open",
        head: "<!--",
        unit: "a\n",
        tail: "",
    },
    Worst {
        name: "inline link then brackets",
        head: "[a](b)",
        unit: "]",
        tail: "",
    },
];

/// A worst case by name: the text of about a length.
type Shaped = (&'static str, fn(usize) -> String);

/// Worst cases that are not one piece repeated.
const SHAPED: &[Shaped] = &[
    // Each run of backticks a length of its own: none closes another.
    ("backtick runs, each longer", |len| {
        let mut text = String::with_capacity(len + 512);
        let mut run = 1;
        while text.len() < len {
            text.push_str(&"`".repeat(run));
            text.push('a');
            run += 1;
        }
        text
    }),
    // A third each of header, delimiter row and rows of one cell: a table
    // as wide as it is long, where every short row is filled out.
    ("table as wide as it is long", |len| {
        let columns = len / 6;
        format!(
            "{}|\n{}|\n{}",
            "|a".repeat(columns),
            "|-".repeat(columns),
            "|\n".repeat(columns)
        )
    }),
    ("table wide, rows of one cell", |len| {
        let columns = len / 8;
        format!(
            "{}|\n{}|\n{}",
            "|a".repeat(columns),
            "|-".repeat(columns),
            "|b\n".repeat(len / 6)
        )
    }),
    ("mentions, each another", |len| {
        let mut text = String::with_capacity(len + 16);
        let mut number = 0;
        while text.len() < len {
            text.push_str(&format!("@u{number} ~c{number} #tag{number} "));
            number += 1;
        }
        text
    }),
    ("links, each another", |len| {
        let mut text = String::with_capacity(len + 32);
        let mut number = 0;
        while text.len() < len {
            text.push_str(&format!("http://a{number}.b [c](d{number}) "));
            number += 1;
        }
        text
    }),
    ("definitions, each another", |len| {
        let mut text = String::with_capacity(len + 32);
        let mut number = 0;
        while text.len() < len / 2 {
            text.push_str(&format!("[r{number}]: u{number}\n"));
            number += 1;
        }
        text.push('\n');
        while text.len() < len {
            number -= 1;
            text.push_str(&format!("[r{}] ", number % 9000));
        }
        text
    }),
    ("emphasis closed in order", |len| {
        format!(
            "{}a{}",
            "*a _b ".repeat(len / 12),
            " b_ a*".repeat(len / 12)
        )
    }),
    ("image with emphasis nested in it", |len| {
        format!(
            "![{}a{}](b)",
            "*a _b ".repeat(len / 12 - 1),
            " b_ a*".repeat(len / 12 - 1)
        )
    }),
    ("quotes, each line one deeper", |len| {
        let mut text = String::with_capacity(len + 512);
        let mut depth = 1;
        while text.len() < len {
            text.push_str(&">".repeat(depth));
            text.push_str(" a\n");
            depth += 1;
        }
        text
    }),
    ("lists, each line one deeper", |len| {
        let mut text = String::with_capacity(len + 512);
        let mut depth = 0;
        while text.len() < len {
            text.push_str(&" ".repeat(depth * 2));
            text.push_str("- a\n");
            depth += 1;
        }
        text
    }),
];

/// Every worst case by name, as a text of about `len` bytes.
fn worst_cases(len: usize) -> Vec<(&'static str, String)> {
    let repeated = WORST.iter().map(|case| (case.name, case.text(len)));
    let shaped = SHAPED.iter().map(|(name, text)| (*name, text(len)));
    repeated.chain(shaped).collect()
}

impl Worst {
    fn text(&self, len: usize) -> String {
        let room = len.saturating_sub(self.head.len() + self.tail.len());
        let mut text = String::with_capacity(len);
        text.push_str(self.head);
        text.push_str(&self.unit.repeat(room / self.unit.len()));
        text.push_str(self.tail);
        text
    }
}

/// A pass over a text, by name.
type Pass = (&'static str, fn(&str));

/// What the app does with a message, pass by pass, for timing.
const PASSES: &[Pass] = &[
    ("parse", |text| {
        std::hint::black_box(parse_with(text, &known_emoji));
    }),
    ("rewrite", |text| {
        std::hint::black_box(rewritten(text));
    }),
    ("show", |text| {
        let shown = resolve_channel_links(&rewritten(text), &display_name);
        let marked = mark_words_in_source(&shown, &["ada".into(), "wor*".into()]);
        std::hint::black_box(parse_source(&marked));
    }),
    ("first line", |text| {
        std::hint::black_box(first_line(text));
    }),
    ("plain", |text| {
        let document = parse(text);
        std::hint::black_box((to_plain(&document), web_links(&document), tables(&document)));
    }),
    ("blocks", |text| {
        std::hint::black_box((wide_blocks(text), code_blocks(text), image_dimensions(text)));
    }),
    ("diff", |text| {
        std::hint::black_box(word_diff(text, &text[..floor(text, text.len() / 2)]));
    }),
];

/// A pass that once took the square of its input's length, with the
/// input that showed it, as a text of about a length, and the shorter of
/// the two lengths to time it at; the longer is sixteen times that. Each
/// length is where the code before the fix took over a hundred times as
/// long for the longer text, in a debug build, and today's takes
/// milliseconds: measured, not guessed, when the fix was made.
struct Guard {
    name: &'static str,
    pass: fn(&str),
    text: fn(usize) -> String,
    small: usize,
}

const GUARDS: &[Guard] = &[
    // The builder walked its stack of open blocks for every event.
    Guard {
        name: "parse: nested quotes",
        pass: |text| {
            std::hint::black_box(parse_source(text));
        },
        text: |len| ">".repeat(len),
        small: 512,
    },
    Guard {
        name: "parse: nested numbered lists",
        pass: |text| {
            std::hint::black_box(parse_source(text));
        },
        text: |len| "1. ".repeat(len / 3),
        small: 1024,
    },
    // And for every text in an image's description.
    Guard {
        name: "parse: emphasis nested in an image",
        pass: |text| {
            std::hint::black_box(parse_source(text));
        },
        text: |len| {
            let pairs = len / 12;
            format!(
                "![{}a{}](b)",
                "*a _b ".repeat(pairs),
                " b_ a*".repeat(pairs)
            )
        },
        small: 4096,
    },
    // An address's closing parentheses were counted again for each one.
    Guard {
        name: "autolink: an address, then closing parentheses",
        pass: |text| {
            std::hint::black_box(parse_source(text));
        },
        text: |len| format!("http://a{}", ")".repeat(len)),
        small: 256,
    },
    // `www.` with no dotted name read on to the next space every time.
    Guard {
        name: "autolink: www without a dotted name",
        pass: |text| {
            std::hint::black_box(parse_source(text));
        },
        text: |len| "\"www.a/".repeat(len / 7),
        small: 512,
    },
    // `mailto:` looked for its `@` in the rest of the message.
    Guard {
        name: "autolink: mailto without an address",
        pass: |text| {
            std::hint::black_box(parse_source(text));
        },
        text: |len| "\"mailto:a".repeat(len / 9),
        small: 16384,
    },
    // Each split of a fence line read and copied the message again.
    Guard {
        name: "fences: closing fences with text after",
        pass: |text| {
            std::hint::black_box(close_fences_with_trailing_text(text));
        },
        text: |len| "``` a\n".repeat(len / 6),
        small: 256,
    },
    // Each `**` walked every run of the paragraph's text.
    Guard {
        name: "strong: bold never closed",
        pass: |text| {
            std::hint::black_box(mattermost_strong(text));
        },
        text: |len| "**a ".repeat(len / 4),
        small: 1024,
    },
    // Each spaced pair read its whole line, before it and after.
    Guard {
        name: "strong: spaced pairs on one line",
        pass: |text| {
            std::hint::black_box(mattermost_strong(text));
        },
        text: |len| "** a ** b ".repeat(len / 10),
        small: 16384,
    },
    // Each sized image walked every code span before it.
    Guard {
        name: "sizes: images among code spans",
        pass: |text| {
            std::hint::black_box(image_dimensions(text));
        },
        text: |len| "`a` ![a](b =1x1) ".repeat(len / 17),
        small: 8192,
    },
    // A link with no `[~` label searched back to the last one resolved.
    Guard {
        name: "channels: links with no label",
        pass: |text| {
            std::hint::black_box(resolve_channel_links(text, &|_| None));
        },
        text: |len| "](matty://channel/a)".repeat(len / 20),
        small: 2048,
    },
    // Each entity walked every address of its run of text. Emoticons,
    // marked words and issue keys ask the same way.
    Guard {
        name: "entities: addresses and channels",
        pass: |text| {
            std::hint::black_box(link_entities_in_source(text, &|_| false));
        },
        text: |len| "a@b.co ~a ".repeat(len / 10),
        small: 8192,
    },
    // Each glyph walked every entity of its run of text.
    Guard {
        name: "glyphs: emoji glyphs and mentions",
        pass: |text| {
            std::hint::black_box(rewritten(text));
        },
        text: |len| "👍@a ".repeat(len / 8),
        small: 4096,
    },
];

/// Each fix that made a pass read its input once keeps doing so: sixteen
/// times the text takes about sixteen times the processor time, where the
/// code before the fix took over a hundred ([`Growth::squares`]). Nothing
/// here bounds the time itself. `HOSTILE_REPORT=1` prints the times.
#[test]
fn fixed_passes_read_their_input_once() {
    let mut failures = Vec::new();
    for guard in GUARDS {
        let (small, large) = ((guard.text)(guard.small), (guard.text)(guard.small * 16));
        failures.extend(in_line_with_length(guard.name, &guard.pass, &small, &large).err());
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Every worst case at 4 KB and at the longest post a server allows, 64
/// KB, through every pass: none may grow with the square of the length
/// ([`in_line_with_length`]). It takes a minute in a debug build, so it
/// runs in a release build (`cargo test --release -p matty-markdown --test
/// suite hostile::worst`) or with `HOSTILE_LONG=1`; `HOSTILE_CASE=fence`
/// times the cases with that in their name. The guards above are what
/// every run checks.
#[test]
fn worst_cases_take_time_in_line_with_their_length() {
    if !thorough() {
        return;
    }
    let only = std::env::var("HOSTILE_CASE").ok();
    let cases = worst_cases(LONGEST_POST / 16)
        .into_iter()
        .zip(worst_cases(LONGEST_POST));
    let mut failures = Vec::new();
    for ((name, small), (_, large)) in cases {
        if only
            .as_ref()
            .is_some_and(|only| !name.contains(only.as_str()))
        {
            continue;
        }
        for (pass_name, pass) in PASSES {
            let name = format!("{pass_name:<10} {name}");
            failures.extend(in_line_with_length(&name, pass, &small, &large).err());
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A header's first line is one line, also where a text holds line ends:
/// raw HTML over several lines, and inline math.
#[test]
fn the_first_line_is_one_line() {
    assert_eq!(first_line("<div>\nmore **words**").0, "<div>");
    assert_eq!(first_line("<!--\n\nnote\nmore\n-->").0, "<!--");
    assert_eq!(first_line("<div>\rmore\n</div>\n\n**after**").0, "<div>");
    assert_eq!(first_line("$a\nb$ c").0, "a");
}

/// The worst cases are also texts no pass may break on.
#[test]
fn worst_cases_break_nothing() {
    for (name, text) in worst_cases(512) {
        if let Err(panic) = std::panic::catch_unwind(|| exercise(&text)) {
            eprintln!("{name:?} breaks");
            std::panic::resume_unwind(panic);
        }
    }
}
