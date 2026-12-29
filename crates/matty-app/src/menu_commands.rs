//! Menu items that act. The helper that builds one also keeps it while a
//! [`Recording`] is on, so whatever a menu offers the command palette can
//! list and run: an item is reachable by typing because it was built, not
//! because someone remembered to list it twice.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{Action, App, ClickEvent, ElementId, SharedString, Window};

use crate::channel::ChannelCommand;
use crate::t;
use crate::ui::menu::MenuItem;

thread_local! {
    /// The recording that is on, if any. Menus are built in one go on the
    /// main thread, so a recording never outlives the call that began it.
    static ON: RefCell<Option<Vec<ChannelCommand>>> = const { RefCell::new(None) };
}

/// Keeps the items built from its start until [`Recording::finish`].
pub struct Recording(Option<Vec<ChannelCommand>>);

impl Recording {
    pub fn start() -> Self {
        Self(ON.replace(Some(Vec::new())))
    }

    pub fn finish(mut self) -> Vec<ChannelCommand> {
        ON.replace(self.0.take()).unwrap_or_default()
    }
}

/// The commands of the items `build` makes.
pub fn record<T>(build: impl FnOnce() -> T) -> Vec<ChannelCommand> {
    let recording = Recording::start();
    build();
    recording.finish()
}

type Run = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// An item that runs `run`, listed in the palette under its own label.
pub fn act(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    run: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> MenuItem {
    let label = label.into();
    build(id.into(), label.clone(), label, Rc::new(run))
}

/// An item that dispatches `action`.
pub fn dispatch(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    action: impl Action,
) -> MenuItem {
    act(id, label, move |_, window, cx| {
        window.dispatch_action(action.boxed_clone(), cx)
    })
}

/// A choice in the submenu `menu`, listed with it: "Remind me: Tomorrow".
pub fn act_in(
    menu: &str,
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    run: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> MenuItem {
    let label = label.into();
    let listed = t!(
        "palette-submenu",
        menu = menu.trim_end_matches('\u{2026}').to_string(),
        item = label.to_string()
    );
    build(id.into(), label, listed, Rc::new(run))
}

/// An item the palette lists as `listed`, where its label alone does not
/// say enough.
pub fn act_as(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    listed: SharedString,
    run: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> MenuItem {
    build(id.into(), label.into(), listed, Rc::new(run))
}

/// An item that does what the keymap row `binding` does, under that row's
/// name and with its keys, as the palette lists the row.
pub fn act_bound(
    id: impl Into<SharedString>,
    binding: &str,
    run: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> MenuItem {
    let row = crate::actions::bindings()
        .into_iter()
        .find(|row| row.label == binding);
    let label = row.map_or_else(|| binding.to_owned().into(), |row| row.name());
    let item = act(id, label, run);
    match crate::actions::keys_for(binding) {
        Some(keys) => item.shortcut(keys),
        None => item,
    }
}

/// The menu item for a command the palette lists by itself.
pub fn of(command: ChannelCommand) -> MenuItem {
    let run = command.run;
    act(command.id, command.label, move |_, window, cx| {
        run(window, cx)
    })
}

/// Menu items the palette leaves out because another of its rows does the
/// same: a menu id, or the start of a submenu's, and that row's (a menu id
/// or a keymap label). The one list of what a menu holds that the palette
/// does not list under the item's own id; each is dropped only while its
/// row is there ([`same_as`]).
const SAME_AS: [(&str, &str); 15] = [
    // The keymap's rows, with their keys.
    ("account.preferences", "Settings"), // i18n-ignore: keymap row labels
    ("account.help.shortcuts", "Keyboard shortcuts"), // i18n-ignore: keymap row labels
    ("teams.app.quit", "Quit Matty"),    // i18n-ignore: keymap row labels
    ("sidebar.row.split", "Open in split view"), // i18n-ignore: keymap row labels
    ("sidebar.row.pop-out", "Open in new window"), // i18n-ignore: keymap row labels
    // Signed out, too.
    ("account.help.about", "app.about"),
    // In both the account's menu and the server's.
    ("teams.add-server", "account.add-server"),
    // In both the open channel's own menu and its sidebar row's.
    ("sidebar.row.read", "channel.mark-read"),
    ("sidebar.row.favorite", "channel.menu.favorite"),
    ("sidebar.row.mute", "channel.menu.mute"),
    ("sidebar.row.move", "channel.menu.move"),
    ("sidebar.row.copy-link", "channel.menu.copy-link"),
    ("sidebar.row.add-members", "channel.menu.add-members"),
    ("sidebar.row.leave", "channel.menu.leave"),
    ("sidebar.row.close", "channel.menu.close"),
];

/// The palette row that does what the menu item `id` does, if another one
/// may.
pub fn same_as(id: &str) -> Option<String> {
    SAME_AS.iter().find_map(|(item, row)| {
        let rest = id.strip_prefix(item)?;
        (rest.is_empty() || rest.starts_with('.')).then(|| format!("{row}{rest}"))
    })
}

fn build(id: SharedString, label: SharedString, listed: SharedString, run: Run) -> MenuItem {
    ON.with_borrow_mut(|on| {
        if let Some(commands) = on {
            let run = run.clone();
            commands.push(ChannelCommand {
                id: id.clone(),
                label: listed,
                // As picked with the keyboard: a picker it opens has no
                // pointer to open at.
                run: Rc::new(move |window, cx| {
                    run(&ClickEvent::Keyboard(Default::default()), window, cx)
                }),
            });
        }
    });
    MenuItem::new(ElementId::Name(id), label)
        .on_click(move |event, window, cx| run(event, window, cx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_listed_with_its_menu() {
        let commands = record(|| {
            MenuItem::submenu(
                "remind",
                "Remind me",
                [act_in(
                    "Remind me\u{2026}",
                    "remind.1",
                    "Tomorrow",
                    |_, _, _| {},
                )],
            )
        });
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].label.as_ref(), "Remind me: Tomorrow");
        assert!(record(|| MenuItem::new("plain", "Plain")).is_empty());
    }

    #[test]
    fn a_repeat_names_a_row_that_exists() {
        assert_eq!(
            same_as("sidebar.row.mute.hour").as_deref(),
            Some("channel.menu.mute.hour")
        );
        assert_eq!(same_as("sidebar.row.muted"), None);
        let bindings = crate::actions::bindings();
        for (item, row) in SAME_AS {
            assert!(
                row.contains('.') || bindings.iter().any(|binding| binding.label == row),
                "{item}: no keymap row is labelled {row:?}"
            );
        }
    }
}
