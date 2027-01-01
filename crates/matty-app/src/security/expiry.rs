//! "Expires" for a personal access token: the presets the server allows, or
//! a day of one's own.

use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, SharedString,
    Styled as _, Subscription, Window, div, prelude::FluentBuilder as _,
};
use jiff::civil::Date;
use matty_model::tokens::{self, Expiry};

use super::SecurityView;
use crate::t;
use crate::ui::{
    calendar::CalendarState,
    date_picker::DatePicker,
    field::Field,
    select::{Select, SelectEvent, SelectItem, SelectState},
    theme::UiTheme,
};
use crate::when::calendar_date;

const CUSTOM: &str = "custom";

pub(super) struct ExpiryPicker {
    choice: Entity<SelectState>,
    day: Entity<CalendarState>,
    /// The most days a token may last; 0 for no limit.
    max_days: u32,
    _subscriptions: [Subscription; 2],
}

/// How a choice is named in the list, and as it is picked.
fn id(expiry: Expiry) -> SharedString {
    match expiry {
        Expiry::Never => "never".into(),
        Expiry::Days(days) => days.to_string().into(),
        Expiry::On(_) => CUSTOM.into(),
    }
}

fn label(expiry: Expiry) -> SharedString {
    match expiry {
        Expiry::Never => t!("security-token-expiry-never"),
        Expiry::Days(365) => t!("security-token-expiry-year"),
        Expiry::Days(days) => t!("security-token-expiry-days", days = u32::from(days)),
        Expiry::On(_) => t!("security-token-expiry-custom"),
    }
}

impl ExpiryPicker {
    pub(super) fn new(window: &mut Window, cx: &mut Context<SecurityView>) -> Self {
        let choice = cx.new(|cx| SelectState::new([], window, cx));
        let day = cx.new(CalendarState::new);
        let subscriptions = [
            cx.subscribe(&choice, |_, _, _: &SelectEvent, cx| cx.notify()),
            cx.observe(&day, |_, _, cx| cx.notify()),
        ];
        Self {
            choice,
            day,
            max_days: 0,
            _subscriptions: subscriptions,
        }
    }

    /// Starts over, on the usual choice under the server's `max_days`.
    pub(super) fn reset(&mut self, max_days: u32, window: &mut Window, cx: &mut App) {
        self.max_days = max_days;
        let now = crate::clock::now();
        let today = now.date();
        let usual = tokens::usual(max_days);
        self.choice.update(cx, |choice, cx| {
            let items = tokens::presets(max_days)
                .into_iter()
                .chain([Expiry::On(today)])
                .map(|expiry| SelectItem::new(id(expiry), label(expiry)))
                .collect::<Vec<_>>();
            choice.set_items(items, cx);
            choice.set_value(Some(usual.map_or(CUSTOM.into(), id)), window, cx);
        });
        let last = tokens::last_day(max_days, &now).map(calendar_date);
        self.day.update(cx, |day, cx| {
            let today = calendar_date(today);
            let month = today.add_days(30);
            day.set_today(today, cx);
            day.set_first_weekday(
                crate::settings::WeekStart::current(cx).calendar_weekday(),
                cx,
            );
            day.set_limits(Some(today), last, cx);
            let picked = last.map_or(month, |last| last.min(month));
            day.set_selected(Some(picked), cx);
            day.set_cursor(picked, cx);
        });
    }

    fn is_custom(&self, cx: &App) -> bool {
        self.choice
            .read(cx)
            .value()
            .is_some_and(|value| value.as_ref() == CUSTOM)
    }

    /// When the token is to expire, in the server's milliseconds: 0 for
    /// never, `None` while no day the server allows is picked.
    pub(super) fn expires_at(&self, cx: &App) -> Option<i64> {
        let expiry = if self.is_custom(cx) {
            let day = self.day.read(cx).selected()?;
            Expiry::On(Date::new(day.year() as i16, day.month() as i8, day.day() as i8).ok()?)
        } else {
            let value = self.choice.read(cx).value()?.clone();
            tokens::presets(self.max_days)
                .into_iter()
                .find(|expiry| id(*expiry) == value)?
        };
        tokens::expires_at(expiry, self.max_days, &crate::clock::now())
    }

    /// The list, with the day beside it when one is picked, and the
    /// server's limit under them.
    pub(super) fn element(&self, cx: &App) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx);
        let gap = theme.space(2.);
        div()
            .flex()
            .flex_col()
            .gap(gap)
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(gap)
                    .child(
                        div().flex_1().child(
                            Field::from_control(
                                "security.token.expiry",
                                Select::new(&self.choice).aria_label(t!("security-token-expiry")),
                            )
                            .label(t!("security-token-expiry")),
                        ),
                    )
                    .when(self.is_custom(cx), |row| {
                        row.child(
                            div().flex_1().child(
                                DatePicker::new("security.token.expiry-day", &self.day)
                                    .aria_label(t!("security-token-expiry-day")),
                            ),
                        )
                    }),
            )
            .when(self.max_days > 0, |block| {
                block.child(super::note(
                    t!("security-token-expiry-limit", days = self.max_days),
                    theme.colors.muted_foreground,
                    theme,
                ))
            })
    }
}
