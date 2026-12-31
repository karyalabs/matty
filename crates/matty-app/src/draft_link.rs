//! The link preview above a composer (#188): the draft's first web link,
//! its card once the server has read it, and the links the user removed
//! from this draft. The channel and thread composers each keep one.

use std::collections::HashSet;

use gpui_kit::{
    App, ClickEvent, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
};

use crate::embeds::{LinkCard, first_link};
use crate::style::{id, muted_icon};

/// How long typing pauses before the draft's link is asked about.
pub const PAUSE: std::time::Duration = std::time::Duration::from_millis(500);

#[derive(Debug, Default)]
pub struct DraftLink {
    link: Option<(SharedString, Option<LinkCard>)>,
    removed: HashSet<SharedString>,
    /// Where the previewed link stands bare in the draft, so the card can
    /// offer to give it the page's title (#1630).
    bare: Option<std::ops::Range<usize>>,
}

impl DraftLink {
    /// Follows the draft's text; a link it has not followed yet comes back
    /// to be asked about after [`PAUSE`].
    pub fn follow(&mut self, text: &str) -> Option<SharedString> {
        self.bare = first_link(text).and_then(|link| bare_link(text, &link));
        let link = first_link(text)
            .map(SharedString::from)
            .filter(|link| !self.removed.contains(link));
        if self.link.as_ref().map(|(url, _)| url) == link.as_ref() {
            return None;
        }
        self.link = link.clone().map(|url| (url, None));
        link
    }

    /// The link the draft previews, if any.
    pub fn url(&self) -> Option<&SharedString> {
        self.link.as_ref().map(|(url, _)| url)
    }

    /// Whether the draft has a link to preview at all.
    pub fn has_link(&self) -> bool {
        self.link.is_some()
    }

    /// What the server read from `url`; true when it is shown.
    pub fn answer(&mut self, url: &str, card: Option<LinkCard>) -> bool {
        match &mut self.link {
            Some((current, shown)) if current.as_ref() == url => {
                *shown = card;
                true
            }
            _ => false,
        }
    }

    /// Remove preview: this draft keeps the link without a card.
    pub fn remove(&mut self) {
        if let Some((url, _)) = self.link.take() {
            self.removed.insert(url);
        }
    }

    /// The draft `body` was sent: whether its post may show a preview, and
    /// a fresh start for the next draft.
    pub fn sent(&mut self, body: &str) -> bool {
        let unfurl = first_link(body).is_none_or(|link| !self.removed.contains(link.as_str()));
        *self = Self::default();
        unfurl
    }

    /// Where the bare link stands in the draft and its Markdown link with
    /// the page's title, when the card has a title of its own (#1630).
    pub fn titled(&self) -> Option<(std::ops::Range<usize>, String)> {
        let (url, card) = self.link.as_ref()?;
        let card = card.as_ref()?;
        let title = card.title.trim();
        if title.is_empty() || title == url.as_ref() {
            return None;
        }
        Some((self.bare.clone()?, crate::channel::titled_link(title, url)))
    }

