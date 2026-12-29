//! What the server takes as a username, of a person or a bot.

/// Why the server doesn't take a username.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsernameProblem {
    /// It isn't 3 to 22 characters.
    Length,
    /// It doesn't start with a lowercase letter.
    Start,
    /// It has something else than lowercase letters, digits, `.`, `-` and `_`.
    Characters,
}

/// Why the server doesn't take `username`, or `None` when it does.
pub fn username_problem(username: &str) -> Option<UsernameProblem> {
    if !(3..=22).contains(&username.chars().count()) {
        return Some(UsernameProblem::Length);
    }
    if !username.starts_with(|c: char| c.is_ascii_lowercase()) {
        return Some(UsernameProblem::Start);
    }
    let taken = |c| matches!(c, 'a'..='z' | '0'..='9' | '.' | '-' | '_');
    (!username.chars().all(taken)).then_some(UsernameProblem::Characters)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_username_is_short_and_lowercase() {
        assert_eq!(username_problem("ada.l-1_"), None);
        assert_eq!(username_problem("ab"), Some(UsernameProblem::Length));
        assert_eq!(username_problem("1ada"), Some(UsernameProblem::Start));
        assert_eq!(username_problem("adA"), Some(UsernameProblem::Characters));
    }
}
