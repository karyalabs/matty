//! Posts from incoming webhooks (#206 follow-up): they show the webhook's
//! icon (`override_icon_url`) rather than the picture of the person who
//! made the webhook, or a webhook glyph when there is no icon or it cannot
//! load yet.

use gpui_icons::LucideIcon;
use gpui_kit::{App, IntoElement, ParentElement as _, SharedString, Styled as _, div};
use matty_model::authors;

use crate::emoji;
use crate::style::{self, TypeStyleExt as _, id, metrics, muted_icon, row, scaled};
use crate::t;
use crate::ui::{
    avatar::{Avatar, AvatarSize},
    popover::popover_popup,
    theme::UiTheme,
};

/// The card a webhook post's name or picture opens: the name it posted
/// as, and who made the integration, as the webapp's popover says it.
pub fn card(
    id: &SharedString,
    webhook: &Webhook,
    name: &SharedString,
    creator: &SharedString,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = UiTheme::read(cx).clone();
    popover_popup(
        id!("webhook.{id}"),
        t!("profile-card-label", name = name.to_string()),
        cx,
    )
    .p(theme.space(4.))
    .gap(theme.space(3.))
    .w(scaled(&theme, 280.))
    .child(
        row(&theme, 3.)
            .child(avatar(
                format!("webhook.{id}.avatar").into(),
                webhook,
                name,
                cx,
            ))
            .child(
                row(&theme, 1.5)
                    .min_w_0()
                    .child(
                        div()
                            .text(style::UI_STRONG, theme.colors.popover_foreground, &theme)
                            .truncate()
                            .child(name.clone()),
                    )
                    .child(crate::profile::author_tag(
                        crate::profile::AuthorTag::Bot,
                        cx,
                    )),
            ),
    )
    .child(
        div()
            .muted(&theme)
            .whitespace_normal()
            .line_clamp(4)
            .text_ellipsis()
            .child(t!("webhook-made-by", username = creator.to_string())),
    )
}

/// How a webhook's post shows its author.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Webhook {
    /// The icon the webhook posted with, when it gave one.
    pub icon_url: Option<SharedString>,
    /// The emoji it chose as its picture instead, by name.
    pub icon_emoji: Option<SharedString>,
}

impl Webhook {
    /// The webhook a post came from: `props.from_webhook` is `"true"`,
    /// with its `override_icon_url` when the server kept one.
    pub fn of(post: &matty_api::models::Post) -> Option<Self> {
        authors::from_webhook(post).then(|| Self {
            icon_url: authors::webhook_icon(post).map(|url| url.to_owned().into()),
            icon_emoji: authors::webhook_emoji(post).map(|name| name.to_owned().into()),
        })
    }
}

/// The avatar of a webhook's post, `id` naming it: its icon once loaded,
/// else its emoji or the webhook glyph over gpuicn's empty avatar.
pub fn avatar(
    id: SharedString,
    webhook: &Webhook,
    name: &SharedString,
    cx: &App,
) -> gpui_kit::AnyElement {
    let avatar = Avatar::new(id)
        .size(AvatarSize::Default)
        .aria_label(name.clone());
    if let Some(source) = webhook
        .icon_url
        .as_deref()
        .and_then(|url| crate::remote_images::source(url, cx))
    {
        return avatar.image(source).into_any_element();
    }
    let theme = UiTheme::read(cx);
    let drawn = |name: &&SharedString| {
        emoji::glyph(name).is_some() || emoji::custom_source(name, cx).is_some()
    };
    let inside = match webhook.icon_emoji.as_ref().filter(drawn) {
        Some(name) => crate::custom_status::emoji(name, theme.space(5.), cx),
        None => muted_icon(LucideIcon::Webhook, metrics::ICON, theme).into_any_element(),
    };
    div()
        .relative()
        .flex_shrink_0()
        .child(avatar)
        .child(div().absolute().inset_0().centered().child(inside))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn post(props: serde_json::Value) -> matty_api::models::Post {
        serde_json::from_value(json!({"id": "p", "user_id": "creator", "props": props})).unwrap()
    }

    #[test]
    fn a_webhook_post_keeps_its_icon() {
        assert_eq!(Webhook::of(&post(json!({}))), None);
        assert_eq!(
            Webhook::of(&post(json!({"from_webhook": "true"}))),
            Some(Webhook::default())
        );
        assert_eq!(
            Webhook::of(&post(json!({
                "from_webhook": "true",
                "override_icon_url": "https://ci.example.com/bot.png"
            }))),
            Some(Webhook {
                icon_url: Some("https://ci.example.com/bot.png".into()),
                icon_emoji: None,
            })
        );
        // An emoji, which the server turns into a path of its own.
        assert_eq!(
            Webhook::of(&post(json!({
                "from_webhook": "true",
                "override_icon_emoji": ":rocket:",
                "override_icon_url": "/static/emoji/1f680.png"
            }))),
            Some(Webhook {
                icon_url: None,
                icon_emoji: Some("rocket".into()),
            })
        );
        // Not a web address: the glyph shows instead.
        assert_eq!(
            Webhook::of(&post(
                json!({"from_webhook": "true", "override_icon_url": " "})
            )),
            Some(Webhook::default())
        );
    }
}
