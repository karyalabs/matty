//! Buttons in a message's text (Mattermost 11.10): a link such as
//! `[Approve](mmaction://approve?ticket=7)` shows as a small button in its
//! line. A press goes to the action of that id in the message's
//! `mm_blocks_actions`, as one on a card does ([`crate::interactive`]).

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::component::text::{
    InlineElement, InlineRenderContext, MarkdownNode, MarkdownParseContext, MarkdownPlugin,
    markdown_ast::Node,
};
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _,
    Window, div, prelude::FluentBuilder as _,
};

use crate::interactive::ActionChoice;
use crate::style::id;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    spinner::Spinner,
    theme::UiTheme,
};

const SCHEME: &str = "mmaction";

/// What the buttons in one message's text need to know about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// What goes with a press on a message that only the user sees.
    pub cookie: SharedString,
    /// The actions that wait for the server.
    pub waiting: Vec<SharedString>,
}

impl State {
    pub fn of(post: &matty_api::models::Post) -> Self {
        let cookie = post.props.get("mm_blocks_actions");
        Self {
            cookie: cookie
                .and_then(serde_json::Value::as_str)
                .map(|cookie| cookie.to_owned().into())
                .unwrap_or_default(),
            waiting: Vec::new(),
        }
    }
}

type Press = Arc<dyn Fn(ActionChoice, &mut Window, &mut App) + Send + Sync>;

/// Shows the buttons in Markdown. The default one shows their words alone, for
/// text that is no message.
#[derive(Clone, Default)]
pub struct TextButtons(Option<(SharedString, State, Press)>);

impl TextButtons {
    /// Those of the message `post`.
    pub fn new(
        post: SharedString,
        state: State,
        on_press: impl Fn(ActionChoice, &mut Window, &mut App) + Send + Sync + 'static,
    ) -> Self {
        Self(Some((post, state, Arc::new(on_press))))
    }

