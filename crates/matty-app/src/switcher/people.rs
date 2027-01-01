//! People on the server the user has no conversation with yet: typing a name
//! asks the server for them, and picking one starts the conversation.

use gpui_kit::SharedString;

use super::places::{item, matches};
use crate::sidebar::{ChannelKind, ChannelRow, Presence};
use crate::t;
use crate::ui::command::CommandItem;

/// The value of a person's row; their id follows it.
pub(super) const PERSON_PREFIX: &str = "~person:";
/// The value of the row that says the server is still looking.
pub(super) const LOOKING: &str = "~looking";

/// Someone the server found.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundPerson {
    /// Their row, as a direct message with them would have.
    pub(super) row: ChannelRow,
    nickname: SharedString,
    /// What finds them, in lowercase.
    keys: Vec<String>,
}

impl FoundPerson {
    /// `person` is what their conversation's row would show; the names that
    /// row may leave out find them as well.
    pub fn new(person: ChannelRow, full_name: &str, nickname: &str) -> Self {
        let keys = [
            person.name.as_ref(),
            person.handle.as_deref().unwrap_or_default(),
            full_name,
            nickname,
        ];
        Self {
            keys: keys.iter().map(|key| key.trim().to_lowercase()).collect(),
            nickname: nickname.trim().to_owned().into(),
            row: ChannelRow {
                id: format!(
                    "{PERSON_PREFIX}{}",
                    person.person.clone().unwrap_or_default()
                )
                .into(),
                ..person
            },
        }
    }

    /// Their user id.
    pub fn id(&self) -> &str {
        self.row.person.as_deref().unwrap_or_default()
    }

    /// How well `name`, in lowercase, finds them, as a conversation's row is
    /// found: better by a name their row shows. `None` when it does not, or
    /// only by its letters.
    pub(crate) fn rank(&self, name: &str) -> Option<u8> {
        let (shown, others) = self.keys.split_at(2);
        let best = |keys: &[String]| {
            let ranks = keys.iter().filter_map(|key| matches(name, key));
            ranks.min().filter(|rank| *rank < 3)
        };
        let others = best(others).map(|rank| rank * 2 + 1);
        best(shown)
            .map(|rank| rank * 2)
            .into_iter()
            .chain(others)
            .min()
    }

    /// Their row for `name`. Found by a nickname the row does not show, it
    /// says so.
    pub(super) fn item(&self, name: &str) -> CommandItem {
        let mut row = item(&super::places::Place::of_person(&self.row), group());
        let shown = self.keys[..2]
            .iter()
            .any(|key| matches(name, key).is_some_and(|rank| rank < 3));
        if !shown && matches(name, &self.nickname.to_lowercase()).is_some_and(|rank| rank < 3) {
            let nickname = t!("switcher-nickname", name = self.nickname.to_string());
            row.description = Some(match row.description.take() {
                Some(rest) => format!("{nickname} · {rest}").into(), // i18n-ignore
                None => nickname,
            });
        }
        row
    }

    /// Takes their presence now; whether it changed.
    pub(super) fn set_presence(&mut self, now: Presence) -> bool {
        let ChannelKind::Direct { presence } = &mut self.row.kind else {
            return false;
        };
        std::mem::replace(presence, now) != now
    }
}

fn group() -> SharedString {
    t!("switcher-group-people")
}

/// "Looking for people…", which can't be picked. After a "~" it is channels
/// that are looked for.
pub(super) fn looking(query: &str) -> CommandItem {
    let item = if query.starts_with(['~', '#']) {
        CommandItem::new(LOOKING, t!("switcher-looking-channels"))
            .icon(gpui_icons::LucideIcon::Hash)
    } else {
        CommandItem::new(LOOKING, t!("switcher-looking"))
            .group(group())
            .icon(gpui_icons::LucideIcon::Users)
    };
    item.disabled(true)
}

/// Where the people found go in `items`, the places for what is typed: after
/// this server's conversations and channels, else its teams.
pub(super) fn place(items: &[CommandItem]) -> usize {
    let after = |group: SharedString| {
        let last = items
            .iter()
            .rposition(|item| item.group.as_ref() == Some(&group));
        last.map(|at| at + 1)
    };
    after(t!("switcher-group-matches"))
        .or_else(|| {
            let teams = after(t!("switcher-group-teams"));
            teams.filter(|_| !items.iter().any(super::places::is_server))
        })
        .unwrap_or(0)
}

/// Puts `found` at `at` in `items`, or after the group of the row `kept`
/// when that is further down, so that row stays where it is.
pub(super) fn insert(
    mut found: Vec<CommandItem>,
    at: usize,
    items: &mut Vec<CommandItem>,
    kept: Option<&SharedString>,
) {
    let on = kept.and_then(|kept| items.iter().position(|item| item.value == *kept));
    let at = match on.filter(|on| *on >= at) {
        Some(on) => {
            // Not under a heading further up.
            let again = Some(t!("switcher-group-matches"));
            for item in found.iter_mut().filter(|item| item.group == again) {
                item.group = Some(group());
            }
            let kept = &items[on].group;
            let rest = items[on..].iter().position(|item| item.group != *kept);
            rest.map_or(items.len(), |rest| on + rest)
        }
        None => at,
    };
    items.splice(at..at, found);
}
