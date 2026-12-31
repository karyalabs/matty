//! What the window tests share: the main window over the preview fixtures,
//! and what it draws.

pub mod reader;

use std::time::Duration;

use gpui_kit::test::ElementSnapshot;
use gpui_kit::{
    AnyView, Bounds, IntoElement, Modifiers, MouseButton, Pixels, Point, Render, TestAppContext,
    VisualTestContext, point, px,
};

/// The window's root: the view alone.
pub struct Root(pub AnyView);

impl Render for Root {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        self.0.clone()
    }
}

/// The main window over the fixtures `preview` names (`MATTY_PREVIEW`), and
/// its view.
pub fn main_view(cx: &mut TestAppContext, preview: &str) -> (AnyView, VisualTestContext) {
    init(cx, preview);
    open_view(cx)
}

/// Turns the fixtures `preview` names on, and sets the app up.
pub fn init(cx: &mut TestAppContext, preview: &str) {
    matty_app::preview::set(preview.into());
    cx.update(matty_app::test_support::init);
}

/// The main window and its view, after [`init`].
pub fn open_view(cx: &mut TestAppContext) -> (AnyView, VisualTestContext) {
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let view = window.read_with(cx, |root, _| root.0.clone()).unwrap();
    (view, VisualTestContext::from_window(window.into(), cx))
}

/// The main window over the fixtures `preview` names, once it has loaded.
pub fn main_window(cx: &mut TestAppContext, preview: &str) -> VisualTestContext {
    let (_, cx) = main_view(cx, preview);
    cx.run_until_parked();
    cx
}

/// [`main_view`] as the active window: typing reaches a field only there.
pub fn active_view(cx: &mut TestAppContext, preview: &str) -> (AnyView, VisualTestContext) {
    init(cx, preview);
    open_active(cx)
}

/// [`open_view`] as the active window.
pub fn open_active(cx: &mut TestAppContext) -> (AnyView, VisualTestContext) {
    let (view, mut cx) = open_view(cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (view, cx)
}

/// Moves the pointer to `label`, clicks, and lets what opens finish.
pub fn click(cx: &mut VisualTestContext, label: &str) {
    let at = cx.center(label);
    cx.click_at(at);
}

pub fn press(cx: &mut VisualTestContext, at: Point<Pixels>, count: usize) {
    cx.simulate_event(gpui_kit::MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::none(),
        click_count: count,
        first_mouse: false,
    });
}

pub fn release(cx: &mut VisualTestContext, at: Point<Pixels>, count: usize) {
    cx.simulate_event(gpui_kit::MouseUpEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::none(),
        click_count: count,
    });
    cx.run_until_parked();
}

/// Whether a control that reads as `drawn` is the one a test calls `label`:
/// "Channel menu" is "Channel menu, general".
fn same(drawn: &str, label: &str) -> bool {
    let of = |rest: &str| rest.starts_with(", ");
    drawn == label
        || (label.ends_with(" menu") || label.ends_with(" options"))
            && drawn.strip_prefix(label).is_some_and(of)
}

/// `label` without what a sidebar row says of its unread messages: "help-desk"
/// for "help-desk, 1 mention".
fn unnoted(label: &str) -> String {
    let (name, open) = match label.strip_suffix(", current destination") {
        Some(name) => (name, ", current destination"),
        None => (label, ""),
    };
    let name = match name.rsplit_once(", ") {
        Some((name, note))
            if note == "unread"
                || note
                    .trim_end_matches(" mentions")
                    .trim_end_matches(" mention")
                    .trim_end_matches(" unread")
                    .bytes()
                    .all(|byte| byte.is_ascii_digit()) =>
        {
            name
        }
        _ => name,
    };
    format!("{name}{open}")
}

/// The window used as a person does: what it shows, by accessible name, and
/// the pointer and the keys on it.
pub trait Drive {
    /// Everything on screen, top to bottom, then left to right.
    fn seen(&mut self) -> Vec<ElementSnapshot>;
    /// Presses and releases `button` at `at`, without moving there first.
    fn mouse(&mut self, at: Point<Pixels>, button: MouseButton);
    /// Lets what was started finish, then draws.
    fn redraw(&mut self);
    /// Lets timers and animations run out, then draws.
    fn settle(&mut self);
    fn in_text_field(&mut self) -> bool;

    /// The accessible name of everything drawn, in the order of
    /// [`Self::seen`].
    fn labels(&mut self) -> Vec<String> {
        let seen = self.seen();
        let labels = seen.iter().filter_map(|element| element.label());
        labels.map(str::to_owned).collect()
    }

    fn has(&mut self, label: &str) -> bool {
        self.find(label).is_some()
    }

    /// What is labelled `label`, in the order of [`Self::seen`], or else the
    /// sidebar row of that name with unread messages.
    fn all(&mut self, label: &str) -> Vec<ElementSnapshot> {
        let mut seen = self.seen();
        let exact = seen.iter().any(|element| element.label() == Some(label));
        seen.retain(|element| {
            element
                .label()
                .is_some_and(|drawn| same(drawn, label) || !exact && unnoted(drawn) == label)
        });
        seen
    }

    fn find(&mut self, label: &str) -> Option<ElementSnapshot> {
        self.all(label).into_iter().next()
    }

