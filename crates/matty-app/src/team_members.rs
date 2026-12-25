//! Team members (#988): everyone on a team, with search. A click messages
//! someone; a team admin also makes or unmakes admins and removes people.
//! A user group's people (#1057) show the same way, from its `@name`.

use gpui_icons::LucideIcon;
use gpui_kit::{
    AppContext as _, Context, Div, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, Window, div, prelude::FluentBuilder as _,
};

use crate::directory::{KeptList, kept_list, row_height, short_list};
use crate::fields::{FocusSoon as _, TextEntity as _};
use crate::profile::UserProfile;
use crate::right_pane::list_for;
use crate::style::{
    self, TypeStyleExt as _, cancel, col, ghost_icon, ghost_sm, id, metrics, muted_icon, one_line,
    outline, scaled,
};
use crate::t;
use crate::ui::{
    badge::{Badge, BadgeVariant},
    dialog::DialogHandle,
    input::{Input, InputEvent, InputState},
    theme::UiTheme,
};
use matty_sync::Request;

/// One person on the team.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamPerson {
    pub profile: UserProfile,
    pub admin: bool,
    /// The user themself, whom the dialog does not offer to change.
    pub me: bool,
}

/// What the dialog asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TeamMembersEvent {
    Message(Box<UserProfile>),
    /// "Edit group" on a custom user group (#1068), with its people.
    EditGroup {
        group_id: SharedString,
        people: Vec<UserProfile>,
    },
}

pub struct TeamMembersView {
    team_id: SharedString,
    team_name: SharedString,
    manage: bool,
    /// The `@name` and member count when the dialog shows a user group
    /// rather than a team.
    group: Option<(SharedString, i64)>,
    /// The group is a custom one, which people can change.
    editable: bool,
    people: Option<Vec<TeamPerson>>,
    /// Linked groups add and remove the team's members, so the server
    /// refuses to remove anyone else (#958).
    group_synced: bool,
    search: Entity<InputState>,
    handle: DialogHandle,
    focus_search: bool,
    list: KeptList<(SharedString, String)>,
    _subscription: gpui_kit::Subscription,
}

impl EventEmitter<TeamMembersEvent> for TeamMembersView {}
impl EventEmitter<Request> for TeamMembersView {}

