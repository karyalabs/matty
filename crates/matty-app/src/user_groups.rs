//! User groups (#1057): the groups `@name` mentions on a licensed server,
//! for the composer's suggestions and for opening a group from its mention,
//! the "User groups" dialog (#1063) that lists them, and the editor that
//! makes and changes custom groups (#1068).

use std::sync::Arc;

use gpui_icons::LucideIcon;
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, EventEmitter, Global, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, Render, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use matty_api::models::Group;

use crate::directory::{KeptList, kept_list, row_height, short_list};
use crate::fields::{FocusSoon as _, TextEntity as _};
use crate::profile::UserProfile;
use crate::right_pane::list_for;
use crate::style::{
    self, TypeStyleExt as _, cancel, col, id, metrics, muted_icon, one_line, outline, outline_sm,
    primary, scaled,
};
use crate::t;
use crate::ui::{
    button::{Button, ButtonVariant},
    checkbox::Checkbox,
    composer::ComposerSuggestion,
    dialog::DialogHandle,
    field::Field,
    input::{Input, InputEvent, InputState},
    tabs::{Tab, Tabs},
    tag::Tag,
    theme::UiTheme,
};
use matty_sync::groups::{HandleProblem, MAX_NAME, handle_for, is_mentionable, is_restorable};
use matty_sync::{GroupChange, Request};

/// The signed-in server's mentionable groups and the ids of those the user
/// is in; absent without a license.
#[derive(Clone, Default)]
pub struct UserGroups {
    groups: Arc<[Group]>,
    mine: Arc<[String]>,
    /// Archived custom groups, which can be restored (#1279).
    archived: Arc<[Group]>,
}

impl Global for UserGroups {}

impl UserGroups {
    /// Keeps the live groups that have an `@name`.
    pub fn set(all: &[Group], mine: Arc<[String]>, cx: &mut App) {
        let groups: Arc<[Group]> = all
            .iter()
            .filter(|group| is_mentionable(group))
            .cloned()
            .collect();
        let archived = all.iter().filter(|group| is_restorable(group));
        cx.set_global(Self {
            groups,
            mine,
            archived: archived.cloned().collect(),
        });
    }

    fn archived(cx: &App) -> &[Group] {
        cx.try_global::<Self>()
            .map_or(&[], |groups| &groups.archived)
    }

    pub fn read(cx: &App) -> &[Group] {
        cx.try_global::<Self>().map_or(&[], |groups| &groups.groups)
    }

    /// Whether the server has user groups at all: it is licensed and sync
    /// loaded them.
    pub fn available(cx: &App) -> bool {
        cx.has_global::<Self>()
    }

    fn is_mine(cx: &App, group_id: &str) -> bool {
        cx.try_global::<Self>()
            .is_some_and(|groups| groups.mine.iter().any(|id| id == group_id))
    }

    /// The group `@name` mentions, ignoring case.
    pub fn named<'a>(cx: &'a App, name: &str) -> Option<&'a Group> {
        matty_sync::mentions::group_named(name, Self::read(cx))
    }
}

/// Which groups the User groups dialog lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Showing {
    #[default]
    All,
    Mine,
    Archived,
}

impl Showing {
    const ALL: [Self; 3] = [Self::All, Self::Mine, Self::Archived];

    fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Mine => "mine",
            Self::Archived => "archived",
        }
    }

    fn label(self) -> SharedString {
        match self {
            Self::All => t!("user-groups-all"),
            Self::Mine => t!("user-groups-mine"),
            Self::Archived => t!("user-groups-archived"),
        }
    }
}

/// `@` suggestions for the groups whose handle starts with `query`
/// (lowercase), or whose name has it, as the webapp's Group Mentions.
pub(crate) fn suggestions(groups: &[Group], query: &str, limit: usize) -> Vec<ComposerSuggestion> {
    matty_sync::mentions::matching_groups(groups, query, limit)
        .into_iter()
        .map(|group| {
            ComposerSuggestion::new(format!("@{}", group.name), group.display_name.clone())
                .description(format!("@{}", group.name))
                .icon(LucideIcon::Users)
        })
        .collect()
}

