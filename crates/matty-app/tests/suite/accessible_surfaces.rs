//! The surfaces added since the main window's audit (#217) name every
//! control too: pop-out windows, split view, the dialogs and panes the
//! shortcuts open, the bookmarks bar, and urgent posts that ask for an
//! acknowledgement.
//!
//! The main window opens over the preview's priority fixtures, which add
//! an urgent post asking for acknowledgements to #general beside its
//! bookmarks bar. Each surface opens in turn, shows a control only it
//! draws, and gpuicn's audit lists the interactive elements of every open
//! window that have no name. What a screen reader then says on each
//! platform still takes a manual pass: `docs/journeys/m2-screen-readers.md`.

use crate::common::{
    self, Drive,
    reader::{self, Tree},
};
use gpui_kit::{Action, AppContext as _, VisualTestContext};
use matty_app::actions;

/// Audits every open window once `surface` shows, which it does when one
/// of them draws `expected`.
fn audit(cx: &mut VisualTestContext, surface: &str, expected: &str, failures: &mut Vec<String>) {
    cx.run_until_parked();
    let mut shown = false;
    for window in cx.update(|_, cx| cx.windows()) {
        let (labels, unnamed) = cx
            .update_window(window, |_, window, cx| {
                use gpui_kit::test::TestQueryExt as _;
                window.draw(cx).clear(cx);
                let labels: Vec<String> = window
                    .elements()
                    .into_iter()
                    .filter_map(|element| element.label().map(|label| label.to_string()))
                    .collect();
                let unnamed: Vec<String> = gpuicn::audit::unnamed_controls(window)
                    .iter()
                    .map(gpuicn::audit::element_path)
                    .collect();
                (labels, unnamed)
            })
            .unwrap();
        shown |= labels.iter().any(|label| label == expected);
        failures.extend(unnamed.into_iter().map(|path| format!("{surface}: {path}")));
        let mut cx = VisualTestContext::from_window(window, cx);
        let tree = reader::tree(&mut cx);
        failures.extend(unusable(&tree).map(|what| format!("{surface}: {what}")));
    }
    assert!(shown, "{surface} did not open: nothing drew {expected:?}");
}

/// What a screen reader can't use of `tree`, the tree the platform is given:
/// a control or a dialog with no name in it, and a control it can't press.
fn unusable(tree: &Tree) -> impl Iterator<Item = String> {
    let nodes = tree.reached().into_iter();
    nodes.filter_map(|node| {
        let pressed = match node.role() {
            "Dialog" | "AlertDialog" => return node.label().is_empty().then(|| node.text()),
            "Button" | "CheckBox" | "Link" | "ListBoxOption" | "MenuItem" | "MenuItemCheckBox"
            | "MenuItemRadio" | "RadioButton" | "Switch" | "Tab" => node.does("Click"),
            "ComboBox" | "MultilineTextInput" | "PasswordInput" | "TextInput" => {
                node.does("SetValue") || node.does("Click")
            }
            _ => return None,
        };
        let pressed = pressed || node.is("disabled") || node.is_chosen_radio();
        (node.label().is_empty() || !pressed).then(|| node.text())
    })
}

