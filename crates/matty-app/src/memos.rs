//! "Remind me in a while" (#1700): a line of text and a wait, and when
//! the wait is over Matty shows the text as a notification. Mattermost's
//! reminders hang off a message and come from the server's bot; a plain
//! "ping me in 20 minutes" has nowhere to go. These are kept in this
//! computer's settings, so they fire only here.

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use serde::{Deserialize, Serialize};

use crate::settings::SettingsStore;
use crate::t;
use crate::ui::{
    UiTheme,
    button::{Button, ButtonSize, ButtonVariant},
    dialog::{DialogHandle, dialog_description, dialog_title},
    input::{Input, InputEvent, InputState},
};

/// One reminder waiting on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memo {
    pub text: String,
    pub due_ms: i64,
    /// Comes back at the same time of day (#1741).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<Repeat>,
    /// The channel it is about, opened when its notification is clicked
    /// (#1835).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
}

/// How a reminder comes back after it fires (#1741).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    /// Monday to Friday, at the same time of day.
    Weekdays,
    /// The same day of the week and time.
    Weekly,
}

/// When a reminder that was due at `due_ms` comes back: the next time
/// after `now_ms` at the same wall-clock time in `zone`, counted on the
/// calendar so a clock change doesn't move it. Missed ones (after sleep)
/// are skipped, so it fires once, not once per missed day.
pub fn next_due(
    due_ms: i64,
    repeat: Repeat,
    now_ms: i64,
    zone: &jiff::tz::TimeZone,
) -> Option<i64> {
    use jiff::civil::Weekday;
    let first = jiff::Timestamp::from_millisecond(due_ms)
        .ok()?
        .to_zoned(zone.clone());
    let step = match repeat {
        Repeat::Weekdays => jiff::Span::new().days(1),
        Repeat::Weekly => jiff::Span::new().weeks(1),
    };
    let mut at = first.datetime();
    // At most a few years of missed days.
    for _ in 0..2000 {
        at = at.checked_add(step).ok()?;
        let zoned = at.to_zoned(zone.clone()).ok()?;
        let weekend = matches!(zoned.weekday(), Weekday::Saturday | Weekday::Sunday);
        if repeat == Repeat::Weekdays && weekend {
            continue;
        }
        let ms = zoned.timestamp().as_millisecond();
        if ms > now_ms {
            return Some(ms);
        }
    }
    None
}

/// At most this many wait at once; the soonest stay.
pub const MAX: usize = 20;

/// The waits the dialog offers, in minutes.
pub const WAITS: [i64; 4] = [10, 30, 60, 180];

/// The wait that means "at a time the user picks" (#1771).
const AT_TIME: i64 = 0;

/// How a wait of `minutes` reads on its button.
fn wait_label(minutes: i64) -> SharedString {
    if minutes < 60 {
        t!("memo-in-minutes", count = minutes)
    } else {
        t!("memo-in-hours", count = minutes / 60)
    }
}

/// Adds `memo`, keeping the soonest [`MAX`].
pub fn add(memos: &mut Vec<Memo>, memo: Memo) {
    memos.push(memo);
    memos.sort_by_key(|memo| memo.due_ms);
    memos.truncate(MAX);
}

/// The reminders added or taken off: the window times them again.
pub struct MemosChanged;

pub struct MemoDialog {
    input: Entity<InputState>,
    handle: DialogHandle,
    /// The wait chosen, in minutes.
    wait: i64,
    /// Whether it comes back, and how (#1741).
    repeat: Option<Repeat>,
    /// The time picked when the wait is [`AT_TIME`] (#1771).
    when: Entity<crate::ui::date_time_picker::DateTimeState>,
    focus_input: bool,
    /// The waiting reminder being changed (#1809): saving replaces it.
    editing: Option<Memo>,
    /// The channel the reminder is about (#1835).
    channel: Option<String>,
    _subscription: gpui_kit::Subscription,
    _when_subscription: gpui_kit::Subscription,
}

impl EventEmitter<MemosChanged> for MemoDialog {}

