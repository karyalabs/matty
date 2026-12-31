//! The server switcher in the sidebar header (matty#879) lists the saved
//! servers with every control named, over the `MATTY_PREVIEW=servers`
//! fixtures, and the header says what waits on other servers.

use crate::common::{self, Drive};

#[gpui_kit::test]
fn the_switcher_lists_teams_and_servers(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "servers");

    // The header is the current server, and its name says how many
    // mentions wait on the other servers.
    cx.click("Matty Community, 4 mentions on other servers");

    let drawn = cx.labels();
    for expected in [
        "Matty Community",
        "Acme Corp",
        "chat.example.org",
        "Add a server\u{2026}",
        "Manage servers\u{2026}",
    ] {
        assert!(
            drawn.iter().any(|label| label.starts_with(expected)),
            "{expected} did not draw: {drawn:?}"
        );
    }
    // The server has three teams, so joining one lives on the tabs.
    assert!(!drawn.iter().any(|label| label.starts_with("Join")));
    let unnamed = cx.update(|window, _| gpuicn::audit::unnamed_controls(window));
    assert!(unnamed.is_empty(), "unnamed controls: {unnamed:?}");
}
