//! The find bar over a list of messages (Cmd/Ctrl+Alt+F): finds text in
//! the loaded messages and steps through them, newest first, as a
//! browser's or an editor's find does. The channel view hosts one over
//! its transcript, and the thread pane one over its thread (#1498).

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, SharedString, Styled as _,
    Subscription, Window, div,
};

use gpui_kit::InteractiveElement as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::base::TestSupportExt as _;

use crate::style::{self, TypeStyleExt as _, metrics, scaled};
use crate::t;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    input::{Input, InputEvent, InputState},
    theme::UiTheme,
};

pub struct FindBar {
    input: Entity<InputState>,
    /// The matching posts' ids, newest first.
    pub(crate) matches: Vec<SharedString>,
    /// The text `matches` were found for. Enter also reports a change,
    /// which must not send the reader back to the newest match.
    pub(crate) query: String,
    pub(crate) current: usize,
    _subscription: Subscription,
}

impl FindBar {
    /// The match shown, if any.
    pub fn shown(&self) -> Option<&SharedString> {
        self.matches.get(self.current)
    }
}

/// A view with a find bar: where it keeps the bar, what matches, and how
/// it shows a match and closes.
pub trait FindHost: Sized + 'static {
    fn find(&self) -> Option<&FindBar>;
    fn find_mut(&mut self) -> Option<&mut FindBar>;
    fn set_find(&mut self, find: Option<FindBar>);
    /// The matches for `query` among the loaded posts, newest first.
    fn find_matches(&self, query: &str) -> Vec<SharedString>;
    /// Scrolls to and tints the match shown, or clears the tint.
    fn show_find_match(&mut self, cx: &mut Context<Self>);
    /// Closes the bar and puts focus back.
    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>);
}

/// The posts among `posts` whose text has `query`, ignoring case, newest
/// first.
pub fn matching<'a>(
    posts: impl DoubleEndedIterator<Item = (&'a SharedString, &'a str)>,
    query: &str,
) -> Vec<SharedString> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    posts
        .rev()
        .filter(|(_, body)| body.to_lowercase().contains(&query))
        .map(|(id, _)| id.clone())
        .collect()
}

/// Opens the find bar, or selects its text when it is open.
pub fn open<H: FindHost>(host: &mut H, window: &mut Window, cx: &mut Context<H>) {
    if let Some(find) = host.find() {
        let input = find.input.clone();
        input.update(cx, |input, cx| {
            input.select_all(window, cx);
            input.focus(window, cx);
        });
        return;
    }
    let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("chan-find-placeholder")));
    let subscription = cx.subscribe_in(
        &input,
        window,
        |this: &mut H, _, event: &InputEvent, _, cx| match event {
            InputEvent::Change => refind(this, cx),
            InputEvent::PressEnter { shift, .. } => step(this, !shift, cx),
            _ => {}
        },
    );
    input.update(cx, |input, cx| input.focus(window, cx));
    host.set_find(Some(FindBar {
        input,
        matches: Vec::new(),
        query: String::new(),
        current: 0,
        _subscription: subscription,
    }));
    cx.notify();
}

/// Finds again after posts arrive, change or go, keeping the match shown
/// when it is still there. Returns that match.
pub fn refresh<H: FindHost>(host: &mut H) -> Option<SharedString> {
    let find = host.find()?;
    let shown = find.shown().cloned();
    let matches = host.find_matches(&find.query);
    let current = shown
        .as_ref()
        .and_then(|shown| matches.iter().position(|id| id == shown));
    if let Some(find) = host.find_mut() {
        find.current = current.unwrap_or_default();
        find.matches = matches;
    }
    current.and(shown)
}

/// Finds the bar's text again, from the newest match.
fn refind<H: FindHost>(host: &mut H, cx: &mut Context<H>) {
    let Some(find) = host.find() else {
        return;
    };
    let query = find.input.read(cx).value().trim().to_string();
    if query == find.query {
        return;
    }
    let matches = host.find_matches(&query);
    if let Some(find) = host.find_mut() {
        find.matches = matches;
        find.query = query;
        find.current = 0;
    }
    host.show_find_match(cx);
}

