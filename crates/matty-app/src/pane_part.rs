//! What a pane shows over and under its messages, each part a view of its
//! own. Scrolling the messages or moving the pointer over them draws the
//! pane again, as every view around a changed one is; its parts then keep
//! their last frame. A part draws again when its pane is notified, or
//! something in the part is.

use gpui_kit::base::ElementExt as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Pixels, Render,
    StyleRefinement, Styled as _, Subscription, WeakEntity, Window, div,
};

use crate::channel::composer_box;

pub(crate) struct PanePart<T: 'static> {
    owner: WeakEntity<T>,
    build: fn(&mut T, &mut Window, &mut Context<T>) -> AnyElement,
    /// As tall as it was last laid out, for GPUI to keep its frame: a kept
    /// view isn't measured. `None` once that may have changed, to measure
    /// it again.
    height: Option<Pixels>,
    /// How wide the window and the pane were then: text wraps to them.
    widths: (Pixels, f32),
    _follow: [Subscription; 2],
}

impl<T: 'static> PanePart<T> {
    pub(crate) fn draw(
        slot: &mut Option<Entity<Self>>,
        pane_width: f32,
        window: &Window,
        cx: &mut Context<T>,
        build: fn(&mut T, &mut Window, &mut Context<T>) -> AnyElement,
    ) -> AnyElement {
        let widths = (window.viewport_size().width, pane_width);
        let part = slot
            .get_or_insert_with(|| {
                let owner = cx.entity();
                cx.new(|cx| Self {
                    owner: owner.downgrade(),
                    build,
                    height: None,
                    widths,
                    _follow: [
                        cx.observe(&owner, |this: &mut Self, _, cx| this.changed(cx)),
                        // An animation in the part, asking for its next frame.
                        cx.observe_self(|this, _| this.height = None),
                    ],
                })
            })
            .clone();
        let height = part.update(cx, |part, _| {
            // A hot reload leaves the address of the first one behind.
            part.build = build;
            if std::mem::replace(&mut part.widths, widths) != widths {
                part.height = None;
            }
            part.height
        });
        match height.filter(|_| !composer_box::sliding(cx)) {
            Some(height) => part
                .cached(
                    StyleRefinement::default()
                        .w_full()
                        .h(height)
                        .flex_shrink_0(),
                )
                .into_any_element(),
            None => part.into_any_element(),
        }
    }

    /// Draws the part again at whatever height it now takes.
    pub(crate) fn changed(&mut self, cx: &mut Context<Self>) {
        self.height = None;
        cx.notify();
    }
}

impl<T: 'static> Render for PanePart<T> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sliding = composer_box::sliding(cx);
        let content = self
            .owner
            .update(cx, |owner, cx| (self.build)(owner, window, cx))
            .unwrap_or_else(|_| div().into_any_element());
        if sliding {
            self.height = None;
        }
        let given = self.height;
        let part = cx.entity().downgrade();
        div()
            .relative()
            .w_full()
            .flex_shrink_0()
            .child(content)
            .on_prepaint(move |bounds, _, cx| {
                let height = bounds.size.height;
                match given {
                    // It outgrew the height it was given, as a wrapped draft
                    // does in a narrower pane: draw it again, measured.
                    Some(given) if f32::from(given - height).abs() >= 1. => {
                        crate::later::soon(&part, cx, |this, cx| this.changed(cx));
                    }
                    Some(_) => {}
                    None if sliding => {}
                    None => {
                        part.update(cx, |this, _| this.height = Some(height)).ok();
                    }
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::Transcript;
    use gpui_kit::TestAppContext;

    /// Draws its parts with the functions of before or after a hot reload.
    #[derive(Default)]
    struct Pane {
        reloaded: bool,
        part: Option<Entity<PanePart<Self>>>,
        transcript: Option<Entity<Transcript<Self>>>,
        drawn: Vec<&'static str>,
    }

    impl Pane {
        fn before(&mut self, _: &mut Window, _: &mut Context<Self>) -> AnyElement {
            self.drawn.push("before");
            div().into_any_element()
        }

        fn after(&mut self, _: &mut Window, _: &mut Context<Self>) -> AnyElement {
            self.drawn.push("after");
            div().into_any_element()
        }
    }

    impl Render for Pane {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let build = if self.reloaded {
                Self::after
            } else {
                Self::before
            };
            let generation = |pane: &Self| u64::from(pane.reloaded);
            let now = generation(self);
            div()
                .size_full()
                .child(PanePart::draw(&mut self.part, 100., window, cx, build))
                .child(Transcript::draw(
                    &mut self.transcript,
                    generation,
                    now,
                    build,
                    cx,
                ))
        }
    }

    /// The parts live longer than the code: `scripts/dev` swaps it under
    /// them, and the next frame has to come from the new one.
    #[gpui_kit::test]
    fn parts_draw_with_the_function_they_were_given_last(cx: &mut TestAppContext) {
        let (pane, cx) = cx.add_window_view(|_, _| Pane::default());
        cx.run_until_parked();
        pane.update(cx, |pane, cx| {
            assert!(pane.drawn.contains(&"before"));
            pane.drawn.clear();
            pane.reloaded = true;
            cx.notify();
        });
        cx.run_until_parked();
        pane.update(cx, |pane, _| assert_eq!(pane.drawn, ["after", "after"]));
    }
}
