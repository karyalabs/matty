//! "Between…" under the search field (#1872): two days picked on one
//! calendar, the first and then the last, searched as `after:` and
//! `before:`.

use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render,
    Styled as _, Window, div, prelude::FluentBuilder as _,
};

use crate::style::{actions_row, cancel, ghost};
use crate::t;
use crate::ui::{
    calendar::{Calendar, CalendarDate, CalendarState},
    dialog::{DialogHandle, dialog, dialog_description, dialog_popup, dialog_title},
    theme::UiTheme,
};
use crate::when::today;

/// The first and last day picked, both included.
pub struct SearchBetweenEvent {
    pub from: CalendarDate,
    pub to: CalendarDate,
}

pub struct SearchBetween {
    handle: DialogHandle,
    calendar: Entity<CalendarState>,
    /// The first day, once picked; the next pick is the last.
    from: Option<CalendarDate>,
}

impl EventEmitter<SearchBetweenEvent> for SearchBetween {}

/// The terms the server reads for `from` to `to`: `after:` and `before:`
/// leave out the day they name, so each goes a day further out.
pub fn between_terms(from: CalendarDate, to: CalendarDate) -> String {
    format!("after:{} before:{}", from.add_days(-1), to.add_days(1))
}

impl SearchBetween {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            handle: DialogHandle::new(false),
            calendar: cx.new(CalendarState::new),
            from: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.handle.is_open()
    }

    /// Opens on the current month for the first day, days after today off.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.from = None;
        self.reset_calendar(cx);
        self.handle.open(window, cx);
        // Once the dialog has been drawn, which takes the focus as it opens:
        // the next frame is the one that draws it.
        let calendar = self.calendar.clone();
        window.on_next_frame(move |window, _| {
            window
                .on_next_frame(move |window, cx| calendar.read(cx).focus.clone().focus(window, cx))
        });
        cx.notify();
    }

    fn reset_calendar(&mut self, cx: &mut Context<Self>) {
        let today = today();
        let from = self.from;
        self.calendar.update(cx, |calendar, cx| {
            calendar.set_today(today, cx);
            calendar.set_first_weekday(
                crate::settings::WeekStart::current(cx).calendar_weekday(),
                cx,
            );
            calendar.set_selected(from, cx);
            calendar.set_cursor(from.unwrap_or(today), cx);
            calendar.set_limits(from, Some(today), cx);
        });
    }

    fn pick(&mut self, day: CalendarDate, window: &mut Window, cx: &mut Context<Self>) {
        match self.from {
            None => {
                self.from = Some(day);
                self.reset_calendar(cx);
            }
            Some(from) => {
                self.from = None;
                self.handle.close(window, cx);
                cx.emit(SearchBetweenEvent { from, to: day });
            }
        }
        cx.notify();
    }
}

impl Render for SearchBetween {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let view = cx.weak_entity();
        let step = match self.from {
            None => t!("search-between-first"),
            Some(from) => t!("search-between-last", from = from.long_label()),
        };
        let popup = dialog_popup("search-between.popup", t!("search-between-title"), cx)
            .child(dialog_title("search-between.title", cx).child(t!("search-between-title")))
            .child(dialog_description("search-between.description", cx).child(step))
            .child(div().pt(theme.space(2.)).flex().justify_center().child(
                Calendar::new(&self.calendar).on_select(move |day, window, cx| {
                    let day = *day;
                    view.update(cx, |this, cx| this.pick(day, window, cx)).ok();
                }),
            ))
            .child(
                actions_row(&theme)
                    .when_some(self.from, |row, _| {
                        row.child(
                            ghost("search-between.back", t!("search-between-back")).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.from = None;
                                    this.reset_calendar(cx);
                                    cx.notify();
                                }),
                            ),
                        )
                    })
                    .child(cancel(
                        "search-between.cancel",
                        t!("search-between-cancel"),
                        &self.handle,
                    )),
            );
        dialog("search-between", &self.handle, popup, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn between_widens_by_a_day_each_side() {
        let from = CalendarDate::new(2026, 3, 1).unwrap();
        let to = CalendarDate::new(2026, 3, 5).unwrap();
        assert_eq!(
            between_terms(from, to),
            "after:2026-02-28 before:2026-03-06"
        );
    }

    /// The arrow keys work at once, and closing gives the keyboard back.
    #[gpui_kit::test]
    fn the_calendar_has_the_keyboard_while_it_is_open(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{FocusHandle, InteractiveElement as _};
        struct Host(FocusHandle, Entity<SearchBetween>);
        impl Render for Host {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
                    .size_full()
                    .child(div().id("field").track_focus(&self.0).size_4())
                    .child(self.1.clone())
            }
        }
        cx.update(crate::init_for_tests);
        let (host, cx) = cx.add_window_view(|_, cx| {
            let dialog = cx.new(SearchBetween::new);
            Host(cx.focus_handle(), dialog)
        });
        let (field, dialog) = host.read_with(cx, |host, _| (host.0.clone(), host.1.clone()));
        let settle = |cx: &mut gpui_kit::VisualTestContext| {
            for _ in 0..4 {
                cx.run_until_parked();
                cx.update(|window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                    window.simulate_next_frame(cx);
                });
            }
        };
        cx.update(|window, cx| {
            window.activate_window();
            field.focus(window, cx);
        });
        settle(cx);
        cx.update(|window, cx| dialog.update(cx, |dialog, cx| dialog.open(window, cx)));
        settle(cx);
        cx.update(|window, cx| {
            let calendar = dialog.read(cx).calendar.read(cx).focus.clone();
            assert!(calendar.is_focused(window));
        });
        cx.update(|window, cx| {
            dialog.update(cx, |dialog, cx| dialog.handle.close(window, cx));
        });
        settle(cx);
        cx.update(|window, _| assert!(field.is_focused(window)));
    }
}
