//! A view's work for a moment from now.

use std::time::Duration;

use gpui_kit::{App, Context, Task, WeakEntity, Window};

/// Runs `then` once `wait` has passed, unless the view is gone or the task
/// was dropped by then.
pub(crate) trait Later<V> {
    fn after(
        &self,
        wait: Duration,
        then: impl FnOnce(&mut V, &mut Context<V>) + 'static,
    ) -> Task<()>;

    fn after_in(
        &self,
        wait: Duration,
        window: &Window,
        then: impl FnOnce(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Task<()>;
}

impl<V: 'static> Later<V> for Context<'_, V> {
    fn after(
        &self,
        wait: Duration,
        then: impl FnOnce(&mut V, &mut Context<V>) + 'static,
    ) -> Task<()> {
        self.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, then).ok();
        })
    }

    fn after_in(
        &self,
        wait: Duration,
        window: &Window,
        then: impl FnOnce(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Task<()> {
        self.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update_in(cx, then).ok();
        })
    }
}

/// Runs `then` on `view` once what is being updated or painted now is done,
/// unless the view is gone.
pub(crate) fn soon<V: 'static>(
    view: &WeakEntity<V>,
    cx: &mut App,
    then: impl FnOnce(&mut V, &mut Context<V>) + 'static,
) {
    let view = view.clone();
    cx.defer(move |cx| {
        view.update(cx, then).ok();
    });
}

/// The moment a view draws again by itself, and the wait for it.
pub(crate) type Redraw = Option<(i64, Task<()>)>;

/// Draws `view` again at `next`, if anything comes back then, with the wait
/// kept in `slot`; both times are Unix milliseconds.
pub(crate) fn redraw_at<V: 'static>(
    view: &mut V,
    slot: fn(&mut V) -> &mut Redraw,
    next: Option<i64>,
    now: i64,
    cx: &mut Context<V>,
) {
    let kept = slot(view);
    if kept.as_ref().map(|(at, _)| *at) == next {
        return;
    }
    // At most a minute at a time: the timer stops while the computer sleeps,
    // and drawing waits again if it isn't time yet.
    *kept = next.map(|next| {
        let wait = Duration::from_millis((next - now + 500).clamp(0, 60_000) as u64);
        let wake = cx.after(wait, move |view, cx| {
            *slot(view) = None;
            cx.notify();
        });
        (next, wake)
    });
}
