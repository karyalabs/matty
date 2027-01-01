//! Messages that say who joined or left. People can turn them off
//! (`advanced_settings/join_leave`, #967), but not those about themselves.

use matty_api::models::Post;

/// The post types that say someone joined, left, was added or was removed.
const KINDS: [&str; 10] = [
    "system_join_channel",
    "system_guest_join_channel",
    "system_leave_channel",
    "system_add_to_channel",
    "system_add_guest_to_chan",
    "system_remove_from_channel",
    "system_join_team",
    "system_leave_team",
    "system_add_to_team",
    "system_remove_from_team",
];

/// The post types the server leaves out of a channel's message counts (its
/// `JoinLeaveMessagePostTypes`, the same since at least Mattermost 10.5).
/// The guest types are not among them: the server counts those.
const UNCOUNTED: [&str; 10] = [
    "system_join_leave",
    "system_add_remove",
    "system_join_channel",
    "system_leave_channel",
    "system_join_team",
    "system_leave_team",
    "system_add_to_channel",
    "system_remove_from_channel",
    "system_add_to_team",
    "system_remove_from_team",
];

/// Whether the server counts `post` as a message of its channel: a channel
/// is not unread because someone joined or left it.
pub fn counts_as_message(post: &Post) -> bool {
    !UNCOUNTED.contains(&post.kind.as_str())
}

/// Whether `post` says that others joined or left: neither done by the user
/// `me` nor about them.
pub fn is_others(post: &Post, me: &str) -> bool {
    let names = |key: &str| post.props.get(key).and_then(|value| value.as_str()) == Some(me);
    KINDS.contains(&post.kind.as_str())
        && post.user_id != me
        && !["addedUserId", "removedUserId", "userId"]
            .into_iter()
            .any(names)
}

/// Whether a channel that leaves out joins and leaves for everyone leaves
/// out `post` (the server's `MembershipSystemPostTypes`), the user's own too.
pub fn is_membership(post: &Post) -> bool {
    KINDS.contains(&post.kind.as_str()) || UNCOUNTED.contains(&post.kind.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_joins_and_leaves_of_others_can_be_hidden() {
        let post = |kind: &str, user: &str, props: serde_json::Value| -> Post {
            let mut post = Post {
                kind: kind.into(),
                user_id: user.into(),
                ..Post::default()
            };
            post.props = serde_json::from_value(props).expect("props");
            post
        };
        let none = serde_json::json!({});
        assert!(is_others(
            &post("system_join_channel", "bea", none.clone()),
            "ada"
        ));
        assert!(!is_others(
            &post("system_join_channel", "ada", none.clone()),
            "ada"
        ));
        let added = serde_json::json!({"addedUserId": "ada"});
        assert!(!is_others(
            &post("system_add_to_channel", "bea", added.clone()),
            "ada"
        ));
        assert!(is_others(
            &post("system_add_to_channel", "bea", added),
            "cyd"
        ));
        assert!(!is_others(
            &post("system_header_change", "bea", none.clone()),
            "ada"
        ));
        assert!(!is_others(&post("", "bea", none), "ada"));
    }
}