/// The next older match, or with `older` false the next newer one, round
/// from the last to the first.
fn step<H: FindHost>(host: &mut H, older: bool, cx: &mut Context<H>) {
    let Some(find) = host.find_mut() else {
        return;
    };
    let count = find.matches.len();
    if count == 0 {
        return;
    }
    find.current = if older {
        (find.current + 1) % count
    } else {
        (find.current + count - 1) % count
    };
    host.show_find_match(cx);
}

/// The bar, when open. `prefix` keeps element ids apart between hosts.
pub fn bar<H: FindHost>(
    host: &H,
    prefix: &'static str,
    cx: &mut Context<H>,
) -> Option<impl IntoElement + use<H>> {
    let find = host.find()?;
    let theme = UiTheme::read(cx).clone();
    let query = find.input.read(cx).value();
    let count = find.matches.len();
    let status = if query.trim().is_empty() {
        SharedString::default()
    } else if count == 0 {
        t!("chan-find-none")
    } else {
        t!("chan-find-count", current = find.current + 1, count = count)
    };
    let view = cx.weak_entity();
    let id = |name: &str| gpui_kit::ElementId::Name(format!("{prefix}.find.{name}").into());
    let step_button = |name: &str, label: SharedString, glyph: LucideIcon, older: bool| {
        let view = view.clone();
        Button::new(id(name))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconSm)
            .aria_label(label)
            .disabled(count == 0)
            .child(
                lucide(glyph)
                    .size(scaled(&theme, metrics::ICON))
                    .text_color(theme.colors.muted_foreground),
            )
            .on_click(move |_, _, cx| {
                view.update(cx, |this, cx| step(this, older, cx)).ok();
            })
    };
    let close = view.clone();
    Some(
        div()
            .flex()
            .items_center()
            .gap(theme.space(2.))
            .px(theme.space(4.))
            .py(theme.space(1.5))
            .border_b_1()
            .border_color(theme.colors.border)
            .child(
                div()
                    .flex_1()
                    .max_w(theme.space(80.))
                    .child(Input::new(&find.input).aria_label(t!("chan-find-label"))),
            )
            .child(
                div()
                    .id(id("status"))
                    .role(gpui_kit::Role::Status)
                    .aria_label(status.clone())
                    .test_support()
                    .min_w(theme.space(20.))
                    .type_style(style::META, &theme)
                    .text_color(theme.colors.muted_foreground)
                    .child(status),
            )
            .child(step_button(
                "older",
                t!("chan-find-older"),
                LucideIcon::ChevronUp,
                true,
            ))
            .child(step_button(
                "newer",
                t!("chan-find-newer"),
                LucideIcon::ChevronDown,
                false,
            ))
            .child(
                Button::new(id("close"))
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::IconSm)
                    .aria_label(t!("chan-find-close"))
                    .child(
                        lucide(LucideIcon::X)
                            .size(scaled(&theme, metrics::ICON))
                            .text_color(theme.colors.muted_foreground),
                    )
                    .on_click(move |_, window, cx| {
                        close
                            .update(cx, |this, cx| this.close_find(window, cx))
                            .ok();
                    }),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_newest_first_ignoring_case() {
        let ids: Vec<SharedString> = ["a", "b", "c"].map(SharedString::from).to_vec();
        let bodies = ["Deploy at noon", "lunch?", "deploy done"];
        let posts = || ids.iter().zip(bodies.iter().copied());
        assert_eq!(matching(posts(), "DEPLOY"), vec!["c", "a"]);
        assert_eq!(matching(posts(), "  "), Vec::<SharedString>::new());
        assert_eq!(matching(posts(), "standup"), Vec::<SharedString>::new());
    }
}