/// What the dialog asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UserGroupsEvent {
    /// Show this group's people.
    Open(Group),
    /// "Create group" (#1068).
    Create,
    /// Join (`true`) or leave a custom group (#1277).
    Membership { group_id: String, join: bool },
    /// Bring an archived custom group back (#1279).
    Restore(String),
}

/// "User groups…" (#1063): every group `@name` mentions, or only the
/// user's, with search. A click shows the group's people.
pub struct UserGroupsView {
    search: Entity<InputState>,
    showing: Showing,
    handle: DialogHandle,
    focus_search: bool,
    list: KeptList<(String, Showing)>,
    _subscription: gpui_kit::Subscription,
}

impl EventEmitter<UserGroupsEvent> for UserGroupsView {}

impl UserGroupsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("user-groups-search")));
        let subscription = cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    if let Some(first) = this.matches(cx).into_iter().next() {
                        this.choose(first, window, cx);
                    }
                } else {
                    cx.notify();
                }
            },
        );
        Self {
            search,
            showing: Showing::All,
            handle: DialogHandle::new(false),
            focus_search: false,
            list: kept_list(),
            _subscription: subscription,
        }
    }

    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.set_text("", window, cx);
        self.list = kept_list();
        self.handle.open(window, cx);
        self.focus_search = true;
        cx.notify();
    }

    fn matches(&self, cx: &App) -> Vec<Group> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let listed = match self.showing {
            Showing::Archived => UserGroups::archived(cx),
            Showing::All | Showing::Mine => UserGroups::read(cx),
        };
        let mut found: Vec<Group> = listed
            .iter()
            .filter(|group| self.showing != Showing::Mine || UserGroups::is_mine(cx, &group.id))
            .filter(|group| {
                query.is_empty()
                    || group.name.to_lowercase().contains(&query)
                    || group.display_name.to_lowercase().contains(&query)
            })
            .cloned()
            .collect();
        found.sort_by_key(|group| group.display_name.to_lowercase());
        found
    }

    fn choose(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        self.handle.close(window, cx);
        cx.emit(UserGroupsEvent::Open(group));
    }

    /// `group`'s row, `height` or more.
    fn row(&self, group: &Group, height: Pixels, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = UiTheme::read(cx).clone();
        let chosen = group.clone();
        // Only custom groups take members from the app; the others follow
        // the directory they were synced from.
        let archived = group.delete_at != 0;
        let name = group.display_name.clone();
        let group_id = group.id.clone();
        let action = if archived {
            let event = UserGroupsEvent::Restore(group_id);
            let named = t!("user-groups-restore-named", name = name);
            Some(("restore", t!("user-groups-restore"), named, event))
        } else if group.source == "custom" {
            let join = !UserGroups::is_mine(cx, &group_id);
            let (label, named) = if join {
                (
                    t!("user-groups-join"),
                    t!("user-groups-join-named", name = name),
                )
            } else {
                (
                    t!("user-groups-leave"),
                    t!("user-groups-leave-named", name = name),
                )
            };
            let event = UserGroupsEvent::Membership { group_id, join };
            Some(("membership", label, named, event))
        } else {
            None
        };
        style::row(&theme, 3.)
            .id(id!("user-groups.{}", group.name))
            .role(gpui_kit::Role::Button)
            .aria_label(group.display_name.clone())
            .min_h(height)
            .px(theme.space(2.))
            .mx(theme.space(-2.))
            .pressable(&theme)
            .on_click(
                cx.listener(move |this, _, window, cx| this.choose(chosen.clone(), window, cx)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .size(scaled(&theme, 24.))
                    .rounded_full()
                    .bg(theme.colors.muted)
                    .centered()
                    .child(muted_icon(LucideIcon::Users, 14., &theme)),
            )
            // The handle gives way first, so the name stays readable.
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(scaled(&theme, 200.))
                    .truncate()
                    .text(style::UI, theme.colors.foreground, &theme)
                    .child(group.display_name.clone()),
            )
            .child(one_line(format!("@{}", group.name)).muted(&theme))
            .child(div().flex_1())
            .child(
                div()
                    .flex_shrink_0()
                    .muted(&theme)
                    .child(t!("user-groups-members", count = group.member_count)),
            )
            .when_some(action, |row, (kind, label, named, event)| {
                let id = format!("user-groups.{}.{kind}", group.name);
                row.child(
                    // A click on the button must not also open the group.
                    div()
                        .id(id!("{id}-cell"))
                        .flex_shrink_0()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(outline_sm(id!("{id}"), label).aria_label(named).on_click(
                            cx.listener(move |_, _, _, cx| {
                                cx.stop_propagation();
                                cx.emit(event.clone());
                            }),
                        )),
                )
            })
    }
}

