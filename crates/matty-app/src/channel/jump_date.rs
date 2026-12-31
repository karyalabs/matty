//! Jump to date: a calendar from the channel menu that opens the channel
//! at the first message of a day, as Slack's and Teams' do. The server's
//! date search finds it (`in:<channel> on:<day>`), trying the next days
//! when the day picked has none, so a quiet weekend lands on Monday.
//!
//! The command palette's Insert a date asks for its day here too.

use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, prelude::FluentBuilder as _,
};

use super::{ChannelCommand, ChannelEvent, ChannelView};
use crate::style::{self, TypeStyleExt as _, actions_row, ghost, outline};
use crate::t;
use crate::ui::{
    calendar::{Calendar, CalendarDate, CalendarState},
    composer::ComposerState,
    dialog::{DialogHandle, dialog, dialog_description, dialog_popup, dialog_title},
    theme::UiTheme,
};
use crate::when::today;

/// How many days from the one picked a jump looks through for messages.
pub const DAYS: i64 = 7;

/// The day picked; none for the channel's first message (#1842).
pub struct JumpDateEvent(pub Option<CalendarDate>);

/// Where the dialog stands after a pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Picking,
    /// Waiting on the day picked, or on the first message.
    Looking(Option<CalendarDate>),
    /// No messages from this day to [`DAYS`] later, or none at all.
    Nothing(Option<CalendarDate>),
}

pub struct JumpDateDialog {
    handle: DialogHandle,
    calendar: Entity<CalendarState>,
    status: Status,
    /// Where the day goes when it is picked to be written, not jumped to.
    into: Option<Entity<ComposerState>>,
}

impl EventEmitter<JumpDateEvent> for JumpDateDialog {}

impl JumpDateDialog {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            handle: DialogHandle::new(false),
            calendar: cx.new(CalendarState::new),
            status: Status::Picking,
            into: None,
        }
    }

    /// Opens on the current month for a day to write into `into`, if any,
    /// or to jump to.
    fn show(
        &mut self,
        into: Option<Entity<ComposerState>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let today = today();
        let latest = into.is_none().then_some(today);
        self.into = into;
        self.calendar.update(cx, |calendar, cx| {
            calendar.set_today(today, cx);
            calendar.set_first_weekday(
                crate::settings::WeekStart::current(cx).calendar_weekday(),
                cx,
            );
            calendar.set_selected(None, cx);
            calendar.set_cursor(today, cx);
            calendar.set_limits(None, latest, cx);
        });
        self.status = Status::Picking;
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

    pub fn is_open(&self) -> bool {
        self.handle.is_open()
    }

    /// Whether a pick is waiting for the server's answer. Closing the
    /// dialog calls it off.
    pub fn looking(&self) -> bool {
        self.is_open() && matches!(self.status, Status::Looking(_))
    }

    /// Whether the pick waiting is `date`, as [`days_from`] writes it;
    /// empty for the channel's first message.
    fn looking_for(&self, date: &str) -> bool {
        let Status::Looking(day) = self.status else {
            return false;
        };
        self.is_open() && day.map_or(String::new(), |day| day.to_string()) == date
    }

    /// The server couldn't be asked, which a toast says: another day can
    /// be picked.
    fn failed(&mut self, cx: &mut Context<Self>) {
        if self.looking() {
            self.status = Status::Picking;
            cx.notify();
        }
    }

    /// The server's answer: found closes the dialog; nothing found says so
    /// and leaves it open for another day.
    pub fn answered(&mut self, found: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Status::Looking(day) = self.status else {
            return;
        };
        if found {
            self.status = Status::Picking;
            self.handle.close(window, cx);
        } else {
            self.status = Status::Nothing(day);
        }
        cx.notify();
    }

    fn pick(&mut self, day: Option<CalendarDate>, window: &mut Window, cx: &mut Context<Self>) {
        if self.looking() {
            return;
        }
        if let (Some(composer), Some(day)) = (self.into.take(), day) {
            let text = crate::ui::theme::locale::text(cx, day.long_text());
            self.handle.close(window, cx);
            // After the dialog hands focus back.
            window.defer(cx, move |window, cx| {
                composer.update(cx, |composer, cx| {
                    composer
                        .input()
                        .update(cx, |input, cx| input.replace(text.to_string(), window, cx));
                    composer.focus(window, cx);
                });
            });
            return;
        }
        self.status = Status::Looking(day);
        cx.emit(JumpDateEvent(day));
        cx.notify();
    }
}

/// The days a jump from `day` asks about, as the search writes them, each
/// with its start (ms) in `zone`.
pub fn days_from(day: CalendarDate, zone: &jiff::tz::TimeZone) -> Vec<(String, i64)> {
    (0..DAYS)
        .map(|offset| {
            let day = day.add_days(offset);
            let start = jiff::civil::date(day.year() as i16, day.month() as i8, day.day() as i8)
                .to_zoned(zone.clone())
                .map_or(0, |start| start.timestamp().as_millisecond());
            (day.to_string(), start)
        })
        .collect()
}