impl MemoDialog {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("memo-placeholder")));
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.set(window, cx);
                }
                cx.notify();
            });
        let when = crate::when::state(cx);
        let when_subscription = cx.subscribe(
            &when,
            |_, _, _: &crate::ui::date_time_picker::DateTimeEvent, cx| cx.notify(),
        );
        Self {
            input,
            handle: DialogHandle::new(false),
            wait: WAITS[1],
            repeat: None,
            when,
            focus_input: false,
            editing: None,
            channel: None,
            _subscription: subscription,
            _when_subscription: when_subscription,
        }
    }

    /// The dialog's open state, for the window's `dialog` wrapper.
    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let clock = crate::settings::ClockFormat::current(cx);
        crate::when::reset(&self.when, None, &crate::clock::now(), clock, cx);
        self.editing = None;
        self.channel = None;
        self.handle.open(window, cx);
        self.focus_input = true;
        cx.notify();
    }

    /// Opens it about a channel (#1835): the words name the channel, and the
    /// reminder's notification opens it.
    pub fn open_for_channel(
        &mut self,
        channel_id: SharedString,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open(window, cx);
        self.channel = Some(channel_id.to_string());
        self.input.update(cx, |input, cx| {
            input.set_value(t!("memo-channel-text", name = name.to_string()), window, cx)
        });
    }

    fn set(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        let Some(due_ms) = self.due_ms(cx) else {
            return;
        };
        let memo = Memo {
            text,
            due_ms,
            repeat: self.repeat.take(),
            channel_id: self.channel.take(),
        };
        let replaced = self.editing.take();
        if replaced.is_some() {
            self.wait = WAITS[1];
        }
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| {
                if let Some(old) = &replaced {
                    settings.memos.retain(|kept| kept != old);
                }
                add(&mut settings.memos, memo)
            })
        });
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.handle.close(window, cx);
        cx.emit(MemosChanged);
    }

    /// When the reminder would come: after the wait, or at the time
    /// picked if it is still ahead.
    fn due_ms(&self, cx: &App) -> Option<i64> {
        if self.wait == AT_TIME {
            crate::when::picked(&self.when, &crate::clock::now(), cx).map(|at| at * 1000)
        } else {
            Some(crate::channel::now_ms() + self.wait * 60_000)
        }
    }

    /// Puts a waiting reminder back in the fields to change (#1809):
    /// its words, its time as a picked time, and how it repeats.
    fn change(&mut self, memo: &Memo, window: &mut Window, cx: &mut Context<Self>) {
        let now = crate::clock::now();
        let at = jiff::Timestamp::from_millisecond(memo.due_ms)
            .ok()
            .map(|at| at.to_zoned(now.time_zone().clone()));
        let clock = crate::settings::ClockFormat::current(cx);
        crate::when::reset(&self.when, at.as_ref(), &now, clock, cx);
        self.wait = AT_TIME;
        self.repeat = memo.repeat;
        self.channel = memo.channel_id.clone();
        self.input.update(cx, |input, cx| {
            input.set_value(memo.text.clone(), window, cx)
        });
        self.editing = Some(memo.clone());
        self.focus_input = true;
        cx.notify();
    }

    fn stop_changing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.wait = WAITS[1];
        self.repeat = None;
        cx.notify();
    }

    fn remove(&mut self, memo: &Memo, cx: &mut Context<Self>) {
        let memo = memo.clone();
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| settings.memos.retain(|kept| *kept != memo))
        });
        cx.emit(MemosChanged);
        cx.notify();
    }
}