impl Render for UserGroupsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if std::mem::take(&mut self.focus_search) {
            self.search.focus_soon(window, cx);
        }
        let query = self.search.typed(cx);
        let matches = self.matches(cx);
        let shown = matches.len();
        let list = list_for(&self.list, (query.clone(), self.showing), shown);
        let empty = match (matches.is_empty(), query.is_empty(), self.showing) {
            (false, ..) => None,
            (true, false, _) => Some(t!("user-groups-none-match", query = query)),
            (true, true, Showing::Mine) => Some(t!("user-groups-none-mine")),
            (true, true, Showing::Archived) => Some(t!("user-groups-none-archived")),
            (true, true, Showing::All) => Some(t!("user-groups-none")),
        };
        let any_archived =
            !UserGroups::archived(cx).is_empty() || self.showing == Showing::Archived;
        let tabs = (Showing::ALL.into_iter())
            .filter(|showing| *showing != Showing::Archived || any_archived)
            .map(|s| Tab::new(id!("user-groups.tabs.{}", s.id()), s.id(), s.label()));
        col(&theme, 4.)
            .child(crate::style::heading(
                &theme,
                "user-groups",
                t!("user-groups-title"),
                t!("user-groups-description"),
                cx,
            ))
            .child(
                Tabs::new("user-groups.tabs")
                    .aria_label(t!("user-groups-title"))
                    .selected(self.showing.id())
                    .map(|bar| tabs.fold(bar, Tabs::item))
                    .on_change(cx.listener(move |this, value: &SharedString, _, cx| {
                        let mut all = Showing::ALL.into_iter();
                        this.showing = all.find(|s| *value == s.id()).unwrap_or_default();
                        cx.notify();
                    })),
            )
            .child(Input::new(&self.search).aria_label(t!("user-groups-search")))
            .child(match empty {
                Some(empty) => div()
                    .id("user-groups.list")
                    .child(style::empty_list(empty, &theme)),
                None => {
                    let max_h = scaled(&theme, metrics::ROW_HEIGHT * 10.);
                    let gap = theme.space(0.5);
                    let height = scaled(&theme, metrics::ROW_HEIGHT + 8.);
                    let height = row_height(height, shown, max_h, gap);
                    let row = cx.processor(move |this: &mut Self, index: usize, _, cx| {
                        let row = this.row(matches.get(index)?, height, cx);
                        let row = row.aria_position_in_set(index + 1).aria_size_of_set(shown);
                        Some(row.into_any_element())
                    });
                    short_list("user-groups.list", &list, max_h, gap, row)
                }
            })
            .child(
                div()
                    .flex()
                    .justify_between()
                    // Only where the server lets people make groups, as
                    // the web app (`EnableCustomGroups`).
                    .child(
                        div().when(crate::priority::Features::read(cx).custom_groups, |this| {
                            this.child(
                                outline("user-groups.create", t!("user-groups-create")).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.handle.close(window, cx);
                                        cx.emit(UserGroupsEvent::Create);
                                    }),
                                ),
                            )
                        }),
                    )
                    .child(cancel(
                        "user-groups.close",
                        t!("team-members-close"),
                        &self.handle,
                    )),
            )
    }
}