impl Render for JumpDateDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let status: Option<(SharedString, bool)> = match self.status {
            Status::Picking => None,
            Status::Looking(_) => Some((t!("chan-jump-date-looking"), false)),
            Status::Nothing(Some(day)) => Some((
                t!(
                    "chan-jump-date-none",
                    from = day.short_label(),
                    to = day.add_days(DAYS - 1).short_label()
                ),
                true,
            )),
            Status::Nothing(None) => Some((t!("chan-jump-date-empty"), true)),
        };
        let view = cx.weak_entity();
        let cancelled = view.clone();
        let jumping = self.into.is_none();
        let title = if jumping {
            t!("chan-jump-date-title")
        } else {
            t!("format-date")
        };
        let popup = dialog_popup("jump-date.popup", title.clone(), cx)
            .child(dialog_title("jump-date.title", cx).child(title))
            .when(jumping, |popup| {
                popup.child(
                    dialog_description("jump-date.description", cx)
                        .child(t!("chan-jump-date-description")),
                )
            })
            .child(
                div().pt(theme.space(2.)).flex().justify_center().child(
                    Calendar::new(&self.calendar)
                        .on_select(move |day, window, cx| {
                            let day = *day;
                            view.update(cx, |this, cx| this.pick(Some(day), window, cx))
                                .ok();
                        })
                        // The calendar keeps Escape to itself.
                        .on_cancel(move |window, cx| {
                            cancelled
                                .update(cx, |this, cx| this.handle.close(window, cx))
                                .ok();
                        }),
                ),
            )
            .when_some(status, |popup, (text, nothing)| {
                popup.child(
                    div()
                        .text(
                            style::META,
                            if nothing {
                                theme.colors.destructive
                            } else {
                                theme.colors.muted_foreground
                            },
                            &theme,
                        )
                        .child(text),
                )
            })
            .child(
                actions_row(&theme)
                    .when(jumping, |buttons| {
                        buttons.justify_between().child(
                            ghost("jump-date.first", t!("chan-jump-date-first")).on_click(
                                cx.listener(|this, _, window, cx| this.pick(None, window, cx)),
                            ),
                        )
                    })
                    .child(
                        outline("jump-date.cancel", t!("chan-jump-date-cancel")).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.handle.close(window, cx);
                            }),
                        ),
                    ),
            );
        dialog("jump-date", &self.handle, popup, window, cx)
    }
}

/// "Insert a date" on `composer`, for the command palette.
pub(crate) fn insert_command(
    dialog: &Entity<JumpDateDialog>,
    composer: &Entity<ComposerState>,
) -> ChannelCommand {
    let (dialog, composer) = (dialog.clone(), composer.clone());
    ChannelCommand {
        id: "composer.format.date".into(),
        label: t!("format-date"),
        run: std::rc::Rc::new(move |window, cx| {
            let composer = composer.clone();
            dialog.update(cx, |dialog, cx| dialog.show(Some(composer), window, cx));
        }),
    }
}

impl ChannelView {
    pub(super) fn open_jump_date(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.jump_date
            .update(cx, |dialog, cx| dialog.show(None, window, cx));
    }

    /// Asks the server for the first message from `day` on.
    pub(super) fn ask_date(&mut self, day: Option<CalendarDate>, cx: &mut Context<Self>) {
        let now = crate::clock::now();
        cx.emit(ChannelEvent::JumpToDate {
            days: day.map_or_else(Vec::new, |day| days_from(day, now.time_zone())),
            time_zone_offset: now.offset().seconds(),
        });
    }

    /// Lets the user pick again when `change` says Jump to date failed.
    pub fn date_refused(&mut self, change: &matty_sync::ChangeSet, cx: &mut Context<Self>) {
        let action = "jump to a date"; // i18n-ignore: an action key
        if let matty_sync::ChangeSet::Failed(failure) = change
            && failure.action() == Some(action)
        {
            self.jump_date.update(cx, |dialog, cx| dialog.failed(cx));
        }
    }

