//! The window's own chrome, as Linux draws it under client-side decorations:
//! its edges resize it, its headers drag it once the pointer moves past a
//! threshold (a button keeps a click that wobbles less, a resize handle its
//! own drag), the
//! window controls keep a row of their own above the right pane, tooltips go
//! when the pointer leaves the window, and the mouse's back and forward
//! buttons step through history.
//!
//! GPUI's test window panics on `start_window_move` and `zoom`, so a press
//! that would drag or zoom the window by mistake fails these tests.

use crate::common::{self, Drive, press, release};
use gpui_kit::{
    Decorations, Modifiers, MouseButton, NavigationDirection, Pixels, Point, Tiling,
    VisualTestContext, point, px, size,
};

fn preview(cx: &mut gpui_kit::TestAppContext) -> VisualTestContext {
    // Preview mode is set once per process, so every test needs the long group name.
    common::main_window(cx, "long-names")
}

/// Decorates the window as a Linux desktop without server-side decorations
/// does, GNOME's for one.
fn client_decorated(cx: &mut VisualTestContext) {
    let window = cx.update(|window, _| window.window_handle());
    cx.simulate_window_decorations_change(
        window,
        Decorations::Client {
            tiling: Tiling::default(),
        },
    );
    cx.run_until_parked();
}

fn drag_to(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::none());
}

#[gpui_kit::test]
fn the_frame_keeps_its_edges_for_resizing(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    client_decorated(&mut cx);
    let paddings = cx.update(|window, _| gpui_kit::component::window_paddings(window));

    // The content starts inside the frame's 1px border, so the band along
    // each edge is the frame's.
    assert_eq!(cx.bounds("Resize sidebar").top(), paddings.top + px(1.));

    // A press on the frame's top edge resizes the window: dragging from it
    // never reaches the header under it as a window move.
    let edge = point(px(400.), paddings.top + px(0.5));
    press(&mut cx, edge, 1);
    drag_to(&mut cx, point(px(400.), paddings.top + px(20.)));
    release(&mut cx, point(px(400.), paddings.top + px(20.)), 1);
}

#[gpui_kit::test]
fn a_header_button_keeps_its_click_when_the_pointer_wobbles(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    let star = cx.center("Add to favorites");
    press(&mut cx, star, 1);
    drag_to(&mut cx, star + point(px(1.), px(0.)));
    drag_to(&mut cx, star + point(px(3.), px(1.)));
    release(&mut cx, star + point(px(3.), px(1.)), 1);
    assert!(
        cx.has("Remove from favorites"),
        "the press stays a click on the star"
    );
}

// On Windows the header's controls stay out of its native caption hitbox
// (`chrome::exclude_from_drag`), so their presses never reach the drag area.
#[gpui_kit::test]
#[cfg_attr(
    windows,
    ignore = "header controls are out of the drag area on Windows"
)]
#[should_panic(expected = "not implemented")]
fn dragging_a_header_button_past_the_threshold_moves_the_window(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    let star = cx.center("Add to favorites");
    press(&mut cx, star, 1);
    drag_to(&mut cx, star + point(px(2.), px(1.)));
    assert!(cx.has("Add to favorites"), "no click yet");
    drag_to(&mut cx, star + point(px(12.), px(0.)));
}

#[gpui_kit::test]
fn dragging_the_sidebar_resize_handle_in_the_header_row_never_moves_the_window(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut cx = preview(cx);
    let handle = cx.bounds("Resize sidebar");
    let row = cx.bounds("Add to favorites").center().y;
    let from = point(handle.center().x, row);
    assert!(handle.top() <= row && row <= handle.bottom());
    press(&mut cx, from, 1);
    drag_to(&mut cx, from + point(px(2.), px(0.)));
    drag_to(&mut cx, from + point(px(40.), px(0.)));
    release(&mut cx, from + point(px(40.), px(0.)), 1);
}

#[gpui_kit::test]
fn a_double_click_on_a_header_button_does_not_zoom(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    let star = cx.center("Add to favorites");
    for count in 1..=2 {
        press(&mut cx, star, count);
        release(&mut cx, star, count);
    }
    assert!(cx.has("Add to favorites"), "both clicks went to the star");
}

