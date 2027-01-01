//! Menus opened at the pointer toggle the way a menu button does: a
//! second click on the button that opened one, or a right-click on the
//! same row, closes it. A gpuicn menu closes on any press outside it,
//! before that press reaches the button or row under it, so on its own
//! the same click would close the menu and open it again.
//!
//! [`watch`] notes, as each press begins, which target its menu was open
//! for; [`open_at`] then leaves the menu closed when the press that closed
//! it asks to open it for that target again. Any other target opens at
//! once, as a right-click on another row moves a context menu there.

use std::collections::HashMap;

use gpui_kit::{
    App, AppContext as _, Entity, EntityId, Global, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Point, SharedString, Styled as _, Window, div, px,
};

use crate::ui::menu::{Menu, MenuItem, MenuState};

/// What each menu was last opened for, and where a press found it open.
#[derive(Default)]
struct Targets(HashMap<EntityId, Target>);

impl Global for Targets {}

struct Target {
    name: SharedString,
    /// Where the press now being handled began, if it found the menu open.
    pressed: Option<Point<Pixels>>,
}

/// A menu of `items` as Matty's are, whose press outside only closes it.
pub(crate) fn popup_menu(
    items: impl IntoIterator<Item = MenuItem>,
    cx: &mut App,
) -> Entity<MenuState> {
    cx.new(|cx| {
        MenuState::new(items, cx)
            .compact()
            .consume_dismissing_press()
    })
}

/// The zero-size host of a menu that only opens at the pointer, through
/// [`open_at`], with [`watch`] beside it. Disabled, so the empty host is
/// not a tab stop.
pub(crate) fn host(menu: &Entity<MenuState>, label: impl Into<SharedString>) -> impl IntoElement {
    div()
        .child(Menu::new(menu, label).context_area(div()).disabled(true))
        .child(watch(menu))
}

/// An empty element that watches the presses in its window for `menu`.
/// Put it in the view that renders `menu`, outside any popup.
fn watch(menu: &Entity<MenuState>) -> impl IntoElement {
    let menu = menu.downgrade();
    // A capture listener: it runs before the menu's own, which closes it.
    div()
        .absolute()
        .size_0()
        .on_mouse_down_out(move |event, _, cx| {
            let Some(menu) = menu.upgrade() else {
                return;
            };
            let open = menu.read(cx).is_open();
            if let Some(target) = cx.default_global::<Targets>().0.get_mut(&menu.entity_id()) {
                target.pressed = open.then_some(event.position);
            }
        })
}

/// Shows `items` in `menu` at `at` for `target`, what the menu acts on
/// (a post, a row, a button), unless the press the pointer is releasing
/// just closed `menu` while it was open for `target`. `at` may be moved off
/// the pointer, as below a header; the press is matched to the pointer.
pub(crate) fn open_at(
    menu: &Entity<MenuState>,
    target: impl Into<SharedString>,
    items: Vec<MenuItem>,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let name = target.into();
    let closed_by_press = closes(menu, &name, window, cx);
    let id = menu.entity_id();
    let known = cx
        .default_global::<Targets>()
        .0
        .insert(
            id,
            Target {
                name,
                pressed: None,
            },
        )
        .is_some();
    if !known {
        // The menu's entry goes with it, as a pop-out's does when it closes.
        cx.observe_release(menu, move |_, cx| {
            cx.default_global::<Targets>().0.remove(&id);
        })
        .detach();
    }
    if closed_by_press {
        return;
    }
    menu.update(cx, |menu, cx| {
        menu.set_items(items, cx);
        menu.open_at(Some(at), window, cx);
    });
}

/// The keys that open the menu of what has focus: the Menu key and
/// Shift+F10.
pub(crate) fn is_menu_key(keys: &gpui_kit::Keystroke) -> bool {
    let mods = &keys.modifiers;
    if mods.control || mods.alt || mods.platform {
        return false;
    }
    // The web's name for the Menu key is "contextmenu".
    matches!(keys.key.as_str(), "menu" | "contextmenu") || (keys.key == "f10" && mods.shift)
}

