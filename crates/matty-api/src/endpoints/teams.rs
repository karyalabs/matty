//! Joining and leaving teams (#745): the teams open to join, joining one
//! or accepting an invite link, and leaving.

use serde_json::{Value, json};

use super::paged;
use crate::{
    Client, Result,
    models::{Team, TeamMember},
};

/// One address or person of an invite, and why the server turned it
/// down when it did (the `graceful` invite and batch-add answers).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct InviteOutcome {
    /// The address, for an email invite.
    pub email: String,
    /// The person, for someone added who is already on the server.
    pub user_id: String,
    /// What went wrong; `None` when the invite went out.
    pub error: Option<InviteError>,
}

/// Why one invite was not sent, as the server words it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct InviteError {
    /// The server's error id, such as `api.team.invite_members.already.app_error`.
    pub id: String,
    /// The server's sentence for people.
    pub message: String,
}

/// The fields of a team to change, as `PUT teams/{id}/patch` takes them;
/// `None` leaves a field alone.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct TeamPatch {
    /// The name people see.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// What the team is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Anyone on the server may join without an invite.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_open_invite: Option<bool>,
    /// Email domains a person must have to join, separated by commas;
    /// empty for any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_domains: Option<String>,
}

endpoints! {
    /// `GET teams`: one page of the teams the user may see. For anyone but
    /// a system admin these are the open teams (`allow_open_invite`), the
    /// user's own among them.
    teams(page: u32, per_page: u32) -> Vec<Team> = get_query("teams", &paged(page, per_page));

    /// `POST teams/{team_id}/members`: adds a user to a team, which for
    /// the user themself is joining an open team.
    add_team_member(team_id: &str, user_id: &str) -> TeamMember
        = post("teams/{team_id}/members", &json!({ "team_id": team_id, "user_id": user_id }));

    /// `POST teams`: an open team with the user as its admin.
    create_team(display_name: &str, name: &str) -> Team
        = post("teams", &json!({ "display_name": display_name, "name": name, "type": "O" }));

    /// `GET teams/{team_id}`.
    team(team_id: &str) -> Team = get("teams/{team_id}");

    /// `PUT teams/{team_id}/patch`: renames a team, changes its
    /// description, or opens or closes it to anyone on the server.
    patch_team(team_id: &str, patch: &TeamPatch) -> Team = put("teams/{team_id}/patch", patch);

    /// `GET teams/{team_id}/members`: one page of a team's memberships,
    /// with their roles.
    team_members(team_id: &str, page: u32, per_page: u32) -> Vec<TeamMember>
        = get_query("teams/{team_id}/members", &paged(page, per_page));

    /// `POST teams/{team_id}/regenerate_invite_id`: a new invite link, so
    /// the old one stops working.
    regenerate_invite_id(team_id: &str) -> Team
        = post("teams/{team_id}/regenerate_invite_id", &json!({}));

    /// `DELETE teams/{team_id}/image`: goes back to the team's initials.
    remove_team_icon(team_id: &str) -> () = delete_ok("teams/{team_id}/image");

    /// `POST teams/{team_id}/invite/email?graceful=true`: emails an invite
    /// to each address, and says which went out.
    invite_by_email(team_id: &str, emails: &[String]) -> Vec<InviteOutcome>
        = post_body_query(
            "teams/{team_id}/invite/email",
            &[("graceful", "true".to_owned())],
            &emails
        );

    /// `POST teams/{team_id}/invite-guests/email?graceful=true`: emails
    /// each address an invite to join as a guest of `channels` (at least
    /// one), with `message` in the email when it is not empty, and says
    /// which went out.
    invite_guests_by_email(
        team_id: &str,
        emails: &[String],
        channels: &[String],
        message: &str
    ) -> Vec<InviteOutcome>
        = post_body_query(
            "teams/{team_id}/invite-guests/email",
            &[("graceful", "true".to_owned())],
            &json!({ "emails": emails, "channels": channels, "message": message })
        );

    /// `POST teams/members/invite?invite_id=`: joins the team an invite
    /// link names, open or not.
    join_team_by_invite(invite_id: &str) -> TeamMember
        = post_query("teams/members/invite", &[("invite_id", invite_id.to_owned())]);

    /// `DELETE teams/{team_id}/members/{user_id}`: leaves a team, or
    /// removes someone from it.
    remove_team_member(team_id: &str, user_id: &str) -> ()
        = delete_ok("teams/{team_id}/members/{user_id}");
}

impl Client {
    /// `PUT teams/{team_id}/members/{user_id}/roles`: makes someone a team
    /// admin, or takes it away.
    pub async fn set_team_admin(&self, team_id: &str, user_id: &str, admin: bool) -> Result<()> {
        let roles = if admin {
            "team_user team_admin"
        } else {
            "team_user"
        };
        self.put_ok(
            &format!("teams/{team_id}/members/{user_id}/roles"),
            &json!({ "roles": roles }),
        )
        .await
    }

    /// `POST teams/{team_id}/image`: sets the team's icon from an image
    /// file (JPEG, PNG, GIF or BMP).
    pub async fn set_team_icon(
        &self,
        team_id: &str,
        bytes: Vec<u8>,
        file_name: String,
    ) -> Result<()> {
        self.send_image(&format!("teams/{team_id}/image"), bytes, file_name)
            .await
    }

    /// `POST teams/{team_id}/members/batch?graceful=true`: adds people
    /// already on the server, and says who could not be added.
    pub async fn add_team_members(
        &self,
        team_id: &str,
        user_ids: &[String],
    ) -> Result<Vec<InviteOutcome>> {
        let members: Vec<Value> = user_ids
            .iter()
            .map(|user_id| json!({ "team_id": team_id, "user_id": user_id }))
            .collect();
        self.post_body_query(
            &format!("teams/{team_id}/members/batch"),
            &[("graceful", "true".to_owned())],
            &members,
        )
        .await
    }
}
