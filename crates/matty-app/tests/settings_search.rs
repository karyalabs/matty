//! Settings search finds what people call things: a font, a theme, the
//! 24-hour clock, telemetry, the toolbar, dark mode, a language or a key,
//! each under the page and card that keeps it.
#![allow(clippy::unwrap_used)]

use gpui_kit::{AnyView, IntoElement, Render, TestAppContext, VisualTestContext};
use matty_app::{actions, test_support};

struct Root(AnyView);

impl Render for Root {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        self.0.clone()
    }
}

#[gpui_kit::test]
fn a_search_finds_what_a_person_means(cx: &mut TestAppContext) {
    cx.update(|cx| {
        test_support::init(cx);
        matty_app::preview::set("1".into());
    });
    let window = cx.add_window(|window, cx| Root(test_support::main_window(window, cx)));
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let cx = &mut cx;
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1400.)));
    let mut missing = Vec::new();
    for (query, found) in [
        ("font", "Interface and messages"),
        ("theme", "New theme from Graphite"),
        ("24", "24-hour"),
        ("telemetry", "Anonymous usage count"),
        ("toolbar", "Formatting bar"),
        ("dark", "System"),
        ("language", "Check spelling"),
    ] {
        let labels = search(query, cx);
        if !labels.iter().any(|label| label.starts_with(found)) {
            missing.push(format!("{query:?} does not find {found:?}: {labels:?}"));
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
    assert!(
        search("no such setting", cx).len() < search("font", cx).len(),
        "words nothing has find nothing"
    );
}

/// The labels of what Settings shows for `query`.
fn search(query: &str, cx: &mut VisualTestContext) -> Vec<String> {
    use gpui_kit::test::TestQueryExt as _;
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    };
    draw(cx);
    let behind: Vec<String> = labels(cx);
    cx.dispatch_action(actions::OpenSettings);
    draw(cx);
    let field = cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .find(|element| element.label() == Some("Search settings"))
            .unwrap()
            .bounds()
            .center()
    });
    cx.simulate_click(field, gpui_kit::Modifiers::none());
    cx.simulate_input(query);
    draw(cx);
    let found = labels(cx);
    // Escape clears the search, then closes.
    for _ in 0..2 {
        cx.simulate_keystrokes("escape");
        draw(cx);
    }
    let mut behind = behind;
    found
        .into_iter()
        .filter(
            |label| match behind.iter().position(|other| other == label) {
                Some(at) => {
                    behind.remove(at);
                    false
                }
                None => true,
            },
        )
        .collect()
}

fn labels(cx: &mut VisualTestContext) -> Vec<String> {
    use gpui_kit::test::TestQueryExt as _;
    cx.update(|window, _| {
        window
            .elements()
            .iter()
            .filter_map(|element| element.label().map(str::to_owned))
            .collect()
    })
}
