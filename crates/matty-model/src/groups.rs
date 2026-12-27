//! The rules for user groups people make: what their `@name` can be.

use matty_api::models::Group;

use crate::mentions::CHANNEL_WIDE;

/// The server's limit on a group's `@name`, which the web app puts on its
/// name too.
pub const MAX_NAME: usize = 64;

/// Whether `@name` mentions `group`.
pub fn is_mentionable(group: &Group) -> bool {
    group.allow_reference && group.delete_at == 0 && !group.name.is_empty()
}

/// Whether `group` is archived and a person can bring it back.
pub fn is_restorable(group: &Group) -> bool {
    group.delete_at != 0 && group.source == "custom" && !group.name.is_empty()
}

/// A group's `@name` from its name: lowercase, with a dash for each run of
/// other characters, as the webapp suggests one.
pub fn handle_for(name: &str) -> String {
    let mut handle = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() || c == '.' || c == '_' {
            handle.push(c);
        } else if !handle.ends_with('-') && !handle.is_empty() {
            handle.push('-');
        }
    }
    handle
        .trim_end_matches('-')
        .chars()
        .take(MAX_NAME)
        .collect()
}

/// Why a group can't have an `@name`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandleProblem {
    /// There is none.
    Empty,
    /// It has more than [`MAX_NAME`] characters.
    TooLong,
    /// It has characters that are not allowed.
    Characters,
    /// Another group has it, or it mentions the whole channel.
    Taken,
}

/// Why `handle` can't be the `@name` of the group `group_id` (`None` for a
/// new one), or `None` when it can. `groups` are the ones there are.
pub fn handle_problem(
    handle: &str,
    group_id: Option<&str>,
    groups: &[Group],
) -> Option<HandleProblem> {
    if handle.is_empty() {
        return Some(HandleProblem::Empty);
    }
    if handle.chars().count() > MAX_NAME {
        return Some(HandleProblem::TooLong);
    }
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c);
    if !handle.chars().all(allowed) {
        return Some(HandleProblem::Characters);
    }
    let taken = groups
        .iter()
        .any(|group| group.name == handle && Some(group.id.as_str()) != group_id);
    (CHANNEL_WIDE.contains(&handle) || taken).then_some(HandleProblem::Taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(source: &str, delete_at: i64) -> Group {
        Group {
            id: "developers-id".into(),
            name: "developers".into(),
            source: source.into(),
            allow_reference: true,
            delete_at,
            ..Group::default()
        }
    }

    #[test]
    fn only_archived_custom_groups_can_be_restored() {
        assert!(is_restorable(&group("custom", 5)));
        assert!(!is_restorable(&group("ldap", 5)));
        assert!(!is_restorable(&group("custom", 0)));
        assert!(is_mentionable(&group("ldap", 0)));
        assert!(!is_mentionable(&group("custom", 5)));
    }

    #[test]
    fn a_handle_comes_from_the_name() {
        assert_eq!(handle_for("Design team"), "design-team");
        assert_eq!(handle_for("  QA & Release  "), "qa-release");
        assert_eq!(handle_for("On-call (EU)"), "on-call-eu");
        assert_eq!(handle_for("ops_2.0"), "ops_2.0");
    }

    #[test]
    fn a_handle_is_plain_and_free() {
        let groups = [group("custom", 0)];
        let problem = |handle: &str, id| handle_problem(handle, id, &groups);
        assert_eq!(problem("qa", None), None);
        assert_eq!(problem("", None), Some(HandleProblem::Empty));
        assert_eq!(problem(&"a".repeat(65), None), Some(HandleProblem::TooLong));
        assert_eq!(problem("Dev Team", None), Some(HandleProblem::Characters));
        assert_eq!(problem("here", None), Some(HandleProblem::Taken));
        assert_eq!(problem("developers", None), Some(HandleProblem::Taken));
        assert_eq!(problem("developers", Some("developers-id")), None);
    }
}
