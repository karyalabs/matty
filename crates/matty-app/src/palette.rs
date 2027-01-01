//! The command palette (Cmd/Ctrl+Shift+P): every keymap row the focused
//! view can run right now, found by name and run with Enter, with its
//! shortcut beside it so the palette also teaches the keys.

use gpui_icons::LucideIcon;
use gpui_kit::{
    Action, App, AppContext as _, Context, Div, Entity, EventEmitter, FocusHandle, IntoElement,
    SharedString, Stateful, Styled as _, Subscription, Window,
};

use crate::actions::{self, Binding, KeyGroup, Platform};
use crate::channel::ChannelCommand;
use crate::style::{self, TypeStyleExt as _};
use crate::t;
use crate::ui::{
    command::{CommandEvent, CommandItem, CommandState, command_dialog_popup},
    dialog::{Dialog, DialogHandle, dialog},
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

/// A dialog that finds a row by typing: the palette, the quick switcher,
/// Links in this channel and Recent notifications.
pub(crate) struct CommandList {
    pub(crate) handle: DialogHandle,
    pub(crate) command: Entity<CommandState>,
    /// Opened since the last frame: the field takes focus as the dialog
    /// mounts.
    focus_field: bool,
}

impl CommandList {
    pub(crate) fn new(placeholder: SharedString, window: &mut Window, cx: &mut App) -> Self {
        let command = cx.new(|cx| {
            let mut state = CommandState::new(Vec::new(), window, cx);
            state.set_placeholder(placeholder, window, cx);
            state
        });
        Self {
            handle: DialogHandle::new(false),
            command,
            focus_field: false,
        }
    }

    pub(crate) fn open(&mut self, window: &mut Window, cx: &mut App) {
        self.handle.open(window, cx);
        // The field takes focus in the frame that mounts the dialog, after
        // the dialog has put focus on itself, so typing that follows the
        // shortcut at once reaches the field however long that frame takes.
        // Focusing it from a next-frame callback lost the race now and then:
        // those run before the frame draws, so the mounting dialog took
        // focus back and the next keys went nowhere (#771).
        self.focus_field = true;
    }

    /// Calls `pick` with the value of the row chosen, the dialog `list`
    /// finds in the view closed again; Escape only closes it.
    pub(crate) fn on_pick<V: 'static>(
        &self,
        list: fn(&V) -> &Self,
        pick: fn(&mut V, &SharedString, &mut Window, &mut Context<V>),
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Subscription {
        cx.subscribe_in(&self.command, window, move |this, _, event, window, cx| {
            if !matches!(event, CommandEvent::Query(_)) {
                list(this).close(window, cx);
            }
            if let CommandEvent::Confirm(value) = event {
                pick(this, value, window, cx);
            }
        })
    }

    /// Closes the dialog and clears what was typed.
    pub(crate) fn close(&self, window: &mut Window, cx: &mut App) {
        self.handle.close(window, cx);
        self.command
            .update(cx, |state, cx| state.set_query("", window, cx));
    }

    /// The field and its rows, for [`Self::element`].
    pub(crate) fn popup(&self, id: &'static str, cx: &App) -> Stateful<Div> {
        let theme = UiTheme::read(cx);
        command_dialog_popup(id, &self.command, cx)
            .max_w(style::scaled(theme, style::metrics::SWITCHER_MAX_WIDTH))
            .type_style(style::UI, theme)
    }

    /// The dialog around `popup`, called `name` while open, for every frame.
    pub(crate) fn element(
        &mut self,
        id: &'static str,
        popup: Stateful<Div>,
        name: SharedString,
        window: &mut Window,
        cx: &mut App,
    ) -> Dialog {
        // Building the dialog moves focus onto it as it opens; the field
        // takes it from there in the same frame.
        let element = dialog(id, &self.handle, popup, window, cx);
        if !self.handle.is_open() {
            self.focus_field = false;
            return element;
        }
        if std::mem::take(&mut self.focus_field) {
            self.command.update(cx, |state, cx| state.focus(window, cx));
        }
        element.accessibility_label(name)
    }
}

pub struct Palette {
    list: CommandList,
    /// What had focus before the palette opened; its commands are listed
    /// and run there.
    origin: Option<FocusHandle>,
    /// The open channel's name menu commands, listed after the keymap's.
    channel: Vec<ChannelCommand>,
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
            // The same places as other rows, by keys that may be off.
            if binding.group() == KeyGroup::GoTo {
                return false;
            }
            let action = (binding.action)();
            action.name() != actions::CommandPalette.name() && available(action.as_ref())
        })
        .map(|binding| {
            let keys = binding.keys(platform);
            let mut item = CommandItem::new(binding.label, binding.name())
                .group(group_name(binding.group()))
                .icon(actions::palette_icon(binding.label).unwrap_or(LucideIcon::Command))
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
        KeyGroup::GoTo => t!("prefs-keys-go-to"),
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

impl Palette {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = CommandList::new(t!("palette-placeholder"), window, cx);
        let subscription = list.on_pick(|this: &Self| &this.list, Self::run, window, cx);
        Self {
            list,
            origin: None,
            channel: Vec::new(),
            _subscription: subscription,
        }
    }

    fn run(&mut self, value: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        crate::settings::change(cx, |settings| {
            remember(&mut settings.recent_commands, value)
        });
        let mut bindings = actions::bindings().into_iter();
        if let Some(binding) = bindings.find(|binding| *value == binding.label) {
            cx.emit(PaletteEvent::Run(binding.label));
        } else if let Some(command) = self.channel.iter().find(|command| command.id == **value) {
            // After the palette has handed focus back, so a dialog the
            // command opens keeps it.
            let run = command.run.clone();
            window.defer(cx, move |window, cx| run(window, cx));
        }
    }

    /// Closes for a dialog that a shortcut opened.
    pub(crate) fn give_way(&self, window: &mut Window, cx: &mut App) {
        if self.list.handle.is_open() {
            self.list.close(window, cx);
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
        if self.list.handle.is_open() {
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
        let recent = crate::settings::get(cx).recent_commands.clone();
        lead.extend(recent_first(rows, &recent, &t!("palette-recent")));
        self.list
            .command
            .update(cx, |state, cx| state.set_items(lead, cx));
        self.list.open(window, cx);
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

    /// The dialog element; the window mounts it every frame.
    pub fn element(&mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let popup = self.list.popup("palette.popup", cx);
        let name = t!("keymap-command-palette");
        self.list.element("palette", popup, name, window, cx)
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
