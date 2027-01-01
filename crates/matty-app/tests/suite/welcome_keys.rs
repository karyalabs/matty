//! The welcome after the first sign-in: Enter closes it as Done does, and
//! still works the button that has the focus.

use gpui_kit::{KeyUpEvent, Keystroke};

use crate::common::reader;
use crate::common::{self, Drive};

const BUTTON: &str = "Open the guide";

#[gpui_kit::test]
fn enter_closes_the_welcome(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");
    cx.dispatch_action(matty_app::welcome::ShowWelcome);
    assert!(cx.has(BUTTON));
    cx.settle();
    cx.press("enter");
    cx.settle();
    assert!(!cx.has(BUTTON));
}

/// Its choices answer to Enter themselves, and the card stays.
#[gpui_kit::test]
fn enter_on_a_choice_makes_it(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = common::main_window(cx, "1");
    cx.dispatch_action(matty_app::welcome::ShowWelcome);
    cx.settle();
    let stop = |cx: &mut _| reader::tree(cx).focused().label().to_owned();
    cx.press("tab");
    while stop(&mut cx) != "Light" {
        let next = if stop(&mut cx) == "System" {
            "right"
        } else {
            "tab"
        };
        cx.press(next);
    }
    cx.press("enter");
    // The choice is made when the key comes up.
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("enter").unwrap(),
    });
    assert!(cx.has(BUTTON), "Enter on a choice closed the card");
    let theme = cx.update(|_, cx| matty_app::settings::get(cx).theme);
    assert_eq!(theme, matty_app::settings::ThemeChoice::Light);
}
