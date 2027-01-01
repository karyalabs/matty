//! `rewrite_source` output read by the parser the message view uses
//! (`markdown`, through gpuicn), which must see the blocks Mattermost shows
//! and never a `\` the source did not have.

use markdown::mdast::Node;

/// The view's parse options (gpuicn's `MarkdownExtensions::parse_options`).
fn view_parse(source: &str) -> Node {
    let mut options = markdown::ParseOptions::gfm();
    options.constructs.math_text = true;
    options.constructs.math_flow = true;
    markdown::to_mdast(source, &options).expect("parses")
}

/// The blocks of `node`, and line breaks as `/`: `p(Steps:/) ol3(...)`.
fn outline(node: &Node, out: &mut String) {
    let children = |node: &Node, out: &mut String| {
        for child in node.children().into_iter().flatten() {
            outline(child, out);
        }
    };
    let space = |out: &mut String| {
        if !out.is_empty() && !out.ends_with(['(', '/', ' ']) {
            out.push(' ');
        }
    };
    let block = |name: &str, node: &Node, out: &mut String| {
        space(out);
        out.push_str(name);
        out.push('(');
        children(node, out);
        out.push(')');
    };
    match node {
        Node::Root(_) | Node::ListItem(_) => children(node, out),
        Node::Paragraph(_) => block("p", node, out),
        Node::Blockquote(_) => block("quote", node, out),
        Node::List(list) => match list.start {
            Some(start) => block(&format!("ol{start}"), node, out),
            None => block("ul", node, out),
        },
        Node::Code(code) => {
            space(out);
            out.push_str(&format!("code({})", code.value));
        }
        Node::Break(_) => out.push('/'),
        Node::Text(text) => out.push_str(&text.value),
        Node::Link(_) => block("link", node, out),
        Node::Strong(_) => block("b", node, out),
        Node::Delete(_) => block("s", node, out),
        Node::Heading(_) => block("h", node, out),
        Node::Table(_) => block("table", node, out),
        Node::TableRow(_) => block("row", node, out),
        _ => children(node, out),
    }
}

/// A message's source as `matty-app`'s `body_source` rewrites it.
fn rewrite(text: &str) -> String {
    let tada = |name: &str| name == "tada";
    matty_markdown::rewrite_source(text, true, &tada, &|_| None, &|_| None, &[])
}

fn read(text: &str) -> String {
    let mut out = String::new();
    outline(&view_parse(&rewrite(text)), &mut out);
    out
}

#[test]
fn messages_read_as_mattermost_shows_them() {
    for (text, shown) in [
        ("Steps:\n1. Open\n2. Save", "p(Steps:) ol1(p(Open) p(Save))"),
        ("Steps:\n3. Open\n4. Save", "p(Steps:) ol3(p(Open) p(Save))"),
        (
            "Steps:\n\n3. Open\n4. Save",
            "p(Steps:) ol3(p(Open) p(Save))",
        ),
        ("Steps:\n- milk\n- eggs", "p(Steps:) ul(p(milk) p(eggs))"),
        ("Steps:\n* milk\n* eggs", "p(Steps:) ul(p(milk) p(eggs))"),
        ("Steps:\n```\nx\ny\n```", "p(Steps:) code(x\ny)"),
        ("> Steps:\n> 3. Open", "quote(p(Steps:) ol3(p(Open)))"),
        ("> quoted\n> lines\nafter", "quote(p(quoted/lines/after))"),
        ("one\ntwo\nthree", "p(one/two/three)"),
        ("Steps:\n3) Open\n4) Save", "p(Steps:/3) Open/4) Save)"),
        ("Steps:\n    3. Open", "p(Steps:/3. Open)"),
        (
            "Links:\nhttps://example.com/a\nhttps://example.com/b",
            "p(Links:/link(https://example.com/a)/link(https://example.com/b))",
        ),
        (
            "see www.example.com\nnext",
            "p(see link(www.example.com)/next)",
        ),
    ] {
        assert_eq!(read(text), shown, "{text:?}");
    }
}

#[test]
fn no_backslash_shows_that_was_not_typed() {
    fn texts(node: &Node, out: &mut Vec<String>) {
        if let Node::Text(text) = node {
            out.push(text.value.clone());
        }
        for child in node.children().into_iter().flatten() {
            texts(child, out);
        }
    }
    let firsts = [
        "Steps:",
        "- item",
        "> quote",
        "1. item",
        "**Steps:**",
        "see https://a.example/x",
    ];
    let markers = [
        "1.",
        "3.",
        "10.",
        "3)",
        "-",
        "*",
        ">",
        "https://b.example/y",
    ];
    for first in firsts {
        for marker in markers {
            for indent in ["", "  ", "    "] {
                for newline in ["\n", "\r\n"] {
                    let text = format!(
                        "{first}{newline}{indent}{marker} one{newline}{indent}{marker} two"
                    );
                    let mut found = Vec::new();
                    texts(&view_parse(&rewrite(&text)), &mut found);
                    assert!(
                        found.iter().all(|text| !text.contains('\\')),
                        "{text:?} shows {found:?}"
                    );
                }
            }
        }
    }
}

