//! What the user may do in a channel, from the permissions their channel,
//! team and system roles grant.

use std::collections::{HashMap, HashSet};

use matty_api::models::{Channel, ChannelMember, Role, TeamMember};
use matty_sync::Request;

/// Every team has this channel, and everyone in the team is in it.
pub const DEFAULT_CHANNEL: &str = "town-square";

/// The user's roles, and what each role allows. Until all of them are known
/// everything is allowed, and the server has the last word either way.
#[derive(Default)]
pub struct Roles {
    /// The user's roles on the whole server.
    pub own: Vec<String>,
    teams: Option<HashMap<String, TeamMember>>,
    permissions: HashMap<String, Vec<String>>,
    asked: HashSet<String>,
    asked_teams: bool,
}

impl Roles {
    pub fn know_teams(&mut self, members: &[TeamMember]) {
        let members = members.iter().filter(|member| member.delete_at == 0);
        self.teams = Some(
            members
                .map(|member| (member.team_id.clone(), member.clone()))
                .collect(),
        );
    }

    pub fn know(&mut self, roles: &[Role]) {
        self.permissions.extend(
            roles
                .iter()
                .map(|role| (role.name.clone(), role.permissions.clone())),
        );
    }

    /// What to ask the server for, to know what the user may do in a channel.
    pub fn missing(&mut self, channel: &Channel, member: Option<&ChannelMember>) -> Vec<Request> {
        let mut requests = Vec::new();
        if !std::mem::replace(&mut self.asked_teams, true) {
            requests.push(Request::TeamRoles);
        }
        let names: Vec<String> = self
            .names(channel, member)
            .into_iter()
            .filter(|name| !self.permissions.contains_key(name) && self.asked.insert(name.clone()))
            .collect();
        if !names.is_empty() {
            requests.push(Request::Roles { names });
        }
        requests
    }

    /// The user's roles that count in a channel.
    fn names(&self, channel: &Channel, member: Option<&ChannelMember>) -> Vec<String> {
        let mut names = self.own.clone();
        if let Some(member) = member {
            if member.roles.trim().is_empty() {
                names.push("channel_user".into());
            }
            if member.scheme_admin {
                names.push("channel_admin".into());
            }
            names.extend(member.roles.split_whitespace().map(str::to_owned));
        }
        if let Some(team) = self.teams.as_ref().and_then(|t| t.get(&channel.team_id)) {
            let role = if team.scheme_guest {
                "team_guest"
            } else {
                "team_user"
            };
            names.push(role.into());
            if team.scheme_admin {
                names.push("team_admin".into());
            }
            names.extend(team.roles.split_whitespace().map(str::to_owned));
        }
        names.sort();
        names.dedup();
        names
    }

    /// Whether the user has `permission` in a channel.
    pub fn allow(
        &self,
        channel: &Channel,
        member: Option<&ChannelMember>,
        permission: &str,
    ) -> bool {
        let names = self.names(channel, member);
        // Someone can read an archived channel without being in it.
        let known = (member.is_some() || channel.delete_at != 0)
            && self.teams.is_some()
            && names.iter().all(|name| self.permissions.contains_key(name));
        !known
            || names.iter().any(|name| {
                name == "system_admin" || self.permissions[name].iter().any(|p| p == permission)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_say_what_the_user_may_do_once_all_are_known() {
        let channel = Channel {
            team_id: "team".into(),
            ..Channel::default()
        };
        let guest = ChannelMember {
            roles: "channel_guest".into(),
            ..ChannelMember::default()
        };
        let mut roles = Roles {
            own: vec!["system_guest".into()],
            ..Roles::default()
        };
        let may = |roles: &Roles, what: &str| roles.allow(&channel, Some(&guest), what);
        assert_eq!(roles.missing(&channel, Some(&guest)).len(), 2);
        assert!(roles.missing(&channel, Some(&guest)).is_empty());
        assert!(may(&roles, "create_post") && may(&roles, "delete_public_channel"));

        roles.know_teams(&[TeamMember {
            team_id: "team".into(),
            scheme_guest: true,
            ..TeamMember::default()
        }]);
        assert_eq!(roles.missing(&channel, Some(&guest)).len(), 1);
        assert!(may(&roles, "delete_public_channel"));
        let role = |name: &str, permissions: &[&str]| Role {
            name: name.into(),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        };
        roles.know(&[
            role("channel_guest", &["create_post"]),
            role("team_guest", &[]),
            role("system_guest", &[]),
        ]);
        assert!(may(&roles, "create_post") && !may(&roles, "delete_public_channel"));

        roles.own = vec!["system_admin".into()];
        roles.know(&[role("system_admin", &[])]);
        assert!(may(&roles, "delete_public_channel"));
    }
}
