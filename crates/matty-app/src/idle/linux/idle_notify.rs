//! The idle time from the compositor's `ext-idle-notify-v1`, which KDE
//! Plasma, Sway, Hyprland, niri and other wlroots desktops offer. It never
//! gives a number: it says when the user has been idle for a timeout and
//! when they're back. With the timeout at the minute that counts as recent
//! input, that is all the automatic Away needs.
//!
//! A connection of its own, on a thread of its own that sleeps until the
//! compositor writes, so GPUI's connection is left alone.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, Proxy as _, QueueHandle};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::{
    self, ExtIdleNotificationV1,
};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;

/// How long without input before the compositor says the user is idle.
const TIMEOUT: Duration = super::super::ACTIVE_WITHIN;

/// What the compositor last said.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Notified {
    /// Input within the timeout: nothing yet, or back since.
    Active,
    /// No input since this long before `Instant`, when it said so.
    Idled(Instant),
    /// The connection ended.
    Gone,
}

impl Notified {
    /// The idle time at `now`. Active reads as none at all: the input came
    /// within the timeout, which is all the automatic Away asks.
    pub(super) fn idle_at(self, now: Instant) -> Option<Duration> {
        match self {
            Self::Active => Some(Duration::ZERO),
            Self::Idled(at) => Some(now.saturating_duration_since(at) + TIMEOUT),
            Self::Gone => None,
        }
    }

    fn heard(&mut self, event: &ext_idle_notification_v1::Event, now: Instant) {
        match event {
            ext_idle_notification_v1::Event::Idled => *self = Self::Idled(now),
            ext_idle_notification_v1::Event::Resumed => *self = Self::Active,
            _ => {}
        }
    }
}

/// The idle time, or `None` where the compositor doesn't offer
/// `ext-idle-notify-v1`.
pub(super) fn idle() -> Option<Duration> {
    // Started once: a compositor without it doesn't grow it later.
    static WATCH: OnceLock<Option<Arc<Mutex<Notified>>>> = OnceLock::new();
    let notified = WATCH.get_or_init(watch).as_ref()?;
    let notified = *notified.lock().ok()?;
    notified.idle_at(Instant::now())
}

struct Watch(Arc<Mutex<Notified>>);

fn watch() -> Option<Arc<Mutex<Notified>>> {
    let connection = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<Watch>(&connection).ok()?;
    let handle = queue.handle();
    let notifier: ExtIdleNotifierV1 = globals.bind(&handle, 1..=2, ()).ok()?;
    let seat: WlSeat = globals.bind(&handle, 1..=1, ()).ok()?;
    let timeout = u32::try_from(TIMEOUT.as_millis()).ok()?;
    // Version 2 counts input only, as the other platforms' idle times do:
    // a video that holds off the screen saver doesn't keep the user Online.
    let notification = if notifier.version() >= 2 {
        notifier.get_input_idle_notification(timeout, &seat, &handle, ())
    } else {
        notifier.get_idle_notification(timeout, &seat, &handle, ())
    };
    let notified = Arc::new(Mutex::new(Notified::Active));
    let mut state = Watch(notified.clone());
    std::thread::Builder::new()
        .name("idle-notify".into())
        .spawn(move || {
            let _keep = (notifier, seat, notification);
            while queue.blocking_dispatch(&mut state).is_ok() {}
            if let Ok(mut notified) = state.0.lock() {
                *notified = Notified::Gone;
            }
        })
        .ok()?;
    Some(notified)
}

impl Dispatch<WlRegistry, GlobalListContents> for Watch {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as wayland_client::Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for Watch {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: <WlSeat as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtIdleNotifierV1, ()> for Watch {
    fn event(
        _: &mut Self,
        _: &ExtIdleNotifierV1,
        _: <ExtIdleNotifierV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtIdleNotificationV1, ()> for Watch {
    fn event(
        state: &mut Self,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Ok(mut notified) = state.0.lock() {
            notified.heard(&event, Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::idle::{AWAY_AFTER, Presence};

    #[test]
    fn active_reads_as_recent_input_and_idled_counts_from_before_the_timeout() {
        let now = Instant::now();
        assert_eq!(Notified::Active.idle_at(now), Some(Duration::ZERO));
        let idled = Notified::Idled(now);
        assert_eq!(idled.idle_at(now), Some(TIMEOUT));
        assert_eq!(
            idled.idle_at(now + Duration::from_secs(90)),
            Some(TIMEOUT + Duration::from_secs(90))
        );
        assert_eq!(Notified::Gone.idle_at(now), None);
    }

    #[test]
    fn idled_then_resumed_goes_back_to_active() {
        let now = Instant::now();
        let mut notified = Notified::Active;
        notified.heard(&ext_idle_notification_v1::Event::Idled, now);
        assert_eq!(notified, Notified::Idled(now));
        notified.heard(&ext_idle_notification_v1::Event::Resumed, now);
        assert_eq!(notified, Notified::Active);
    }

    /// What the presence machine makes of it: Active while input comes,
    /// Away once the server's timeout has passed since the last Active,
    /// and Active again at the first check after the compositor says the
    /// user is back.
    #[test]
    fn presence_follows_the_notifications() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut presence = Presence::default();
        let mut notified = Notified::Active;
        assert_eq!(presence.check(notified.idle_at(at(0)), at(0)), Some(true));
        // The last input at 10 s; the compositor says so a minute later.
        notified.heard(&ext_idle_notification_v1::Event::Idled, at(70));
        assert_eq!(presence.check(notified.idle_at(at(90)), at(90)), None);
        // Five minutes from the last input, which came after the last
        // Active the server heard.
        let away = 10 + AWAY_AFTER.as_secs();
        assert_eq!(
            presence.check(notified.idle_at(at(away - 1)), at(away - 1)),
            None
        );
        assert_eq!(
            presence.check(notified.idle_at(at(away)), at(away)),
            Some(false)
        );
        notified.heard(&ext_idle_notification_v1::Event::Resumed, at(away + 40));
        assert_eq!(
            presence.check(notified.idle_at(at(away + 50)), at(away + 50)),
            Some(true)
        );
    }
}
