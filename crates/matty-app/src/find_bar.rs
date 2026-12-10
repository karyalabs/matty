//! The find bar over a list of messages (Cmd/Ctrl+Alt+F): finds text in
//! the loaded messages and steps through them, newest first, as a
//! browser's or an editor's find does. The channel view hosts one over
//! its transcript, and the thread pane one over its thread (#1498).

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    AppContext as _, Context, Entity, IntoElement, ParentElement as _, SharedString, Styled as _,
    Subscription, Window, div,
};

use gpui_kit::Focusable as _;
use gpui_kit::InteractiveElement as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::FluentBuilder as _;

use crate::style::{self, TypeStyleExt as _, metrics, scaled};
use crate::t;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    input::{Input, InputEvent, InputState},
    theme::UiTheme,
    toggle::{Toggle, ToggleSize},
};

pub struct FindBar {
    input: Entity<InputState>,
    /// The matching posts' ids, newest first.
    pub(crate) matches: Vec<SharedString>,
    /// The text `matches` were found for. Enter also reports a change,
    /// which must not send the reader back to the newest match.
    pub(crate) query: String,
    pub(crate) current: usize,
    /// For this bar only: a new bar starts with both off, as a browser's.
    pub(crate) options: FindOptions,
    /// Every match listed under the bar (#1671).
    pub(crate) listing: bool,
    _subscription: Subscription,
}

/// At most this many matches are listed under the bar.
const LISTED: usize = 200;

/// How much of a message comes before its match in the list.
const LEAD: usize = 32;

/// How the bar's text matches a message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
    pub match_case: bool,
    /// Only where the text stands as whole words, not inside a longer one.
    pub whole_word: bool,
    /// The text is a regular expression.
    pub regex: bool,
}

/// The bar's text as a regular expression under `options`, or the
/// compile error to show. Longer patterns than anyone types are refused,
/// so a paste can't make finding slow.
pub fn pattern(query: &str, options: FindOptions) -> Result<regex::Regex, String> {
    let source = if options.whole_word {
        format!(r"\b(?:{query})\b")
    } else {
        query.to_string()
    };
    regex::RegexBuilder::new(&source)
        .case_insensitive(!options.match_case)
        .size_limit(1 << 20)
        .build()
        .map_err(|error| match error {
            regex::Error::Syntax(_) => t!("chan-find-invalid").to_string(),
            _ => t!("chan-find-too-long").to_string(),
        })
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
    fn find_matches(&self, query: &str, options: FindOptions) -> Vec<SharedString>;
    /// Scrolls to and tints the match shown, or clears the tint.
    fn show_find_match(&mut self, cx: &mut Context<Self>);
    /// Closes the bar and puts focus back.
    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// The loaded post `id`, for the list of matches.
    fn find_post(&self, id: &str) -> Option<&crate::channel::Post>;
}

/// A message's text around its first match, on one line: what comes
/// before (cut to [`LEAD`] characters behind an ellipsis), the match and
/// what follows. None when the text does not match.
pub fn snippet(body: &str, query: &str, options: FindOptions) -> Option<(String, String, String)> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let source = if options.regex {
        query.to_string()
    } else {
        regex::escape(query)
    };
    let pattern = pattern(&source, options).ok()?;
    let line = body.split_whitespace().collect::<Vec<_>>().join(" ");
    let found = pattern.find_iter(&line).find(|found| !found.is_empty())?;
    let before = &line[..found.start()];
    let count = before.chars().count();
    let before = if count > LEAD {
        let kept: String = before.chars().skip(count - LEAD).collect();
        format!("…{}", kept.trim_start())
    } else {
        before.to_string()
    };
    Some((
        before,
        found.as_str().to_string(),
        line[found.end()..].to_string(),
    ))
}