    /// The card above the composer, once there is one, with "Use page
    /// title" while its link stands bare in the draft.
    pub fn preview(
        &self,
        id: SharedString,
        cx: &App,
        on_remove: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        on_title: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Option<gpui_kit::AnyElement> {
        use crate::ui::button::{Button, ButtonSize, ButtonVariant};
        let theme = crate::ui::theme::UiTheme::read(cx).clone();
        let card = self.link.as_ref()?.1.as_ref()?;
        let title = self.titled().map(|_| {
            div().flex().justify_end().pt(theme.space(1.)).child(
                Button::new(id!("{id}.use-title"))
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .aria_label(crate::t!("embed-use-title-label"))
                    .child(muted_icon(
                        gpui_icons::LucideIcon::Link,
                        crate::style::metrics::ICON,
                        &theme,
                    ))
                    .child(crate::t!("embed-use-title"))
                    .on_click(on_title),
            )
        });
        let mut preview = crate::ui::embed::LinkPreview::new(id, card.title.clone())
            .density(crate::channel::message_density(cx))
            .site_name(card.site_name.clone())
            .on_remove(on_remove);
        if !card.description.is_empty() {
            preview = preview.description(card.description.clone());
        }
        Some(
            div()
                .pb(theme.space(2.))
                .child(preview)
                .children(title)
                .into_any_element(),
        )
    }
}

/// Where `link` first stands bare in `text`: not already a Markdown
/// link's target or label, not in angle brackets and not in code.
pub fn bare_link(text: &str, link: &str) -> Option<std::ops::Range<usize>> {
    let mut from = 0;
    while let Some(found) = text.get(from..)?.find(link) {
        let start = from + found;
        let end = start + link.len();
        from = end;
        let before = &text[..start];
        let (lines, line) = before.rsplit_once('\n').unwrap_or(("", before));
        let in_code = matty_markdown::Fences::open_at_end(lines)
            || line.replace("```", "").matches('`').count() % 2 == 1;
        let wrapped = before.ends_with('(') || before.ends_with('<') || before.ends_with('[');
        // A longer link that starts the same is another link.
        let whole = text[end..]
            .chars()
            .take_while(|c| !c.is_whitespace())
            .all(|c| crate::embeds::AFTER_LINK.contains(&c));
        if !in_code && !wrapped && whole {
            return Some(start..end);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(url: &str) -> LinkCard {
        LinkCard {
            url: url.to_owned().into(),
            site_name: "GitHub".into(),
            title: "Repo".into(),
            description: SharedString::default(),
            image: None,
        }
    }

    #[test]
    fn only_a_bare_link_gets_its_title() {
        let url = "https://github.com/a";
        assert_eq!(bare_link("see https://github.com/a now", url), Some(4..24));
        assert_eq!(bare_link("[Repo](https://github.com/a)", url), None);
        assert_eq!(bare_link("<https://github.com/a>", url), None);
        assert_eq!(bare_link("run `curl https://github.com/a`", url), None);
        assert_eq!(bare_link("```\nhttps://github.com/a\n```", url), None);
        assert_eq!(
            bare_link("````\n```\n```\nhttps://github.com/a\n````", url),
            None,
            "a ``` line inside a long fence closes nothing"
        );
        assert_eq!(
            bare_link("[Repo](https://github.com/a) https://github.com/a/b", url),
            None,
            "a longer link is another one"
        );
        assert_eq!(bare_link("see https://github.com/a.", url), Some(4..24));
        assert_eq!(
            bare_link("[Repo](https://github.com/a) and https://github.com/a", url),
            Some(33..53)
        );

        let mut link = DraftLink::default();
        link.follow("see https://github.com/a");
        assert_eq!(link.titled(), None, "no card yet");
        link.answer(url, Some(card(url)));
        assert_eq!(
            link.titled(),
            Some((4..24, "[Repo](https://github.com/a)".to_string()))
        );
        link.follow("see [Repo](https://github.com/a)");
        assert_eq!(link.titled(), None, "already titled");
        let mut untitled = DraftLink::default();
        untitled.follow(url);
        untitled.answer(
            url,
            Some(LinkCard {
                title: url.into(),
                ..card(url)
            }),
        );
        assert_eq!(untitled.titled(), None, "the card fell back to the address");
    }

    #[test]
    fn a_link_is_followed_once_and_a_removed_one_stays_removed() {
        let mut link = DraftLink::default();
        let url = "https://github.com/a";
        assert_eq!(
            link.follow("see https://github.com/a").as_deref(),
            Some(url)
        );
        assert_eq!(
            link.follow("see https://github.com/a now"),
            None,
            "same link"
        );
        assert!(link.answer(url, Some(card(url))));
        assert!(!link.answer("https://other.org", None), "not the draft's");
        link.remove();
        assert_eq!(
            link.follow("see https://github.com/a again"),
            None,
            "removed"
        );
        assert!(!link.sent("see https://github.com/a"));
        assert_eq!(
            link.follow("https://github.com/a").as_deref(),
            Some(url),
            "new draft"
        );
        assert!(link.sent("https://github.com/a"));
    }
}
