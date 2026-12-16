//! The automatic Away: how long the computer has had no keyboard or pointer
//! input, and what to tell the server about it, as the official desktop app
//! does. The server keeps a status the user picked (Away, Do Not Disturb,
//! Offline, Out of Office) and only moves an automatic Online to Away and
//! back.
//!
//! The server sets Away on its own once no client has said the user is
//! active for its away timeout, so Active is said only for fresh input: in
//! Matty's window at once, elsewhere from the whole system's idle time,
//! so someone typing in another app stays Online. Where that can't be read
//! (the web, a Wayland desktop without an idle service), Matty's own input
//! still counts and the server's timeout does the rest.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    App, DispatchPhase, IntoElement, MouseDownEvent, MouseMoveEvent, ScrollEvent, Styled as _,
    canvas,
};
use web_time::Instant;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

/// Idle this long and the server hears the user is away: its default
/// away timeout (`UserStatusAwayTimeout`), which it doesn't tell clients.
/// The server checks against its own timeout, so on a server set longer
/// this is a no-op, and on one set shorter it has gone Away already.
pub const AWAY_AFTER: Duration = Duration::from_secs(5 * 60);
/// Idle this long and what notifies meanwhile is summed up on return
/// (#1795): a coffee break says nothing.
pub const SUMMARY_AFTER: Duration = Duration::from_secs(30 * 60);
/// How often the idle time is read.
pub const CHECK_EVERY: Duration = Duration::from_secs(30);
/// Input this recent means the user is at the computer: the official
/// desktop app's threshold.
const ACTIVE_WITHIN: Duration = Duration::from_secs(60);
/// How often the server hears Active again while the user keeps at it, as
/// from the desktop app. Each one restarts the server's away timeout.
const REPEAT_EVERY: Duration = Duration::from_secs(60);

/// How long the computer has had no input, or `None` where that can't be
/// read.
pub async fn system_idle() -> Option<Duration> {
    #[cfg(target_os = "linux")]
    return linux::idle().await;
    #[cfg(target_os = "macos")]
    return macos::idle();
    #[cfg(target_os = "windows")]
    return windows::idle();
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    None
}

/// What the servers have heard about the user being at the computer, and
/// what they should hear next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Presence {
    /// The last input seen, in Matty or, by the idle time, anywhere.
    input: Option<Instant>,
    /// When the servers last heard Active.
    active_at: Option<Instant>,
    /// Away was said since then.
    away: bool,
}

impl Presence {
    /// Input in Matty's window at `now`: `true` when the servers should
    /// hear Active now.
    pub fn input(&mut self, now: Instant) -> bool {
        self.input = Some(now);
        self.say_active(now)
    }

    /// The computer's idle time, read at `now` (`None` where it can't be):
    /// whether the servers should hear Active (`Some(true)`) or Away
    /// (`Some(false)`), or `None` while the last word stands.
    pub fn check(&mut self, idle: Option<Duration>, now: Instant) -> Option<bool> {
        if let Some(input) = idle.and_then(|idle| now.checked_sub(idle)) {
            self.input = self.input.max(Some(input));
        }
        let input = self.input?;
        if now.duration_since(input) < ACTIVE_WITHIN {
            return self.say_active(now).then_some(true);
        }
        // Quiet in Matty alone is no reason: the user may be busy in
        // another app. And the server counts its timeout from the last
        // Active it heard, which can come after the input it was for.
        let quiet_since = input.max(self.active_at.unwrap_or(input));
        if idle.is_some() && !self.away && now.duration_since(quiet_since) >= AWAY_AFTER {
            self.away = true;
            return Some(false);
        }
        None
    }

    fn say_active(&mut self, now: Instant) -> bool {
        let due = self.away
            || self
                .active_at
                .is_none_or(|at| now.duration_since(at) >= REPEAT_EVERY);
        if due {
            self.active_at = Some(now);
            self.away = false;
        }
        due
    }
}