    fn element(&self, node: &MarkdownNode, cx: &App) -> gpui_kit::AnyElement {
        let label = SharedString::from(node.as_text().to_string());
        let link = node.data::<Link>().filter(|_| !label.trim().is_empty());
        let (Some(link), Some((post, state, on_press))) = (link, &self.0) else {
            return div().child(label).into_any_element();
        };
        let theme = UiTheme::read(cx);
        let waits = state.waiting.contains(&link.action);
        let choice = ActionChoice {
            post_id: post.clone(),
            action_id: link.action.clone(),
            selected: None,
            cookie: state.cookie.clone(),
            query: Some(link.query.clone()),
        };
        let on_press = on_press.clone();
        let name = if waits {
            crate::t!("text-button-sending", name = label.to_string())
        } else {
            label.clone()
        };
        let selector = format!("text-button-{}", link.action);
        div()
            .debug_selector(move || selector.clone())
            .px(theme.space(0.5))
            .child(
                Button::new(id!("text-button.{}", link.url))
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Xs)
                    .aria_label(name)
                    .disabled(waits)
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        on_press(choice.clone(), window, cx);
                    })
                    // The line keeps its layout while the button waits: the
                    // spinner takes the place of the words.
                    .child(
                        div()
                            .relative()
                            .child(
                                crate::style::one_line(label)
                                    .max_w(theme.space(80.))
                                    .when(waits, |words| words.opacity(0.)),
                            )
                            .when(waits, |words| {
                                words.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(Spinner::new(id!(
                                            "text-button.{}.spinner",
                                            link.url
                                        ))),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}

/// Where a button in text goes.
#[derive(Clone, Debug)]
struct Link {
    url: SharedString,
    action: SharedString,
    query: HashMap<String, String>,
}

/// The words of a link; a picture in it has its other text.
fn words(nodes: &[Node], out: &mut String) {
    for node in nodes {
        match node {
            Node::Image(image) => out.push_str(&image.alt),
            node => match node.children() {
                Some(children) => words(children, out),
                None => out.push_str(&node.to_string()),
            },
        }
    }
}

impl MarkdownPlugin for TextButtons {
    fn name(&self) -> &str {
        SCHEME
    }

    fn parse(&self, node: &Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::Link(link) = node else {
            return None;
        };
        link.url.strip_prefix(SCHEME)?.strip_prefix(':')?;
        let mut label = String::new();
        words(&link.children, &mut label);
        // One the server would refuse is its words alone, as in the web app.
        let button = matty_model::links::text_button(&link.url).map(|(action, query)| Link {
            url: link.url.clone().into(),
            action: action.into(),
            query,
        });
        Some(match button {
            Some(button) => MarkdownNode::new(SCHEME, button)
                .text(label.clone())
                .accessibility_label(label),
            None => MarkdownNode::new(SCHEME, ()).text(label),
        })
    }

    fn render(&self, node: &MarkdownNode, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.element(node, cx)
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        _context: &InlineRenderContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let element = InlineElement::new(self.element(node, cx));
        if self.0.is_none() || node.data::<Link>().is_none() {
            return Some(element);
        }
        // Its words stand on the line's own.
        let theme = UiTheme::read(cx);
        let font = gpui_kit::font(theme.fonts.body.clone());
        let text = window.text_system();
        let (font, size) = (text.resolve_font(&font), theme.text(12.));
        let (ascent, descent) = (text.ascent(font, size), text.descent(font, size).abs());
        let baseline = (theme.space(6.) - ascent - descent) / 2. + ascent;
        Some(element.with_baseline(baseline))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use gpui_kit::{Render, TestAppContext, VisualTestContext, px};

    use super::*;
    use crate::links::{ChannelMentions, OwnMentions, message_body};

    type Pressed = Arc<Mutex<Vec<ActionChoice>>>;

    struct Body {
        text: &'static str,
        state: State,
        pressed: Pressed,
    }

    impl Render for Body {
        fn render(&mut self, _: &mut Window, cx: &mut gpui_kit::Context<Self>) -> impl IntoElement {
            let pressed = self.pressed.clone();
            let press = move |choice, _: &mut Window, _: &mut App| {
                pressed.lock().expect("no panic").push(choice);
            };
            div()
                .debug_selector(|| "body".into())
                .w(px(600.))
                .child(message_body(
                    "p1",
                    &self.text.into(),
                    &[],
                    |_, _, _| panic!("a button opens no link"),
                    None,
                    &OwnMentions::default(),
                    None,
                    &ChannelMentions::default(),
                    &TextButtons::new("p1".into(), self.state.clone(), press),
                    400.,
                    cx,
                ))
        }
    }

    fn body<'a>(
        text: &'static str,
        cx: &'a mut TestAppContext,
    ) -> (gpui_kit::Entity<Body>, Pressed, &'a mut VisualTestContext) {
        cx.update(crate::init_for_tests);
        let pressed = Pressed::default();
        let (view, cx) = cx.add_window_view({
            let pressed = pressed.clone();
            move |_, _| Body {
                text,
                state: State {
                    cookie: "k1".into(),
                    waiting: Vec::new(),
                },
                pressed,
            }
        });
        draw(cx);
        (view, pressed, cx)
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// A press goes with the link's query and the message's cookie, from a
    /// line and from a table; the button keeps its place while it waits, and
    /// takes no press then.
    #[gpui_kit::test]
    fn a_press_sends_what_the_link_says(cx: &mut TestAppContext) {
        let text = "Ticket 7: [**Approve** it](mmaction://approve?ticket=7&by=ada) now\n\n\
                    | Who | |\n| --- | --- |\n| Ada | [Ask](mmaction://ask) |";
        let (view, pressed, cx) = body(text, cx);
        let approve = cx.debug_bounds("text-button-approve").expect("in a line");
        let ask = cx.debug_bounds("text-button-ask").expect("in a table");
        cx.simulate_click(approve.center(), Default::default());
        cx.simulate_click(ask.center(), Default::default());
        let choice = |action: &'static str, query: &[(&str, &str)]| ActionChoice {
            post_id: "p1".into(),
            action_id: action.into(),
            selected: None,
            cookie: "k1".into(),
            query: Some(
                (query.iter())
                    .map(|(key, value)| (key.to_string(), value.to_string()))
                    .collect(),
            ),
        };
        let sent = std::mem::take(&mut *pressed.lock().expect("no panic"));
        assert_eq!(
            sent,
            [
                choice("approve", &[("ticket", "7"), ("by", "ada")]),
                choice("ask", &[])
            ]
        );

        view.update(cx, |body, cx| {
            body.state.waiting = vec!["approve".into()];
            cx.notify();
        });
        draw(cx);
        assert_eq!(cx.debug_bounds("text-button-approve"), Some(approve));
        cx.simulate_click(approve.center(), Default::default());
        assert!(pressed.lock().expect("no panic").is_empty());
    }

    /// A link the server would refuse is no button and leads nowhere.
    #[gpui_kit::test]
    fn a_broken_button_is_its_words(cx: &mut TestAppContext) {
        let (_, pressed, cx) = body("[Go](mmaction:go) or [Stop](mmaction://a%20b)", cx);
        let bounds = cx.debug_bounds("body").expect("drawn");
        for x in [5., 15., 40., 50., 60.] {
            let at = bounds.origin + gpui_kit::point(px(x), bounds.size.height / 2.);
            cx.simulate_click(at, Default::default());
        }
        assert!(pressed.lock().expect("no panic").is_empty());
    }
}