/// The posts among `posts` whose text has `query`, newest first.
pub fn matching<'a>(
    posts: impl DoubleEndedIterator<Item = (&'a SharedString, &'a str)>,
    query: &str,
    options: FindOptions,
) -> Vec<SharedString> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    if options.regex {
        let Ok(pattern) = pattern(query, options) else {
            return Vec::new();
        };
        return posts
            .rev()
            // An empty match ("a*") matches anything; only text counts.
            .filter(|(_, body)| pattern.find_iter(body).any(|found| !found.is_empty()))
            .map(|(id, _)| id.clone())
            .collect();
    }
    let query = if options.match_case {
        query.to_string()
    } else {
        query.to_lowercase()
    };
    posts
        .rev()
        .filter(|(_, body)| {
            if options.match_case {
                has(body, &query, options.whole_word)
            } else {
                has(&body.to_lowercase(), &query, options.whole_word)
            }
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// Whether `text` has `query`, with `whole_word` only where no letter or
/// digit touches it on either side.
fn has(text: &str, query: &str, whole_word: bool) -> bool {
    if !whole_word {
        return text.contains(query);
    }
    text.match_indices(query).any(|(at, found)| {
        let before = text[..at].chars().next_back();
        let after = text[at + found.len()..].chars().next();
        // A query that starts or ends with punctuation ("v2.", "@ada")
        // already marks its own edge there.
        let starts_word = found.chars().next().is_some_and(char::is_alphanumeric);
        let ends_word = found.chars().next_back().is_some_and(char::is_alphanumeric);
        !(starts_word && before.is_some_and(char::is_alphanumeric))
            && !(ends_word && after.is_some_and(char::is_alphanumeric))
    })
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
        options: FindOptions::default(),
        listing: false,
        _subscription: subscription,
    }));
    cx.notify();
}

/// Finds again after posts arrive, change or go, keeping the match shown
/// when it is still there. Returns that match.
pub fn refresh<H: FindHost>(host: &mut H) -> Option<SharedString> {
    let find = host.find()?;
    let shown = find.shown().cloned();
    let matches = host.find_matches(&find.query, find.options);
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
    let matches = host.find_matches(&query, find.options);
    if let Some(find) = host.find_mut() {
        find.matches = matches;
        find.query = query;
        find.current = 0;
    }
    host.show_find_match(cx);
}

/// Turns an option on or off and finds again, keeping the match shown
/// when it still matches.
fn set_options<H: FindHost>(host: &mut H, options: FindOptions, cx: &mut Context<H>) {
    let Some(find) = host.find_mut() else {
        return;
    };
    if find.options == options {
        return;
    }
    find.options = options;
    refresh(host);
    host.show_find_match(cx);
}

/// Shows the match `at` in the list.
fn pick<H: FindHost>(host: &mut H, at: usize, cx: &mut Context<H>) {
    let Some(find) = host.find_mut() else {
        return;
    };
    if at < find.matches.len() {
        find.current = at;
        host.show_find_match(cx);
    }
}