/// Why `handle` can't be the `@name` of the group `group_id` (`None` for a
/// new one), or `None` when it can.
fn handle_problem(handle: &str, group_id: Option<&str>, groups: &[Group]) -> Option<SharedString> {
    let problem = matty_sync::groups::handle_problem(handle, group_id, groups)?;
    Some(match problem {
        HandleProblem::Empty => t!("group-editor-handle-empty"),
        HandleProblem::TooLong => t!("group-editor-too-long", max = MAX_NAME),
        HandleProblem::Characters => t!("group-editor-handle-characters"),
        HandleProblem::Taken => t!("group-editor-handle-taken", handle = handle),
    })
}

/// Makes a custom group, or changes one: its name, `@name` and people, or
/// archives it (#1068).
pub struct GroupEditorView {
    /// The group being changed; `None` while making one.
    group: Option<Group>,
    /// Its people when the editor opened.
    original: Vec<String>,
    picked: Vec<UserProfile>,
    people: Vec<UserProfile>,
    name: Entity<InputState>,
    handle_input: Entity<InputState>,
    search: Entity<InputState>,
    /// The user typed an `@name`, so the name no longer suggests one.
    handle_typed: bool,
    /// The editor itself is setting the `@name`.
    setting_handle: bool,
    /// Save was pressed with something wrong, so problems show.
    tried: bool,
    confirm_archive: bool,
    handle: DialogHandle,
    focus_name: bool,
    list: KeptList<String>,
    _subscriptions: Vec<gpui_kit::Subscription>,
}

impl EventEmitter<Request> for GroupEditorView {}