    /// Where the first element whose label `wanted` accepts is.
    #[track_caller]
    fn place_of(&mut self, what: &str, wanted: impl Fn(&str) -> bool) -> Bounds<Pixels> {
        let seen = self.seen();
        let found = seen.iter().find(|e| e.label().is_some_and(&wanted));
        found.map(|element| element.bounds()).unwrap_or_else(|| {
            let labels: Vec<_> = seen.iter().filter_map(|e| e.label()).collect();
            panic!("nothing is labelled {what:?}: {labels:?}")
        })
    }

    #[track_caller]
    fn bounds(&mut self, label: &str) -> Bounds<Pixels> {
        match self.find(label) {
            Some(element) => element.bounds(),
            None => self.place_of(label, |drawn| drawn == label),
        }
    }

    #[track_caller]
    fn center(&mut self, label: &str) -> Point<Pixels> {
        self.bounds(label).center()
    }

    /// The middle of the lowest element labelled `label`, such as the
    /// newest post's.
    #[track_caller]
    fn last(&mut self, label: &str) -> Point<Pixels> {
        match self.all(label).last() {
            Some(element) => element.bounds().center(),
            None => self.center(label),
        }
    }

    #[track_caller]
    fn click(&mut self, label: &str) {
        let at = self.center(label);
        self.mouse(at, MouseButton::Left);
    }

    /// Clicks the first element whose label starts with `label`.
    #[track_caller]
    fn click_starting(&mut self, label: &str) {
        let at = self.place_of(label, |drawn| drawn.starts_with(label));
        self.mouse(at.center(), MouseButton::Left);
    }

    /// Clicks `label`, or else the first element whose label starts with it: a
    /// menu item's label goes on with its shortcut.
    #[track_caller]
    fn click_item(&mut self, label: &str) {
        match self.has(label) {
            true => self.click(label),
            false => self.click_starting(label),
        }
    }

    #[track_caller]
    fn click_last(&mut self, label: &str) {
        let at = self.last(label);
        self.mouse(at, MouseButton::Left);
    }

    #[track_caller]
    fn right_click_last(&mut self, label: &str) {
        let at = self.last(label);
        self.mouse(at, MouseButton::Right);
    }

    /// Whether the control labelled `label` shows pressed.
    fn pressed(&mut self, label: &str) -> Option<bool> {
        self.find(label)?.checked()
    }

    /// The first label that ends with `suffix`.
    fn label_ending(&mut self, suffix: &str) -> Option<String> {
        let labels = self.labels();
        labels.into_iter().find(|label| label.ends_with(suffix))
    }

    /// The rows the sidebar marks as open.
    fn open_rows(&mut self) -> Vec<String> {
        let labels = self.labels();
        let open = labels
            .iter()
            .map(|label| unnoted(label))
            .filter_map(|label| Some(label.strip_suffix(", current destination")?.to_owned()));
        open.collect()
    }

    fn open_row(&mut self) -> String {
        self.open_rows().into_iter().next().unwrap_or_default()
    }

    /// What the field labelled `label` holds.
    fn value(&mut self, label: &str) -> Option<String> {
        self.find(label)?.value().map(str::to_owned)
    }

    /// What the composer holds.
    fn message(&mut self) -> String {
        self.value("Message").unwrap_or_default()
    }

    fn press(&mut self, keys: &str);
    fn write(&mut self, text: &str);

    /// Rests the pointer on `at` for longer than what opens there waits.
    fn rest_at(&mut self, at: Point<Pixels>);

    /// Turns the wheel up a notch over the middle of the transcript.
    fn wheel_back(&mut self);

    /// Moves the pointer to `at`, clicks, and lets what opens finish.
    fn click_at(&mut self, at: Point<Pixels>);

    fn press_and_settle(&mut self, keys: &str) {
        self.press(keys);
        self.settle();
    }

    fn write_and_settle(&mut self, text: &str) {
        self.write(text);
        self.settle();
    }
}

impl Drive for VisualTestContext {
    fn seen(&mut self) -> Vec<ElementSnapshot> {
        use gpui_kit::test::TestQueryExt as _;
        self.update(|window, cx| window.draw(cx).clear(cx));
        self.update(|window, _| window.elements())
    }

    fn mouse(&mut self, at: Point<Pixels>, button: MouseButton) {
        self.simulate_mouse_down(at, button, Modifiers::none());
        self.simulate_mouse_up(at, button, Modifiers::none());
        self.run_until_parked();
    }

    fn redraw(&mut self) {
        self.run_until_parked();
        self.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.redraw();
            self.executor().advance_clock(Duration::from_millis(400));
        }
        self.redraw();
    }

    fn in_text_field(&mut self) -> bool {
        let stack = self.update(|window, _| window.context_stack());
        stack.iter().any(|context| context.contains("Input"))
    }

    fn press(&mut self, keys: &str) {
        self.simulate_keystrokes(keys);
        self.run_until_parked();
    }

    fn write(&mut self, text: &str) {
        self.simulate_input(text);
        self.run_until_parked();
    }

    fn rest_at(&mut self, at: Point<Pixels>) {
        self.simulate_mouse_move(at, None, Modifiers::none());
        self.executor().advance_clock(Duration::from_secs(1));
        self.run_until_parked();
    }

    fn wheel_back(&mut self) {
        let size = self.update(|window, _| window.viewport_size());
        self.simulate_event(gpui_kit::ScrollEvent {
            position: point(size.width * 0.6, size.height * 0.5),
            delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(300.))),
            ..Default::default()
        });
        self.run_until_parked();
    }

    fn click_at(&mut self, at: Point<Pixels>) {
        self.simulate_mouse_move(at, None, Modifiers::none());
        self.mouse(at, MouseButton::Left);
        self.settle();
    }
}
