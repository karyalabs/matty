//! Links in this channel (#1621): every web link in the loaded messages,
//! newest first with who posted it, found by typing. Enter opens the
//! link; Jump shows the message it came from.

use std::rc::Rc;

use gpui_icons::LucideIcon;
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Subscription, Window, prelude::FluentBuilder as _,
};

use super::{Burn, ChannelView, Post, PostStatus};
use crate::style::{self, TypeStyleExt as _, ghost_sm, id};
use crate::surface::PostEvent;
use crate::t;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    command::{CommandEvent, CommandItem, CommandState, command_dialog_popup},
    dialog::{DialogHandle, dialog},
    theme::UiTheme,
};

/// A link and the newest message that has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub url: SharedString,
    pub post: SharedString,
    pub author: SharedString,
    pub when: SharedString,
}

/// The web links in `posts` (oldest first, as the channel holds them),
/// newest first and each once, from its newest message. Unsent, hidden
/// and unrevealed burn-on-read messages stay out.
pub fn links(posts: &[Post], cx: &gpui_kit::App) -> Vec<Link> {
    let clock = crate::settings::ClockFormat::current(cx);
    let mut found: Vec<Link> = Vec::new();
    for post in posts.iter().rev() {
        if post.status != PostStatus::Sent
            || post.burn == Some(Burn::Concealed)
            || crate::hidden_users::folds(&post.author_id, &post.id, &post.body, cx).is_some()
        {
            continue;
        }
        for url in matty_markdown::web_links(&matty_markdown::parse(&post.body)) {
            if found.iter().any(|link| *link.url == *url) {
                continue;
            }
            found.push(Link {
                url: url.into(),
                post: post.id.clone(),
                author: post.author.clone(),
                when: format!("{} {}", post.day, clock.format(post.time)).into(),
            });
        }
    }
    found
}

/// Whether `link` is among what the dialog shows for `query`: the
/// command list's own match (substring, or the letters in order) on the
/// address or who posted it.
fn shown_for(link: &Link, query: &str) -> bool {
    let query = query.to_lowercase();
    if query.is_empty() {
        return true;
    }
    [&link.url, &link.author].into_iter().any(|text| {
        let text = text.to_lowercase();
        let mut chars = text.chars();
        text.contains(&query) || query.chars().all(|wanted| chars.any(|c| c == wanted))
    })
}