impl GroupEditorView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx
            .new(|cx| InputState::new(window, cx).placeholder(t!("group-editor-name-placeholder")));
        let handle_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("group-editor-handle-placeholder"))
        });
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("directory-search-people")));
        let subscriptions = vec![
            cx.subscribe_in(
                &name,
                window,
                |this: &mut Self, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.save(window, cx);
                        return;
                    }
                    if !this.handle_typed {
                        let suggested = handle_for(this.name.read(cx).value().as_ref());
                        this.setting_handle = true;
                        this.handle_input.set_text(suggested, window, cx);
                        this.setting_handle = false;
                    }
                    cx.notify();
                },
            ),
            cx.subscribe_in(
                &handle_input,
                window,
                |this: &mut Self, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.save(window, cx);
                        return;
                    }
                    if !this.setting_handle && matches!(event, InputEvent::Change) {
                        this.handle_typed = true;
                    }
                    cx.notify();
                },
            ),
            cx.subscribe_in(
                &search,
                window,
                |this: &mut Self, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. })
                        && let Some(first) = this
                            .matches(cx)
                            .into_iter()
                            .find(|person| !this.is_picked(&person.user_id))
                    {
                        this.toggle(first, cx);
                        this.search.set_text("", window, cx);
                    }
                    cx.notify();
                },
            ),
        ];
        Self {
            group: None,
            original: Vec::new(),
            picked: Vec::new(),
            people: Vec::new(),
            name,
            handle_input,
            search,
            handle_typed: false,
            setting_handle: false,
            tried: false,
            confirm_archive: false,
            handle: DialogHandle::new(false),
            focus_name: false,
            list: kept_list(),
            _subscriptions: subscriptions,
        }
    }

    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    /// The people the picker offers, from the team's.
    pub fn set_people(&mut self, people: Vec<UserProfile>, cx: &mut Context<Self>) {
        self.people = people;
        cx.notify();
    }

    /// Opens the editor for a new group, or for `group` with its `members`.
    pub fn open(
        &mut self,
        group: Option<Group>,
        members: Vec<UserProfile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (name, handle) = group
            .as_ref()
            .map(|group| (group.display_name.clone(), group.name.clone()))
            .unwrap_or_default();
        self.handle_typed = group.is_some();
        self.setting_handle = true;
        self.name.set_text(name, window, cx);
        self.handle_input.set_text(handle, window, cx);
        self.setting_handle = false;
        self.search.set_text("", window, cx);
        self.list = kept_list();
        self.original = members
            .iter()
            .map(|person| person.user_id.to_string())
            .collect();
        self.picked = members;
        self.group = group;
        self.tried = false;
        self.confirm_archive = false;
        self.handle.open(window, cx);
        self.focus_name = true;
        cx.notify();
    }

    fn matches(&self, cx: &App) -> Vec<UserProfile> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut found: Vec<UserProfile> = self
            .people
            .iter()
            .filter(|person| {
                query.is_empty()
                    || person.display_name.to_lowercase().contains(&query)
                    || person.username.to_lowercase().contains(&query)
            })
            .cloned()
            .collect();
        // People picked from outside the team still show, at the top.
        for person in self.picked.iter().rev() {
            if !found.iter().any(|found| found.user_id == person.user_id)
                && (query.is_empty()
                    || person.display_name.to_lowercase().contains(&query)
                    || person.username.to_lowercase().contains(&query))
            {
                found.insert(0, person.clone());
            }
        }
        found
    }

    fn is_picked(&self, user_id: &str) -> bool {
        self.picked
            .iter()
            .any(|person| person.user_id.as_ref() == user_id)
    }

    fn toggle(&mut self, person: UserProfile, cx: &mut Context<Self>) {
        match self
            .picked
            .iter()
            .position(|picked| picked.user_id == person.user_id)
        {
            Some(index) => {
                self.picked.remove(index);
            }
            None => self.picked.push(person),
        }
        cx.notify();
    }

    fn name_problem(&self, cx: &App) -> Option<SharedString> {
        let name = self.name.typed(cx);
        if name.is_empty() {
            Some(t!("group-editor-name-empty"))
        } else if name.chars().count() > MAX_NAME {
            Some(t!("group-editor-too-long", max = MAX_NAME))
        } else {
            None
        }
    }

    fn handle_problem(&self, cx: &App) -> Option<SharedString> {
        let handle = self.handle_input.typed(cx);
        let group_id = self.group.as_ref().map(|group| group.id.as_str());
        handle_problem(&handle, group_id, UserGroups::read(cx))
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nobody = self.picked.is_empty();
        if self.name_problem(cx).is_some() || self.handle_problem(cx).is_some() || nobody {
            self.tried = true;
            cx.notify();
            return;
        }
        let display_name = self.name.typed(cx);
        let name = self.handle_input.typed(cx);
        let picked: Vec<String> = self
            .picked
            .iter()
            .map(|person| person.user_id.to_string())
            .collect();
        let changes = match &self.group {
            None => vec![GroupChange::Create {
                name,
                display_name,
                user_ids: picked,
            }],
            Some(group) => {
                let mut changes = Vec::new();
                if group.name != name || group.display_name != display_name {
                    changes.push(GroupChange::Rename {
                        group_id: group.id.clone(),
                        name,
                        display_name,
                    });
                }
                let added: Vec<String> = picked
                    .iter()
                    .filter(|id| !self.original.contains(id))
                    .cloned()
                    .collect();
                let removed: Vec<String> = self
                    .original
                    .iter()
                    .filter(|id| !picked.contains(id))
                    .cloned()
                    .collect();
                if !added.is_empty() {
                    changes.push(GroupChange::AddMembers {
                        group_id: group.id.clone(),
                        user_ids: added,
                    });
                }
                if !removed.is_empty() {
                    changes.push(GroupChange::RemoveMembers {
                        group_id: group.id.clone(),
                        user_ids: removed,
                    });
                }
                changes
            }
        };
        self.handle.close(window, cx);
        for change in changes {
            cx.emit(Request::ChangeGroup(change));
        }
    }

    fn archive(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = &self.group else {
            return;
        };
        if !self.confirm_archive {
            self.confirm_archive = true;
            cx.notify();
            return;
        }
        let group_id = group.id.clone();
        self.handle.close(window, cx);
        cx.emit(Request::ChangeGroup(GroupChange::Archive { group_id }));
    }

    /// `person`'s row, `height` or more.
    fn person_row(
        &self,
        person: &UserProfile,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = UiTheme::read(cx).clone();
        let username = person.username.clone();
        let checked = self.is_picked(&person.user_id);
        let (clicked, ticked) = (person.clone(), person.clone());
        style::row(&theme, 3.)
            .id(id!("group-editor.{username}"))
            .role(gpui_kit::Role::Button)
            .aria_label(person.display_name.clone())
            .min_h(height)
            .px(theme.space(2.))
            .mx(theme.space(-2.))
            .pressable(&theme)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(clicked.clone(), cx)))
            .child(
                div()
                    .id(id!("group-editor.{username}.tick"))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        Checkbox::new(id!("group-editor.{username}.checkbox"))
                            .checked(checked)
                            .aria_label(person.display_name.clone())
                            .on_change(
                                cx.listener(move |this, _, _, cx| this.toggle(ticked.clone(), cx)),
                            ),
                    ),
            )
            .child(div().flex_shrink_0().child(crate::avatars::small(
                id!("group-editor.{username}.avatar"),
                &person.display_name,
                &person.user_id,
                cx,
            )))
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(scaled(&theme, 180.))
                    .truncate()
                    .text(style::UI, theme.colors.foreground, &theme)
                    .child(person.display_name.clone()),
            )
            .child(one_line(format!("@{username}")).muted(&theme))
    }
}