#[gpui_kit::test]
fn the_new_surfaces_have_no_unnamed_controls(cx: &mut gpui_kit::TestAppContext) {
    let (_, mut cx) = common::active_view(cx, "priority");
    // Tall enough that the urgent post draws above the latest ones.
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(3000.)));
    let mut failures = Vec::new();

    audit(&mut cx, "Bookmarks bar", "Add a bookmark", &mut failures);
    audit(&mut cx, "Acknowledge bar", "Acknowledge", &mut failures);

    // The menus and pickers on those, and on a post.
    let menus = [
        ("Bookmark actions", "Bookmark actions", "Add a link\u{2026}"),
        (
            "Priority picker",
            "Message priority",
            "Request acknowledgement",
        ),
        ("Post menu", "More actions", "Copy link"),
    ];
    for (surface, opener, expected) in menus {
        if opener == "More actions" {
            // A post draws its actions while the mouse is over it.
            let at = cx.center("Acknowledge");
            cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::none());
        }
        cx.click(opener);
        audit(&mut cx, surface, expected, &mut failures);
        cx.press("escape");
    }

    // The composer's formatting bar (#219), and its preview of a message
    // with a link in it. The preview draws no controls of its own, so its
    // audit covers the composer around it.
    audit(&mut cx, "Formatting bar", "Numbered list", &mut failures);
    cx.dispatch_action(actions::FocusComposer);
    cx.run_until_parked();
    cx.write("See **the plan** at https://example.com/plan");
    // Preview is in the menu behind "…".
    cx.click("More formatting options");
    audit(
        &mut cx,
        "More formatting options",
        "Preview message",
        &mut failures,
    );
    cx.click("Preview message");
    audit(&mut cx, "Message preview", "Preview", &mut failures);
    cx.click("More formatting options");
    cx.click("Preview message");
    cx.click("Hide formatting");
    audit(
        &mut cx,
        "Hidden formatting bar",
        "Show formatting",
        &mut failures,
    );
    cx.click("Show formatting");
    cx.dispatch_action(actions::FocusComposer);
    cx.press("secondary-a backspace");

    let surfaces: [(&str, &str, Box<dyn Action>); 10] = [
        (
            "Quick switcher",
            "Search commands",
            Box::new(actions::QuickSwitcher),
        ),
        (
            "Browse channels",
            "Search channels",
            Box::new(actions::BrowseChannels),
        ),
        (
            "Create channel",
            "Name (required)",
            Box::new(actions::CreateChannel),
        ),
        (
            "Direct messages",
            "Search people",
            Box::new(actions::DirectMessagesMenu),
        ),
        ("Search", "Search messages", Box::new(actions::Search)),
        (
            "Channel info",
            "Leave channel",
            Box::new(actions::ChannelInfo),
        ),
        (
            "Recent mentions",
            "No bots",
            Box::new(actions::RecentMentions),
        ),
        (
            "Saved messages",
            "Copy as checklist",
            Box::new(actions::SavedMessages),
        ),
        (
            "Settings",
            "Search settings",
            Box::new(actions::OpenSettings),
        ),
        (
            "Settings > Keyboard",
            "Keyboard, current destination",
            Box::new(actions::ShowShortcuts),
        ),
    ];
    for (surface, expected, action) in surfaces {
        cx.update(|window, cx| window.dispatch_action(action, cx));
        audit(&mut cx, surface, expected, &mut failures);
        cx.press("escape");
    }

    // Channel info's own surfaces (#208): Add members and its files.
    cx.dispatch_action(actions::ChannelInfo);
    // The transcript introduction also offers Add members. Target Channel info.
    let add = cx.last("Add members");
    cx.simulate_click(add, gpui_kit::Modifiers::none());
    audit(&mut cx, "Add members", "Search people", &mut failures);
    cx.press("escape");
    // Escape closed the pane with the dialog.
    cx.dispatch_action(actions::ChannelInfo);
    cx.click("Files");
    audit(&mut cx, "Channel files", "Back", &mut failures);
    cx.dispatch_action(actions::CloseRightPane);
    cx.run_until_parked();

    // The account menu and what it opens (#212). Message avatars share its
    // name; the sidebar footer draws last.
    cx.click_last("Arya, online");
    audit(
        &mut cx,
        "Account menu",
        "Edit profile\u{2026}",
        &mut failures,
    );
    cx.click("Edit profile\u{2026}");
    audit(&mut cx, "Edit profile", "Username", &mut failures);
    cx.press("escape");

    cx.dispatch_action(actions::OpenInSplitView);
    audit(&mut cx, "Split view", "Resize split view", &mut failures);
    cx.dispatch_action(actions::ClosePane);
    cx.run_until_parked();

    let before = cx.update(|_, cx| cx.windows().len());
    cx.dispatch_action(actions::OpenInNewWindow);
    cx.run_until_parked();
    let after = cx.update(|_, cx| cx.windows().len());
    assert_eq!(after, before + 1, "the channel popped out");
    audit(&mut cx, "Pop-out window", "Message", &mut failures);

    assert!(
        failures.is_empty(),
        "{} controls have no accessible name:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