impl TeamMembersView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("directory-search-people")));
        let subscription = cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    if let Some(first) = this.matches(cx).first() {
                        let profile = first.profile.clone();
                        this.message(profile, window, cx);
                    }
                } else {
                    cx.notify();
                }
            },
        );
        Self {
            team_id: SharedString::default(),
            team_name: SharedString::default(),
            manage: false,
            group: None,
            editable: false,
            people: None,
            group_synced: false,
            search,
            handle: DialogHandle::new(false),
            focus_search: false,
            list: kept_list(),
            _subscription: subscription,
        }
    }

    /// Says the team's members follow linked groups.
    pub fn set_group_synced(&mut self, group_synced: bool, cx: &mut Context<Self>) {
        self.group_synced = group_synced;
        cx.notify();
    }

    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    /// Opens the dialog for a team; [`Self::set_people`] fills it.
    /// `manage` offers the admin's actions.
    pub fn open(
        &mut self,
        team_id: SharedString,
        team_name: SharedString,
        manage: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.team_id != team_id {
            self.people = None;
        }
        self.team_id = team_id;
        self.team_name = team_name;
        self.manage = manage;
        self.group_synced = false;
        self.group = None;
        self.editable = false;
        self.search.set_text("", window, cx);
        self.list = kept_list();
        self.handle.open(window, cx);
        self.focus_search = true;
        cx.notify();
    }

    /// Opens the dialog for the user group `@name`;
    /// [`Self::set_people`] fills it with the group's id.
    pub fn open_group(
        &mut self,
        group: &matty_api::models::Group,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open(
            group.id.clone().into(),
            group.display_name.clone().into(),
            false,
            window,
            cx,
        );
        self.group = Some((group.name.clone().into(), group.member_count));
        // Custom groups can be changed by people; synced ones (LDAP) can't.
        self.editable = group.source == "custom";
    }

    /// The group's member count, once the server says it.
    pub fn set_group_total(&mut self, group_id: &str, total: i64, cx: &mut Context<Self>) {
        if let Some((_, count)) = self.group.as_mut().filter(|_| self.team_id == group_id) {
            *count = total;
            cx.notify();
        }
    }

    /// The team's people, sorted by name, for the open team.
    pub fn set_people(
        &mut self,
        team_id: &str,
        mut people: Vec<TeamPerson>,
        cx: &mut Context<Self>,
    ) {
        if self.team_id.as_ref() != team_id {
            return;
        }
        people.sort_by_key(|person| person.profile.display_name.to_lowercase());
        self.people = Some(people);
        cx.notify();
    }

    fn matches(&self, cx: &gpui_kit::App) -> Vec<TeamPerson> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        self.people
            .iter()
            .flatten()
            .filter(|person| {
                query.is_empty()
                    || person.profile.display_name.to_lowercase().contains(&query)
                    || person.profile.username.to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    }

    fn message(&mut self, profile: UserProfile, window: &mut Window, cx: &mut Context<Self>) {
        self.handle.close(window, cx);
        cx.emit(TeamMembersEvent::Message(Box::new(profile)));
    }

    /// `person`'s row, `height` or more.
    fn row(&self, person: &TeamPerson, height: Pixels, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = UiTheme::read(cx).clone();
        let profile = &person.profile;
        let username = profile.username.clone();
        let chosen = profile.clone();
        let (team_id, user_id, admin) =
            (self.team_id.clone(), profile.user_id.clone(), person.admin);
        let (remove_team, remove_user) = (team_id.clone(), user_id.clone());
        let actions = self.manage && !person.me;
        let removable = !self.group_synced || profile.tag == Some(crate::profile::AuthorTag::Bot);
        style::row(&theme, 3.)
            .id(id!("team-members.{username}"))
            .role(gpui_kit::Role::Button)
            .aria_label(t!(
                "new-message-person",
                name = profile.display_name.to_string()
            ))
            .min_h(height)
            .px(theme.space(2.))
            .mx(theme.space(-2.))
            .pressable(&theme)
            .on_click(
                cx.listener(move |this, _, window, cx| this.message(chosen.clone(), window, cx)),
            )
            .child(style::with_presence(
                crate::avatars::small(
                    id!("team-members.{username}.avatar"),
                    &profile.display_name,
                    &profile.user_id,
                    cx,
                ),
                24.,
                style::shown_presence(profile.presence, profile.tag),
                theme.colors.popover,
                cx,
            ))
            // The handle gives way first, so the name stays readable.
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(scaled(&theme, 160.))
                    .truncate()
                    .text(style::UI, theme.colors.foreground, &theme)
                    .child(profile.display_name.clone()),
            )
            .child(one_line(format!("@{username}")).muted(&theme))
            .when(person.admin, |row| {
                row.child(
                    Badge::new(t!("pane-admin"))
                        .variant(BadgeVariant::Secondary)
                        .flex_shrink_0()
                        .h(theme.space(4.5))
                        .px(theme.space(1.5))
                        .text_size(theme.text(10.)),
                )
            })
            .child(div().flex_1())
            .when(actions, |row| {
                row.child(
                    div()
                        .id(id!("team-members.{username}.actions"))
                        .flex()
                        .flex_shrink_0()
                        .gap(theme.space(1.))
                        // The buttons act on the person, never also message them.
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            ghost_sm(
                                id!("team-members.{username}.admin"),
                                if admin {
                                    t!("team-members-remove-admin")
                                } else {
                                    t!("team-members-make-admin")
                                },
                            )
                            .on_click(cx.listener(
                                move |_, _, _, cx| {
                                    cx.emit(Request::TeamAdmin {
                                        team_id: team_id.to_string(),
                                        user_id: user_id.to_string(),
                                        admin: !admin,
                                    });
                                },
                            )),
                        )
                        .when(removable, |row| {
                            row.child(
                                ghost_icon(
                                    id!("team-members.{username}.remove"),
                                    t!(
                                        "team-members-remove",
                                        name = profile.display_name.to_string()
                                    ),
                                )
                                .child(muted_icon(LucideIcon::UserMinus, metrics::ICON, &theme))
                                .on_click(cx.listener(
                                    move |_, _, _, cx| {
                                        cx.emit(Request::RemoveFromTeam {
                                            team_id: remove_team.to_string(),
                                            user_id: remove_user.to_string(),
                                        });
                                    },
                                )),
                            )
                        }),
                )
            })
    }
}

