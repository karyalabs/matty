//! The server's own emoji: seeing them all, adding one and taking one away.
//! `CoreEvent::OwnEmoji` says when they changed.

use super::rows::OwnEmoji;
use crate::session::{self, session};
use crate::text;
use flutter_rust_bridge::frb;
use matty_model::own_emoji::{self as rules, NameProblem, PictureProblem};
use matty_sync::Request;

/// All of them, A to Z.
#[frb(sync)]
pub fn own_emoji() -> Vec<OwnEmoji> {
    session().own_emoji()
}

/// Why a new emoji can't be called `name`. None when it can, and before
/// anything is written.
#[frb(sync)]
pub fn emoji_name_problem(name: String) -> Option<String> {
    match rules::name_problem(&name) {
        Some(NameProblem::Empty) => None,
        Some(NameProblem::Long) => Some(format!("Use {} characters or fewer.", rules::MAX_NAME)),
        Some(NameProblem::Characters) => {
            Some("Use lowercase letters, numbers, -, + and _.".to_owned())
        }
        None => (text::emoji(&name).is_some() || session().has_own_emoji(&name))
            .then(|| format!("There's already an emoji called :{name}:.")),
    }
}

/// Why an image file's `bytes` can't be an emoji.
#[frb(sync)]
pub fn emoji_picture_problem(bytes: Vec<u8>) -> Option<String> {
    rules::picture_problem(&bytes).map(|problem| {
        let problem = match problem {
            PictureProblem::Kind => "Choose a PNG, JPEG or GIF image.",
            PictureProblem::Large => "Choose an image of 512 KB or less.",
        };
        problem.to_owned()
    })
}

/// Adds an emoji from an image file's `bytes` and its name, `file`. False when
/// the open account is not the one with the key `account`.
pub fn add_emoji(account: String, name: String, bytes: Vec<u8>, file: String) -> bool {
    session::act_on(&account, |session| {
        session.send(Request::AddEmoji {
            name,
            image: (bytes, file),
        });
    })
}

/// Takes an emoji away for everyone. False as for [`add_emoji`].
pub fn delete_emoji(account: String, id: String) -> bool {
    session::act_on(&account, |session| {
        session.send(Request::DeleteEmoji { emoji_id: id });
    })
}