/// Opens Recent mentions beside the channel, docked at the window's right.
fn mentions_docked(cx: &mut VisualTestContext) {
    cx.simulate_resize(size(px(1400.), px(800.)));
    client_decorated(cx);
    cx.click("Recent mentions");
}

#[gpui_kit::test]
fn the_window_controls_keep_a_row_above_the_right_pane(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    mentions_docked(&mut cx);
    let right = frame_right(&mut cx);
    let mentions = cx.bounds("Recent mentions");
    let close = cx.bounds("Close");
    if cfg!(target_os = "macos") {
        // Native traffic lights are on the left. Close shares this row.
        assert_eq!(close.center().y, mentions.center().y);
        assert!(close.right() <= mentions.left());
        return;
    }
    assert!(
        close.top() >= mentions.bottom(),
        "the pane's header is under the controls: {close:?} {mentions:?}"
    );
    assert!(
        right - close.right() < px(16.),
        "the pane's Close ends its header: {close:?} {right:?}"
    );
}

/// Where the window's content ends on the right, inside the frame.
fn frame_right(cx: &mut VisualTestContext) -> Pixels {
    cx.update(|window, _| {
        window.viewport_size().width - gpui_kit::component::window_paddings(window).right - px(1.)
    })
}

#[gpui_kit::test]
#[should_panic(expected = "not implemented")]
fn dragging_the_empty_row_above_the_right_pane_moves_the_window(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    mentions_docked(&mut cx);
    // The row's empty start, left of Mentions and the window controls.
    let mentions = cx.bounds("Recent mentions");
    let empty = point(frame_right(&mut cx) - px(360.), mentions.center().y);
    assert!(empty.x < mentions.left());
    press(&mut cx, empty, 1);
    drag_to(&mut cx, empty + point(px(1.), px(1.)));
    drag_to(&mut cx, empty + point(px(10.), px(0.)));
}

#[gpui_kit::test]
fn a_tooltip_goes_when_the_pointer_leaves_the_window(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    let star = cx.center("Add to favorites");
    cx.rest_at(star);
    cx.redraw();
    assert!(cx.debug_bounds("anchored-tooltip").is_some());

    cx.simulate_event(gpui_kit::MouseExitEvent {
        position: star,
        pressed_button: None,
        modifiers: Modifiers::none(),
    });
    cx.redraw();
    assert!(cx.debug_bounds("anchored-tooltip").is_none());
}

#[gpui_kit::test]
fn the_mouse_back_and_forward_buttons_step_through_history(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    assert_eq!(cx.open_rows(), ["general"]);
    cx.click("random");
    assert_eq!(cx.open_rows(), ["random"]);

    let content = cx.update(|window, _| {
        let viewport = window.viewport_size();
        point(viewport.width * 0.6, viewport.height * 0.5)
    });
    let navigate = |cx: &mut VisualTestContext, direction| {
        let button = MouseButton::Navigate(direction);
        cx.simulate_mouse_down(content, button, Modifiers::none());
        cx.simulate_mouse_up(content, button, Modifiers::none());
        cx.run_until_parked();
    };
    navigate(&mut cx, NavigationDirection::Back);
    assert_eq!(cx.open_rows(), ["general"]);
    navigate(&mut cx, NavigationDirection::Forward);
    assert_eq!(cx.open_rows(), ["random"]);
}

#[gpui_kit::test]
fn a_long_channel_name_truncates_before_the_header_buttons(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(900.), px(700.)));
    cx.click_starting("Priya Nair, Sam Okafor, Lena Fischer");
    let viewport = cx.update(|window, _| window.viewport_size());
    let title = cx.bounds("Channel menu");
    let star = cx.bounds("Add to favorites");
    let actions = cx.bounds("Channel actions");
    assert!(title.right() <= star.left(), "{title:?} {star:?}");
    assert!(star.right() <= actions.left(), "{star:?} {actions:?}");
    assert!(actions.right() <= viewport.width, "{actions:?}");
}