impl Render for TeamMembersView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if std::mem::take(&mut self.focus_search) {
            self.search.focus_soon(window, cx);
        }
        let query = self.search.typed(cx);
        let matches = self.matches(cx);
        let shown = matches.len();
        let list = list_for(&self.list, (self.team_id.clone(), query.clone()), shown);
        let empty = match &self.people {
            None => Some(t!("team-settings-loading")),
            Some(_) if shown == 0 => Some(t!("directory-nobody-matches", query = query)),
            Some(_) => None,
        };
        let count = self.people.as_ref().map_or(0, Vec::len);
        let description = match &self.group {
            Some((name, total)) => t!(
                "user-group-description",
                name = name.to_string(),
                count = *total
            ),
            None => t!("team-members-count", count = count),
        };
        let title = if self.group.is_some() {
            self.team_name.clone()
        } else if self.manage {
            t!(
                "team-members-manage-title",
                team = self.team_name.to_string()
            )
        } else {
            t!("team-members-title", team = self.team_name.to_string())
        };
        col(&theme, 4.)
            .child(crate::style::heading(
                &theme,
                "team-members",
                title,
                description,
                cx,
            ))
            .child(Input::new(&self.search).aria_label(t!("directory-search-people")))
            .child(match empty {
                Some(empty) => div()
                    .id("team-members.list")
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
                    short_list("team-members.list", &list, max_h, gap, row)
                }
            })
            .child(
                div()
                    .flex()
                    .gap(theme.space(2.))
                    .when(self.editable && self.people.is_some(), |footer| {
                        footer.child(
                            outline("team-members.edit-group", t!("team-members-edit-group"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let people = this
                                        .people
                                        .iter()
                                        .flatten()
                                        .map(|person| person.profile.clone())
                                        .collect();
                                    this.handle.close(window, cx);
                                    cx.emit(TeamMembersEvent::EditGroup {
                                        group_id: this.team_id.clone(),
                                        people,
                                    });
                                })),
                        )
                    })
                    .child(div().flex_1())
                    .child(cancel(
                        "team-members.close",
                        t!("team-members-close"),
                        &self.handle,
                    )),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::base::Root;
    use gpui_kit::test::TestQueryExt as _;
    use gpui_kit::{ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px, size};

    fn people(count: usize) -> Vec<TeamPerson> {
        let person = |index: usize| TeamPerson {
            profile: UserProfile {
                user_id: format!("id{index}").into(),
                username: format!("p{index:04}").into(),
                display_name: format!("Person {index:04}").into(),
                ..Default::default()
            },
            admin: false,
            me: false,
        };
        (0..count).map(person).collect()
    }

    /// The dialog's body over a team of `count`, as an admin sees it.
    fn opened(
        count: usize,
        cx: &mut TestAppContext,
    ) -> (Entity<TeamMembersView>, &mut VisualTestContext) {
        cx.update(crate::test_support::init);
        let mut view = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let body = cx.new(|cx| {
                let mut body = TeamMembersView::new(window, cx);
                body.open("t1".into(), "Team".into(), true, window, cx);
                body.set_people("t1", people(count), cx);
                body
            });
            view = Some(body.clone());
            Root::new(body, window, cx)
        });
        cx.simulate_resize(size(px(400.), px(600.)));
        cx.update(|window, _| window.activate_window());
        draw(cx);
        (view.unwrap(), cx)
    }

    fn draw(cx: &mut VisualTestContext) {
        for _ in 0..2 {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
    }

    /// The numbers of the people drawn in the last frame, top to bottom.
    fn drawn(cx: &mut VisualTestContext) -> Vec<usize> {
        let mut drawn: Vec<usize> = cx.update(|window, _| {
            let elements = window.elements().into_iter();
            let rows = elements.filter_map(|element| match element.path().last() {
                Some(gpui_kit::ElementId::Name(name)) => {
                    let name = name.strip_prefix("team-members.p")?;
                    name.strip_suffix(".admin")?.parse().ok()
                }
                _ => None,
            });
            rows.collect()
        });
        drawn.sort_unstable();
        drawn
    }

    /// The person whose button has focus, when it shows.
    fn focused(cx: &mut VisualTestContext) -> Option<String> {
        cx.update(|window, _| {
            let mut elements = window.elements().into_iter();
            let element = elements.find(|element| {
                element.visible() && element.try_focused().is_ok_and(|on| on == Some(true))
            })?;
            Some(format!("{:?}", element.path().last()?))
        })
    }

    fn list_height(view: &Entity<TeamMembersView>, cx: &mut VisualTestContext) -> f32 {
        view.read_with(cx, |view, _| {
            f32::from(view.list.borrow().1.viewport_bounds().size.height)
        })
    }

    fn wheel(lines: f32, cx: &mut VisualTestContext) {
        cx.simulate_event(ScrollEvent {
            position: point(px(200.), px(250.)),
            delta: ScrollDelta::Lines(point(0., -lines)),
            ..Default::default()
        });
        draw(cx);
    }

    /// Only the rows in sight are built, so a frame of a team of a
    /// thousand costs what one of twenty does.
    #[gpui_kit::test]
    fn a_big_team_builds_only_the_rows_in_sight(cx: &mut TestAppContext) {
        let (_, cx) = opened(1000, cx);
        assert_eq!(drawn(cx), (0..10).collect::<Vec<_>>());
    }

    /// A list shorter than the dialog's is as tall as its rows.
    #[gpui_kit::test]
    fn a_small_team_takes_the_room_of_its_rows(cx: &mut TestAppContext) {
        let (view, cx) = opened(3, cx);
        assert_eq!(list_height(&view, cx), 3. * 36. + 2. * 2.);
        view.update(cx, |view, cx| view.set_people("t1", people(1000), cx));
        draw(cx);
        assert_eq!(list_height(&view, cx), 280.);
        view.update(cx, |view, cx| view.set_people("t1", people(1), cx));
        draw(cx);
        assert_eq!(list_height(&view, cx), 36.);
    }

    /// People who load or leave keep the place; a search starts at its top,
    /// and so does the dialog opened again.
    #[gpui_kit::test]
    fn the_list_keeps_its_place_until_a_search(cx: &mut TestAppContext) {
        let (view, cx) = opened(100, cx);
        wheel(60., cx);
        let first = drawn(cx)[0];
        assert!(first > 10, "scrolled to {first}");
        view.update(cx, |view, cx| view.set_people("t1", people(300), cx));
        draw(cx);
        assert_eq!(drawn(cx)[0], first);

        view.update_in(cx, |view, window, cx| {
            view.search.set_text("person 02", window, cx);
        });
        draw(cx);
        assert_eq!(drawn(cx)[0], 200);

        wheel(60., cx);
        view.update_in(cx, |view, window, cx| {
            view.handle.close(window, cx);
            view.open("t1".into(), "Team".into(), true, window, cx);
        });
        draw(cx);
        assert_eq!(drawn(cx)[0], 0);
    }

    /// Tab goes from row to row past the ones in sight, and Shift+Tab back.
    #[gpui_kit::test]
    fn tab_walks_the_rows_out_of_sight(cx: &mut TestAppContext) {
        let (_, cx) = opened(30, cx);
        let button = |index: usize| Some(format!("Name(\"team-members.p{index:04}.remove\")"));
        let mut press = |key: &str, until: usize| {
            for _ in 0..70 {
                if focused(cx) == button(until) {
                    return;
                }
                cx.simulate_keystrokes(key);
                draw(cx);
                assert!(focused(cx).is_some(), "what has focus shows");
            }
            panic!("{key} never reached {until}");
        };
        press("tab", 29);
        press("shift-tab", 0);
    }
}