impl Render for GroupEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if std::mem::take(&mut self.focus_name) {
            self.name.focus_soon(window, cx);
        }
        let editing = self.group.is_some();
        let description = if self.confirm_archive {
            t!("group-editor-archive-hint")
        } else {
            t!("group-editor-description")
        };
        let title = match &self.group {
            Some(group) => t!("group-editor-edit-title", name = group.display_name.clone()),
            None => t!("group-editor-create-title"),
        };
        let handle_now = self.handle_input.typed(cx);
        let name_field = Field::new("group-editor.name", &self.name).label(t!("group-editor-name"));
        let name_field = match self.name_problem(cx).filter(|_| self.tried) {
            Some(problem) => name_field.error(problem),
            None => name_field,
        };
        let handle_field =
            Field::new("group-editor.handle", &self.handle_input).label(t!("group-editor-handle"));
        let handle_field = match self
            .handle_problem(cx)
            .filter(|_| self.tried || self.handle_typed)
        {
            Some(problem) if !handle_now.is_empty() || self.tried => handle_field.error(problem),
            _ => handle_field.description(t!("group-editor-handle-hint", handle = handle_now)),
        };
        let tags: Vec<_> = self
            .picked
            .iter()
            .map(|person| {
                let removed = person.clone();
                Tag::new(
                    id!("group-editor.picked.{}", person.username),
                    person.display_name.clone(),
                )
                .on_remove(cx.listener(move |this, _, _, cx| this.toggle(removed.clone(), cx)))
                .into_any_element()
            })
            .collect();
        let matches = self.matches(cx);
        let shown = matches.len();
        let list = list_for(&self.list, self.search.typed(cx), shown);
        let height = scaled(&theme, metrics::ROW_HEIGHT + 4.);
        let max_h = height * 5.;
        let height = row_height(height, shown, max_h, px(0.));
        let row = cx.processor(move |this: &mut Self, index: usize, _, cx| {
            let row = this.person_row(matches.get(index)?, height, cx);
            let row = row.aria_position_in_set(index + 1).aria_size_of_set(shown);
            Some(row.into_any_element())
        });
        let nobody = self.tried && self.picked.is_empty();
        col(&theme, 4.)
            .child(crate::style::heading(
                &theme,
                "group-editor",
                title,
                description,
                cx,
            ))
            .child(name_field)
            .child(handle_field)
            .child(
                col(&theme, 2.)
                    .child(
                        div()
                            .text(style::UI, theme.colors.foreground, &theme)
                            .child(t!("group-editor-people", count = self.picked.len())),
                    )
                    .when(!tags.is_empty(), |column| {
                        column.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(theme.space(1.5))
                                .children(tags),
                        )
                    })
                    .child(Input::new(&self.search).aria_label(t!("directory-search-people")))
                    .when(nobody, |column| {
                        column.child(
                            div()
                                .text(style::META, theme.colors.destructive, &theme)
                                .child(t!("group-editor-nobody")),
                        )
                    })
                    .child(short_list("group-editor.people", &list, max_h, px(0.), row)),
            )
            .child(
                style::row(&theme, 2.)
                    .when(editing, |footer| {
                        footer.child(
                            Button::new("group-editor.archive")
                                .variant(ButtonVariant::Destructive)
                                .label(if self.confirm_archive {
                                    t!("group-editor-archive-confirm")
                                } else {
                                    t!("group-editor-archive")
                                })
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.archive(window, cx)),
                                ),
                        )
                    })
                    .child(div().flex_1())
                    .child(cancel(
                        "group-editor.cancel",
                        t!("group-editor-cancel"),
                        &self.handle,
                    ))
                    .child(
                        primary(
                            "group-editor.save",
                            if editing {
                                t!("group-editor-save")
                            } else {
                                t!("group-editor-create")
                            },
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(name: &str, display: &str) -> Group {
        Group {
            id: format!("{name}-id"),
            name: name.into(),
            display_name: display.into(),
            allow_reference: true,
            member_count: 4,
            ..Group::default()
        }
    }

    #[test]
    fn groups_match_by_handle_first_then_by_name() {
        let groups = [
            group("oncall", "On-call"),
            group("design-team", "Design team"),
            group("developers", "Developers"),
        ];
        let values = |query: &str| {
            suggestions(&groups, query, 8)
                .into_iter()
                .map(|s| s.value.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(values("de"), ["@design-team", "@developers"]);
        assert_eq!(values("call"), ["@oncall"]);
        assert_eq!(values("team"), ["@design-team"]);
        assert!(values("zzz").is_empty());
        assert_eq!(suggestions(&groups, "", 2).len(), 2);
    }

    /// How many things of a row that end in `suffix` a frame builds.
    fn built<V: Render>(
        view: &Entity<V>,
        prefix: &str,
        suffix: &str,
        cx: &mut gpui_kit::VisualTestContext,
    ) -> usize {
        use gpui_kit::test::TestQueryExt as _;
        for _ in 0..2 {
            view.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        cx.update(|window, _| {
            let elements = window.elements().into_iter();
            let of_rows = elements.filter(|element| {
                matches!(element.path().last(), Some(gpui_kit::ElementId::Name(name))
                    if name.starts_with(prefix) && name.ends_with(suffix))
            });
            of_rows.count()
        })
    }

    /// A thousand groups, or people for one, cost a frame what is in sight.
    #[gpui_kit::test]
    fn long_lists_build_only_the_rows_in_sight(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::init_for_tests);
        let groups: Vec<_> = (0..1000)
            .map(|index| Group {
                source: "custom".into(),
                ..group(&format!("g{index}"), "Group")
            })
            .collect();
        cx.update(|cx| UserGroups::set(&groups, Vec::new().into(), cx));
        let (view, cx) = cx.add_window_view(UserGroupsView::new);
        view.update_in(cx, |view, window, cx| view.open(window, cx));
        assert_eq!(built(&view, "user-groups.g", ".membership", cx), 10);

        let people = (0..1000).map(|index| UserProfile {
            user_id: format!("id{index}").into(),
            username: format!("p{index}").into(),
            display_name: "Person".into(),
            ..Default::default()
        });
        let people = people.collect();
        let (view, cx) = cx.add_window_view(GroupEditorView::new);
        view.update_in(cx, |view, window, cx| {
            view.open(None, Vec::new(), window, cx);
        });
        assert_eq!(built(&view, "group-editor.p", ".checkbox", cx), 0);
        view.update(cx, |view, cx| view.set_people(people, cx));
        assert_eq!(built(&view, "group-editor.p", ".checkbox", cx), 7);
        // People who load once the dialog shows are at their top.
        let top = view.read_with(cx, |view, _| view.list.borrow().1.logical_scroll_top());
        assert_eq!(top.item_ix, 0);
    }
}