    /// The server's answer to Jump to date: the first message from `date`
    /// on, if any. One the user no longer waits for is dropped.
    pub fn date_found(
        &mut self,
        date: &str,
        post: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.jump_date.read(cx).looking_for(date) {
            return;
        }
        let found = post.is_some();
        self.jump_date
            .update(cx, |dialog, cx| dialog.answered(found, window, cx));
        if let Some(post) = post {
            self.jump_to(post, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{TestAppContext, VisualTestContext};

    fn channel_view(cx: &mut TestAppContext) -> (Entity<ChannelView>, &mut VisualTestContext) {
        cx.update(crate::init_for_tests);
        let general = crate::preview::channel("general").unwrap();
        cx.add_window_view(|window, cx| ChannelView::new(Some(general), "me", window, cx))
    }

    /// Opens Jump to date and picks `day`.
    fn pick(view: &Entity<ChannelView>, day: CalendarDate, cx: &mut VisualTestContext) {
        view.update_in(cx, |view, window, cx| view.open_jump_date(window, cx));
        crate::surface::draw(cx);
        let dialog = view.read_with(cx, |view, _| view.jump_date.clone());
        dialog.update_in(cx, |dialog, window, cx| dialog.pick(Some(day), window, cx));
        crate::surface::draw(cx);
    }

    /// The server answers that the first message from `day` on is `post`;
    /// the post jumped to, if any.
    fn answer(
        view: &Entity<ChannelView>,
        day: CalendarDate,
        post: &str,
        cx: &mut VisualTestContext,
    ) -> Option<SharedString> {
        view.update_in(cx, |view, window, cx| {
            let post = SharedString::from(post.to_string());
            view.date_found(&day.to_string(), Some(post), window, cx);
            view.permalink.clone()
        })
    }

    #[gpui_kit::test]
    fn escape_calls_a_jump_off(cx: &mut TestAppContext) {
        let (view, cx) = channel_view(cx);
        let day = CalendarDate::new(2026, 12, 1).unwrap();
        let post = view.read_with(cx, |view, _| view.model().unwrap().posts[0].id.clone());
        pick(&view, day, cx);
        cx.simulate_keystrokes("escape");
        crate::surface::draw(cx);
        assert!(!view.read_with(cx, |view, cx| view.jump_date.read(cx).is_open()));
        assert_eq!(answer(&view, day, &post, cx), None);
    }

    /// The calendar has the focus once the dialog is up.
    #[gpui_kit::test]
    fn escape_in_the_calendar_closes_the_dialog(cx: &mut TestAppContext) {
        let (view, cx) = channel_view(cx);
        view.update_in(cx, |view, window, cx| view.open_jump_date(window, cx));
        let dialog = view.read_with(cx, |view, _| view.jump_date.clone());
        for _ in 0..3 {
            crate::surface::draw(cx);
            cx.update(|window, cx| window.simulate_next_frame(cx));
        }
        assert!(dialog.update_in(cx, |dialog, window, cx| {
            dialog.calendar.read(cx).focus.is_focused(window)
        }));
        cx.simulate_keystrokes("escape");
        assert!(!dialog.read_with(cx, |dialog, _| dialog.is_open()));
    }

    #[gpui_kit::test]
    fn only_the_answer_for_the_day_picked_last_jumps(cx: &mut TestAppContext) {
        let (view, cx) = channel_view(cx);
        let [first, second] = [1, 2].map(|day| CalendarDate::new(2026, 12, day).unwrap());
        let [one, two] = view.read_with(cx, |view, _| {
            [0, 1].map(|at| view.model().unwrap().posts[at].id.clone())
        });
        pick(&view, first, cx);
        cx.simulate_keystrokes("escape");
        pick(&view, second, cx);
        assert_eq!(answer(&view, first, &one, cx), None);
        assert_eq!(answer(&view, second, &two, cx), Some(two));
    }

    #[gpui_kit::test]
    fn a_failed_jump_lets_another_day_be_picked(cx: &mut TestAppContext) {
        let (view, cx) = channel_view(cx);
        pick(&view, CalendarDate::new(2026, 12, 1).unwrap(), cx);
        let looking = |cx: &mut VisualTestContext| {
            view.read_with(cx, |view, cx| view.jump_date.read(cx).looking())
        };
        assert!(looking(cx));
        let failed =
            |action| matty_sync::ChangeSet::Failed(matty_sync::CommandError::Offline { action });
        view.update(cx, |view, cx| view.date_refused(&failed("edit"), cx));
        assert!(looking(cx), "another action's failure");
        view.update(cx, |view, cx| {
            view.date_refused(&failed("jump to a date"), cx)
        });
        assert!(!looking(cx));
        assert!(view.read_with(cx, |view, cx| view.jump_date.read(cx).is_open()));
    }

    #[test]
    fn a_jump_asks_about_a_week_from_the_day_picked() {
        let day = CalendarDate::new(2026, 12, 28).unwrap();
        let days = days_from(day, &jiff::tz::TimeZone::UTC);
        assert_eq!(days[0].1, 1_798_416_000_000, "midnight UTC");
        assert_eq!(
            days.iter()
                .map(|(date, _)| date.as_str())
                .collect::<Vec<_>>(),
            [
                "2026-12-28",
                "2026-12-29",
                "2026-12-30",
                "2026-12-31",
                "2027-01-01",
                "2027-01-02",
                "2027-01-03"
            ]
        );
    }
}