impl Render for MemoDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if self.focus_input {
            self.focus_input = false;
            let focus = self.input.read(cx).focus_handle(cx);
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
        let empty = self.input.read(cx).value().trim().is_empty();
        let settings = SettingsStore::global(cx).read(cx).get();
        let clock = settings.clock;
        let now = crate::clock::now();
        let waiting: Vec<Memo> = settings.memos.clone();
        let editing = self.editing.clone();
        let waits = div()
            .flex()
            .flex_wrap()
            .gap(theme.space(1.))
            .children(WAITS.into_iter().map(|minutes| {
                Button::new(gpui_kit::ElementId::Name(
                    format!("memo.wait.{minutes}").into(),
                ))
                .variant(if minutes == self.wait {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Ghost
                })
                .size(ButtonSize::Sm)
                .label(wait_label(minutes))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.wait = minutes;
                    cx.notify();
                }))
            }))
            .child(
                Button::new("memo.wait.at")
                    .variant(if self.wait == AT_TIME {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    })
                    .size(ButtonSize::Sm)
                    .label(t!("memo-at-time"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.wait = AT_TIME;
                        cx.notify();
                    })),
            );
        let at_time = self.wait == AT_TIME;
        let past = at_time && self.due_ms(cx).is_none();
        let repeats = div().flex().flex_wrap().gap(theme.space(1.)).children(
            [
                (None, t!("memo-repeat-once")),
                (Some(Repeat::Weekdays), t!("memo-repeat-weekdays")),
                (Some(Repeat::Weekly), t!("memo-repeat-weekly")),
            ]
            .into_iter()
            .enumerate()
            .map(|(index, (repeat, label))| {
                Button::new(gpui_kit::ElementId::Name(
                    format!("memo.repeat.{index}").into(),
                ))
                .variant(if repeat == self.repeat {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Ghost
                })
                .size(ButtonSize::Sm)
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.repeat = repeat;
                    cx.notify();
                }))
            }),
        );
        let list = (!waiting.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(theme.space(1.))
                .pt(theme.space(2.))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.colors.muted_foreground)
                        .child(t!("memo-waiting")),
                )
                .children(waiting.into_iter().enumerate().map(|(index, memo)| {
                    let mut when =
                        crate::scheduled::when_label(memo.due_ms, &now, clock).to_string();
                    match memo.repeat {
                        Some(Repeat::Weekdays) => {
                            when = format!("{when} · {}", t!("memo-repeats-weekdays"))
                        }
                        Some(Repeat::Weekly) => {
                            when = format!("{when} · {}", t!("memo-repeats-weekly"))
                        }
                        None => {}
                    }
                    div()
                        .id(gpui_kit::ElementId::Name(
                            format!("memo.row.{index}").into(),
                        ))
                        .flex()
                        .items_center()
                        .gap(theme.space(2.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().truncate().child(memo.text.clone()))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.colors.muted_foreground)
                                        .child(when),
                                ),
                        )
                        .child({
                            let changing = editing.as_ref() == Some(&memo);
                            let memo = memo.clone();
                            Button::new(gpui_kit::ElementId::Name(
                                format!("memo.change.{index}").into(),
                            ))
                            .variant(if changing {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .size(ButtonSize::Sm)
                            .label(t!("memo-change"))
                            .on_click(cx.listener(
                                move |this, _, window, cx| this.change(&memo, window, cx),
                            ))
                        })
                        .child(
                            Button::new(gpui_kit::ElementId::Name(
                                format!("memo.remove.{index}").into(),
                            ))
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .label(t!("memo-remove"))
                            .on_click(cx.listener(move |this, _, _, cx| this.remove(&memo, cx))),
                        )
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap(theme.space(2.))
            .child(dialog_title("memo.title", cx).child(t!("memo-title")))
            .child(dialog_description("memo.description", cx).child(t!("memo-description")))
            .child(Input::new(&self.input).aria_label(t!("memo-title")))
            .child(waits)
            .when(at_time, |dialog| {
                dialog.child(
                    crate::ui::date_time_picker::DateTimePicker::new("memo.when", &self.when)
                        .aria_label(t!("memo-at-time")),
                )
            })
            .when(past, |dialog| {
                dialog.child(
                    div()
                        .text_xs()
                        .text_color(theme.colors.muted_foreground)
                        .child(t!("memo-at-past")),
                )
            })
            .child(repeats)
            .when_some(list, |dialog, list| dialog.child(list))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(theme.space(2.))
                    .pt(theme.space(2.))
                    .child(
                        Button::new("memo.cancel")
                            .variant(ButtonVariant::Outline)
                            .label(t!("memo-close"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.handle.close(window, cx)),
                            ),
                    )
                    .when(editing.is_some(), |row| {
                        row.child(
                            Button::new("memo.stop-changing")
                                .variant(ButtonVariant::Ghost)
                                .label(t!("memo-change-cancel"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.stop_changing(window, cx)
                                })),
                        )
                    })
                    .child(
                        Button::new("memo.set")
                            .label(if editing.is_some() {
                                t!("memo-save")
                            } else {
                                t!("memo-set")
                            })
                            .disabled(empty || past)
                            .on_click(cx.listener(|this, _, window, cx| this.set(window, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_soonest_reminders_stay() {
        let mut memos = Vec::new();
        for due_ms in (0..25).rev() {
            add(
                &mut memos,
                Memo {
                    text: format!("{due_ms}"),
                    due_ms,
                    repeat: None,
                    channel_id: None,
                },
            );
        }
        assert_eq!(memos.len(), MAX);
        assert_eq!(memos[0].due_ms, 0);
        assert_eq!(memos[MAX - 1].due_ms, MAX as i64 - 1);
    }

    #[test]
    fn repeats_skip_weekends_and_missed_days() {
        let zone = jiff::tz::TimeZone::get("Europe/Berlin").unwrap();
        let at = |text: &str| {
            text.parse::<jiff::civil::DateTime>()
                .unwrap()
                .to_zoned(zone.clone())
                .unwrap()
                .timestamp()
                .as_millisecond()
        };
        // Friday 9:00, fired: next is Monday 9:00.
        let friday = at("2026-12-11T09:00");
        assert_eq!(
            next_due(friday, Repeat::Weekdays, friday, &zone),
            Some(at("2026-12-14T09:00"))
        );
        // Asleep until Wednesday noon: Thursday 9:00, once.
        assert_eq!(
            next_due(friday, Repeat::Weekdays, at("2026-12-16T12:00"), &zone),
            Some(at("2026-12-17T09:00"))
        );
        // Over the clock change, still 9:00 on the wall.
        let before = at("2026-03-26T09:00");
        assert_eq!(
            next_due(before, Repeat::Weekly, before, &zone),
            Some(at("2026-04-02T09:00"))
        );
    }
}
