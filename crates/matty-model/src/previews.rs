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
        (!url.is_empty() && width > 0 && height > 0).then(|| Self {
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
                let page = embed.opengraph()?;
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