/// Where a key opens the menu of the row painted at `row`: just under its
/// first line, in from its edge.
pub(crate) fn at_row(row: gpui_kit::Bounds<Pixels>, cx: &App) -> Point<Pixels> {
    let theme = crate::ui::theme::UiTheme::read(cx);
    let down = theme.space(8.).min(row.size.height);
    row.origin + gpui_kit::point(theme.space(14.), down)
}

/// Whether [`open_at`] for `target` now would leave `menu` closed: the
/// press the pointer is releasing closed it while it was open for `target`.
pub(crate) fn closes(menu: &Entity<MenuState>, target: &str, window: &Window, cx: &App) -> bool {
    // A key opens the menu whatever the last press did.
    if window.last_input_was_keyboard() {
        return false;
    }
    let pointer = window.mouse_position();
    cx.try_global::<Targets>()
        .and_then(|targets| targets.0.get(&menu.entity_id()))
        .is_some_and(|known| {
            known.name.as_ref() == target
                && known.pressed.is_some_and(|pressed| near(pressed, pointer))
        })
}

/// How many menus have a target, for tests.
#[cfg(test)]
fn tracked(cx: &App) -> usize {
    cx.try_global::<Targets>()
        .map_or(0, |targets| targets.0.len())
}

/// Whether a press at `pressed` and the pointer at `at` are the same
/// gesture: the pointer may drift a little before it is released.
fn near(pressed: Point<Pixels>, at: Point<Pixels>) -> bool {
    (pressed.x - at.x).abs() < px(4.) && (pressed.y - at.y).abs() < px(4.)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        Context, Entity, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
        Render, Styled as _, VisualTestContext, Window, div, point, px,
    };

    use super::popup_menu;
    use crate::ui::menu::{MenuItem, MenuState};

    /// Two rows that open one menu at the pointer on a right-click.
    struct Rows {
        menu: Entity<MenuState>,
    }

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let row = |name: &'static str, cx: &mut Context<Self>| {
                div().id(name).h(px(40.)).w(px(400.)).on_mouse_up(
                    MouseButton::Right,
                    cx.listener(move |this, event: &gpui_kit::MouseUpEvent, window, cx| {
                        let items = vec![MenuItem::new("copy", "Copy")];
                        super::open_at(&this.menu, name, items, event.position, window, cx);
                    }),
                )
            };
            div()
                .size_full()
                .child(row("first", cx))
                .child(row("second", cx))
                .child(super::host(&self.menu, "Row actions"))
        }
    }

    #[gpui_kit::test]
    fn a_second_right_click_on_the_same_row_closes_its_menu(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::ui::theme::init);
        let (view, cx) = cx.add_window_view(|_, cx| Rows {
            menu: popup_menu([], cx),
        });
        let right_click = |y: f32, cx: &mut VisualTestContext| {
            let at = point(px(20.), px(y));
            cx.simulate_mouse_move(at, None, Default::default());
            cx.simulate_mouse_down(at, MouseButton::Right, Default::default());
            cx.simulate_mouse_up(at, MouseButton::Right, Default::default());
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.update(|_, cx| view.read(cx).menu.read(cx).is_open())
        };
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(right_click(20., cx), "the first right-click opens it");
        assert!(!right_click(20., cx), "the second closes it");
        assert!(right_click(20., cx), "and the third opens it again");
        assert!(right_click(60., cx), "another row's moves it there");
        assert!(right_click(22., cx), "back on the first row it moves again");
    }

    /// A menu's target goes when the menu does: opening menus in pop-out
    /// after pop-out leaves nothing behind once they close.
    #[gpui_kit::test]
    fn a_closed_windows_menu_leaves_no_target(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::ui::theme::init);
        for _ in 0..3 {
            let (_, cx) = cx.add_window_view(|_, cx| Rows {
                menu: popup_menu([], cx),
            });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let at = point(px(20.), px(20.));
            cx.simulate_mouse_move(at, None, Default::default());
            cx.simulate_mouse_down(at, MouseButton::Right, Default::default());
            cx.simulate_mouse_up(at, MouseButton::Right, Default::default());
            cx.run_until_parked();
            assert_eq!(
                cx.update(|_, cx| super::tracked(cx)),
                1,
                "its menu has a target"
            );
            cx.update(|window, _| window.remove_window());
            cx.run_until_parked();
        }
        assert_eq!(
            cx.update(|cx| super::tracked(cx)),
            0,
            "every target went with its window"
        );
    }
}