#[gpui_kit::test]
fn the_channel_header_opens_members_pinned_and_files(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(1400.), px(800.)));
    let members = cx.label_ending(" members").expect("a members button");
    let pinned = cx
        .label_ending("pinned message")
        .or_else(|| cx.label_ending("pinned messages"))
        .unwrap_or_else(|| "Pinned messages".to_owned());
    for label in [members, pinned, "Channel files".to_owned()] {
        assert_eq!(cx.pressed(&label), Some(false), "{label} starts up");
        cx.click(&label);
        assert_eq!(cx.pressed(&label), Some(true), "{label} shows its pane");
        cx.click("Close");
        assert_eq!(
            cx.pressed(&label),
            Some(false),
            "{label} with its pane closed"
        );
    }
}

#[gpui_kit::test]
fn the_header_buttons_outlast_the_name_then_fold_into_the_menu(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(860.), px(700.)));
    cx.click_starting("Priya Nair, Sam Okafor, Lena Fischer");
    // The name truncates before the buttons give way.
    let title = cx.bounds("Channel menu");
    let files = cx.bounds("Channel files");
    assert!(title.right() <= files.left(), "{title:?} {files:?}");
    // Too narrow to keep some of the name beside them, they fold into the
    // channel's actions.
    cx.simulate_resize(size(px(420.), px(700.)));
    assert!(!cx.has("Channel files"));
    cx.click("Channel actions");
    assert!(cx.has("Channel files"), "the menu still offers them");
}

/// The window controls end the window's top row in a place that fills the
/// window, whatever its detail side shows: Threads with no thread picked
/// (its list header ends mid-window), Threads with one open, and Drafts,
/// wide and narrow.
#[gpui_kit::test]
fn the_window_controls_stay_at_the_window_edge_in_threads_and_drafts(
    cx: &mut gpui_kit::TestAppContext,
) {
    if cfg!(target_os = "macos") {
        // Native traffic lights, on the left.
        return;
    }
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(1400.), px(800.)));
    client_decorated(&mut cx);
    let at_the_edge = |cx: &mut VisualTestContext, place: &str| {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let right = frame_right(cx);
        let controls = cx
            .debug_bounds("window-controls")
            .unwrap_or_else(|| panic!("{place}: no window controls"));
        assert!(
            right - controls.right() < px(2.),
            "{place}: the controls end the top row: {controls:?} {right:?}"
        );
        assert!(
            controls.top() < px(40.),
            "{place}: on the top row: {controls:?}"
        );
    };
    at_the_edge(&mut cx, "the channel");
    cx.click("Threads");
    at_the_edge(&mut cx, "Threads, no thread picked");
    cx.simulate_resize(size(px(900.), px(700.)));
    at_the_edge(&mut cx, "Threads, no thread picked, narrow");
    cx.simulate_resize(size(px(1400.), px(800.)));
    // The first thread row, beside its author's picture (the rows aren't
    // labelled for queries; the picture is).
    let avatar = cx
        .all("Sam Okafor")
        .into_iter()
        .map(|picture| picture.bounds())
        .find(|bounds| bounds.left() > px(266.))
        .expect("the first thread's author");
    let row = point(avatar.right() + px(120.), avatar.center().y);
    cx.simulate_click(row, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.has("Following"), "the thread opened");
    at_the_edge(&mut cx, "Threads, a thread open");
    cx.click("Drafts");
    at_the_edge(&mut cx, "Drafts");
}

/// In a narrow window the right pane is a drawer over the channel. Once
/// Escape closes it, the drawer only fades out: the very next click, on
/// the channel's actions under the fading panel, opens their menu.
#[gpui_kit::test]
fn a_click_right_after_closing_the_right_pane_drawer_lands(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(700.), px(800.)));
    cx.click("Channel files");
    assert_eq!(cx.pressed("Channel files"), Some(true));
    // Let the drawer finish sliding in.
    cx.settle();
    let panel = cx
        .debug_bounds("drawer-panel")
        .expect("the pane is a drawer");
    let actions = cx.bounds("Channel actions");
    assert!(
        panel.contains(&actions.center()),
        "the drawer covers the channel's actions"
    );
    // The channel actions list its members first.
    let saved = cx.all("42 members").len();
    cx.simulate_keystrokes("escape");
    assert_eq!(
        cx.pressed("Channel files"),
        Some(false),
        "Escape closes the pane"
    );
    // No clock moves on: the drawer is still fading out.
    assert!(cx.debug_bounds("drawer-panel").is_some());
    cx.click("Channel actions");
    assert!(
        cx.all("42 members").len() > saved,
        "the first click opens the channel's actions"
    );
}

