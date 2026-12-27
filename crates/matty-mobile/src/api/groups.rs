//! User groups, whose `@name` mentions everyone in them. Only some servers
//! have them. They arrive as `CoreEvent::Groups`, also after each change.

use flutter_rust_bridge::frb;
use matty_sync::{GroupChange, Request};

use crate::session::{self, session, with_session};

/// A user group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupRow {
    /// Group id.
    pub id: String,
    /// The name to show, such as "Design team".
    pub name: String,
    /// What mentions it, without the `@`.
    pub handle: String,
    /// How many people are in it.
    pub people: i32,
    /// People made it and can change it. Others follow a directory.
    pub custom: bool,
    /// The user is in it.
    pub mine: bool,
    /// Nothing mentions it any more, until someone brings it back.
    pub archived: bool,
}

/// What is wrong with a group's names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupProblems {
    /// With its name.
    pub name: Option<String>,
    /// With its `@name`.
    pub handle: Option<String>,
}

/// Asks who is in a group, which arrives as `CoreEvent::Members`.
pub fn load_group_people(group_id: String) {
    session::send(Request::GroupMembers { group_id });
}

/// The `@name` that suits a group's name.
#[frb(sync)]
pub fn suggest_handle(name: String) -> String {
    matty_model::groups::handle_for(&name)
}

/// What is wrong with the names of a group, which is null for a new one.
#[frb(sync)]
pub fn group_problems(group_id: Option<String>, name: String, handle: String) -> GroupProblems {
    session().group_problems(group_id.as_deref(), &name, &handle)
}

/// Makes a group, or changes the names and people of one.
pub fn save_group(group_id: Option<String>, name: String, handle: String, user_ids: Vec<String>) {
    with_session(|session| session.save_group(group_id, &name, &handle, user_ids));
}

/// Adds the user to a group, or takes them out.
pub fn join_group(group_id: String, join: bool) {
    with_session(|session| session.join_group(group_id, join));
}

/// Archives a group, or brings it back.
pub fn archive_group(group_id: String, archive: bool) {
    session::send(Request::ChangeGroup(if archive {
        GroupChange::Archive { group_id }
    } else {
        GroupChange::Restore { group_id }
    }));
}