/// The links shown for `query` as a Markdown list, newest first, as the
/// dialog lists them (#1789). `clean` drops tracking parameters, as
/// pasting a link does when Preferences say so.
pub fn link_list(links: &[Link], query: &str, clean: bool) -> String {
    links
        .iter()
        .filter(|link| shown_for(link, query))
        .map(|link| {
            let url = clean
                .then(|| super::format_bar::clean_link(&link.url))
                .flatten()
                .unwrap_or_else(|| link.url.to_string());
            format!("- {url}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub enum LinksEvent {
    Open(SharedString),
    Jump(SharedString),
}

pub struct LinksDialog {
    handle: DialogHandle,
    command: Entity<CommandState>,
    links: Rc<Vec<Link>>,
    /// The field's placeholder, which names the dialog too.
    label: SharedString,
    /// Copy all was pressed for the query shown (#1789).
    copied: Option<SharedString>,
    focus_field: bool,
    _subscription: Subscription,
}

impl EventEmitter<LinksEvent> for LinksDialog {}

impl LinksDialog {
    pub fn is_open(&self) -> bool {
        self.handle.is_open()
    }
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let handle = DialogHandle::new(false);
        let command = cx.new(|cx| CommandState::new(Vec::new(), window, cx));
        let close = handle.clone();
        let subscription = cx.subscribe_in(
            &command,
            window,
            move |this: &mut Self, _, event, window, cx| match event {
                CommandEvent::Confirm(url) => {
                    close.close(window, cx);
                    this.reset(window, cx);
                    cx.emit(LinksEvent::Open(url.clone()));
                }
                CommandEvent::Cancel => {
                    close.close(window, cx);
                    this.reset(window, cx);
                }
                CommandEvent::Query(_) => {}
            },
        );
        Self {
            handle,
            command,
            links: Rc::default(),
            label: SharedString::default(),
            copied: None,
            focus_field: false,
            _subscription: subscription,
        }
    }

    pub fn open(
        &mut self,
        links: Vec<Link>,
        placeholder: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items: Vec<CommandItem> = links
            .iter()
            .map(|link| {
                CommandItem::new(link.url.clone(), link.url.clone())
                    .description(t!(
                        "chan-links-from",
                        author = link.author.to_string(),
                        when = link.when.to_string()
                    ))
                    .icon(LucideIcon::Link)
                    .keywords([link.author.clone()])
            })
            .collect();
        self.links = Rc::new(links);
        self.copied = None;
        let (links, view, handle) = (self.links.clone(), cx.weak_entity(), self.handle.clone());
        self.command.update(cx, |state, cx| {
            state.set_placeholder(placeholder.clone(), window, cx);
            state.set_items(items, cx);
            // Jump to the message a link came from, beside each row.
            state.set_trailing(
                move |item, _, _| {
                    let post = links
                        .iter()
                        .find(|link| link.url == item.value)?
                        .post
                        .clone();
                    let (view, handle) = (view.clone(), handle.clone());
                    Some(
                        Button::new(id!("links.jump.{post}"))
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Xs)
                            .label(t!("chan-links-jump"))
                            .on_click(move |_, window, cx| {
                                handle.close(window, cx);
                                view.update(cx, |this, cx| {
                                    this.reset(window, cx);
                                    cx.emit(LinksEvent::Jump(post.clone()));
                                })
                                .ok();
                            })
                            .into_any_element(),
                    )
                },
                cx,
            );
        });
        self.label = placeholder;
        self.handle.open(window, cx);
        self.focus_field = true;
        cx.notify();
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.command
            .update(cx, |state, cx| state.set_query("", window, cx));
    }
}

impl Render for LinksDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let query = self.command.read(cx).query(cx);
        let shown = self.command.read(cx).matched_count();
        let copied = self.copied.as_ref() == Some(&query);
        let popup = command_dialog_popup("links.popup", &self.command, cx)
            .max_w(style::scaled(&theme, style::metrics::SWITCHER_MAX_WIDTH))
            .type_style(style::UI, &theme)
            .when(shown > 0, |popup| {
                popup.child(
                    gpui_kit::div()
                        .flex()
                        .justify_end()
                        .px(theme.space(2.))
                        .py(theme.space(1.5))
                        .border_t(style::hairline())
                        .border_color(theme.colors.border)
                        .child(
                            ghost_sm(
                                "links.copy-all",
                                if copied {
                                    t!("chan-links-copied", count = shown)
                                } else {
                                    t!("chan-links-copy-all", count = shown)
                                },
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let query = this.command.read(cx).query(cx);
                                    let clean = crate::settings::get(cx).clean_links;
                                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                        link_list(&this.links, &query, clean),
                                    ));
                                    this.copied = Some(query);
                                    cx.notify();
                                },
                            )),
                        ),
                )
            });
        let element = dialog("links", &self.handle, popup, window, cx);
        let element = if self.handle.is_open() {
            element.accessibility_label(self.label.clone())
        } else {
            element
        };
        if std::mem::take(&mut self.focus_field) && self.handle.is_open() {
            self.command.update(cx, |state, cx| state.focus(window, cx));
        }
        element
    }
}

impl ChannelView {
    /// Opens Links in this channel on the loaded messages' links.
    pub(super) fn open_links(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let found = self
            .model
            .as_ref()
            .map(|model| links(&model.posts, cx))
            .unwrap_or_default();
        if found.is_empty() {
            cx.emit(PostEvent::Notice(t!("chan-links-none")).into());
            return;
        }
        self.links_dialog.update(cx, |dialog, cx| {
            dialog.open(found, t!("chan-links-placeholder"), window, cx)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Link, link_list};

    fn link(url: &str, author: &str) -> Link {
        Link {
            url: url.into(),
            post: "p".into(),
            author: author.into(),
            when: "Today 09:00".into(),
        }
    }

    #[test]
    fn copies_what_the_query_shows() {
        let links = [
            link("https://example.com/plan?utm_source=chat", "ada"),
            link("https://docs.example.org/guide", "grace"),
        ];
        assert_eq!(
            link_list(&links, "", true),
            "- https://example.com/plan\n- https://docs.example.org/guide"
        );
        assert_eq!(
            link_list(&links, "", false),
            "- https://example.com/plan?utm_source=chat\n- https://docs.example.org/guide"
        );
        assert_eq!(
            link_list(&links, "GRACE", true),
            "- https://docs.example.org/guide"
        );
        assert_eq!(link_list(&links, "nothing", true), "");
    }
}