/// Mentions and Saved stay at the window's top right edge whatever shows
/// beside the channel (#2162).
#[gpui_kit::test]
fn mentions_and_saved_stay_at_the_window_edge(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    // Windows draws its minimize, maximize and close buttons at the edge.
    let edge = px(if cfg!(windows) { 160. } else { 120. });
    let at_edge = |cx: &mut VisualTestContext, when: &str| {
        let right = frame_right(cx);
        let saved = cx.all("Saved messages");
        assert_eq!(saved.len(), 1, "one Saved button {when}");
        assert!(
            right - saved[0].bounds().right() < edge,
            "Saved is at the window's edge {when}: {saved:?} {right:?}"
        );
    };
    at_edge(&mut cx, "beside a lone channel");
    // A narrow window's compact header keeps them as buttons.
    cx.simulate_resize(size(px(600.), px(800.)));
    at_edge(&mut cx, "in a compact header");
    cx.simulate_resize(size(px(1200.), px(800.)));
    cx.simulate_keystrokes("ctrl-\\");
    at_edge(&mut cx, "in split view");
    cx.click("Threads");
    at_edge(&mut cx, "in Threads");
}

/// At ~820px the pinned sidebar steps aside so a right pane docks beside
/// the channel instead of covering all but a sliver of it (#2161).
#[gpui_kit::test]
fn a_right_pane_docks_at_820px_with_the_sidebar_aside(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(820.), px(800.)));
    assert!(cx.has("Threads"), "the sidebar is pinned");
    cx.click("Recent mentions");
    cx.settle();
    assert!(
        cx.debug_bounds("drawer-panel").is_none(),
        "the pane docks rather than sliding over the channel"
    );
    assert!(!cx.has("Threads"), "the sidebar stepped aside");
    // Closing the pane, a second click on Mentions, brings the sidebar back.
    cx.click("Recent mentions");
    assert_eq!(cx.pressed("Recent mentions"), Some(false));
    assert!(cx.has("Threads"), "the sidebar is back");
}

#[gpui_kit::test]
fn no_post_shows_its_hover_bar_while_the_pointer_is_out_of_the_window(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(1400.), px(800.)));
    // The window opens with the pointer somewhere it never said it entered.
    assert!(!cx.has("More actions"), "a hover bar at startup");
    let post = cx.bounds("Following").center();
    cx.simulate_mouse_move(post, None, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.has("More actions"), "the post under the pointer");
    // Out of the window from over the post: its last place is still over
    // the post, and the next frames must not hover it again.
    cx.simulate_event(gpui_kit::MouseExitEvent {
        position: post,
        pressed_button: None,
        modifiers: Modifiers::none(),
    });
    cx.run_until_parked();
    assert!(!cx.has("More actions"), "a hover bar after leaving");
    // And on the frames after, once the exit's refresh has been drawn.
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
    assert!(!cx.has("More actions"), "a hover bar a frame later");
}

/// The Downloads button is reached and opened with the keys alone.
#[gpui_kit::test]
fn downloads_open_from_the_keyboard(cx: &mut gpui_kit::TestAppContext) {
    use matty_app::attachments::{Downloads, FileDownload, RecentDownloads};
    let mut cx = preview(cx);
    cx.update(|window, cx| {
        window.activate_window();
        let saved = FileDownload::Saved("/downloads/notes.txt".into());
        RecentDownloads::started(cx, "f1".into(), "notes.txt".into());
        Downloads::set(cx, "f1".into(), saved);
        window.refresh();
    });
    cx.settle();
    let focused = |cx: &mut VisualTestContext| {
        cx.find("Downloads")
            .is_some_and(|button| button.focused() == Some(true))
    };
    for _ in 0..200 {
        if focused(&mut cx) {
            break;
        }
        cx.press("tab");
    }
    assert!(focused(&mut cx));
    assert!(!cx.has("Show notes.txt in its folder"));
    cx.press_and_settle("enter");
    assert!(cx.has("Show notes.txt in its folder"));
}
