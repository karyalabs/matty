//! Open an issue from a message (#1876): the user's tracker's new-issue
//! address, with `{title}`, `{text}` and `{link}` filled in from the
//! message, opens in the browser.

/// The longest title taken from a message's first line, in characters.
const TITLE_MAX: usize = 80;

/// Whether `template` can make an issue: a web address with at least one
/// of the places to fill in.
pub fn usable(template: &str) -> bool {
    crate::settings::is_web_link(template)
        && ["{title}", "{text}", "{link}"]
            .iter()
            .any(|slot| template.contains(slot))
}

/// The address for an issue from a message whose plain text is `text`
/// and permalink is `link`; none when `template` isn't usable.
pub fn new_issue_url(template: &str, text: &str, link: &str) -> Option<String> {
    let template = template.trim();
    if !usable(template) {
        return None;
    }
    let first = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    let mut title: String = first.trim().chars().take(TITLE_MAX).collect();
    if first.trim().chars().count() > TITLE_MAX {
        title.push('…');
    }
    let encode = |value: &str| {
        url::form_urlencoded::byte_serialize(value.as_bytes())
            .collect::<String>()
            // Spaces as %20, which a path takes as well as a query.
            .replace('+', "%20")
    };
    Some(
        template
            .replace("{title}", &encode(&title))
            .replace("{text}", &encode(text.trim()))
            .replace("{link}", &encode(link)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_template_from_the_message() {
        let url = new_issue_url(
            "https://example.com/new?title={title}&body={text}%0A%0A{link}",
            "\nLogin fails on Safari\nSteps: open & sign in",
            "https://chat.example.com/team/pl/abc",
        );
        assert_eq!(
            url.as_deref(),
            Some(
                "https://example.com/new?title=Login%20fails%20on%20Safari\
                 &body=Login%20fails%20on%20Safari%0ASteps%3A%20open%20%26%20sign%20in\
                 %0A%0Ahttps%3A%2F%2Fchat.example.com%2Fteam%2Fpl%2Fabc"
            )
        );
    }

    #[test]
    fn needs_a_web_address_with_a_place_to_fill() {
        assert!(!usable("https://example.com/new"));
        assert!(!usable("example.com/new?title={title}"));
        assert!(usable("https://example.com/new?title={title}"));
        assert_eq!(new_issue_url("https://example.com/new", "hi", ""), None);
    }

    #[test]
    fn a_long_first_line_is_cut() {
        let url = new_issue_url("https://example.com/new?t={title}", &"a".repeat(100), "")
            .unwrap_or_default();
        assert!(url.ends_with(&format!("{}%E2%80%A6", "a".repeat(TITLE_MAX))));
    }
}
