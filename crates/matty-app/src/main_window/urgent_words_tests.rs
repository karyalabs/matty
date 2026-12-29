//! Urgent words (#2047) during quiet hours, on the shown server and on
//! the others.

use gpui_kit::TestAppContext;

use super::sharing_tests::{arrival, saved, window};
use crate::fields::TextEntity as _;
use crate::settings;
use crate::why_notified::{self, Reason};

#[gpui_kit::test]
fn an_urgent_word_gets_through_quiet_hours_on_every_server(cx: &mut TestAppContext) {
    let (view, popped, cx) = window(false, cx);
    let arrive = |cx: &mut gpui_kit::VisualTestContext| {
        view.update_in(cx, |this, window, cx| {
            this.notify(&arrival(), window, cx);
            let other = saved("other");
            let store = matty_store::Store::open_in_memory().unwrap();
            this.follow(matty_sync::spawn(store).unwrap(), &other, cx);
            this.notify_from(&other.data_key(), &arrival(), cx);
        });
        let why = cx.update(|_, cx| why_notified::reason("p2", cx).unwrap());
        (popped.take().len(), why)
    };
    cx.update(|_, cx| {
        settings::change(cx, |settings| {
            settings.quiet_hours.on = true;
            settings.quiet_hours.days_off = 0b111_1111;
        });
    });
    let held = Reason::Rules(matty_notify::Why::DoNotDisturb);
    assert_eq!(arrive(cx), (0, held));

    // "secret plan" has the word added in Settings.
    view.update_in(cx, |this, window, cx| {
        this.urgent_words
            .clone()
            .set_text("lunch, Plan", window, cx);
        this.add_urgent_words(window, cx);
    });
    let urgent = Reason::Rules(matty_notify::Why::Urgent);
    assert_eq!(arrive(cx), (2, urgent));
}
