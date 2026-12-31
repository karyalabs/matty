//! What goes under a message for the link in it, and what the boxes that
//! integrations send hold.

use std::collections::HashMap;

use matty_api::models::{EmbedKind, MessageAttachment, OpenGraph, Post, PostImage};
use serde_json::Value;

/// The post property Mattermost clients set to hide a post's link
/// preview: the web app's Remove link preview writes `"true"`.
pub const REMOVE_LINK_PREVIEW: &str = "remove_link_preview";

/// The size Open Graph recommends for a page's image, for one whose size
/// nobody gave.
const OPEN_GRAPH_SIZE: (i64, i64) = (1200, 630);

/// The most characters a link's card shows of a page's title, its
/// description and its site's name. Mattermost cuts them to 300, 300 and 30
/// before it sends them; what another server sends is as long as it likes,
/// and megabytes of text are laid out with every frame.
pub const MAX_TITLE: usize = 300;
/// See [`MAX_TITLE`].
pub const MAX_DESCRIPTION: usize = 500;
/// See [`MAX_TITLE`].
pub const MAX_SITE_NAME: usize = 100;
/// The longest address a linked picture has. A longer one is not fetched.
pub const MAX_PICTURE_URL: usize = 8192;

/// The first `most` characters of `text`.
pub fn clipped(text: &str, most: usize) -> &str {
    match text.char_indices().nth(most) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

/// Cuts `text` to `most` characters.
fn clip(text: &mut String, most: usize) {
    let end = clipped(text, most).len();
    text.truncate(end);
}

/// Whether `url` is on the web.
pub fn is_web_page(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// A picture elsewhere on the web, and the pixels to keep room for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedPicture {
    /// Its address.
    pub url: String,
    /// Its width.
    pub width: u32,
    /// Its height.
    pub height: u32,
}

impl LinkedPicture {
    /// The picture at `url` in the size the server measured, or the size
    /// that was `declared`; `None` without either, as a message must keep
    /// room for it.
    pub fn new(
        url: &str,
        images: &HashMap<String, PostImage>,
        declared: (i64, i64),
    ) -> Option<Self> {
        let measured = images.get(url);
        let size = measured.map_or(declared, |image| (image.width, image.height));
        let (width, height) = (u32::try_from(size.0).ok()?, u32::try_from(size.1).ok()?);
        let fits = !url.is_empty() && url.len() <= MAX_PICTURE_URL;
        (fits && width > 0 && height > 0).then(|| Self {
            url: url.to_owned(),
            width,
            height,
        })
    }
}

/// What a message shows for the first link in it that has something to show.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkPreview<'a> {
    /// The link is to a picture.
    Picture(LinkedPicture),
    /// The link is to a page that describes itself.
    Page {
        /// Its address.
        url: &'a str,
        /// What it says about itself.
        page: OpenGraph,
        /// Its picture.
        picture: Option<LinkedPicture>,
    },
}

/// The preview of the first link in `post`, unless whoever wrote it took
/// that away.
pub fn link_preview(post: &Post) -> Option<LinkPreview<'_>> {
    if post.props.get(REMOVE_LINK_PREVIEW).and_then(Value::as_str) == Some("true") {
        return None;
    }
    let images = &post.metadata.images;
    post.metadata
        .embeds
        .iter()
        .find_map(|embed| match embed.kind {
            // The server measures a linked image into `metadata.images`;
            // without that size its box cannot be reserved.
            EmbedKind::Image => {
                LinkedPicture::new(&embed.url, images, (0, 0)).map(LinkPreview::Picture)
            }
            EmbedKind::OpenGraph => {
                let mut page = embed.opengraph()?;
                clip(&mut page.title, MAX_TITLE);
                clip(&mut page.description, MAX_DESCRIPTION);
                clip(&mut page.site_name, MAX_SITE_NAME);
                let picture = page.images.first().and_then(|image| {
                    let url = match image.secure_url.as_str() {
                        "" => &image.url,
                        secure => secure,
                    };
                    // A page may name its image without a size, and the server
                    // may not have measured it (Figma's do neither, #756): size
                    // it as Open Graph images are meant to be rather than drop it.
                    LinkedPicture::new(url, images, (image.width, image.height))
                        .or_else(|| LinkedPicture::new(url, &HashMap::new(), OPEN_GRAPH_SIZE))
                });
                Some(LinkPreview::Page {
                    url: &embed.url,
                    page,
                    picture,
                })
            }
            _ => None,
        })
}

