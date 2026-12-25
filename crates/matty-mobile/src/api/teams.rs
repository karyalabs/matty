//! The user's teams: joining and leaving them, who is in them, and inviting
//! people. What the user may do of it is in `TeamRights`.

use flutter_rust_bridge::frb;
use matty_sync::Request;

use crate::session::{self, session, with_session};

/// A team anyone can join.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinableTeam {
    /// Team id.
    pub id: String,
    /// The name to show.
    pub name: String,
    /// What it is for, or empty.
    pub about: String,
}

/// Asks for the teams the user can join, which arrive as
/// `CoreEvent::JoinableTeams`.
pub fn browse_teams() {
    session::send(Request::BrowseTeams);
}

/// Joins a team that anyone can join. `CoreEvent::TeamJoined` follows.
pub fn join_team(team_id: String) {
    session::send(Request::JoinTeam { team_id });
}

/// Joins the team of an invite link or its code. `CoreEvent::TeamJoined`
/// follows, unless this returns what is wrong with the link.
#[frb(sync)]
pub fn join_team_by_link(link: String) -> Option<String> {
    session().join_by_link(&link)
}

/// Leaves a team.
pub fn leave_team(team_id: String) {
    session::send(Request::LeaveTeam { team_id });
}

/// Asks who is in a team, which arrives as `CoreEvent::Members`.
pub fn load_team_people(team_id: String) {
    with_session(|session| session.load_team_people(team_id));
}

/// Makes someone an admin of a team, or takes that away.
pub fn set_team_admin(team_id: String, user_id: String, admin: bool) {
    session::send(Request::TeamAdmin {
        team_id,
        user_id,
        admin,
    });
}

/// Removes someone from a team.
pub fn remove_from_team(team_id: String, user_id: String) {
    session::send(Request::RemoveFromTeam { team_id, user_id });
}

/// Asks who can be added to a team, and for its invite link, which arrive as
/// `CoreEvent::Invitable`.
pub fn find_invitable(team_id: String) {
    with_session(|session| session.find_invitable(team_id));
}

/// Adds people who are on the server to a team. `CoreEvent::Invited` follows.
pub fn add_to_team(team_id: String, user_ids: Vec<String>) {
    session::send(Request::AddTeamMembers { team_id, user_ids });
}

/// How many email addresses are in a list of them, with commas or spaces
/// between.
#[frb(sync)]
pub fn count_addresses(text: String) -> u32 {
    matty_sync::invites::email_list(&text).len() as u32
}

/// Sends an invite to each address in a list. `CoreEvent::Invited` follows.
pub fn invite_by_email(team_id: String, addresses: String) {
    with_session(|session| session.invite_by_email(team_id, &addresses));
}

/// Marks everything in the open team read: its channels, the direct messages,
/// and the threads the user follows.
pub fn mark_team_read() {
    with_session(session::Session::mark_team_read);
}
