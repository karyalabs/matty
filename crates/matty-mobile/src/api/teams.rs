//! The user's teams: joining and leaving them, who is in them, and inviting
//! people. What the user may do of it is in `TeamRights`.

use flutter_rust_bridge::frb;
use matty_model::teams;
use matty_sync::Request;

use crate::api::rows::ChannelRow;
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

/// A team's settings, for those who manage it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamAbout {
    /// Team id.
    pub id: String,
    /// The name to show.
    pub name: String,
    /// What it is for, or empty.
    pub about: String,
    /// Anyone on the server can join it.
    pub open: bool,
    /// The email domains someone needs one of to join, or empty for any.
    pub domains: String,
    /// The link that lets anyone join it, unless it has none.
    pub link: Option<String>,
    /// Its people come from a directory, so nobody can join by themselves.
    pub synced: bool,
}

/// Asks for a team's settings, which arrive as `CoreEvent::TeamAbout`.
pub fn load_team(team_id: String) {
    session::send(Request::TeamSettings { team_id });
}

/// Changes what a team is called, what it is for and whose email addresses
/// can join. `CoreEvent::TeamAbout` follows. False when the open account is
/// not the one with the key `account`.
#[frb(sync)]
pub fn change_team(
    account: String,
    team_id: String,
    name: String,
    about: String,
    domains: String,
) -> bool {
    session::act_on(&account, |session| {
        session.change_team(team_id, &name, &about, &domains);
    })
}

/// Lets anyone on the server join a team, or only those with an invite.
/// `CoreEvent::TeamAbout` follows.
pub fn open_team(team_id: String, open: bool) {
    session::send(Request::PatchTeam {
        team_id,
        patch: matty_api::TeamPatch {
            allow_open_invite: Some(open),
            ..matty_api::TeamPatch::default()
        },
    });
}

/// Sets a team's icon from an image file's `bytes` and `name`.
/// `CoreEvent::TeamIcon` follows. False when the open account is not the one
/// with the key `account`.
pub fn set_team_icon(account: String, team_id: String, bytes: Vec<u8>, name: String) -> bool {
    let icon = Some((bytes, name));
    session::act_on(&account, |session| {
        session.send(Request::SetTeamIcon { team_id, icon });
    })
}

/// Takes a team's icon off, so its initials show. As [`set_team_icon`].
pub fn remove_team_icon(account: String, team_id: String) -> bool {
    session::act_on(&account, |session| {
        session.send(Request::SetTeamIcon {
            team_id,
            icon: None,
        });
    })
}

/// Gives a team a new invite link, after which the old one no longer works.
/// `CoreEvent::TeamAbout` follows.
pub fn replace_invite_link(team_id: String) {
    session::send(Request::RegenerateInvite { team_id });
}

/// Makes a team and joins it. `CoreEvent::TeamJoined` follows. False when the
/// open account is not the one with the key `account`.
#[frb(sync)]
pub fn create_team(account: String, name: String) -> bool {
    session::act_on(&account, |session| session.create_team(&name))
}

/// What is wrong with a team's name, or nothing.
#[frb(sync)]
pub fn team_name_problem(name: String) -> Option<String> {
    match name.trim().chars().count() {
        0..teams::NAME_MIN => Some("Use at least two letters.".to_owned()),
        teams::NAME_MIN..=teams::NAME_MAX => None,
        _ => Some(format!("Use at most {} characters.", teams::NAME_MAX)),
    }
}

/// The most characters in what a team is for.
#[frb(sync)]
pub fn longest_team_about() -> u32 {
    teams::DESCRIPTION_MAX as u32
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
    matty_model::invites::email_list(&text).len() as u32
}

/// Sends an invite to each address in a list, for the account with the key
/// `account`. With `guest_channels` they join as guests, who see only those,
/// and `message` is in their email. `CoreEvent::Invited` follows. False when
/// another account is open.
#[frb(sync)]
pub fn invite_by_email(
    account: String,
    team_id: String,
    addresses: String,
    guest_channels: Vec<String>,
    message: String,
) -> bool {
    session::act_on(&account, |session| {
        session.invite_by_email(team_id, &addresses, guest_channels, &message);
    })
}

/// The channels of a team that a guest can be let into.
#[frb(sync)]
pub fn guest_channels(team_id: String) -> Vec<ChannelRow> {
    session().guest_channels(&team_id)
}

/// Marks everything in the open team read: its channels, the direct messages,
/// and the threads the user follows.
pub fn mark_team_read() {
    with_session(session::Session::mark_team_read);
}
