//! About Matty after signing out (karyalabs/matty#2005): what the last
//! session's server said about itself can outlive the session until
//! another server answers, and must not reach the dialog or its Copy
//! details. No preview here, so the window lists real sessions only.

use crate::common::{self, Drive};
use gpui_kit::Modifiers;

#[gpui_kit::test]
fn a_signed_out_servers_details_stay_out_of_about(cx: &mut gpui_kit::TestAppContext) {
    cx.update(matty_app::test_support::init);
    let (_, mut cx) = common::open_view(cx);
    cx.run_until_parked();
    // Signed out of Alpha, whose session's word is still about.
    cx.update(|_, cx| {
        cx.set_global(matty_app::about::ServerAbout {
            site: "Alpha".into(),
            server: "https://alpha.example.com".into(),
            version: "10.11.4".into(),
            enterprise: true,
            licensed_to: Some("Alpha Inc.".into()),
            ..Default::default()
        })
    });

    cx.dispatch_action(matty_app::about::ShowAbout);
    cx.redraw();
    let copy = cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window.find_by_label("Copy details").bounds().center()
    });
    cx.simulate_click(copy, Modifiers::none());
    cx.run_until_parked();
    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default();
    assert!(copied.starts_with("Matty\nVersion: "), "{copied}");
    for leftover in ["Alpha", "alpha.example.com", "Alpha Inc."] {
        assert!(!copied.contains(leftover), "{leftover} leaked: {copied}");
    }
}
