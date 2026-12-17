//! Keep dialog hosts mounted for focus restoration, but separate their layout
//! from the scrolling transcript. DialogHandle::open/close refresh the window,
//! and changes to the owner or a child invalidate the cached layer normally.

use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, IntoElement, Render, StyleRefinement,
    Styled as _, Subscription, WeakEntity, Window, div,
};

pub(crate) struct DialogLayer<T: 'static> {
    owner: WeakEntity<T>,
    build: fn(&mut T, &mut Window, &mut Context<T>) -> AnyElement,
    _follow: Subscription,
}

impl<T: 'static> DialogLayer<T> {
    pub(crate) fn cached(
        slot: &mut Option<Entity<Self>>,
        cx: &mut Context<T>,
        build: fn(&mut T, &mut Window, &mut Context<T>) -> AnyElement,
    ) -> AnyElement {
        let layer = slot.get_or_insert_with(|| {
            let owner = cx.entity();
            cx.new(|cx| Self {
                owner: owner.downgrade(),
                build,
                _follow: cx.observe(&owner, |_, _, cx| cx.notify()),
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
            .update(cx, |owner, cx| (self.build)(owner, window, cx))
            .unwrap_or_else(|_| div().into_any_element())
    }
}
