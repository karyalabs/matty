//! Who a post says it is from, when that is not simply the person it is
//! stored under: webhooks post as the person who made them, and AI agents
//! can post through someone.

use matty_api::models::Post;

/// The type of an out-of-office reply, which the server sends for someone who
/// is away. It is a message from them, but nobody can edit it.
pub const AUTO_REPLY: &str = "system_auto_responder";

fn text<'a>(post: &'a Post, key: &str) -> Option<&'a str> {
    let text = post.props.get(key)?.as_str()?.trim();
    (!text.is_empty()).then_some(text)
}

/// Whether an incoming webhook or a slash command's integration sent `post`:
/// `props.from_webhook` is `"true"`.
pub fn from_webhook(post: &Post) -> bool {
    text(post, "from_webhook") == Some("true")
}

/// The name a webhook or a slash command's integration posts under
/// (`override_username`), as the server keeps it only where it allows
/// integrations to choose one.
pub fn webhook_name(post: &Post) -> Option<&str> {
    from_webhook(post)
        .then(|| text(post, "override_username"))
        .flatten()
}

/// The web address of the icon a webhook posted with (`override_icon_url`),
/// when the server kept one.
pub fn webhook_icon(post: &Post) -> Option<&str> {
    from_webhook(post)
        .then(|| text(post, "override_icon_url"))
        .flatten()
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
}

/// The name of the emoji a webhook chose as its picture
/// (`override_icon_emoji`), without colons. The server then puts a path of
/// its own in `override_icon_url`; for an emoji it does not have it puts
/// nothing, or leaves the web address the webhook gave too.
pub fn webhook_emoji(post: &Post) -> Option<&str> {
    (from_webhook(post) && text(post, "override_icon_url")?.starts_with('/'))
        .then(|| text(post, "override_icon_emoji"))
        .flatten()
        .map(|name| name.trim_matches(':'))
        .filter(|name| !name.is_empty())
}

/// Who posted what an AI agent wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiGenerated<'a> {
    /// The agent itself.
    ByAgent,
    /// This username, for the agent.
    PostedBy(&'a str),
}

/// The AI-generated mark of `post`, when an AI agent wrote it
/// (`ai_generated_by`), as Mattermost 11 has it.
pub fn ai_generated(post: &Post) -> Option<AiGenerated<'_>> {
    let by = text(post, "ai_generated_by")?;
    Some(match text(post, "ai_generated_by_username") {
        Some(username) if by != post.user_id => AiGenerated::PostedBy(username),
        _ => AiGenerated::ByAgent,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn post(props: serde_json::Value) -> Post {
        serde_json::from_value(json!({"id": "p", "user_id": "ada", "props": props})).unwrap()
    }

    #[test]
    fn only_a_webhook_chooses_its_name_and_icon() {
        let icon = "https://ci.example.com/bot.png";
        let hooked = post(json!({
            "from_webhook": "true", "override_username": " ci-bot ", "override_icon_url": icon
        }));
        assert!(from_webhook(&hooked));
        assert_eq!(webhook_name(&hooked), Some("ci-bot"));
        assert_eq!(webhook_icon(&hooked), Some(icon));

        let forged = post(json!({"override_username": "ci-bot", "override_icon_url": icon}));
        assert!(!from_webhook(&forged));
        assert_eq!((webhook_name(&forged), webhook_icon(&forged)), (None, None));

        // Neither blank nor away from the web.
        for icon in [" ", "file:///etc/hosts"] {
            let plain = post(json!({
                "from_webhook": "true", "override_username": " ", "override_icon_url": icon
            }));
            assert!(from_webhook(&plain));
            assert_eq!((webhook_name(&plain), webhook_icon(&plain)), (None, None));
        }
    }

    #[test]
    fn a_webhook_can_choose_an_emoji_the_server_has() {
        let chosen = |emoji: &str, icon: Option<&str>, hook: &str| {
            let mut props = json!({"from_webhook": hook, "override_icon_emoji": emoji});
            if let Some(icon) = icon {
                props["override_icon_url"] = icon.into();
            }
            webhook_emoji(&post(props)).map(str::to_owned)
        };
        let drawn = Some("/static/emoji/1f680.png");
        assert_eq!(chosen(":rocket:", drawn, "true").as_deref(), Some("rocket"));
        let own = Some("/api/v4/emoji/e1/image");
        assert_eq!(chosen("shipit", own, "true").as_deref(), Some("shipit"));
        // Not from a webhook, without a name, or one the server doesn't have.
        assert_eq!(chosen(":rocket:", drawn, "false"), None);
        assert_eq!(chosen("::", drawn, "true"), None);
        assert_eq!(chosen("nosuch", None, "true"), None);
        let web = Some("https://ci.example.com/bot.png");
        assert_eq!(chosen("nosuch", web, "true"), None);
    }

    #[test]
    fn what_an_ai_agent_wrote_says_who_posted_it() {
        let own = post(json!({"ai_generated_by": "ada", "ai_generated_by_username": "ada"}));
        assert_eq!(ai_generated(&own), Some(AiGenerated::ByAgent));
        let relayed =
            post(json!({"ai_generated_by": "agent", "ai_generated_by_username": "copilot"}));
        assert_eq!(
            ai_generated(&relayed),
            Some(AiGenerated::PostedBy("copilot"))
        );
        assert_eq!(ai_generated(&post(json!({}))), None);
    }
}
