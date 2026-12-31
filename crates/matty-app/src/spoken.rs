//! What a screen reader is told about messages (#171): each one as a
//! sentence, the one picked with the keyboard as it is picked, and those
//! that arrive while the reader is there.

use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    component::live_region::LiveRegion, div, prelude::FluentBuilder as _,
};

use crate::channel::{Burn, Post, PostStatus};
use crate::embeds::Embed;
use crate::settings::ClockFormat;
use crate::t;

/// More messages than this at once are counted instead of read out.
const READ_OUT: usize = 3;

/// The words of `post`, unless the row keeps them from being seen: a
/// burn-on-read message not opened yet, or one from someone hidden.
fn words(post: &Post, cx: &App) -> Option<String> {
    let hidden = post.burn == Some(Burn::Concealed)
        || !post.mine
            && !post.is_system()
            && crate::hidden_users::folds(&post.author_id, &post.id, &post.body, cx).is_some();
    if hidden {
        return None;
    }
    // What a bot or a forward says is often only in a card under the message.
    let cards = post.embeds.iter().flat_map(|embed| match embed {
        Embed::Attachment(card) => vec![&card.pretext, &card.author, &card.title, &card.text],
        Embed::Permalink(quoted) => vec![&quoted.author, &quoted.message],
        Embed::Link(_) | Embed::Image(_) => Vec::new(),
    });
    let words = std::iter::once(post.body.as_ref())
        .chain(cards.map(|text| text.as_ref()))
        .map(|text| crate::channel::plain_text(text).trim().to_owned())
        .filter(|text| !text.is_empty());
    let words = words.collect::<Vec<_>>().join(", ");
    (!words.is_empty()).then_some(words)
}

/// "Priya Nair, 08:05, Could you take a look?, 2 reactions, 1 reply".
pub(crate) fn message(post: &Post, cx: &App) -> SharedString {
    let mut said: Vec<String> = Vec::new();
    if let Some(shown) = &post.priority
        && shown.level != crate::priority::Level::Standard
    {
        said.push(shown.level.label().into());
    }
    said.push(post.author.to_string());
    if post.day != crate::channel::TODAY {
        said.push(post.day.to_string());
    }
    said.push(ClockFormat::current(cx).format(post.time));
    said.extend(words(post, cx));
    if !post.files.is_empty() {
        let names: Vec<&str> = post.files.iter().map(|file| file.name.as_ref()).collect();
        said.push(
            t!(
                "spoken-files",
                count = names.len(),
                names = names.join(", ")
            )
            .into(),
        );
    }
    match post.status {
        PostStatus::Pending => said.push(t!("chan-sending").into()),
        PostStatus::Failed => said.push(t!("chan-not-sent").into()),
        PostStatus::Sent | PostStatus::Ephemeral => {}
    }
    said.extend(post.edited.then(|| t!("chan-edited").into()));
    said.extend(post.pinned.then(|| t!("chan-pinned").into()));
    said.extend(post.saved.then(|| t!("chan-saved").into()));
    let reactions: usize = post.reactions.iter().map(|reaction| reaction.count).sum();
    if reactions > 0 {
        said.push(t!("spoken-reactions", count = reactions).into());
    }
    if let Some(replies) = &post.replies {
        said.push(t!("chan-replies", count = replies.count).into());
    }
    said.join(", ").into()
}

/// `row`, which draws `post`, with the message as its name. The `picked`
/// one is what a screen reader reads while [`messages`] has the focus.
/// Without a screen reader the row stays as it is.
pub(crate) fn row(
    post: &Post,
    picked: bool,
    row: AnyElement,
    window: &Window,
    cx: &App,
) -> AnyElement {
    if !window.is_a11y_active() {
        return row;
    }
    div()
        .id(ElementId::NamedChild(
            std::sync::Arc::new("spoken".into()),
            post.id.clone(),
        ))
        .role(Role::Article)
        .aria_label(message(post, cx))
        .when(picked, |row| row.aria_active_descendant())
        .child(row)
        .into_any_element()
}

/// A list of messages, called `name`, that takes the keys through `focus`,
/// and the news of it.
pub(crate) fn messages(
    id: impl Into<ElementId>,
    name: SharedString,
    focus: &FocusHandle,
    news: &News,
    list: impl IntoElement,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .role(Role::List)
        .aria_label(name)
        .track_focus(focus)
        .relative()
        .size_full()
        .child(list)
        .child(
            LiveRegion::new("news", news.0.clone())
                .absolute()
                .size_0()
                .overflow_hidden(),
        )
}

/// The messages that came in last, to read out.
#[derive(Default)]
pub(crate) struct News(SharedString);

impl News {
    /// Reads out those of `posts` that others wrote.
    pub(crate) fn tell<'a>(&mut self, posts: impl Iterator<Item = &'a Post>, cx: &App) {
        let posts: Vec<&Post> = posts
            .filter(|post| !post.mine && !post.is_system())
            .collect();
        if posts.is_empty() {
            return;
        }
        let text = if posts.len() > READ_OUT {
            t!("spoken-new-messages", count = posts.len()).to_string()
        } else {
            let said = posts.iter().map(|post| match words(post, cx) {
                Some(words) => t!(
                    "spoken-new-message",
                    author = post.author.to_string(),
                    words = words
                )
                .to_string(),
                None => t!("spoken-new-wordless", author = post.author.to_string()).to_string(),
            });
            said.collect::<Vec<_>>().join("\n")
        };
        // Only a change is read out, and "ok" may well follow "ok".
        self.0 = if self.0 == text {
            format!("{text}\u{a0}").into()
        } else {
            text.into()
        };
    }

    /// Nothing is new any more, as in a channel that just opened.
    pub(crate) fn clear(&mut self) {
        self.0 = SharedString::default();
    }
}
