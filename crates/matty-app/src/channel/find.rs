//! Find in channel (Cmd/Ctrl+Alt+F): a bar over the transcript that finds
//! text in the open channel's loaded messages and steps through them,
//! newest first, as a browser's or an editor's find does. The server's
//! search stays on Cmd/Ctrl+Shift+F for the whole team and all history.

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, SharedString, Styled as _,
    Subscription, Window, div,
};

use gpui_kit::InteractiveElement as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::base::TestSupportExt as _;

use super::{ChannelView, PostKind};
use crate::style::{self, TypeStyleExt as _, metrics, scaled};
use crate::t;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    input::{Input, InputEvent, InputState},
    theme::UiTheme,
};

pub(super) struct FindBar {
    input: Entity<InputState>,
    /// The matching posts' ids, newest first.
    matches: Vec<SharedString>,
    /// The text `matches` were found for. Enter also reports a change,
    /// which must not send the reader back to the newest match.
    query: String,
    current: usize,
    _subscription: Subscription,
}

/// The posts among `posts` whose text has `query`, ignoring case, newest
/// first.
pub(super) fn matching<'a>(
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

impl ChannelView {
    /// Opens the find bar, or selects its text when it is open.
    pub(crate) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.is_none() {
            return;
        }
        if let Some(find) = &self.find {
            let input = find.input.clone();
            input.update(cx, |input, cx| {
                input.select_all(window, cx);
                input.focus(window, cx);
            });
            return;
        }
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("chan-find-placeholder")));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, _, event: &InputEvent, _, cx| match event {
                InputEvent::Change => this.refind(cx),
                InputEvent::PressEnter { shift, .. } => this.step_find(!shift, cx),
                _ => {}
            },
        );
        input.update(cx, |input, cx| input.focus(window, cx));
        self.find = Some(FindBar {
            input,
            matches: Vec::new(),
            query: String::new(),
            current: 0,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Closes the find bar and goes back to the composer.
    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.take().is_some() {
            self.permalink = None;
            self.pending_jump = None;
            self.jump_asked = None;
            self.focus_composer(window, cx);
            cx.notify();
        }
    }

    /// The matches for `query` among the loaded posts the reader can read.
    fn find_matches(&self, query: &str) -> Vec<SharedString> {
        self.model.as_ref().map_or_else(Vec::new, |model| {
            matching(
                model
                    .posts
                    .iter()
                    .filter(|post| {
                        !matches!(
                            post.kind,
                            PostKind::System { .. } | PostKind::Unsupported(_)
                        ) && post.burn != Some(super::Burn::Concealed)
                    })
                    .map(|post| (&post.id, post.body.as_ref())),
                query,
            )
        })
    }

    /// Finds again after posts arrive, change or go, keeping the match
    /// shown when it is still there, and its tint, without scrolling.
    pub(super) fn refresh_find(&mut self) {
        let Some(find) = &self.find else {
            return;
        };
        let shown = find.matches.get(find.current).cloned();
        let matches = self.find_matches(&find.query);
        let current = shown
            .as_ref()
            .and_then(|shown| matches.iter().position(|id| id == shown));
        self.permalink = current.and(shown);
        if let Some(find) = self.find.as_mut() {
            find.current = current.unwrap_or_default();
            find.matches = matches;
        }
    }

    /// Finds the bar's text again, from the newest match.
    fn refind(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &self.find else {
            return;
        };
        let query = find.input.read(cx).value().trim().to_string();
        if query == find.query {
            return;
        }
        let matches = self.find_matches(&query);
        if let Some(find) = self.find.as_mut() {
            find.matches = matches;
            find.query = query;
            find.current = 0;
        }
        self.show_find_match(cx);
    }

    /// The next older match, or with `older` false the next newer one,
    /// round from the last to the first.
    fn step_find(&mut self, older: bool, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut() else {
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
        self.show_find_match(cx);
    }

    fn show_find_match(&mut self, cx: &mut Context<Self>) {
        let post = self
            .find
            .as_ref()
            .and_then(|find| find.matches.get(find.current).cloned());
        let loaded = post.as_ref().is_some_and(|post| {
            self.model
                .as_ref()
                .is_some_and(|model| model.posts.iter().any(|loaded| &loaded.id == post))
        });
        match post {
            Some(post) if loaded => {
                self.jump_to(post, cx);
                // Tinted for as long as it is the match shown.
                self._permalink_task = None;
            }
            _ => self.permalink = None,
        }
        cx.notify();
    }

    /// The bar over the transcript, when open.
    pub(super) fn find_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let find = self.find.as_ref()?;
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
        let step = |id: &'static str, label: SharedString, glyph: LucideIcon, older: bool| {
            let view = view.clone();
            Button::new(id)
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
                    view.update(cx, |this, cx| this.step_find(older, cx)).ok();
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
                        .id("channel.find.status")
                        .role(gpui_kit::Role::Status)
                        .aria_label(status.clone())
                        .test_support()
                        .min_w(theme.space(20.))
                        .type_style(style::META, &theme)
                        .text_color(theme.colors.muted_foreground)
                        .child(status),
                )
                .child(step(
                    "channel.find.older",
                    t!("chan-find-older"),
                    LucideIcon::ChevronUp,
                    true,
                ))
                .child(step(
                    "channel.find.newer",
                    t!("chan-find-newer"),
                    LucideIcon::ChevronDown,
                    false,
                ))
                .child(
                    Button::new("channel.find.close")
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
