//! The command palette (Cmd/Ctrl+Shift+P): every keymap row the focused
//! view can run right now, found by name and run with Enter, with its
//! shortcut beside it so the palette also teaches the keys.

use gpui_icons::LucideIcon;
use gpui_kit::{
    Action, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, IntoElement,
    SharedString, Styled as _, Subscription, Window,
};

use crate::actions::{self, Binding, KeyGroup, Platform};
use crate::channel::ChannelCommand;
use crate::style::{self, TypeStyleExt as _};
use crate::t;
use crate::ui::{
    command::{CommandEvent, CommandItem, CommandState, command_dialog_popup},
    dialog::{DialogHandle, dialog},
    theme::UiTheme,
};

/// How many recent picks lead the palette (#1714).
pub const RECENT: usize = 5;

/// Rows that show a count rather than do something, never listed as
/// recent.
const NOT_RECENT: [&str; 1] = ["app.waiting-for-reply"];

/// `rows` with the ones `recent` names (newest first) moved to the top
/// under `heading`. A recent pick that is not in `rows`, because the
/// focused view cannot run it now, is left out.
fn recent_first(
    mut rows: Vec<CommandItem>,
    recent: &[String],
    heading: &SharedString,
) -> Vec<CommandItem> {
    let mut first = Vec::new();
    for value in recent.iter().take(RECENT) {
        if let Some(at) = rows.iter().position(|row| row.value.as_ref() == value) {
            first.push(rows.remove(at).group(heading.clone()));
        }
    }
    first.extend(rows);
    first
}

/// `recent` with `value` put first, once, kept to [`RECENT`].
fn remember(recent: &mut Vec<String>, value: &str) {
    if NOT_RECENT.contains(&value) {
        return;
    }
    recent.retain(|seen| seen != value);
    recent.insert(0, value.to_owned());
    recent.truncate(RECENT);
}

/// What the palette asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteEvent {
    /// Run the keymap row labelled this, where focus was before the
    /// palette opened.
    Run(&'static str),
}

/// Menu commands under one heading.
pub type CommandGroup = (SharedString, Vec<ChannelCommand>);

pub struct Palette {
    handle: DialogHandle,
    command: Entity<CommandState>,
    /// What had focus before the palette opened; its commands are listed
    /// and run there.
    origin: Option<FocusHandle>,
    /// The open channel's name menu commands, listed after the keymap's.
    channel: Vec<ChannelCommand>,
    focus_field: bool,
    _subscription: Subscription,
}

impl EventEmitter<PaletteEvent> for Palette {}

/// The palette's rows for `bindings`, keeping those `available` says the
/// focused view can run, and never the palette itself.
fn items(
    bindings: &[Binding],
    platform: Platform,
    available: impl Fn(&dyn Action) -> bool,
) -> Vec<CommandItem> {
    bindings
        .iter()
        .filter(|binding| {
            // Escape's rows step back first (cancel an edit, clear a
            // selection) and only then do what they are named for.
            if binding.keys(platform) == "escape" {
                return false;
            }
            let action = (binding.action)();
            action.name() != actions::CommandPalette.name() && available(action.as_ref())
        })
        .map(|binding| {
            let keys = binding.keys(platform);
            let mut item = CommandItem::new(binding.label, binding.name())
                .group(group_name(binding.group()))
                .icon(
                    actions::palette_icon(binding.label)
                        .unwrap_or_else(|| group_icon(binding.group())),
                )
                // The English label finds a command in any language.
                .keywords([binding.label]);
            if !actions::browser_keeps(keys) {
                item = item.shortcut(keys);
            }
            if let Some(description) = command_description(binding.label) {
                item = item.description(description);
            }
            item
        })
        .collect()
}

/// Rows for the open channel's commands, found by their words like the
/// keymap's and keyed by their menu ids, which no keymap label matches.
fn channel_items(group: &SharedString, commands: &[ChannelCommand]) -> Vec<CommandItem> {
    commands
        .iter()
        .map(|command| {
            let mut item = CommandItem::new(command.id.clone(), command.label.clone())
                .group(group.clone())
                .icon(command_icon(&command.id));
            if command.id == "channel.menu.notifications" {
                // What it was called before.
                item = item.keywords([t!("prefs-words-notifications")]);
            }
            // The key a selected message answers to, as its menu shows.
            let key = message_item(&command.id).and_then(|item| match item {
                // Its menu cannot show "+" as a key of its own.
                "react" => (!gpui_kit::is_mobile()).then_some("+"),
                item => crate::post_menu::menu_key(item),
            });
            match key {
                Some(key) => item.shortcut(key),
                None => item,
            }
        })
        .collect()
}

