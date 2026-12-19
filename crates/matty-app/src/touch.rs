//! Touch input on a phone, where there is no pointer to hover with and no
//! second button to click.

use gpui_kit::{
    BackGestureEvent, BackGesturePhase, Context, DispatchPhase, IntoElement, LongPressEvent,
    Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, Styled as _, TouchPhase,
    WeakEntity, canvas,
};

/// Makes a long press act as a right click, for the whole window.
///
/// Every menu the desktop opens on a right click (a post, a thread, a
/// sidebar row, a member, a link) then opens on a long press, without touch
/// code in each of them. An element that claims the long press itself, such
/// as a tooltip, keeps it: this listener is painted first, so it runs last.
pub fn long_press_as_right_click() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |_, _, window, _| {
            window.on_mouse_event(|event: &LongPressEvent, phase, window, cx| {
                if !phase.bubble()
                    || event.phase != TouchPhase::Started
                    || window.default_prevented()
                {
                    return;
                }
                window.prevent_default();
                let position = event.start_position;
                // Not from inside this dispatch: the window's mouse listeners
                // are taken out while it runs.
                window.defer(cx, move |window, cx| {
                    window.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            button: MouseButton::Right,
                            position,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                            first_mouse: false,
                        }),
                        cx,
                    );
                    window.dispatch_event(
                        PlatformInput::MouseUp(MouseUpEvent {
                            button: MouseButton::Right,
                            position,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                        }),
                        cx,
                    );
                });
            });
        },
    )
    .absolute()
    .size_0()
}

/// Runs `back` on the view when a back swipe from the screen's edge
/// completes, for the whole window: the pages a phone shows are drawers,
/// which cover the elements a per-element listener would hang on.
pub fn back_swipe<V: 'static>(
    view: WeakEntity<V>,
    back: fn(&mut V, &mut Context<V>),
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let view = view.clone();
            window.on_mouse_event(move |event: &BackGestureEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                match event.phase {
                    BackGesturePhase::Started => window.prevent_default(),
                    BackGesturePhase::Committed => {
                        view.update(cx, back).ok();
                    }
                    BackGesturePhase::Progressed | BackGesturePhase::Cancelled => {}
                }
            });
        },
    )
    .absolute()
    .size_0()
}
