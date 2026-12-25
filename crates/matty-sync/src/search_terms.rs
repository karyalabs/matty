//! Search text tidied the way people type it before the server reads it
//! (#2186): `in:#town-square` and `in:~town-square` name the channel
//! `town-square`, `from:@ada` names `ada`, and `from:Ada` names the one
//! person called Ada when nobody's username is `ada`.

use matty_api::models::Post;
use matty_notify::mention::{has_word, without_code};
use matty_store::{StoreError, posts};
use rusqlite::Connection;

/// Cached posts in `team_id`'s channels and in direct and group messages
/// that hold any of `terms`, read as the notifications read them, newest
/// first: Recent mentions offline.
pub(crate) fn mentioning(
    conn: &Connection,
    team_id: &str,
    terms: &[&str],
    limit: usize,
) -> Result<Vec<Post>, StoreError> {
    posts::find(conn, Some(team_id), 0, limit, |_, _, message| {
        let message = without_code(message);
        terms.iter().any(|term| has_word(&message, term))
    })
}

/// `terms` with each `from:` and `in:` (and `-from:`, `-in:`) value in the
/// form the server matches: no `@`, `#` or `~` in front, a channel name in
/// lower case, and a person's name swapped for their username when
/// `username` finds one. Quoted phrases are left as they are.
pub(crate) fn tidy(terms: &str, username: impl Fn(&str) -> Option<String>) -> String {
    let mut words = Vec::new();
    let mut rest = terms;
    while let Some(start) = rest.find(|c: char| !c.is_whitespace()) {
        rest = &rest[start..];
        if let Some(open) = rest.strip_prefix('"') {
            let end = open.find('"').map_or(rest.len(), |end| end + 2);
            words.push(rest[..end].to_owned());
            rest = &rest[end..];
            continue;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        words.push(tidy_word(&rest[..end], &username));
        rest = &rest[end..];
    }
    words.join(" ")
}

fn tidy_word(word: &str, username: &impl Fn(&str) -> Option<String>) -> String {
    let (minus, bare) = match word.strip_prefix('-') {
        Some(bare) => ("-", bare),
        None => ("", word),
    };
    if let Some(name) = bare.strip_prefix("from:") {
        let name = name.trim_start_matches('@');
        let name = username(name).unwrap_or_else(|| name.to_owned());
        format!("{minus}from:{name}")
    } else if let Some(name) = bare.strip_prefix("in:") {
        let name = name.trim_start_matches(['#', '~']).to_lowercase();
        format!("{minus}in:{name}")
    } else {
        word.to_owned()
    }
}

/// The username `name` stands for: `None` when it is already someone's
/// username (or empty), else the username of the one person whose first
/// name, nickname or username before its first dot is `name`.
pub(crate) fn username_for(name: &str, people: &[matty_api::models::User]) -> Option<String> {
    if name.is_empty() || people.iter().any(|p| p.username.eq_ignore_ascii_case(name)) {
        return None;
    }
    let mut found = people.iter().filter(|person| {
        person.delete_at == 0
            && [
                person.first_name.as_str(),
                person.nickname.as_str(),
                person.username.split('.').next().unwrap_or_default(),
            ]
            .iter()
            .any(|part| part.eq_ignore_ascii_case(name))
    });
    let one = found.next()?;
    found.next().is_none().then(|| one.username.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(username: &str, first: &str, nickname: &str) -> matty_api::models::User {
        matty_api::models::User {
            username: username.into(),
            first_name: first.into(),
            nickname: nickname.into(),
            ..Default::default()
        }
    }

    #[test]
    fn channel_and_people_marks_are_dropped() {
        let none = |_: &str| None;
        assert_eq!(
            tidy("deploy in:#Town-Square from:@ada.lovelace", none),
            "deploy in:town-square from:ada.lovelace"
        );
        assert_eq!(
            tidy("-in:~off-topic  -from:@bob", none),
            "-in:off-topic -from:bob"
        );
        assert_eq!(
            tidy("\"in:#kept as is\" #tag @me", none),
            "\"in:#kept as is\" #tag @me"
        );
        assert_eq!(tidy("\"open quote in:#x", none), "\"open quote in:#x");
        assert_eq!(tidy("from: in:", none), "from: in:");
    }

    #[test]
    fn a_first_name_finds_the_one_person_called_that() {
        let people = [
            person("ada.lovelace", "Ada", ""),
            person("alan.allen", "Alan", "Al"),
            person("alan.turing", "Alan", ""),
            person("arya", "Arya", ""),
        ];
        let find = |name: &str| username_for(name, &people);
        assert_eq!(tidy("from:@Ada", find), "from:ada.lovelace");
        assert_eq!(tidy("from:al", find), "from:alan.allen");
        // Two Alans: the server is asked as typed and says no one matched.
        assert_eq!(tidy("from:Alan", find), "from:Alan");
        // A username wins over anyone's first name.
        assert_eq!(tidy("from:arya", find), "from:arya");
        assert_eq!(tidy("from:nobody", find), "from:nobody");
    }
}