/// The part of a message menu's id that names its action.
fn message_item(id: &str) -> Option<&str> {
    id.strip_prefix("post.menu.")
        .or_else(|| id.strip_prefix("thread.context."))
}

/// The icon the command has in its menu; a submenu's choice has the
/// submenu's.
fn command_icon(id: &str) -> LucideIcon {
    let mut item = id;
    loop {
        let icon = message_item(item)
            .and_then(crate::post_menu::menu_icon)
            .or_else(|| crate::channel::header_menu_icon(item))
            .or_else(|| crate::sidebar::SidebarView::menu_icon(item));
        if let Some(icon) = icon {
            return icon;
        }
        let Some((menu, _)) = item.rsplit_once('.') else {
            break;
        };
        item = menu;
    }
    // Their menu items' icons follow what they would do.
    match message_item(id) {
        Some("save") => return crate::channel::save_icon(false),
        Some("pin") => return crate::channel::pin_icon(false),
        Some("follow") => return LucideIcon::Bell,
        _ => {}
    }
    match id {
        "app.recent-notifications" => LucideIcon::Bell,
        "app.about" => LucideIcon::Info,
        "channel.mark-read" => LucideIcon::Check,
        "composer.format.table" => LucideIcon::Table,
        "composer.format.tasks" => LucideIcon::ListChecks,
        "composer.format.date" => LucideIcon::CalendarDays,
        "composer.burn" => LucideIcon::Flame,
        _ => match id.split('.').next().unwrap_or_default() {
            "post" | "thread" => LucideIcon::MessageSquare,
            "saved-replies" => LucideIcon::MessageSquareText,
            "composer" => LucideIcon::Type,
            "priority" => LucideIcon::CircleExclamationPoint,
            "account" => LucideIcon::User,
            "teams" => LucideIcon::Server,
            "preferences" => LucideIcon::Settings,
            "app" => LucideIcon::AlarmClock,
            _ => LucideIcon::Hash,
        },
    }
}

/// Drops the rows another row already covers
/// ([`crate::menu_commands::same_as`]).
fn drop_repeats(lead: &mut Vec<CommandItem>, rows: &mut Vec<CommandItem>) {
    let listed: std::collections::HashSet<SharedString> = lead
        .iter()
        .chain(rows.iter())
        .map(|row| row.value.clone())
        .collect();
    for rows in [lead, rows] {
        rows.retain(|row| {
            crate::menu_commands::same_as(&row.value)
                .is_none_or(|same| !listed.contains(same.as_str()))
        });
    }
}

fn group_name(group: KeyGroup) -> SharedString {
    match group {
        KeyGroup::Navigation => t!("prefs-keys-navigation"),
        KeyGroup::Messages => t!("prefs-keys-messages"),
        KeyGroup::TeamsAndServers => t!("prefs-keys-teams"),
        KeyGroup::Window => t!("prefs-keys-window"),
    }
}

/// What tells apart the palette's look-alike rows (#2170): a new search
/// of every message, back to the search that is open, and find in the
/// open channel.
fn command_description(label: &str) -> Option<SharedString> {
    match label {
        "Search" => Some(t!("palette-search-detail")),
        "Focus search" => Some(t!("palette-focus-search-detail")),
        "Find in channel" => Some(t!("palette-find-detail")),
        _ => None,
    }
}

fn group_icon(group: KeyGroup) -> LucideIcon {
    match group {
        KeyGroup::Navigation => LucideIcon::Compass,
        KeyGroup::Messages => LucideIcon::MessageSquare,
        KeyGroup::TeamsAndServers => LucideIcon::Users,
        KeyGroup::Window => LucideIcon::AppWindow,
    }
}

