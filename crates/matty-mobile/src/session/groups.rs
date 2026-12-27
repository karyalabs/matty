//! User groups, which their `@name` mentions.

use std::collections::{HashMap, HashSet};

use matty_api::models::{Group, User};
use matty_model::groups::{HandleProblem, MAX_NAME, handle_problem, is_mentionable, is_restorable};
use matty_model::mentions::group_named;
use matty_sync::{GroupChange, Request};

use super::{Session, State, lock};
use crate::api::groups::{GroupProblems, GroupRow};
use crate::api::rows::CoreEvent;

/// What is known of the server's groups.
#[derive(Default)]
pub(super) struct Groups {
    /// Those that can be mentioned.
    pub(super) live: Vec<Group>,
    /// The ids of those the user is in.
    mine: HashSet<String>,
    /// People can make their own.
    pub(super) can_create: bool,
    /// The ids of the people in a group, once its list came.
    people: HashMap<String, Vec<String>>,
}

impl Groups {
    fn row(&self, group: &Group) -> GroupRow {
        GroupRow {
            id: group.id.clone(),
            name: group.display_name.clone(),
            handle: group.name.clone(),
            people: group.member_count as i32,
            custom: group.source == "custom",
            mine: self.mine.contains(&group.id),
            archived: group.delete_at != 0,
        }
    }

    /// The group `@handle` mentions, ignoring case.
    pub(super) fn named(&self, handle: &str) -> Option<GroupRow> {
        group_named(handle, &self.live).map(|group| self.row(group))
    }
}

impl Session {
    pub fn group_problems(
        &self,
        group_id: Option<&str>,
        name: &str,
        handle: &str,
    ) -> GroupProblems {
        let too_long = || format!("Use at most {MAX_NAME} characters.");
        let (name, handle) = (name.trim(), handle.trim());
        let state = lock(&self.state);
        GroupProblems {
            name: match name.chars().count() {
                0 => Some("Give the group a name.".to_owned()),
                MAX_NAME.. => (name.chars().count() > MAX_NAME).then(too_long),
                _ => None,
            },
            // An archived group keeps its name only until someone takes it.
            handle: handle_problem(handle, group_id, &state.groups.live).map(
                |problem| match problem {
                    HandleProblem::Empty => {
                        "Give the group a mention, like design-team.".to_owned()
                    }
                    HandleProblem::TooLong => too_long(),
                    HandleProblem::Characters => {
                        "Use lowercase letters, numbers, dots, dashes and underscores.".to_owned()
                    }
                    HandleProblem::Taken => format!("@{handle} is already taken."),
                },
            ),
        }
    }

    /// Makes a group, or sends only what is different in the one there is.
    pub fn save_group(
        &self,
        group_id: Option<String>,
        name: &str,
        handle: &str,
        user_ids: Vec<String>,
    ) {
        let (name, display_name) = (handle.trim().to_owned(), name.trim().to_owned());
        let Some(group_id) = group_id else {
            self.send(Request::ChangeGroup(GroupChange::Create {
                name,
                display_name,
                user_ids,
            }));
            return;
        };
        let changes = {
            let state = lock(&self.state);
            let groups = &state.groups;
            let before = groups.people.get(&group_id).cloned().unwrap_or_default();
            let without = |ids: &[String], others: &[String]| -> Vec<String> {
                let mut ids = ids.to_vec();
                ids.retain(|id| !others.contains(id));
                ids
            };
            let same = |group: &Group| {
                group.id == group_id && group.name == name && group.display_name == display_name
            };
            let mut changes = Vec::new();
            if !groups.live.iter().any(same) {
                changes.push(GroupChange::Rename {
                    group_id: group_id.clone(),
                    name,
                    display_name,
                });
            }
            let added = without(&user_ids, &before);
            if !added.is_empty() {
                changes.push(GroupChange::AddMembers {
                    group_id: group_id.clone(),
                    user_ids: added,
                });
            }
            let removed = without(&before, &user_ids);
            if !removed.is_empty() {
                changes.push(GroupChange::RemoveMembers {
                    group_id,
                    user_ids: removed,
                });
            }
            changes
        };
        for change in changes {
            self.send(Request::ChangeGroup(change));
        }
    }

    pub fn join_group(&self, group_id: String, join: bool) {
        let user_ids = vec![lock(&self.state).me.id.clone()];
        self.send(Request::ChangeGroup(if join {
            GroupChange::AddMembers { group_id, user_ids }
        } else {
            GroupChange::RemoveMembers { group_id, user_ids }
        }));
    }
}

impl State {
    pub(super) fn know_groups(&mut self, all: &[Group], mine: &[String]) -> CoreEvent {
        self.groups.mine = mine.iter().cloned().collect();
        let mut rows: Vec<GroupRow> = all
            .iter()
            .filter(|group| is_mentionable(group) || is_restorable(group))
            .map(|group| self.groups.row(group))
            .collect();
        let live = all.iter().filter(|group| is_mentionable(group));
        self.groups.live = live.cloned().collect();
        rows.sort_by_cached_key(|row| row.name.to_lowercase());
        CoreEvent::Groups { rows }
    }

    pub(super) fn group_people(&mut self, group_id: String, members: &[User]) -> CoreEvent {
        let ids = members.iter().map(|user| user.id.clone()).collect();
        self.groups.people.insert(group_id.clone(), ids);
        CoreEvent::Members {
            channel_id: group_id,
            rows: self.people(members, true),
        }
    }
}
