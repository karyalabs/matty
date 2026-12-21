//! The shown server's session expiring: the sign-in card asks to sign in
//! again, and so does cancelling Add server when the session expired
//! behind its card, instead of leaving the expired server on screen with
//! nothing to sign in from.
#![allow(clippy::unwrap_used)]

use gpui_kit::{AnyView, IntoElement, Modifiers, Render, VisualTestContext};

struct Root(AnyView);

impl Render for Root {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        self.0.clone()
    }
}

const EXPIRED: &str = "Your session expired. Sign in again.";

/// Clicks the element whose label starts with `label`.
fn click(cx: &mut VisualTestContext, label: &str) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let at = cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        let elements = window.elements();
        let found = elements
            .iter()
            .find(|element| element.label().is_some_and(|l| l == label))
            .or_else(|| {
                elements
                    .iter()
                    .find(|element| element.label().is_some_and(|l| l.starts_with(label)))
            });
        found
            .unwrap_or_else(|| panic!("{label:?} did not draw"))
            .bounds()
            .center()
    });
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

fn open(cx: &mut gpui_kit::TestAppContext) -> (VisualTestContext, AnyView) {
    // Its own test binary, so turning the fixtures on touches nothing else.
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let mut view = None;
    let window = cx.add_window(|window, cx| {
        let main = matty_app::test_support::main_window(window, cx);
        view = Some(main.clone());
        Root(main)
    });
    let cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    (cx, view.unwrap())
}

fn card(cx: &mut VisualTestContext, view: &AnyView) -> Option<(bool, Option<String>)> {
    cx.update(|_, cx| matty_app::test_support::login_card(view, cx))
}

#[gpui_kit::test]
fn an_expired_session_asks_to_sign_in_again(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, view) = open(cx);
    assert_eq!(card(&mut cx, &view), None);
    cx.update(|window, cx| matty_app::test_support::expire_session(&view, window, cx));
    cx.run_until_parked();
    assert_eq!(card(&mut cx, &view), Some((false, Some(EXPIRED.into()))));
}

/// The server is known, so the card opens on its sign-in with no error,
/// not on an empty address.
#[gpui_kit::test]
fn an_expired_session_opens_that_servers_sign_in(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, view) = open(cx);
    cx.update(|_, cx| {
        matty_app::settings::SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| {
                settings.account = Some(matty_app::settings::SavedAccount {
                    server: "https://chat.example.com".into(),
                    ..Default::default()
                })
            })
        })
    });
    cx.update(|window, cx| matty_app::test_support::expire_session(&view, window, cx));
    cx.run_until_parked();
    assert_eq!(card(&mut cx, &view), Some((false, None)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let on_methods = cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window.elements().iter().any(|element| {
            element
                .label()
                .is_some_and(|label| label == "Change server")
        })
    });
    assert!(on_methods, "the card stayed on the address");
}

#[gpui_kit::test]
fn cancelling_add_server_asks_to_sign_in_to_the_server_that_expired_behind_it(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (mut cx, view) = open(cx);
    click(&mut cx, "Matty Demo");
    click(&mut cx, "Add a server\u{2026}");
    assert_eq!(card(&mut cx, &view), Some((true, None)));

    // The session expires behind the card, which stays as it was.
    cx.update(|window, cx| matty_app::test_support::expire_session(&view, window, cx));
    cx.run_until_parked();
    assert_eq!(card(&mut cx, &view), Some((true, None)));

    click(&mut cx, "Cancel");
    assert_eq!(
        card(&mut cx, &view),
        Some((false, Some(EXPIRED.into()))),
        "cancelling Add server left the expired server on screen"
    );
}

#[gpui_kit::test]
fn cancelling_add_server_with_the_session_alive_returns_to_the_server(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (mut cx, view) = open(cx);
    click(&mut cx, "Matty Demo");
    click(&mut cx, "Add a server\u{2026}");
    click(&mut cx, "Cancel");
    assert_eq!(card(&mut cx, &view), None);
}