impl Palette {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let handle = DialogHandle::new(false);
        let command = cx.new(|cx| {
            let mut state = CommandState::new(Vec::new(), window, cx);
            state.set_placeholder(t!("palette-placeholder"), window, cx);
            state
        });
        let close = handle.clone();
        let subscription =
            cx.subscribe_in(
                &command,
                window,
                move |this, _, event, window, cx| match event {
                    CommandEvent::Confirm(value) => {
                        close.close(window, cx);
                        this.reset(window, cx);
                        if let Some(store) = crate::settings::SettingsStore::try_global(cx) {
                            let value = value.to_string();
                            store.update(cx, |store, cx| {
                                store.update(cx, |settings| {
                                    remember(&mut settings.recent_commands, &value)
                                })
                            });
                        }
                        let label = actions::bindings()
                            .into_iter()
                            .find(|binding| binding.label == value.as_ref())
                            .map(|binding| binding.label);
                        if let Some(label) = label {
                            cx.emit(PaletteEvent::Run(label));
                        } else if let Some(command) =
                            this.channel.iter().find(|command| command.id == *value)
                        {
                            // After the palette has handed focus back, so a
                            // dialog the command opens keeps it.
                            let run = command.run.clone();
                            window.defer(cx, move |window, cx| run(window, cx));
                        }
                    }
                    CommandEvent::Cancel => {
                        close.close(window, cx);
                        this.reset(window, cx);
                    }
                    CommandEvent::Query(_) => {}
                },
            );
        Self {
            handle,
            command,
            origin: None,
            channel: Vec::new(),
            focus_field: false,
            _subscription: subscription,
        }
    }

    /// Opens on what the focused view can run now, then each of `groups`,
    /// menu commands under their heading. `first`, a selected message's and
    /// its channel's, come before all of it.
    pub fn open(
        &mut self,
        first: Vec<CommandGroup>,
        groups: Vec<CommandGroup>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Pressed again while open, the keys would list the palette's own
        // field's commands and lose where to run the pick.
        if self.handle.is_open() {
            return;
        }
        self.origin = window.focused(cx);
        let bindings = actions::bindings();
        let mut rows = items(&bindings, Platform::current(), |action| {
            window.is_action_available(action, cx)
        });
        let mut lead: Vec<CommandItem> = first
            .iter()
            .flat_map(|(group, commands)| channel_items(group, commands))
            .collect();
        rows.extend(
            groups
                .iter()
                .flat_map(|(group, commands)| channel_items(group, commands)),
        );
        drop_repeats(&mut lead, &mut rows);
        self.channel = first
            .into_iter()
            .chain(groups)
            .flat_map(|(_, commands)| commands)
            .collect();
        let recent = crate::settings::SettingsStore::try_global(cx)
            .map(|store| store.read(cx).get().recent_commands.clone())
            .unwrap_or_default();
        lead.extend(recent_first(rows, &recent, &t!("palette-recent")));
        self.command
            .update(cx, |state, cx| state.set_items(lead, cx));
        self.handle.open(window, cx);
        self.focus_field = true;
        cx.notify();
    }

    /// The menu commands it last opened with, as id, label and key, before
    /// repeats are dropped.
    pub(crate) fn commands_for_tests(&self) -> Vec<(String, String, Option<String>)> {
        channel_items(&SharedString::default(), &self.channel)
            .into_iter()
            .map(|row| {
                (
                    row.value.to_string(),
                    row.label.to_string(),
                    row.shortcut.map(|key| key.to_string()),
                )
            })
            .collect()
    }

    /// Where the palette opened from, to run its pick there.
    pub fn origin(&self) -> Option<FocusHandle> {
        self.origin.clone()
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.command
            .update(cx, |state, cx| state.set_query("", window, cx));
    }

    /// The dialog element; the window mounts it every frame.
    pub fn element(&mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let popup = command_dialog_popup("palette.popup", &self.command, cx)
            .max_w(style::scaled(&theme, style::metrics::SWITCHER_MAX_WIDTH))
            .type_style(style::UI, &theme);
        let element = dialog("palette", &self.handle, popup, window, cx);
        let element = if self.handle.is_open() {
            element.accessibility_label(t!("keymap-command-palette"))
        } else {
            element
        };
        if std::mem::take(&mut self.focus_field) && self.handle.is_open() {
            let field = gpui_kit::Focusable::focus_handle(self.command.read(cx), cx);
            window.focus(&field, cx);
        }
        element
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_what_can_run_with_its_keys_but_not_itself() {
        let bindings = actions::bindings();
        let rows = items(&bindings, Platform::Other, |action| {
            action.name() != actions::Search.name()
        });
        let labels: Vec<&str> = rows.iter().map(|row| row.value.as_ref()).collect();
        assert!(labels.contains(&"Quick switcher"));
        assert!(!labels.contains(&"Search"), "unavailable commands stay out");
        assert!(!labels.contains(&"Command palette"));
        assert!(
            !labels.contains(&"Mark channel read"),
            "Escape cancels first"
        );
        let switcher = rows
            .iter()
            .find(|row| row.value.as_ref() == "Quick switcher")
            .expect("the switcher row");
        assert_eq!(switcher.shortcut.as_deref(), Some("ctrl-k"));
    }

    /// A message's rows show the key they answer to and the icon they have
    /// in its menu, a submenu's choice its menu's.
    #[test]
    fn message_commands_show_their_keys_and_icons() {
        let run: crate::channel::CommandRun = std::rc::Rc::new(|_, _| {});
        let commands = ["post.menu.copy", "post.menu.remind.custom"].map(|id| ChannelCommand {
            id: id.into(),
            label: id.into(),
            run: run.clone(),
        });
        let rows = channel_items(&"Selected message".into(), &commands);
        assert_eq!(rows[0].shortcut.as_deref(), Some("c"));
        assert_eq!(rows[0].icon, Some(LucideIcon::Copy));
        assert!(rows[1].shortcut.is_none());
        assert_eq!(rows[1].icon, Some(LucideIcon::Clock));
    }

    /// A channel's "Notifications…" is found by the name it had.
    #[test]
    fn a_renamed_command_is_found_by_its_old_words() {
        let command = ChannelCommand {
            id: "channel.menu.notifications".into(),
            label: t!("chan-menu-notifications"),
            run: std::rc::Rc::new(|_, _| {}),
        };
        let rows = channel_items(&"Channel".into(), &[command]);
        assert_eq!(rows[0].keywords, ["notification preferences"]);
    }

    /// A row goes only while the one that does the same is listed.
    #[test]
    fn a_repeat_goes_only_with_its_row_there() {
        let rows = |ids: &[&'static str]| -> Vec<CommandItem> {
            ids.iter().map(|id| CommandItem::new(*id, *id)).collect()
        };
        let mut lead = rows(&["channel.menu.leave"]);
        let mut rest = rows(&["sidebar.row.leave", "sidebar.row.close", "Settings"]);
        drop_repeats(&mut lead, &mut rest);
        let left: Vec<_> = rest.iter().map(|row| row.value.as_ref()).collect();
        assert_eq!(left, ["sidebar.row.close", "Settings"]);
    }

    /// #2170: commands show their own icons, and the three find rows say
    /// how they differ.
    #[test]
    fn commands_have_their_own_icons_and_find_rows_differ() {
        let bindings = actions::bindings();
        let rows = items(&bindings, Platform::Other, |_| true);
        let icons: std::collections::HashSet<_> = rows.iter().filter_map(|row| row.icon).collect();
        assert!(icons.len() > 20, "{} distinct icons", icons.len());
        for label in ["Search", "Focus search", "Find in channel"] {
            let row = rows.iter().find(|row| row.value.as_ref() == label);
            assert!(
                row.and_then(|row| row.description.as_ref()).is_some(),
                "{label} says what it searches"
            );
        }
    }

    #[test]
    fn channel_commands_follow_under_their_heading_by_menu_id() {
        let run: crate::channel::CommandRun = std::rc::Rc::new(|_, _| {});
        let commands = [ChannelCommand {
            id: "channel.menu.copy-link".into(),
            label: "Copy link".into(),
            run,
        }];
        let rows = channel_items(&"This channel".into(), &commands);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].value.as_ref(), "channel.menu.copy-link");
        assert_eq!(rows[0].group.as_deref(), Some("This channel"));
        assert!(rows[0].shortcut.is_none(), "menu commands have no keys");
        assert!(
            actions::bindings()
                .iter()
                .all(|binding| binding.label != rows[0].value.as_ref()),
            "a menu id never runs a keymap row"
        );
    }
}

#[cfg(test)]
mod recent_tests {
    use super::*;

    #[test]
    fn recent_picks_lead_only_while_they_can_run() {
        let rows = ["Search", "Back", "app.memo", "Forward"]
            .map(|value| CommandItem::new(value, value).group("All"))
            .to_vec();
        let recent = ["Forward".to_string(), "Gone".into(), "Search".into()];
        let heading = SharedString::from("Recent");
        let rows = recent_first(rows, &recent, &heading);
        let values: Vec<_> = rows.iter().map(|row| row.value.as_ref()).collect();
        assert_eq!(values, ["Forward", "Search", "Back", "app.memo"]);
        assert_eq!(rows[1].group.as_ref(), Some(&heading));
        assert_eq!(rows[2].group.as_deref(), Some("All"));
    }

    #[test]
    fn remembering_moves_a_pick_first_and_keeps_five() {
        let mut recent = Vec::new();
        for value in ["a", "b", "c", "d", "e", "f", "c", "app.waiting-for-reply"] {
            remember(&mut recent, value);
        }
        assert_eq!(recent, ["c", "f", "e", "d", "b"]);
    }
}
