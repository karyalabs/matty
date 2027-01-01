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

/// `markdown` 1.0.0 panicked on these, which nothing can catch on the web.
/// Now it gives an error, and the message shows as plain text.
#[test]
fn a_mismatch_is_an_error_and_not_a_panic() {
    for text in [
        "- ```x\n1. y",
        "- ```x\n  z\n3. y",
        "- ```x\n    - z\n1. - y\n\n```\n   - z\n``` x",
        "| a | b |\n|--|---|\n| 1 | 2 |\n- > --",
    ] {
        let _ = markdown::to_mdast(text, &markdown::ParseOptions::gfm());
        let source =
            matty_markdown::rewrite_source(text, true, &|_| true, &|_| None, &|_| None, &[]);
        let _ = markdown::to_mdast(&source, &markdown::ParseOptions::gfm());
    }
}