/// A fence of four backticks or tildes, as people write to show code that
/// has fences, holds ``` lines as code, and nothing inside it is rewritten:
/// mentions, emoji, links and sized images stay as typed.
#[test]
fn a_long_fence_holds_shorter_ones_as_code() {
    let inner =
        "```rust\nlet x = 1;\n```\n@ana :tada: ~town-square #release ![a](a.png =10x10) **b**";
    for (text, shown) in [
        (
            format!("Write it like this:\n````\n{inner}\n````\nthen send"),
            format!("p(Write it like this:) code({inner}) p(then send)"),
        ),
        (
            format!("~~~~\n{inner}\n~~~\n~~~~"),
            format!("code({inner}\n~~~)"),
        ),
        // ``` cannot close ````: CommonMark runs the block to the end.
        ("````\na\n```\nb".to_owned(), "code(a\n```\nb)".to_owned()),
    ] {
        assert_eq!(read(&text), shown, "{text:?}");
    }
}

/// The blocks Mattermost's own web app makes of these, read off its page:
/// its parser differs from CommonMark in where a list ends and what nests.
#[test]
fn lists_end_and_nest_as_in_mattermost() {
    for (text, shown) in [
        ("- a\n- b\nThanks", "ul(p(a) p(b)) p(Thanks)"),
        ("- a\n  more", "ul(p(a/more))"),
        ("- a\n more", "ul(p(a/more))"),
        ("1. a\nthen\n2. b", "ol1(p(a)) p(then) ol2(p(b))"),
        ("- a\n**b**", "ul(p(a)) p(b(b))"),
        ("1. a\n  - b\n  - c\n2. d", "ol1(p(a) ul(p(b) p(c)) p(d))"),
        ("1. a\n - b\n2. c", "ol1(p(a) ul(p(b)) p(c))"),
        ("10. a\n   - b\n11. c", "ol10(p(a) ul(p(b)) p(c))"),
        ("1. a\n 1. b\n 2. c\n2. d", "ol1(p(a) ol1(p(b) p(c)) p(d))"),
        (
            "- a\n - b\n  - c\n   - d",
            "ul(p(a) ul(p(b) p(c) ul(p(d))))",
        ),
        ("- a\n    - b\n    - c", "ul(p(a) ul(p(b) p(c)))"),
        ("- a\n   1. b\n   2. c", "ul(p(a) ol1(p(b) p(c)))"),
        ("   1. a\n   2. b", "ol1(p(a) p(b))"),
        (
            "1. a\n  ```\n  x\n    y\n  ```\n2. b",
            "ol1(p(a) code(x\n  y) p(b))",
        ),
        ("- ```\nx\n```\n- b", "ul(code(x) p(b))"),
        (
            "| a | b |\n|--|--|\n| 1 | 2 |\nend",
            "table(row(ab) row(12)) p(end)",
        ),
        // Code is left alone.
        (
            "```\n- a\n - b\n> c\n1) d\n#\n```",
            "code(- a\n - b\n> c\n1) d\n#)",
        ),
    ] {
        assert_eq!(read(text), shown, "{text:?}");
    }
}

/// What only CommonMark reads as markup shows as it was typed.
#[test]
fn nothing_typed_goes_missing() {
    for (text, shown) in [
        ("-", "p(-)"),
        ("#", "p(#)"),
        (">", "p(>)"),
        ("8)", "p(8))"),
        ("a\n-", "p(a/-)"),
        ("1) a\n2) b", "p(1) a/2) b)"),
        ("- 1) a", "ul(p(1) a))"),
        ("# #1 thing", "h(#1 thing)"),
        ("~5 to 10~", "p(~5 to 10~)"),
        ("~~5~~", "p(s(5))"),
        ("[todo]: call", "p([todo]: call)"),
        ("C:\\dir\\\nx", "p(C:\\dir\\/x)"),
        ("```npm i", "p(```npm i)"),
        ("- ```npm i", "ul(p(```npm i))"),
        ("```one\ntwo```", "code(one\ntwo)"),
        ("```one\ntwo``` three", "code(one\ntwo) p(three)"),
        ("```js\none```", "code(one)"),
        ("```\none", "code(one)"),
    ] {
        assert_eq!(read(text), shown, "{text:?}");
    }
}

#[test]
fn bold_may_touch_a_word() {
    for (text, shown) in [
        ("**Note:**read", "p(b(Note:)read)"),
        ("- **Note:**read", "ul(p(b(Note:)read))"),
        ("see**(here)**", "p(see b((here)))"),
        ("**a:**b and **c**", "p(b(a:)b and b(c))"),
        ("**a:**b @ana", "p(b(a:)b link(@ana))"),
        (
            "**Docs:**https://a.example",
            "p(b(Docs:) link(https://a.example))",
        ),
    ] {
        assert_eq!(read(text), shown, "{text:?}");
    }
}

#[test]
fn a_link_after_any_mark_stays_whole() {
    assert_eq!(
        read("Docs:https://a.example/#setup"),
        "p(Docs: link(https://a.example/#setup))"
    );
}

/// `markdown` 1.0.0 panicked on these, which nothing can catch on the web:
/// the whole app stopped for everyone who saw the message.
#[test]
fn lists_with_an_open_code_block_are_read() {
    for text in [
        "- ```x\n1. y",
        "- ```x\n  z\n3. y",
        "- ```x\n    - z\n1. - y\n\n```\n   - z\n``` x",
        "| a | b |\n|--|---|\n| 1 | 2 |\n- > --",
    ] {
        read(text);
        // Nor does text that wasn't rewritten stop it.
        let _ = markdown::to_mdast(text, &markdown::ParseOptions::gfm());
    }
}