/// Lists every match under the bar, or stops listing.
fn toggle_listing<H: FindHost>(host: &mut H, cx: &mut Context<H>) {
    if let Some(find) = host.find_mut() {
        find.listing = !find.listing;
        cx.notify();
    }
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
    let invalid = (find.options.regex && !query.trim().is_empty())
        .then(|| pattern(query.trim(), find.options).err())
        .flatten();
    let status = if query.trim().is_empty() {
        SharedString::default()
    } else if let Some(error) = invalid {
        error.into()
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
    let options = find.options;
    let field = find.input.read(cx).focus_handle(cx);
    let option_toggle = |name: &str,
                         label: SharedString,
                         glyph: LucideIcon,
                         on: bool,
                         set: fn(FindOptions) -> FindOptions| {
        use crate::ui::tooltip::AnchoredTooltip as _;
        let view = view.clone();
        let tip = label.clone();
        let toggle = Toggle::new(id(name))
            .size(ToggleSize::Sm)
            .w(scaled(&theme, 28.))
            .h(scaled(&theme, 28.))
            .px_0()
            .aria_label(label)
            .pressed(on)
            .when(on, |toggle| toggle.bg(theme.colors.accent))
            .on_change(move |_, _, cx| {
                view.update(cx, |this, cx| set_options(this, set(options), cx))
                    .ok();
            })
            .child(
                lucide(glyph)
                    .size(scaled(&theme, metrics::ICON))
                    .text_color(if on {
                        theme.colors.accent_foreground
                    } else {
                        theme.colors.muted_foreground
                    }),
            )
            .anchored_tooltip(move |_, cx| crate::ui::tooltip::text_tooltip(tip.clone(), cx));
        // A click hands typing back to the field, as an editor's find
        // does; from the keyboard the toggle keeps focus.
        let field = field.clone();
        div()
            .child(toggle)
            .on_mouse_up(gpui_kit::MouseButton::Left, move |_, window, _| {
                let field = field.clone();
                window.on_next_frame(move |window, cx| window.focus(&field, cx));
            })
    };
    let close = view.clone();
    let listing = find.listing;
    let list_toggle = {
        use crate::ui::tooltip::AnchoredTooltip as _;
        let view = view.clone();
        let label = t!("chan-find-list");
        let tip = label.clone();
        let field = field.clone();
        div()
            .child(
                Toggle::new(id("list"))
                    .size(ToggleSize::Sm)
                    .w(scaled(&theme, 28.))
                    .h(scaled(&theme, 28.))
                    .px_0()
                    .aria_label(label)
                    .pressed(listing)
                    .when(listing, |toggle| toggle.bg(theme.colors.accent))
                    .on_change(move |_, _, cx| {
                        view.update(cx, |this, cx| toggle_listing(this, cx)).ok();
                    })
                    .child(
                        lucide(LucideIcon::List)
                            .size(scaled(&theme, metrics::ICON))
                            .text_color(if listing {
                                theme.colors.accent_foreground
                            } else {
                                theme.colors.muted_foreground
                            }),
                    )
                    .anchored_tooltip(move |_, cx| {
                        crate::ui::tooltip::text_tooltip(tip.clone(), cx)
                    }),
            )
            .on_mouse_up(gpui_kit::MouseButton::Left, move |_, window, _| {
                let field = field.clone();
                window.on_next_frame(move |window, cx| window.focus(&field, cx));
            })
    };
    let list = (listing && count > 0).then(|| {
        let clock = crate::settings::ClockFormat::current(cx);
        let query = query.trim().to_string();
        let rows = find
            .matches
            .iter()
            .take(LISTED)
            .enumerate()
            .filter_map(|(at, post_id)| {
                let post = host.find_post(post_id)?;
                let (before, hit, after) = snippet(&post.body, &query, options)
                    .unwrap_or_else(|| (String::new(), String::new(), post.body.to_string()));
                let view = view.clone();
                let shown = at == find.current;
                Some(
                    div()
                        .id(gpui_kit::ElementId::Name(
                            format!("{prefix}.find.row.{post_id}").into(),
                        ))
                        .flex()
                        .items_center()
                        .gap(theme.space(2.))
                        .px(theme.space(4.))
                        .py(theme.space(1.))
                        .cursor_pointer()
                        .when(shown, |row| row.bg(theme.colors.accent))
                        .hover(|row| row.bg(theme.colors.accent))
                        .on_click(move |_, _, cx| {
                            view.update(cx, |this, cx| pick(this, at, cx)).ok();
                        })
                        .child(
                            div()
                                .flex_none()
                                .w(theme.space(28.))
                                .truncate()
                                .type_style(style::META, &theme)
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .child(post.author.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .w(theme.space(44.))
                                .truncate()
                                .type_style(style::META, &theme)
                                .text_color(theme.colors.muted_foreground)
                                .child(format!("{} · {}", post.day, clock.format(post.time))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .type_style(style::META, &theme)
                                .child(div().flex_none().child(before))
                                .child(
                                    div()
                                        .flex_none()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .bg(theme.colors.accent)
                                        .rounded(theme.space(0.5))
                                        .child(hit),
                                )
                                .child(div().flex_1().min_w_0().truncate().child(after)),
                        ),
                )
            })
            .collect::<Vec<_>>();
        div()
            .id(id("list"))
            .occlude()
            .bg(theme.colors.background)
            .max_h(scaled(&theme, 200.))
            .overflow_y_scroll()
            .py(theme.space(1.))
            .border_b_1()
            .border_color(theme.colors.border)
            .children(rows)
    });
    let row = |bar: gpui_kit::Div| div().flex().flex_col().child(bar).children(list);
    Some(row(div()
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
        .child(option_toggle(
            "case",
            t!("chan-find-match-case"),
            LucideIcon::CaseSensitive,
            options.match_case,
            |options| FindOptions {
                match_case: !options.match_case,
                ..options
            },
        ))
        .child(option_toggle(
            "word",
            t!("chan-find-whole-word"),
            LucideIcon::WholeWord,
            options.whole_word,
            |options| FindOptions {
                whole_word: !options.whole_word,
                ..options
            },
        ))
        .child(option_toggle(
            "regex",
            t!("chan-find-regex"),
            LucideIcon::Regex,
            options.regex,
            |options| FindOptions {
                regex: !options.regex,
                ..options
            },
        ))
        .child(list_toggle)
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
        )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_newest_first_ignoring_case() {
        let ids: Vec<SharedString> = ["a", "b", "c"].map(SharedString::from).to_vec();
        let bodies = ["Deploy at noon", "lunch?", "deploy done"];
        let posts = || ids.iter().zip(bodies.iter().copied());
        let any = FindOptions::default();
        assert_eq!(matching(posts(), "DEPLOY", any), vec!["c", "a"]);
        assert_eq!(matching(posts(), "  ", any), Vec::<SharedString>::new());
        assert_eq!(
            matching(posts(), "standup", any),
            Vec::<SharedString>::new()
        );
    }

    #[test]
    fn snippets_show_the_match_in_its_line() {
        let options = FindOptions::default();
        assert_eq!(
            snippet("The staging\nserver is down", "SERVER", options),
            Some(("The staging ".into(), "server".into(), " is down".into()))
        );
        let long = format!("{} needle after", "word ".repeat(20));
        let (before, hit, after) = snippet(&long, "needle", options).unwrap_or_default();
        assert!(before.starts_with('…'));
        assert!(before.chars().count() <= LEAD + 1);
        assert_eq!((hit.as_str(), after.as_str()), ("needle", " after"));
        // A literal search escapes what a pattern would read.
        assert_eq!(
            snippet("costs $5 (approx)", "(approx)", options).map(|found| found.1),
            Some("(approx)".into())
        );
        assert_eq!(snippet("nothing here", "absent", options), None);
    }

    #[test]
    fn regular_expressions_find_patterns() {
        let ids: Vec<SharedString> = ["a", "b", "c"].map(SharedString::from).to_vec();
        let bodies = ["error E1042 in build", "no errors", "Error e7 again"];
        let posts = || ids.iter().zip(bodies.iter().copied());
        let regex = FindOptions {
            regex: true,
            ..FindOptions::default()
        };
        assert_eq!(matching(posts(), r"e\d+", regex), vec!["c", "a"]);
        let cased = FindOptions {
            match_case: true,
            ..regex
        };
        assert_eq!(matching(posts(), r"E\d+", cased), vec!["a"]);
        let word = FindOptions {
            whole_word: true,
            ..regex
        };
        assert_eq!(matching(posts(), "errors?", word), vec!["c", "b", "a"]);
        // Empty matches and broken patterns find nothing.
        assert_eq!(matching(posts(), "x*", regex), Vec::<SharedString>::new());
        assert_eq!(matching(posts(), "(", regex), Vec::<SharedString>::new());
        assert!(pattern("(", regex).is_err());
    }

    #[test]
    fn options_narrow_the_matches() {
        let ids: Vec<SharedString> = ["a", "b", "c", "d"].map(SharedString::from).to_vec();
        let bodies = [
            "Deploy at noon",
            "redeploy later",
            "deploy done",
            "ship v2.1 now",
        ];
        let posts = || ids.iter().zip(bodies.iter().copied());
        let case = FindOptions {
            match_case: true,
            whole_word: false,
            regex: false,
        };
        let word = FindOptions {
            match_case: false,
            whole_word: true,
            regex: false,
        };
        assert_eq!(matching(posts(), "Deploy", case), vec!["a"]);
        assert_eq!(matching(posts(), "deploy", case), vec!["c", "b"]);
        assert_eq!(matching(posts(), "deploy", word), vec!["c", "a"]);
        assert_eq!(
            matching(
                posts(),
                "deploy",
                FindOptions {
                    match_case: true,
                    whole_word: true,
                    regex: false
                }
            ),
            vec!["c"]
        );
        assert_eq!(matching(posts(), "v2.", word), vec!["d"]);
        assert_eq!(matching(posts(), "2.1", word), Vec::<SharedString>::new());
    }
}
