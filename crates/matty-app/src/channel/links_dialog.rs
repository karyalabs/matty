//! Links in this channel (#1621): every web link in the loaded messages,
//! newest first with who posted it, found by typing. Enter opens the
//! link; Jump shows the message it came from.

use std::rc::Rc;

use gpui_icons::LucideIcon;
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, Render, SharedString, Styled as _,
    Subscription, Window,
};

use super::{Burn, ChannelView, Post, PostStatus};
use crate::style::{self, TypeStyleExt as _};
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

pub enum LinksEvent {
    Open(SharedString),
    Jump(SharedString),
}

pub struct LinksDialog {
    handle: DialogHandle,
    command: Entity<CommandState>,
    links: Rc<Vec<Link>>,
    focus_field: bool,
    _subscription: Subscription,
}

impl EventEmitter<LinksEvent> for LinksDialog {}

impl LinksDialog {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let handle = DialogHandle::new(false);
        let command = cx.new(|cx| {
            let mut state = CommandState::new(Vec::new(), window, cx);
            state.set_placeholder(t!("chan-links-placeholder"), window, cx);
            state
        });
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
        let (links, view, handle) = (self.links.clone(), cx.weak_entity(), self.handle.clone());
        self.command.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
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
                        Button::new(gpui_kit::ElementId::Name(
                            format!("links.jump.{post}").into(),
                        ))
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
        let popup = command_dialog_popup("links.popup", &self.command, cx)
            .max_w(style::scaled(&theme, style::metrics::SWITCHER_MAX_WIDTH))
            .type_style(style::UI, &theme);
        let element = dialog("links", &self.handle, popup, window, cx);
        if std::mem::take(&mut self.focus_field) && self.handle.is_open() {
            let field = gpui_kit::Focusable::focus_handle(self.command.read(cx), cx);
            window.focus(&field, cx);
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
            cx.emit(super::ChannelEvent::Notice(t!("chan-links-none")));
            return;
        }
        self.links_dialog.update(cx, |dialog, cx| {
            dialog.open(found, t!("chan-links-placeholder"), window, cx)
        });
    }
}
