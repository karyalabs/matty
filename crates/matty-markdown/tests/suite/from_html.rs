//! What a browser or a document editor puts on the clipboard, as the
//! Markdown that goes in a message. Mattermost's own tests of its paste are
//! the first ones; it writes wider list markers.

use matty_markdown::{MAX_DEPTH, markdown_from_html, parse};

fn paste(html: &str) -> String {
    markdown_from_html(html).map_or_else(|| "(plain)".into(), |pasted| pasted.markdown)
}

#[test]
fn formatting_is_kept_as_in_mattermost() {
    for (html, markdown) in [
        (r#"<span style="color: red">a * b</span>"#, "(plain)"),
        ("<p>2 * 3 * 4</p>", "(plain)"),
        (
            r#"<b style="font-weight:normal" id="docs-internal-guid-1"><p>plain <em>emphasized</em> text</p></b>"#,
            "plain *emphasized* text",
        ),
        ("<p>a <del>struck</del> word</p>", "a ~~struck~~ word"),
        ("<p>a <strike>struck</strike> word</p>", "a ~~struck~~ word"),
        (
            "<pre><code class=\"language-js\">const a = 1;\nconsole.log(a);</code></pre>",
            "```js\nconst a = 1;\nconsole.log(a);\n```",
        ),
        (
            r#"<ul><li><input type="checkbox" checked>done</li><li><input type="checkbox">todo</li></ul>"#,
            "- [x] done\n- [ ] todo",
        ),
        (
            r#"<html><body><!--StartFragment--><h2>A heading</h2><!--EndFragment--></body></html>"#,
            "## A heading",
        ),
        (
            "<p>Some <strong>bold</strong> and <em>italic</em> and <code>code</code></p>",
            "Some **bold** and *italic* and `code`",
        ),
        (
            "<ul><li>one</li><li>two<ul><li>nested</li></ul></li></ul>",
            "- one\n- two\n  - nested",
        ),
        ("<ol><li>one</li><li>two</li></ol>", "1. one\n2. two"),
        ("<blockquote><p>a quote</p></blockquote>", "> a quote"),
        (
            "<table><thead><tr><th>a</th><th>b</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table>",
            "| a | b |\n| --- | --- |\n| 1 | 2 |",
        ),
        (
            r#"<p>Go to <a href="https://example.com">the site</a></p>"#,
            "Go to [the site](https://example.com)",
        ),
        (
            r#"<div class="post-code"><span class="post-code__language">Rust</span><div class="hljs"><code>use a ``` fence</code></div></div>"#,
            "````\nuse a ``` fence\n````",
        ),
        (
            r##"<p>A <b>bold</b> <a class="mention-link" href="#" data-hashtag="#tag">#tag</a> in <a class="mention-link" href="/x" data-channel-mention="town-square">~Town Square</a></p>"##,
            "A **bold** #tag in ~town-square",
        ),
        (
            r#"<p>Thanks <b>a lot</b> <span data-mention="ada.lovelace">@Ada Lovelace</span></p>"#,
            "Thanks **a lot** @ada.lovelace",
        ),
        (
            r#"<table class="highlight js-file-line-container"><tr><td class="blob-code"><span>if</span> (1 &gt; 0) {</td></tr><tr><td class="blob-num">&nbsp;</td><td class="blob-code">  go();</td></tr></table>"#,
            "```\nif (1 > 0) {\n  go();\n```",
        ),
    ] {
        assert_eq!(paste(html), markdown, "{html}");
    }
}

#[test]
fn pages_and_documents_read_well() {
    for (html, markdown) in [
        // Spaces stay outside of the marks, and no second one is added.
        ("a<b> bold </b>word", "a **bold** word"),
        ("<b>a</b> <b> </b> c", "**a** c"),
        ("<p>one<br>two <i>three</i></p>", "one\ntwo *three*"),
        ("<strong><b>twice</b></strong>", "**twice**"),
        (
            "<h1>Title</h1>\n<p>One\n  line</p>\n<p>Two</p><hr>",
            "# Title\n\nOne line\n\nTwo\n\n---",
        ),
        // Google Docs: bold is a style, and a nested list stands beside its item.
        (
            r#"<b id="docs-internal-guid-2" style="font-weight:normal;"><ul><li><p><span style="font-weight:700">Plan</span></p></li><ul><li><p><span style="font-weight:400">first</span></p></li></ul><li><p>next</p></li></ul></b>"#,
            "- **Plan**\n  - first\n- next",
        ),
        // A page's look is no emphasis.
        (r#"<span style="font-weight:700">Menu</span>"#, "(plain)"),
        (
            r#"<ol start="3"><li>a<ul><li>b</li></ul></li><li>c</li></ol>"#,
            "3. a\n   - b\n4. c",
        ),
        (
            "<ul><li><p>a</p><p>more</p></li><li>b</li></ul>",
            "- a\n\n  more\n- b",
        ),
        ("<ul><li>a<li>b</ul>", "- a\n- b"),
        // Links that go nowhere outside of their page are their text.
        (
            r##"<p><a href="#top">Top</a> <a href="javascript:x()">run</a> <a href="/docs">docs</a> <b>x</b></p>"##,
            "Top run docs **x**",
        ),
        (
            r#"<a href="https://example.com/a">https://example.com/a</a> <a href="mailto:ada@example.com">ada@example.com</a>"#,
            "https://example.com/a ada@example.com",
        ),
        (
            r#"<a href="https://example.com/a_(b)">a [b]</a>"#,
            r"[a \[b\]](https://example.com/a_%28b%29)",
        ),
        (
            r#"<a href="https://example.com"><div><div>Card</div><div>of two lines</div></div></a>"#,
            "[Card of two lines](https://example.com)",
        ),
        // Words that would read as Markdown stay words; names with a `_` do too.
        (
            "<p><b>a</b> snake_case and *stars* and C:\\dir</p>",
            r"**a** snake\_case and \*stars\* and C:\\dir",
        ),
        ("<p>snake_case <b>a</b></p>", "snake_case **a**"),
        (
            "<p>1. not a list</p><p># nor a heading</p><p><b>x</b></p>",
            "1\\. not a list\n\n\\# nor a heading\n\n**x**",
        ),
        ("<p><b>-1</b> degree</p>", "**-1** degree"),
        // A table that only lays a mail out.
        (
            "<table><tr><td><table><tr><td><p>Hello <b>Ada</b></p></td></tr></table></td></tr></table>",
            "Hello **Ada**",
        ),
        (
            "<table><tr><td>a|b</td><td><b>c</b><br>d</td></tr><tr><td>e</td></tr></table>",
            "| a\\|b | **c** d |\n| --- | --- |\n| e |  |",
        ),
        (
            r#"<p>Hi <img alt="🎉" src="https://example.com/1f389.png"> <img alt="A chart" src="https://example.com/c.png"><img src="data:image/png;base64,AA" alt="inline"></p>"#,
            "Hi 🎉 ![A chart](https://example.com/c.png)inline",
        ),
        ("<div>one</div><div>two <b>x</b></div>", "one\ntwo **x**"),
        (
            "<style>p{color:red}</style><p><b>a</b></p><script>alert('</b>')</script>",
            "**a**",
        ),
        ("<pre>a\n\n  b</pre>", "```\na\n\n  b\n```"),
        ("run <code>a`b</code>", "run `` a`b ``"),
        (
            "<p>&lt;b&gt; &amp;amp; &#8364;&#x41; <b>&copy;</b></p>",
            r"\<b> \&amp; €A **©**",
        ),
    ] {
        assert_eq!(paste(html), markdown, "{html}");
    }
}

#[test]
fn only_what_needs_lines_of_its_own_is_a_block() {
    let block = |html| markdown_from_html(html).map(|pasted| pasted.block);
    assert_eq!(block("a <b>b</b>"), Some(false));
    assert_eq!(block("<p>a <b>b</b></p>"), Some(false));
    assert_eq!(block("<p>a</p><p><b>b</b></p>"), Some(true));
    assert_eq!(block("<ul><li>a</li></ul>"), Some(true));
}

/// Nothing a page holds makes it panic, take long or nest without end.
#[test]
fn broken_and_hostile_html_is_read() {
    for html in [
        "<",
        "</",
        "<>",
        "</>",
        "<b",
        "<a href=",
        "<a href=\"",
        "<a href='x",
        "<!--",
        "<!",
        "&#",
        "&#x110000;",
        "&#0;",
        "<b/>",
        "<td>",
        "</b></b>",
        "<li>a",
        "<tr><td><b>x",
        "<pre>",
        "<script>",
        "<é é=é>é</é>",
        "<a =>x</a>",
        "<input",
        "<ul><ul><ul><li>x",
    ] {
        let _ = markdown_from_html(html);
    }
    let started = std::time::Instant::now();
    for piece in [
        "<b>",
        "<ul><li>",
        "<div>",
        "<blockquote>",
        "<table><tr><td>",
        "<a href='https://a.example'>",
        "<",
        "&",
        "</b>",
        "<!--",
        "<b>x</b>",
        "<p>x",
        "<li>x",
        "*x_ ",
        "<br>",
        "<svg>",
        "<a b",
        "`",
        "<script></",
        "<i> </i>",
    ] {
        let html = piece.repeat(40_000);
        if let Some(pasted) = markdown_from_html(&html) {
            assert!(pasted.markdown.len() < html.len() * 8, "{piece}");
        }
    }
    assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());
    let deep = format!("{}x", "<blockquote><b>".repeat(MAX_DEPTH * 4));
    parse(&paste(&deep));
}
