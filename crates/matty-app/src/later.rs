//! A view's work for a moment from now.

use std::time::Duration;

use gpui_kit::{Context, Task, Window};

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