/// An empty element that calls `on_input` for each pointer input to the
/// window it is drawn in: any click, which is always the user, but moves
/// and scrolls only while the window is active, as a window opening under
/// a resting pointer gets a move too. It goes first among the window's
/// children: capture listeners run in paint order and any may stop the
/// event.
pub fn pointer_input(on_input: impl Fn(&mut App) + 'static) -> impl IntoElement {
    let on_input: Rc<dyn Fn(&mut App)> = Rc::new(on_input);
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let input = on_input.clone();
            window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    input(cx);
                }
            });
            let input = on_input.clone();
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && window.is_window_active() {
                    input(cx);
                }
            });
            let input = on_input.clone();
            window.on_mouse_event(move |_: &ScrollEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && window.is_window_active() {
                    input(cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn input_in_matty_says_active_at_once_then_once_a_minute() {
        let start = Instant::now();
        let mut presence = Presence::default();
        assert!(presence.input(start));
        assert!(!presence.input(start + secs(1)));
        assert!(!presence.input(start + secs(59)));
        assert!(presence.input(start + secs(60)), "again after a minute");
    }

    #[test]
    fn input_elsewhere_says_active_within_a_check() {
        let start = Instant::now();
        let at = |seconds| start + secs(seconds);
        let mut presence = Presence::default();
        assert_eq!(presence.check(Some(secs(5)), at(0)), Some(true));
        assert_eq!(presence.check(Some(secs(2)), at(30)), None);
        assert_eq!(
            presence.check(Some(secs(10)), at(60)),
            Some(true),
            "still typing in another app a minute on"
        );
        // A minute without input anywhere: no more Active, so the server's
        // timeout runs.
        assert_eq!(presence.check(Some(secs(70)), at(120)), None);
        assert_eq!(presence.check(Some(secs(100)), at(150)), None);
    }

    #[test]
    fn idle_past_the_away_timeout_says_away_once() {
        let start = Instant::now();
        let at = |seconds| start + secs(seconds);
        let mut presence = Presence::default();
        // Last input at 0, heard as Active at 20.
        assert_eq!(presence.check(Some(secs(20)), at(20)), Some(true));
        // Counted from the Active the server heard, not from the input.
        assert_eq!(presence.check(Some(AWAY_AFTER), at(300)), None);
        assert_eq!(presence.check(Some(secs(320)), at(320)), Some(false));
        assert_eq!(presence.check(Some(secs(350)), at(350)), None, "said once");
        assert_eq!(presence.check(Some(secs(3600)), at(3600)), None);
        // Back: Active at once, even within a minute of the last one.
        assert_eq!(presence.check(Some(secs(1)), at(3630)), Some(true));
    }

    #[test]
    fn input_in_matty_after_away_says_active_at_once() {
        let start = Instant::now();
        let at = |seconds| start + secs(seconds);
        let mut presence = Presence::default();
        assert!(presence.input(at(0)));
        assert_eq!(presence.check(Some(secs(400)), at(400)), Some(false));
        assert!(presence.input(at(410)));
        assert_eq!(
            presence.check(Some(secs(15)), at(425)),
            None,
            "heard already"
        );
    }

    #[test]
    fn without_an_idle_time_only_input_in_matty_counts_and_away_is_left_to_the_server() {
        let start = Instant::now();
        let at = |seconds| start + secs(seconds);
        let mut presence = Presence::default();
        assert_eq!(presence.check(None, at(0)), None, "nothing known yet");
        assert!(presence.input(at(10)));
        assert_eq!(presence.check(None, at(30)), None);
        assert_eq!(presence.check(None, at(3600)), None);
        assert!(presence.input(at(3601)));
    }

    struct Pointed(Rc<std::cell::Cell<usize>>);

    impl gpui_kit::Render for Pointed {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl IntoElement {
            use gpui_kit::ParentElement as _;
            let count = self.0.clone();
            gpui_kit::div()
                .size_full()
                .child(pointer_input(move |_| count.set(count.get() + 1)))
        }
    }

    /// Moving, scrolling and clicking over the window count while it is
    /// active; inactive, only a click does.
    #[gpui_kit::test]
    fn pointer_input_counts_in_the_active_window_and_any_click(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{Modifiers, MouseButton, ScrollDelta, point, px};
        let count = Rc::new(std::cell::Cell::new(0));
        let window = cx.add_window({
            let count = count.clone();
            move |_, _| Pointed(count)
        });
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        assert!(cx.update(|window, _| window.is_window_active()));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let at = point(px(20.), px(20.));
        cx.simulate_mouse_move(at, None, Modifiers::none());
        assert_eq!(count.get(), 1, "a move");
        cx.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(10.))),
            ..Default::default()
        });
        assert_eq!(count.get(), 2, "a scroll");

        cx.deactivate_window();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.simulate_mouse_move(point(px(30.), px(30.)), None, Modifiers::none());
        cx.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(10.))),
            ..Default::default()
        });
        assert_eq!(count.get(), 2, "inactive, moves and scrolls don't count");
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        assert_eq!(count.get(), 3, "a click into the window does");
    }

    #[test]
    fn idle_longer_than_the_clock_reaches_counts_as_long_idle() {
        let start = Instant::now();
        let mut presence = Presence::default();
        assert!(presence.input(start));
        assert_eq!(
            presence.check(Some(Duration::MAX), start + secs(400)),
            Some(false)
        );
    }
}
