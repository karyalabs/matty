//! Keep dialog hosts mounted for focus restoration, but separate their layout
//! from the scrolling transcript. DialogHandle::open/close redraw the layer,
//! and changes to the owner or a child invalidate the cached layer normally.

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, IntoElement, Render,
    StyleRefinement, Styled as _, Subscription, WeakEntity, Window, div,
};

/// What a window does when GPUI says focus is lost: `window_focus` takes it,
/// unless focus is on something that is on screen. A layer's dialog gives
/// focus back as it closes, in the middle of a frame whose transcript and
/// composer were laid out before it, so that frame has no focus of its own
/// although the next one does. Drawing the window's own view again is that
/// next frame, and leaves the panes in it as they are.
pub(crate) fn focus_lost<T: 'static>(
    window_focus: &FocusHandle,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    if window
        .focused(cx)
        .is_some_and(|focused| focused.is_rendered(window))
    {
        cx.defer_in(window, |_, _, cx| cx.notify());
    } else {
        window.focus(window_focus, cx);
    }
}

pub(crate) struct DialogLayer<T: 'static> {
    owner: WeakEntity<T>,
    build: fn(&mut T, &mut Window, &mut Context<T>) -> AnyElement,
    any_open: fn(&T, &App) -> bool,
    was_open: bool,
    _follow: Subscription,
}

impl<T: 'static> DialogLayer<T> {
    pub(crate) fn cached(
        slot: &mut Option<Entity<Self>>,
        cx: &mut Context<T>,
        was_open: bool,
        any_open: fn(&T, &App) -> bool,
        build: fn(&mut T, &mut Window, &mut Context<T>) -> AnyElement,
    ) -> AnyElement {
        let layer = slot.get_or_insert_with(|| {
            let owner = cx.entity();
            cx.new(|cx| Self {
                owner: owner.downgrade(),
                build,
                any_open,
                was_open,
                _follow: cx.observe(&owner, |this: &mut Self, owner, cx| {
                    let open = (this.any_open)(owner.read(cx), cx);
                    if open || this.was_open {
                        this.was_open = open;
                        cx.notify();
                    }
                }),
            })
        });
        layer
            .clone()
            .cached(
                StyleRefinement::default()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .into_any_element()
    }
}

impl<T: 'static> Render for DialogLayer<T> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.owner
            .update(cx, |owner, cx| {
                self.was_open = (self.any_open)(owner, cx);
                (self.build)(owner, window, cx)
            })
            .unwrap_or_else(|_| div().into_any_element())
    }
}
