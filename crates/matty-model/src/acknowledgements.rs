//! Who acknowledged a message that asks for it (#220), and who has yet to.

use std::collections::{HashMap, HashSet};

use matty_api::models::{Post, PostAcknowledgement, User};

/// How long after acknowledging the server lets the user take it back, as
/// the web app offers "Remove acknowledgement".
pub const UNDO_WINDOW_MS: i64 = 5 * 60 * 1000;

/// The acknowledgements of `post` that were not taken back, in order.
pub fn acknowledged(post: &Post) -> impl Iterator<Item = &PostAcknowledgement> + Clone {
    let all = post.metadata.acknowledgements.iter();
    all.filter(|ack| ack.acknowledged_at > 0)
}

/// The usernames `text` mentions with `@name`, lowercase, in order, once
/// each (#1756). A trailing dot or colon is the sentence's, not the name's.
pub fn mentioned_usernames(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    // A message can name thousands of people: looking each up among the
    // ones before it took the square of their number.
    let mut seen: HashSet<String> = HashSet::new();
    // Code notifies nobody.
    let text = matty_notify::mention::without_code(text);
    let mut rest = text.as_ref();
    while let Some(at) = rest.find('@') {
        let before = rest[..at].chars().next_back();
        rest = &rest[at + 1..];
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':')))
            .unwrap_or(rest.len());
        let name = rest[..end].trim_end_matches(['.', ':']).to_lowercase();
        if !name.is_empty() && seen.insert(name.clone()) {
            names.push(name);
        }
    }
    names
}

/// Who `post` mentions by name and has not acknowledged it, in that order
/// (#1756): of `users`, but not who wrote it, bots or deactivated people.
/// Group and channel-wide mentions name no one.
pub fn not_acknowledged<'a>(
    post: &Post,
    users: impl IntoIterator<Item = &'a User>,
) -> Vec<&'a User> {
    let names = mentioned_usernames(&post.message);
    if names.is_empty() {
        return Vec::new();
    }
    let place: HashMap<&str, usize> = names
        .iter()
        .enumerate()
        .map(|(at, name)| (name.as_str(), at))
        .collect();
    let mut waiting: Vec<(usize, &User)> = users
        .into_iter()
        .filter(|user| {
            user.id != post.user_id
                && !user.is_bot
                && user.delete_at == 0
                && !acknowledged(post).any(|ack| ack.user_id == user.id)
        })
        .filter_map(|user| {
            let name = user.username.to_lowercase();
            Some((*place.get(name.as_str())?, user))
        })
        .collect();
    waiting.sort_by_key(|(at, _)| *at);
    waiting.into_iter().map(|(_, user)| user).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mentions_are_read_by_username() {
        assert_eq!(
            mentioned_usernames("@Ana and @raj.k, see a@b.c and @ana. Thanks @team-x."),
            ["ana", "raj.k", "team-x"]
        );
        // Someone from a connected server, and a name before a colon.
        assert_eq!(
            mentioned_usernames("@ana:org: hello, @raj: too"),
            ["ana:org", "raj"]
        );
    }

    #[test]
    fn a_name_in_code_mentions_nobody() {
        let text = "run `@ada` for @raj\n```\n@grace\n```";
        assert_eq!(mentioned_usernames(text), ["raj"]);
    }

    #[test]
    fn those_named_are_waited_for_until_they_acknowledge() {
        let user = |name: &str| User {
            id: name.into(),
            username: name.into(),
            ..User::default()
        };
        let mut bot = user("helper");
        bot.is_bot = true;
        let users = [user("ada"), user("bea"), user("cyd"), user("dan"), bot];
        let mut post = Post {
            user_id: "ada".into(),
            message: "@cyd, @bea, @helper and @ada: please read. @channel".into(),
            ..Post::default()
        };
        let ack = |id: &str, at| PostAcknowledgement {
            user_id: id.into(),
            acknowledged_at: at,
            ..PostAcknowledgement::default()
        };
        // Bea's was taken back.
        post.metadata.acknowledgements = vec![ack("bea", 0)];
        let waiting = |post: &Post| -> Vec<String> {
            let users = not_acknowledged(post, &users);
            users.iter().map(|user| user.id.clone()).collect()
        };
        assert_eq!(waiting(&post), ["cyd", "bea"]);
        post.metadata.acknowledgements = vec![ack("bea", 0), ack("cyd", 5)];
        assert_eq!(waiting(&post), ["bea"]);
        assert_eq!(acknowledged(&post).count(), 1);
    }
}
