//! Forwarding a message (#213): a new message that holds a link to it, which
//! the server turns into a quoted card.

/// The post a forward sends: the comment, then the permalink, as the webapp
/// writes it.
pub fn message(comment: &str, link: &str) -> String {
    let comment = comment.trim();
    if comment.is_empty() {
        link.to_owned()
    } else {
        format!("{comment}\n{link}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_goes_above_the_link() {
        assert_eq!(message("", "https://x/pl/1"), "https://x/pl/1");
        assert_eq!(message("  ", "https://x/pl/1"), "https://x/pl/1");
        assert_eq!(message(" Look ", "https://x/pl/1"), "Look\nhttps://x/pl/1");
    }
}