/// The text of an integration's box: its fallback stands in when it has
/// nothing else to read.
pub fn attachment_text(attachment: &MessageAttachment) -> &str {
    let has_words = !attachment.text.is_empty()
        || !attachment.title.is_empty()
        || !attachment.fields.is_empty();
    if has_words {
        &attachment.text
    } else {
        &attachment.fallback
    }
}

/// The title and value of each field that has either, and whether it is
/// short enough to stand beside another.
pub fn attachment_fields(
    attachment: &MessageAttachment,
) -> impl Iterator<Item = (&str, String, bool)> {
    attachment
        .fields
        .iter()
        .map(|field| (field.title.as_str(), field_value(&field.value), field.short))
        .filter(|(title, value, _)| !title.is_empty() || !value.is_empty())
}

/// A field's value: integrations send numbers and yes or no too.
fn field_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use matty_api::models::{PostEmbed, PostMetadata};
    use serde_json::json;

    use super::*;

    fn page(data: Value) -> Post {
        Post {
            metadata: PostMetadata {
                embeds: vec![PostEmbed {
                    kind: EmbedKind::OpenGraph,
                    url: "https://example.com/a".into(),
                    data: Some(data),
                }],
                ..PostMetadata::default()
            },
            ..Post::default()
        }
    }

    fn picture(post: &Post) -> Option<LinkedPicture> {
        match link_preview(post) {
            Some(LinkPreview::Page { picture, .. }) => picture,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_page_that_says_megabytes_about_itself_is_cut_short() {
        let long = "é".repeat(2_000_000);
        let post = page(json!({ "title": long, "description": long, "site_name": long }));
        let Some(LinkPreview::Page { page, .. }) = link_preview(&post) else {
            panic!("no preview");
        };
        assert_eq!(page.title.chars().count(), MAX_TITLE);
        assert_eq!(page.description.chars().count(), MAX_DESCRIPTION);
        assert_eq!(page.site_name.chars().count(), MAX_SITE_NAME);
        // A short one is left as it is.
        let post = page_titled("Ada’s notes");
        let Some(LinkPreview::Page { page, .. }) = link_preview(&post) else {
            panic!("no preview");
        };
        assert_eq!(page.title, "Ada’s notes");
    }

    fn page_titled(title: &str) -> Post {
        page(json!({ "title": title }))
    }

    #[test]
    fn a_pictures_size_is_kept_only_when_it_can_be_one() {
        let sized = |width: Value, height: Value| {
            let image =
                json!({ "url": "https://example.com/a.png", "width": width, "height": height });
            picture(&page(json!({ "images": [image] })))
                .map(|picture| (picture.width, picture.height))
        };
        assert_eq!(sized(json!(640), json!(480)), Some((640, 480)));
        // None, nothing, less than nothing or more than a size holds: the
        // size Open Graph recommends.
        for (width, height) in [
            (json!(0), json!(0)),
            (json!(640), json!(0)),
            (json!(-640), json!(480)),
            (json!(i64::MAX), json!(480)),
            (json!(i64::MIN), json!(i64::MIN)),
        ] {
            assert_eq!(sized(width, height), Some((1200, 630)));
        }
        assert_eq!(sized(json!(u32::MAX), json!(1)), Some((u32::MAX, 1)));
    }

    #[test]
    fn a_picture_with_an_endless_address_is_left_out() {
        let at = |url: String| {
            let image = json!({ "url": url, "width": 640, "height": 480 });
            picture(&page(json!({ "images": [image] })))
        };
        assert!(at("https://example.com/a.png".into()).is_some());
        assert!(
            at(format!(
                "https://example.com/{}",
                "a".repeat(MAX_PICTURE_URL)
            ))
            .is_none()
        );
        assert!(at(format!("data:image/png;base64,{}", "A".repeat(3_000_000))).is_none());
        assert!(at(String::new()).is_none());
    }
}
