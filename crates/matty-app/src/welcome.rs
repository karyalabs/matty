//! Welcome to Matty: one card shown once, after the first sign-in on this
//! computer, and again from Help. It holds what is worth choosing at first
//! (light or dark, and the browser's leave to notify) and says that Matty
//! counts itself; everything else keeps its default and is in Settings.

use gpui_kit::{
    App, Context, Div, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window,
    div,
};

use crate::actions::shortcut_for;
use crate::main_window::settings_pages::choices;
use crate::settings::{Settings, SettingsStore, ThemeChoice, ThemeSource};
use crate::style::{self, TypeStyleExt as _};
use crate::t;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    dialog::{DialogHandle, dialog_description, dialog_title},
    item::{Item, ItemGroup},
    markdown::markdown,
    theme::UiTheme,
};

gpui_kit::actions!(
    matty,
    [
        /// Show the welcome again. (Matty)
        ShowWelcome,
        /// Open Matty's user guide in the browser. (Matty)
        OpenGuide,
    ]
);

/// Where the user guide lives: site/guide in this repository.
pub const GUIDE_URL: &str = "https://karyalabs.dev/matty/guide/";

/// Installs the app-wide handler of [`OpenGuide`], on every platform.
pub fn init(cx: &mut App) {
    cx.on_action(|_: &OpenGuide, cx| cx.open_url(GUIDE_URL));
}

pub struct WelcomeView {
    handle: DialogHandle,
}

impl Default for WelcomeView {
    fn default() -> Self {
        Self::new()
    }
}

impl WelcomeView {
    pub fn new() -> Self {
        Self {
            handle: DialogHandle::new(false),
        }
    }

    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // It mentions the anonymous usage count.
        crate::usage::told(cx);
        self.handle.open(window, cx);
        cx.notify();
    }
}

/// Whether to greet this person now: once per computer, only in the app
/// itself (not tests or design previews), and only while connected.
pub fn due(seen: bool) -> bool {
    !seen && crate::crash::in_app() && !crate::preview::enabled() && !crate::offline()
}

/// What the card says first, with this platform's key.
fn hello() -> SharedString {
    let keys = shortcut_for("Quick switcher"); // i18n-ignore: keymap row label
    t!(
        "welcome-hello",
        keys = keys.map(|keys| keys.to_string()).unwrap_or_default()
    )
}

/// Light or dark, as in Settings, unless a Mattermost theme decides it.
fn mode_row(settings: &Settings) -> Option<Item> {
    if settings.theme_source == ThemeSource::Mattermost
        || crate::style::share::pasted_theme_shown(settings)
    {
        return None;
    }
    let label = t!("prefs-light-dark");
    Some(
        Item::new("welcome.theme.row")
            .title(label.clone())
            .description(t!("prefs-theme-detail"))
            .actions(choices(
                "welcome.theme",
                label,
                match settings.theme {
                    ThemeChoice::System => "system",
                    ThemeChoice::Light => "light",
                    ThemeChoice::Dark => "dark",
                },
                &[
                    ("system", t!("prefs-theme-system")),
                    ("light", t!("prefs-theme-light")),
                    ("dark", t!("prefs-theme-dark")),
                ],
                |value, cx| {
                    let choice = match value {
                        "light" => ThemeChoice::Light,
                        "dark" => ThemeChoice::Dark,
                        _ => ThemeChoice::System,
                    };
                    SettingsStore::global(cx)
                        .update(cx, |store, cx| store.update(cx, |s| s.theme = choice));
                },
            )),
    )
}

impl WelcomeView {
    /// In a browser that has not been asked yet, its leave to notify.
    fn notifications_row(&self, cx: &mut Context<Self>) -> Option<Item> {
        (matty_notify::permission() == matty_notify::Permission::NotAsked).then(|| {
            Item::new("welcome.notifications.row")
                .title(t!("welcome-notifications"))
                .description(t!("welcome-notifications-detail"))
                .actions(
                    Button::new("welcome.notifications")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .label(t!("prefs-browser-allow"))
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.spawn(async move |this, cx| {
                                matty_notify::ask_permission().await;
                                this.update(cx, |_, cx| cx.notify()).ok();
                            })
                            .detach();
                        })),
                )
        })
    }
}

impl Render for WelcomeView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let rows: Vec<Item> = mode_row(SettingsStore::global(cx).read(cx).get())
            .into_iter()
            .chain(self.notifications_row(cx))
            .collect();
        let choose: Option<ItemGroup> =
            (!rows.is_empty()).then(|| ItemGroup::new("welcome.choices").children(rows));
        let body: Div = div()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .child(dialog_title("welcome.title", cx).child(t!("welcome-title")))
            .child(
                dialog_description("welcome.description", cx)
                    .type_style(style::UI, &theme)
                    .child(markdown("welcome.hello", hello(), cx)),
            )
            .children(choose)
            .child(
                div()
                    .type_style(style::UI, &theme)
                    .text_color(theme.colors.foreground)
                    .child(t!("welcome-usage")),
            );
        body.child(
            div()
                .flex()
                .flex_wrap()
                .justify_between()
                .items_center()
                .gap(theme.space(2.))
                .child(
                    Button::new("welcome.guide")
                        .variant(ButtonVariant::Outline)
                        .label(t!("welcome-guide"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.handle.close(window, cx);
                            cx.open_url(GUIDE_URL);
                        })),
                )
                .child(
                    Button::new("welcome.done")
                        .variant(ButtonVariant::Default)
                        .label(t!("welcome-done"))
                        .on_click(cx.listener(|this, _, window, cx| this.handle.close(window, cx))),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_fills_in_its_key() {
        let text = hello();
        assert!(!text.contains('{') && !text.contains("****"), "{text}");
    }

    /// The card is the notice for the usage count (`usage::told`): what is
    /// sent, that it is anonymous, and where to turn it off.
    #[test]
    fn the_card_says_matty_counts_itself_and_how_to_stop_it() {
        let text = t!("welcome-usage");
        for said in [
            "anonymously",
            "once a day",
            "no ID",
            "turn this off",
            "General",
        ] {
            assert!(text.contains(said), "{said:?} is missing: {text}");
        }
    }

    #[test]
    fn not_due_outside_the_app() {
        // Tests never install the crash hook, so they are never the app.
        assert!(!due(false));
        assert!(!due(true));
    }
}
