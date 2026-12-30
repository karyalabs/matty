//! Finding someone on the server by a typed name, to write to them: who is
//! asked for, when, and whose answer still counts.

use matty_api::models::User;

/// The name to look for in what is typed into a field that finds channels and
/// people, in lowercase. `None` when that can't be a person: nothing, a
/// channel's `~` or `#`, a link, or the message in "ada: running late".
pub fn name_typed(query: &str) -> Option<String> {
    let query = query.trim();
    let name = query.strip_prefix('@').unwrap_or(query).trim_start();
    let person = !name.is_empty() && !name.starts_with(['~', '#']) && !name.contains(':');
    person.then(|| name.to_lowercase())
}

/// Those of `found` that `me` can start a conversation with: someone else
/// whose account is active. Bots too, as in Mattermost.
pub fn to_write_to<'a>(found: &'a [User], me: &'a str) -> impl Iterator<Item = &'a User> {
    found
        .iter()
        .filter(move |user| user.id != me && user.delete_at == 0)
}

/// Asks the server for the name typed: once the typing pauses, one question
/// at a time, and only the answer to what is typed now counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lookup {
    /// The name typed now; empty when there is nobody to look for.
    wanted: String,
    /// The question the server hasn't answered yet.
    asked: Option<String>,
    /// The typing paused while another question was out.
    due: bool,
    /// The name last answered for, while it is the one typed.
    answered: Option<String>,
    /// A name that nobody has, so nobody has one that starts with it.
    nobody: Option<String>,
}

/// What an answer was good for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// It is for the name typed now.
    Shown,
    /// It is not. This is the next question, if it waited for this one.
    Late(Option<String>),
}

impl Lookup {
    /// Takes the name typed now ([`name_typed`]). Returns whether to
    /// [`ask`](Self::ask) for it once the typing pauses.
    pub fn typed(&mut self, name: Option<String>) -> bool {
        let name = name.unwrap_or_default();
        if name == self.wanted {
            return false;
        }
        self.wanted = name;
        self.answered = None;
        self.due = false;
        !self.wanted.is_empty()
    }

    /// The typing paused: what to ask the server now. Nothing while another
    /// question is out; [`answered`](Self::answered) then says when.
    pub fn ask(&mut self) -> Option<String> {
        if self.wanted.is_empty() || self.answered.is_some() {
            return None;
        }
        if self.asked.is_some() {
            self.due = true;
            return None;
        }
        self.asked = Some(self.wanted.clone());
        self.asked.clone()
    }

    /// The server answered for `name`, with `anyone` or nobody.
    pub fn answered(&mut self, name: &str, anyone: bool) -> Answer {
        if self.asked.as_deref() != Some(name) {
            return Answer::Late(None);
        }
        self.asked = None;
        if !anyone {
            self.nobody = Some(name.to_owned());
        }
        if name == self.wanted {
            self.answered = Some(name.to_owned());
            return Answer::Shown;
        }
        Answer::Late(if std::mem::take(&mut self.due) {
            self.ask()
        } else {
            None
        })
    }

    /// Whether the server may still name someone new for what is typed.
    pub fn waiting(&self) -> bool {
        let nobody = self.nobody.as_ref();
        !self.wanted.is_empty()
            && self.answered.is_none()
            && !nobody.is_some_and(|nobody| self.wanted.starts_with(nobody.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(lookup: &mut Lookup, query: &str) -> bool {
        lookup.typed(name_typed(query))
    }

    #[test]
    fn only_a_name_is_looked_for() {
        let name = |query| name_typed(query);
        assert_eq!(name(" Ada L ").as_deref(), Some("ada l"));
        assert_eq!(name("@ada").as_deref(), Some("ada"));
        assert_eq!(name("@ ada").as_deref(), Some("ada"));
        for nobody in [
            "",
            "  ",
            "@",
            "~design",
            "#design",
            "ada: running late",
            "https://example.com",
        ] {
            assert_eq!(name(nobody), None, "{nobody}");
        }
    }

    #[test]
    fn the_user_and_who_left_are_not_written_to() {
        let user = |id: &str, delete_at, is_bot| User {
            id: id.into(),
            delete_at,
            is_bot,
            ..User::default()
        };
        let found = [
            user("me", 0, false),
            user("ada", 0, false),
            user("gone", 5, false),
            user("bot", 0, true),
        ];
        let ids: Vec<_> = to_write_to(&found, "me").map(|user| &user.id).collect();
        assert_eq!(ids, ["ada", "bot"]);
    }

    #[test]
    fn one_question_is_out_at_a_time() {
        let mut lookup = Lookup::default();
        assert!(typed(&mut lookup, "ze"));
        assert!(lookup.waiting());
        assert_eq!(lookup.ask().as_deref(), Some("ze"));
        assert_eq!(lookup.ask(), None, "already asked");
        // Typing goes on and pauses before the answer: the next question
        // waits for it.
        assert!(typed(&mut lookup, "zed"));
        assert_eq!(lookup.ask(), None);
        assert_eq!(
            lookup.answered("ze", true),
            Answer::Late(Some("zed".into()))
        );
        assert!(lookup.waiting());
        assert_eq!(lookup.answered("zed", true), Answer::Shown);
        assert!(!lookup.waiting());
        assert_eq!(lookup.ask(), None, "answered");
    }

    /// An answer that comes while the user still types changes nothing, and
    /// the pause asks.
    #[test]
    fn a_late_answer_does_not_ask_before_the_pause() {
        let mut lookup = Lookup::default();
        typed(&mut lookup, "ze");
        lookup.ask();
        typed(&mut lookup, "zed");
        assert_eq!(lookup.answered("ze", true), Answer::Late(None));
        assert_eq!(lookup.ask().as_deref(), Some("zed"));
        assert_eq!(
            lookup.answered("somebody else asked", true),
            Answer::Late(None)
        );
        assert!(lookup.waiting());
    }

    #[test]
    fn the_same_name_is_not_asked_for_again() {
        let mut lookup = Lookup::default();
        assert!(typed(&mut lookup, "zed"));
        assert!(!typed(&mut lookup, "@Zed "));
        lookup.ask();
        lookup.answered("zed", true);
        assert!(!typed(&mut lookup, "zed"));
        assert!(!typed(&mut lookup, ""), "nothing to look for");
        assert!(!lookup.waiting());
        assert_eq!(lookup.ask(), None);
        assert!(typed(&mut lookup, "zed"));
    }

    /// Nobody called "zed" means nobody called "zed l", but the server is
    /// still asked: its answer may have been an error.
    #[test]
    fn a_longer_name_nobody_has_is_not_waited_for() {
        let mut lookup = Lookup::default();
        typed(&mut lookup, "zed");
        lookup.ask();
        assert_eq!(lookup.answered("zed", false), Answer::Shown);
        assert!(typed(&mut lookup, "zed l"));
        assert!(!lookup.waiting());
        assert_eq!(lookup.ask().as_deref(), Some("zed l"));
        typed(&mut lookup, "ze");
        assert!(lookup.waiting());
    }
}
