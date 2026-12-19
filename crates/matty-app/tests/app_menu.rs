//! The app's own items in the sidebar's server menu, for Linux and Windows,
//! which draw no menu bar: About Matty opens a dialog whose Copy button
//! copies this build's and every server's details, the command palette
//! and the account menu's Help open it too, and Quit Matty quits, from the
//! menu, from Ctrl+Q and from the command palette, also while "Keep running
//! when closed" keeps Matty running after its window closes.
#![allow(clippy::unwrap_used)]
#![cfg(not(target_os = "macos"))]

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{AnyView, IntoElement, Modifiers, Render, VisualTestContext};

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

fn labels(cx: &mut VisualTestContext) -> Vec<(String, gpui_kit::Point<gpui_kit::Pixels>)> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .iter()
            .filter_map(|element| {
                let label = element.label()?.to_string();
                Some((label, element.bounds().center()))
            })
            .collect()
    })
}

/// Clicks the element labelled `label`, or else the first whose label
/// starts with it (a menu item's label goes on with its shortcut).
fn click(cx: &mut VisualTestContext, label: &str) {
    let drawn = labels(cx);
    let (_, at) = drawn
        .iter()
        .find(|(drawn, _)| drawn == label)
        .or_else(|| drawn.iter().find(|(drawn, _)| drawn.starts_with(label)))
        .unwrap_or_else(|| panic!("{label:?} did not draw: {drawn:?}"))
        .clone();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

/// The main window over the preview's three servers, with a count of the
/// Quit actions that reach the app instead of quitting the test.
fn open(cx: &mut gpui_kit::TestAppContext) -> (VisualTestContext, Rc<Cell<usize>>) {
    // Its own test binary, so turning the fixtures on touches nothing else.
    matty_app::preview::set("servers".into());
    cx.update(matty_app::test_support::init);
    let quits = Rc::new(Cell::new(0));
    let count = quits.clone();
    cx.update(|cx| {
        cx.on_action(move |_: &matty_app::menu::Quit, _| count.set(count.get() + 1));
    });
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    (cx, quits)
}

#[gpui_kit::test]
fn the_server_menu_opens_about_matty_and_copies_its_details(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, _) = open(cx);
    click(&mut cx, "Matty Community");
    let drawn: Vec<String> = labels(&mut cx).into_iter().map(|(l, _)| l).collect();
    for expected in [
        "About Matty\u{2026}",
        "Settings\u{2026}",
        "Help",
        "Quit Matty",
    ] {
        assert!(
            drawn.iter().any(|label| label.starts_with(expected)),
            "{expected} did not draw: {drawn:?}"
        );
    }
    // Help holds the rest, once the pointer rests on it.
    let (_, help) = labels(&mut cx)
        .into_iter()
        .find(|(label, _)| label == "Help")
        .unwrap_or_else(|| panic!("no Help: {drawn:?}"));
    cx.simulate_mouse_move(help, None, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    let drawn: Vec<String> = labels(&mut cx).into_iter().map(|(l, _)| l).collect();
    for expected in ["Keyboard shortcuts", "Open logs folder", "Report a problem"] {
        assert!(
            drawn.iter().any(|label| label.starts_with(expected)),
            "{expected} did not draw under Help: {drawn:?}"
        );
    }
    // The preview updates nothing itself, as a package manager's build.
    assert!(
        !drawn
            .iter()
            .any(|label| label.starts_with("Check for updates"))
    );

    click(&mut cx, "About Matty\u{2026}");
    let drawn: Vec<String> = labels(&mut cx).into_iter().map(|(l, _)| l).collect();
    assert!(
        drawn.iter().any(|label| label == "Copy details"),
        "no About dialog: {drawn:?}"
    );
    click(&mut cx, "Copy details");
    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default();
    let expected_start = format!("Matty\nVersion: {}\n", matty_app::VERSION);
    assert!(copied.starts_with(&expected_start), "{copied}");
    for server in [
        "\n\nMatty Community\nServer: https://community.matty.example\nMattermost version: 10.11.4\n",
        "\n\nAcme Corp\nServer: https://chat.acme.example\nMattermost version: 10.5.14\n\
         Edition: Enterprise Edition\nPlan: Professional\nLicensed to: Acme Corp\n",
        "\n\nchat.example.org\nServer: https://chat.example.org\n",
    ] {
        assert!(copied.contains(server), "{server:?} missing from {copied}");
    }
    assert!(copied.contains("\nSystem: "), "{copied}");
    let drawn: Vec<String> = labels(&mut cx).into_iter().map(|(l, _)| l).collect();
    assert!(drawn.iter().any(|label| label == "Copied"), "{drawn:?}");

    // The command palette opens it too.
    click(&mut cx, "Close");
    cx.simulate_keystrokes("ctrl-shift-p");
    cx.run_until_parked();
    cx.simulate_input("About Matty");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let drawn: Vec<String> = labels(&mut cx).into_iter().map(|(l, _)| l).collect();
    assert!(
        drawn.iter().any(|label| label == "Copy details"),
        "the palette did not open About Matty: {drawn:?}"
    );

    // So does the account menu's Help, under the same name.
    click(&mut cx, "Close");
    let drawn = labels(&mut cx);
    // The footer's account button, below any message author of that name.
    let (_, account) = drawn
        .iter()
        .filter(|(label, _)| label == "Arya, online")
        .max_by(|a, b| a.1.y.partial_cmp(&b.1.y).unwrap())
        .unwrap_or_else(|| panic!("no account button: {drawn:?}"))
        .clone();
    cx.simulate_click(account, Modifiers::none());
    cx.run_until_parked();
    // Help opens its submenu once the pointer rests on it.
    let drawn = labels(&mut cx);
    let (_, help) = drawn
        .iter()
        .find(|(label, _)| label == "Help")
        .unwrap_or_else(|| panic!("no Help: {drawn:?}"))
        .clone();
    cx.simulate_mouse_move(help, None, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    labels(&mut cx);
    click(&mut cx, "About Matty\u{2026}");
    let drawn: Vec<String> = labels(&mut cx).into_iter().map(|(l, _)| l).collect();
    assert!(
        drawn.iter().any(|label| label == "Copy details"),
        "Help did not open About Matty: {drawn:?}"
    );
}

#[gpui_kit::test]
fn quit_matty_quits_from_the_menu_the_keys_and_the_palette(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, quits) = open(cx);
    // "Keep running when closed" sends a closed window to the tray; Quit
    // still quits.
    let sent_to_tray = cx.update(|_, cx| matty_app::test_support::tray_up(cx));

    click(&mut cx, "Matty Community");
    click(&mut cx, "Quit Matty");
    assert_eq!(quits.get(), 1, "the menu's Quit Matty did not quit");

    cx.simulate_keystrokes("ctrl-q");
    cx.run_until_parked();
    assert_eq!(quits.get(), 2, "Ctrl+Q did not quit");

    cx.simulate_keystrokes("ctrl-shift-p");
    cx.run_until_parked();
    cx.simulate_input("Quit Matty");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(quits.get(), 3, "the palette's Quit Matty did not quit");
    assert_eq!(sent_to_tray.get(), 0);
}
