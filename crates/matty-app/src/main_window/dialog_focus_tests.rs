//! What keeps the keyboard in a dialog when the control that has it goes.

use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px, size};

use super::switch_tests::launch;
use crate::profile::UserProfile;
use crate::team_members::TeamPerson;

fn draw(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
}

/// Where the button with focus is, and its id.
fn focused(cx: &mut VisualTestContext) -> Option<(String, gpui_kit::Point<gpui_kit::Pixels>)> {
    cx.update(|window, _| {
        let element = window
            .elements()
            .into_iter()
            .find(|element| element.try_focused().is_ok_and(|on| on == Some(true)))?;
        let id = format!("{:?}", element.path().last()?);
        Some((id, element.bounds().center()))
    })
}

/// A row out of sight isn't built, so its button goes when it scrolls away.
/// Focus stays in the dialog: Escape closes it.
#[gpui_kit::test]
fn escape_closes_a_dialog_whose_focused_row_scrolled_away(cx: &mut TestAppContext) {
    let (view, _sender, cx) = launch(cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    let people = (0..100).map(|index| TeamPerson {
        profile: UserProfile {
            user_id: format!("id{index}").into(),
            username: format!("p{index:03}").into(),
            display_name: format!("Person {index:03}").into(),
            ..Default::default()
        },
        admin: false,
        me: false,
    });
    let members = view.read_with(cx, |this, _| this.team_members.clone());
    members.update_in(cx, |members, window, cx| {
        members.open("t1".into(), "Team".into(), true, window, cx);
        members.set_people("t1", people.collect(), cx);
    });
    draw(cx);
    let at = (0..200)
        .find_map(|_| {
            cx.update(|window, cx| window.focus_next(cx));
            draw(cx);
            focused(cx).filter(|(id, _)| id.contains("team-members.p"))
        })
        .expect("a row's button takes focus")
        .1;
    cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Lines(point(0., -60.)),
        ..Default::default()
    });
    draw(cx);
    assert_eq!(focused(cx).map(|(id, _)| id), None, "its row is gone");

    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(!members.read_with(cx, |members, _| members.handle.is_open()));
}

/// A shortcut pressed in the palette or the quick switcher closes the list and
/// opens its dialog with the keyboard in it, not out of sight behind the list.
#[gpui_kit::test]
fn a_list_gives_way_to_the_dialog_a_shortcut_opens(cx: &mut TestAppContext) {
    let (view, _sender, cx) = launch(cx);
    cx.simulate_resize(size(px(1200.), px(800.)));
    draw(cx);
    let create = view.read_with(cx, |this, _| this.create_channel.clone());
    for list in ["secondary-shift-p", "secondary-k"] {
        cx.simulate_keystrokes(list);
        draw(cx);
        cx.simulate_keystrokes("secondary-shift-n");
        draw(cx);
        cx.update(|window, cx| window.simulate_next_frame(cx));
        assert!(create.read_with(cx, |create, _| create.handle.is_open()));
        cx.simulate_input("plans");
        draw(cx);
        let name = create.read_with(cx, |create, cx| create.typed_name(cx));
        assert_eq!(name, "plans", "{list}");
        // One Escape closes the dialog and leaves no list behind it.
        cx.simulate_keystrokes("escape");
        draw(cx);
        assert!(!view.read_with(cx, |this, cx| this.dialog_open(cx)));
        cx.simulate_keystrokes("secondary-shift-n");
        draw(cx);
        assert!(create.read_with(cx, |create, _| create.handle.is_open()));
        cx.simulate_keystrokes("escape");
        draw(cx);
    }
}
