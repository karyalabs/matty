//! How well what someone typed finds a person or a channel by its name.

/// What of a name was typed, the best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    /// All of it.
    Whole,
    /// Its start.
    Start,
    /// The start of another word in it.
    Word,
    /// Something in the middle of a word.
    Inside,
}

/// How `typed` finds `name`, both in lowercase, or `None` when it does not.
pub fn fit(typed: &str, name: &str) -> Option<Fit> {
    if name == typed {
        Some(Fit::Whole)
    } else if name.starts_with(typed) {
        Some(Fit::Start)
    } else if name
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.starts_with(typed))
    {
        Some(Fit::Word)
    } else {
        name.contains(typed).then_some(Fit::Inside)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_found_by_its_parts() {
        assert_eq!(fit("ada", "ada"), Some(Fit::Whole));
        assert_eq!(fit("ada l", "ada lovelace"), Some(Fit::Start));
        assert_eq!(fit("love", "ada lovelace"), Some(Fit::Word));
        assert_eq!(fit("é", "zoé.émile"), Some(Fit::Word));
        assert_eq!(fit("lace", "ada lovelace"), Some(Fit::Inside));
        assert_eq!(fit("al", "ada lovelace"), None);
    }
}
