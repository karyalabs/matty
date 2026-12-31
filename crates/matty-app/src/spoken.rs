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

/// Whether the row keeps what `post` says from being seen: a burn-on-read
/// message not opened yet, or one the user folded away.
fn concealed(post: &Post, cx: &App) -> bool {
    post.burn == Some(Burn::Concealed) || folded(post, cx)
}

/// Whether the user hid the message, its author or a word in it.
fn folded(post: &Post, cx: &App) -> bool {
    !post.mine
        && !post.is_system()
        && crate::hidden_users::folds(&post.author_id, &post.id, &post.body, cx).is_some()
}

/// What `post` says, in Markdown. What a bot or a forward says is often only
/// in a card under the message.
fn texts(post: &Post) -> Vec<SharedString> {
    let cards = post.embeds.iter().flat_map(|embed| match embed {
        Embed::Attachment(card) => [&card.pretext, &card.author, &card.title, &card.text]
            .map(Clone::clone)
            .to_vec(),
        Embed::Permalink(quoted) => vec![quoted.author.clone(), quoted.message.clone()],
        Embed::Blocks(card) => card.texts(),
        Embed::Link(_) | Embed::Image(_) => Vec::new(),
    });
    let texts = std::iter::once(post.body.clone()).chain(cards);
    texts.filter(|text| !text.is_empty()).collect()
}

/// The words of `post`, unless they are [`concealed`].
fn words(post: &Post, cx: &App) -> Option<String> {
    if concealed(post, cx) {
        return None;
    }
    let words = texts(post)
        .into_iter()
        .map(|text| crate::channel::plain_text(&text).trim().to_owned())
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
    if post.day != crate::transcript::today_label() {
        said.push(post.day.to_string());
    }
    said.push(ClockFormat::current(cx).format(post.time));
    said.extend(words(post, cx));
    if !post.files.is_empty() && !concealed(post, cx) {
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
            LiveRegion::new("news", news.text.clone())
                .absolute()
                .size_0()
                .overflow_hidden(),
        )
}

/// The messages read out last, wherever that was: a reply can land in its
/// channel and in its open thread, and one of them says it.
#[derive(Default)]
struct Told(std::collections::VecDeque<SharedString>);

impl gpui_kit::Global for Told {}

impl Told {
    /// Whether `post` is news still.
    fn first(&mut self, post: &SharedString) -> bool {
        let first = !self.0.contains(post);
        if first {
            self.0.truncate(63);
            self.0.push_front(post.clone());
        }
        first
    }
}

/// The messages that came in last, to read out.
#[derive(Default)]
pub(crate) struct News {
    text: SharedString,
    /// Each with what of it was read out.
    posts: Vec<(SharedString, Vec<SharedString>)>,
}

impl News {
    /// Reads out those of `posts` that others wrote and the user didn't
    /// hide.
    pub(crate) fn tell<'a>(&mut self, posts: impl Iterator<Item = &'a Post>, cx: &mut App) {
        let posts: Vec<&Post> = posts
            .filter(|post| !post.mine && !post.is_system() && !folded(post, cx))
            .collect();
        let told = cx.default_global::<Told>();
        let posts: Vec<&Post> = posts
            .into_iter()
            .filter(|post| told.first(&post.id))
            .collect();
        if posts.is_empty() {
            return;
        }
        let counted = posts.len() > READ_OUT;
        let said = |post: &&Post| {
            let read = !counted && !concealed(post, cx);
            let texts = read.then(|| texts(post));
            (post.id.clone(), texts.unwrap_or_default())
        };
        let said: Vec<_> = posts.iter().map(said).collect();
        let text = if counted {
            t!("spoken-new-messages", count = posts.len()).to_string()
        } else {
            let said = posts.iter().map(|post| {
                let author = post.author.to_string();
                match words(post, cx) {
                    Some(words) => t!("spoken-new-message", author = author, words = words),
                    None => t!("spoken-new-wordless", author = author),
                }
                .to_string()
            });
            said.collect::<Vec<_>>().join("\n")
        };
        // Only a change is read out, and "ok" may well follow "ok".
        self.text = if self.text == text {
            format!("{text}\u{a0}").into()
        } else {
            text.into()
        };
        self.posts = said;
    }

    /// Drops the news once something it read out is no longer there: a
    /// message was edited, or the user hid it. More of it may come, such as
    /// a card or the name of who is quoted. `shown` finds a message that is
    /// drawn.
    pub(crate) fn keep_if_shown<'a>(
        &mut self,
        shown: impl Fn(&SharedString) -> Option<&'a Post>,
        cx: &App,
    ) {
        let stands = |(id, said): &(SharedString, Vec<SharedString>)| {
            said.is_empty()
                || shown(id).is_some_and(|post| {
                    let now = texts(post);
                    said.iter().all(|text| now.contains(text)) && !concealed(post, cx)
                })
        };
        if !self.posts.iter().all(stands) {
            self.clear();
        }
    }

    /// Nothing is new any more: another channel opened, or this one went
    /// out of view and its news would be read again as it comes back.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Drops the news if one of the messages `gone` is in it.
    pub(crate) fn forget(&mut self, gone: &[SharedString]) {
        if self.posts.iter().any(|(post, _)| gone.contains(post)) {
            self.clear();
        }
    }

    #[cfg(test)]
    pub(crate) fn text(&self) -> &str {
        &self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_told_once_though_others_came_since() {
        let mut told = Told::default();
        assert!(told.first(&"a".into()));
        assert!(told.first(&"b".into()));
        assert!(!told.first(&"a".into()));
    }
}
