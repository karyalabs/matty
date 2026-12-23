//! The app's own items on Linux and Windows, which draw no menu bar: the
//! account menu has Settings with its key and Help, whose About Matty opens
//! a dialog whose Copy button copies this build's and every server's
//! details (the command palette opens it too), and Quit Matty quits, from
//! the server menu, from Ctrl+Q and from the command palette, also while "Keep running
//! when closed" keeps Matty running after its window closes.
#![cfg(not(target_os = "macos"))]

use crate::common::{self, Drive};
use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{MouseButton, VisualTestContext};

/// Opens the account menu and rests the pointer on its Help.
fn open_account_help(cx: &mut VisualTestContext) {
    // The footer's account button, below any message author of that name.
    let accounts = cx.all("Arya, online");
    let places = accounts.iter().map(|account| account.bounds().center());
    let account = places.max_by(|a, b| a.y.partial_cmp(&b.y).unwrap());
    cx.mouse(account.expect("the account button"), MouseButton::Left);
    let help = cx.center("Help");
    cx.rest_at(help);
}

/// The main window over the preview's three servers, with a count of the
/// Quit actions that reach the app instead of quitting the test.
fn open(cx: &mut gpui_kit::TestAppContext) -> (VisualTestContext, Rc<Cell<usize>>) {
    let quits = Rc::new(Cell::new(0));
    let count = quits.clone();
    cx.update(|cx| {
        cx.on_action(move |_: &matty_app::menu::Quit, _| count.set(count.get() + 1));
    });
    (common::main_window(cx, "servers"), quits)
}

#[gpui_kit::test]
fn the_account_menu_opens_about_matty_and_copies_its_details(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, _) = open(cx);
    // The server menu keeps to servers and Quit.
    cx.click_item("Matty Community");
    let drawn = cx.labels();
    let has = |drawn: &[String], label: &str| drawn.iter().any(|l| l.starts_with(label));
    assert!(has(&drawn, "Quit Matty"), "{drawn:?}");
    for moved in ["About Matty", "Settings\u{2026}"] {
        assert!(!has(&drawn, moved), "{moved} is still there: {drawn:?}");
    }
    assert!(!drawn.iter().any(|label| label == "Help"), "{drawn:?}");
    cx.press("escape");

    open_account_help(&mut cx);
    let drawn = cx.labels();
    for expected in [
        "Settings\u{2026}",
        "Keyboard shortcuts",
        "Report a problem with Matty",
        "Open logs folder",
        "About Matty\u{2026}",
    ] {
        assert!(has(&drawn, expected), "no {expected}: {drawn:?}");
    }
    // The preview updates nothing itself, as a package manager's build.
    assert!(!has(&drawn, "Check for updates"));

    cx.click_item("About Matty\u{2026}");
    let drawn = cx.labels();
    assert!(
        drawn.iter().any(|label| label == "Copy details"),
        "no About dialog: {drawn:?}"
    );
    cx.click_item("Copy details");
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
    let drawn = cx.labels();
    assert!(drawn.iter().any(|label| label == "Copied"), "{drawn:?}");

    // The command palette opens it too.
    cx.click_item("Close");
    cx.press("ctrl-shift-p");
    cx.write("About Matty");
    cx.press("enter");
    let drawn = cx.labels();
    assert!(
        drawn.iter().any(|label| label == "Copy details"),
        "the palette did not open About Matty: {drawn:?}"
    );
}

#[gpui_kit::test]
fn quit_matty_quits_from_the_menu_the_keys_and_the_palette(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, quits) = open(cx);
    // "Keep running when closed" sends a closed window to the tray; Quit
    // still quits.
    let sent_to_tray = cx.update(|_, cx| matty_app::test_support::tray_up(cx));

    cx.click_item("Matty Community");
    cx.click_item("Quit Matty");
    assert_eq!(quits.get(), 1, "the menu's Quit Matty did not quit");

    cx.press("ctrl-q");
    assert_eq!(quits.get(), 2, "Ctrl+Q did not quit");

    cx.press("ctrl-shift-p");
    cx.write("Quit Matty");
    cx.press("enter");
    assert_eq!(quits.get(), 3, "the palette's Quit Matty did not quit");
    assert_eq!(sent_to_tray.get(), 0);
}
