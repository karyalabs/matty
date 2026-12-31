//! Switching teams (#89): the rail, Cmd/Ctrl+Alt+Up/Down and 1…9, and any
//! channel of another team (a notification, a link, history, a draft)
//! show that team's sidebar, Threads view, unreads and mentions. Each
//! team reopens where the user last was in it.

use gpui_kit::{Context, SharedString, Window};

use super::MainWindow;
use crate::sidebar::{DRAFTS_ID, THREADS_ID};

impl MainWindow {
    /// The team on screen: sync's pick with an account, the rail's in the
    /// preview.
    pub(super) fn current_team(&self, cx: &gpui_kit::App) -> Option<SharedString> {
        match &self.live {
            Some(live) => live.team().map(SharedString::from),
            None => self.teams_model.read(cx).current().cloned(),
        }
    }

    /// The rail, a shortcut or the menu picked `team`: shows it where the
    /// user last was in it, or at its town square the first time.
    pub(super) fn switch_team(
        &mut self,
        team: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.show_team(team.clone(), window, cx) {
            let place = self.team_places.get(&team).cloned();
            self.arrive_in_team(place, window, cx);
        }
    }

    /// The `n`th team on the rail, from Cmd/Ctrl+Alt+1…9.
    fn switch_team_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let team = self
            .teams_model
            .read(cx)
            .teams()
            .get(index)
            .map(|team| team.id.clone());
        if let Some(team) = team {
            self.switch_team(team, window, cx);
        }
    }

    /// Cmd/Ctrl+Alt+Up/Down: the team above or below on the rail, wrapping
    /// around as Mattermost does.
    fn step_team(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let teams: Vec<SharedString> = self
            .teams_model
            .read(cx)
            .teams()
            .iter()
            .map(|team| team.id.clone())
            .collect();
        if teams.len() < 2 {
            return;
        }
        let current = self.current_team(cx);
        let at = teams
            .iter()
            .position(|team| Some(team) == current.as_ref())
            .unwrap_or(0);
        let next = if down {
            (at + 1) % teams.len()
        } else {
            (at + teams.len() - 1) % teams.len()
        };
        self.switch_team(teams[next].clone(), window, cx);
    }

    /// Shows the team holding `channel_id` when it is not the one on
    /// screen, before the channel opens: a notification, a link, history
    /// or a draft may name any team's channel.
    pub(super) fn show_team_of(
        &mut self,
        channel_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let team: Option<SharedString> = match &self.live {
            Some(live) => live.team_of(channel_id).map(SharedString::from),
            None if crate::preview::enabled() => crate::preview::team_of(channel_id),
            None => None,
        };
        if let Some(team) = team
            && Some(&team) != self.current_team(cx).as_ref()
        {
            self.show_team(team, window, cx);
        }
    }

    /// Where the user is in the team on screen: a channel, Threads or
    /// Drafts, by its sidebar id.
    pub(super) fn place(&self) -> Option<SharedString> {
        if self.threads_open {
            Some(THREADS_ID.into())
        } else if self.drafts_open {
            Some(DRAFTS_ID.into())
        } else {
            self.selected_channel.clone()
        }
    }

    /// Puts `team` on screen without opening anything in it: its sidebar,
    /// name, Threads list and badges. The right pane closes, as what it
    /// held belongs to the last team. `false` when `team` is already shown
    /// or not one of the user's.
    pub(super) fn show_team(
        &mut self,
        team: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let current = self.current_team(cx);
        if current.as_ref() == Some(&team) {
            return false;
        }
        let place = self.place();
        // Another team's channels are not this one's for `~`.
        cx.set_global(crate::channel::OtherChannels::default());
        self.others_asked = None;
        if let Some(live) = self.live.as_mut() {
            let Some(mut update) = live.switch_team(&team) else {
                return false;
            };
            if let Some((teams, current)) = update.teams.take() {
                self.teams_model
                    .update(cx, |rail, cx| rail.set_teams(teams, current, cx));
            }
            self.apply_update(update, window, cx);
        } else if crate::preview::enabled()
            && let Some(name) = self
                .teams_model
                .read(cx)
                .team(&team)
                .map(|t| t.name.clone())
        {
            self.teams_model
                .update(cx, |rail, cx| rail.set_current(Some(team.clone()), cx));
            self.browse
                .update(cx, |browse, cx| browse.set_team_name(name.clone(), cx));
            let model = self.sidebar.update(cx, |sidebar, cx| {
                let mut model = crate::preview::team_sidebar(&team);
                model.selected = None;
                sidebar.set_team_name(name, cx);
                sidebar.set_model(model, cx);
                sidebar.model().clone()
            });
            self.switcher
                .update(cx, |switcher, cx| switcher.set_model(&model, cx));
        } else {
            return false;
        }
        if let (Some(old), Some(place)) = (current, place) {
            self.team_places.insert(old, place);
        }
        if self.right_pane_open {
            self.leave_thread();
            self.right_pane_open = false;
        }
        self.right_pane.update(cx, |pane, _| pane.forget_filters());
        tracing::debug!(team = %team, "switched team");
        cx.notify();
        true
    }

    /// Opens `place` in the team just shown when it is still there, else
    /// its town square, else its first channel; with none, the channel
    /// view empties.
    fn arrive_in_team(
        &mut self,
        place: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut rows: Vec<crate::sidebar::ChannelRow> =
            self.sidebar.read(cx).model().rows().cloned().collect();
        // A direct message past the sidebar's limit is still a place to
        // come back to.
        if let Some(place) = &place
            && !rows.iter().any(|row| &row.id == place)
            && let Some(row) = self.live.as_ref().and_then(|live| live.row(place))
        {
            rows.push(row);
        }
        match arrival(place, &rows) {
            Arrival::Threads => self.show_threads(cx),
            Arrival::Drafts => self.show_drafts(cx),
            Arrival::Channel(id) => self.open_channel(id, window, cx),
            Arrival::Nothing => self.show_nothing(window, cx),
        }
    }

    fn show_nothing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.threads_open = false;
        self.drafts_open = false;
        self.selected_channel = None;
        self.channel
            .update(cx, |view, cx| view.set_model(None, window, cx));
    }

    /// The first sidebar from a server came with nothing open, as at launch
    /// or after signing in: the team opens where the user last was in it,
    /// even before Matty closed ([`Self::recall_places`]), else at its town square or first channel, so the window
    /// does not sit empty while connected.
    pub(super) fn open_first_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_channel.is_some() || self.live.is_none() {
            return;
        }
        if !self.threads_open && !self.drafts_open {
            let place = self
                .teams_model
                .read(cx)
                .current()
                .and_then(|team| self.team_places.get(team).cloned());
            self.arrive_in_team(place, window, cx);
        }
        // Threads or Drafts can reopen before sync sends the team's rows.
        // Once they arrive, load the channel a panel will return to, without
        // visiting it or consuming its unread mark.
        if (self.threads_open || self.drafts_open)
            && !self.sidebar.read(cx).model().categories.is_empty()
            && let Some(live) = &self.live
        {
            let settings = crate::settings::get(cx);
            let saved = settings.opens_on.get(&self.shown_server(cx));
            if let Some(row) = saved
                .and_then(|id| live.row(id))
                .or_else(|| default_channel(&live.directory()).and_then(|id| live.row(&id)))
            {
                self.kept_unread =
                    (row.unread || row.mentions > 0 || settings.keeps_unread(&row.id))
                        .then(|| row.id.clone());
                self.selected_channel = Some(row.id.clone());
                self.load_live_channel(row, window, cx);
            }
        }
    }

    /// Notes where the user is, for this team when they come back to it
    /// and for the next launch, which opens on this team and place and
    /// fetches the channel's posts with the account
    /// ([`matty_sync::Command::Prefetch`]).
    pub(super) fn remember_place(&mut self, cx: &mut Context<Self>) {
        let (Some(team), Some(place)) = (self.current_team(cx), self.place()) else {
            return;
        };
        self.team_places.insert(team.clone(), place.clone());
        if self.live.is_none() || crate::demo() || crate::preview::enabled() {
            return;
        }
        let key = self.shown_server(cx);
        if key.is_empty() {
            return;
        }
        let channel = self.selected_channel.clone();
        self.settings.update(cx, |settings, cx| {
            settings.note(cx, |s| {
                if let Some(channel) = channel {
                    s.opens_on.insert(key.clone(), channel.to_string());
                }
                let last = s.last_places.entry(key).or_default();
                last.team = team.to_string();
                last.places.insert(team.to_string(), place.to_string());
            })
        });
    }

    /// Brings back where the user last was on `server` (its data key), so
    /// its first sidebar opens there rather than at a town square.
    pub(super) fn recall_places(
        &mut self,
        server: &str,
        live: &mut crate::live::Live,
        cx: &gpui_kit::App,
    ) {
        let Some(last) = crate::settings::get(cx).last_places.get(server) else {
            return;
        };
        if !last.team.is_empty() {
            live.open_on_team(last.team.clone());
        }
        for (team, place) in &last.places {
            self.team_places
                .entry(team.clone().into())
                .or_insert_with(|| place.clone().into());
        }
    }

    /// Sync's teams changed: the rail follows. When the team on screen is
    /// gone (the user left it or was removed), the window moves on to the
    /// team sync shows instead.
    pub(super) fn show_rail_teams(
        &mut self,
        teams: Vec<crate::teams::Team>,
        current: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.teams_model.read(cx).current().cloned();
        let gone = before
            .as_ref()
            .is_some_and(|before| !teams.iter().any(|team| &team.id == before));
        self.teams_model
            .update(cx, |rail, cx| rail.set_teams(teams, current.clone(), cx));
        let somewhere = self.selected_channel.is_some() || self.threads_open || self.drafts_open;
        if gone && somewhere && current.is_some() && current != before {
            if self.right_pane_open {
                self.leave_thread();
                self.right_pane_open = false;
            }
            self.right_pane.update(cx, |pane, _| pane.forget_filters());
            // The sidebar still holds the gone team's rows here; it fills
            // with the new team's later in this update, and opening the
            // first channel then picks one of those (matty#948).
            self.show_nothing(window, cx);
        }
    }

    /// Cmd/Ctrl+Alt+Up/Down and 1…9, on the window's root.
    pub(super) fn on_team_actions(root: gpui_kit::Div, cx: &mut Context<Self>) -> gpui_kit::Div {
        use crate::actions::*;
        use gpui_kit::InteractiveElement as _;
        macro_rules! switch {
            ($root:expr, $($action:ident => $index:literal),*) => {
                $root$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                    this.switch_team_at($index, window, cx)
                })))*
            };
        }
        let root = root
            .on_action(
                cx.listener(|this, _: &PreviousTeam, window, cx| this.step_team(false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &NextTeam, window, cx| this.step_team(true, window, cx)),
            );
        switch!(
            root,
            SwitchTeam1 => 0,
            SwitchTeam2 => 1,
            SwitchTeam3 => 2,
            SwitchTeam4 => 3,
            SwitchTeam5 => 4,
            SwitchTeam6 => 5,
            SwitchTeam7 => 6,
            SwitchTeam8 => 7,
            SwitchTeam9 => 8
        )
    }
}

/// Where arriving in a team lands.
#[derive(Debug, PartialEq, Eq)]
enum Arrival {
    Threads,
    Drafts,
    Channel(SharedString),
    Nothing,
}

/// Where arriving in a team with `rows` lands: `place`, where the user
/// last was in it, while it is still there; else its default channel.
fn arrival(place: Option<SharedString>, rows: &[crate::sidebar::ChannelRow]) -> Arrival {
    match place {
        Some(place) if place.as_ref() == THREADS_ID => Arrival::Threads,
        Some(place) if place.as_ref() == DRAFTS_ID => Arrival::Drafts,
        Some(place) if rows.iter().any(|row| row.id == place) => Arrival::Channel(place),
        _ => default_channel(rows).map_or(Arrival::Nothing, Arrival::Channel),
    }
}

/// The channel a team opens on the first time: its town square, as in
/// Mattermost, else its first channel, else its first conversation.
fn default_channel(rows: &[crate::sidebar::ChannelRow]) -> Option<SharedString> {
    let town_square = |row: &&crate::sidebar::ChannelRow| {
        row.handle.as_deref() == Some("town-square")
            || row.name.as_ref() == "town-square"
            || row.name.as_ref() == "Town Square" // i18n-ignore: the server's name for it
    };
    let channel = |row: &&crate::sidebar::ChannelRow| !row.kind.is_direct();
    rows.iter()
        .find(town_square)
        .or_else(|| rows.iter().find(channel))
        .or_else(|| rows.first())
        .map(|row| row.id.clone())
}

#[cfg(test)]
mod tests {
    use super::{Arrival, arrival, default_channel};
    use crate::main_window::switch_tests::{account, launch_over};
    use crate::sidebar::{ChannelKind, ChannelRow, Presence};

    /// After sign-in the team opens where the user last was in it, while
    /// that channel is still there, else at its default channel; a team
    /// with nothing leaves the view empty.
    #[test]
    fn arriving_opens_the_last_place_or_the_default_channel() {
        let design = ChannelRow::new("c1", "Design", ChannelKind::Public);
        let mut town = ChannelRow::new("c2", "Town Square", ChannelKind::Public);
        town.handle = Some("town-square".into());
        let rows = vec![design, town];
        assert_eq!(arrival(None, &rows), Arrival::Channel("c2".into()));
        assert_eq!(
            arrival(Some("c1".into()), &rows),
            Arrival::Channel("c1".into())
        );
        assert_eq!(
            arrival(Some("gone".into()), &rows),
            Arrival::Channel("c2".into())
        );
        assert_eq!(
            arrival(Some(super::THREADS_ID.into()), &rows),
            Arrival::Threads
        );
        assert_eq!(arrival(None, &[]), Arrival::Nothing);
    }

    #[test]
    fn a_team_opens_first_at_its_town_square() {
        let dm = ChannelRow::new(
            "dm",
            "Ana",
            ChannelKind::Direct {
                presence: Presence::Online,
            },
        );
        let design = ChannelRow::new("c1", "Design", ChannelKind::Public);
        let mut town = ChannelRow::new("c2", "Town Square", ChannelKind::Public);
        town.handle = Some("town-square".into());
        let rows = vec![dm.clone(), design.clone(), town];
        assert_eq!(default_channel(&rows).as_deref(), Some("c2"));
        let rows = vec![dm.clone(), design];
        assert_eq!(default_channel(&rows).as_deref(), Some("c1"));
        assert_eq!(default_channel(&[dm]).as_deref(), Some("dm"));
        assert_eq!(default_channel(&[]), None);
    }

    /// A server signed in to at one address makes its invite links with
    /// another, its Site URL. Another server on that host stays refused.
    #[gpui_kit::test]
    fn an_invite_link_with_the_servers_site_url_joins(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestQueryExt as _;
        let settings = crate::settings::Settings {
            account: Some(account()),
            servers: vec![account()],
            ..Default::default()
        };
        let config = [("Version", "10.5.0"), ("SiteURL", "http://localhost:8065")];
        let config = config.map(|(key, value)| (key.to_owned(), value.into()));
        let server =
            matty_api::ServerCapabilities::from_old_format(&config.into(), &Default::default());
        let config = matty_sync::ChangeSet::Config(std::sync::Arc::new(server.unwrap()));
        let (view, cx) = launch(settings, cx);
        let mut stays_open_after = |link: &str| {
            view.update_in(cx, |main, window, cx| {
                main.apply(&config, window, cx);
                main.join_team(window, cx);
                // With no team to pick, typing goes to the invite link.
                let none = matty_sync::ChangeSet::JoinableTeams([].into());
                main.apply(&none, window, cx);
            });
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.simulate_input(link);
            cx.simulate_keystrokes("enter");
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                let mut controls = window.elements().into_iter();
                controls.any(|control| control.label() == Some("Paste an invite link"))
            })
        };
        assert!(stays_open_after(
            "http://localhost:9000/signup_user_complete/?id=abc123"
        ));
        assert!(!stays_open_after(
            "http://localhost:8065/signup_user_complete/?id=abc123"
        ));
    }

    /// A main window over an account's cache, as at launch, with what sync
    /// first sends of a server with two teams.
    fn launch(
        settings: crate::settings::Settings,
        cx: &mut gpui_kit::TestAppContext,
    ) -> (
        gpui_kit::Entity<super::MainWindow>,
        &mut gpui_kit::VisualTestContext,
    ) {
        use crate::live::tests::{change, channel, section};

        let first = vec![channel("town", "O", 0, 0), channel("general", "O", 1, 1)];
        let second = vec![channel("lobby", "O", 0, 0), channel("design", "O", 0, 0)];
        let changes = [
            change::unreads(&["t1", "t2"]),
            change::sidebar("t1", [section("c1", first)]),
            change::sidebar("t2", [section("c2", second)]),
        ];
        let (view, sender, _, cx) = launch_over(Some(settings), &changes, cx);
        // The window goes on listening to sync.
        std::mem::forget(sender);
        (view, cx)
    }

    /// Where the window is: the team, and the place in it.
    fn at(
        view: &gpui_kit::Entity<super::MainWindow>,
        cx: &mut gpui_kit::VisualTestContext,
    ) -> (String, String) {
        view.update(cx, |this, cx| {
            (
                this.current_team(cx).unwrap_or_default().to_string(),
                this.place().unwrap_or_default().to_string(),
            )
        })
    }

    fn saved(
        view: &gpui_kit::Entity<super::MainWindow>,
        cx: &mut gpui_kit::VisualTestContext,
    ) -> crate::settings::Settings {
        view.update(cx, |_, cx| crate::settings::get(cx).clone())
    }

    fn signed_in() -> crate::settings::Settings {
        crate::settings::Settings {
            account: Some(account()),
            ..Default::default()
        }
    }

    /// The next launch opens on the team and channel on screen when Matty
    /// closed, and each other team where the user last was in it.
    #[gpui_kit::test]
    fn a_launch_opens_where_the_user_left_off(cx: &mut gpui_kit::TestAppContext) {
        let (view, window) = launch(signed_in(), cx);
        assert_eq!(at(&view, window), ("t1".into(), "town".into()));
        view.update_in(window, |this, window, cx| {
            this.open_channel("general".into(), window, cx);
            this.switch_team("t2".into(), window, cx);
            this.open_channel("design".into(), window, cx);
        });
        let left = saved(&view, window);
        let key = account().data_key();
        // Its posts are fetched with the account, before the sidebar.
        assert_eq!(left.opens_on.get(&key).map(String::as_str), Some("design"));

        let (view, window) = launch(left, cx);
        assert_eq!(at(&view, window), ("t2".into(), "design".into()));
        view.update_in(window, |this, window, cx| {
            this.switch_team("t1".into(), window, cx)
        });
        assert_eq!(at(&view, window), ("t1".into(), "general".into()));
    }

    /// The channel a launch opens on keeps no unread mark in the sidebar
    /// (#2373), also when the server then has newer messages than the cache.
    #[gpui_kit::test]
    fn the_channel_a_launch_opens_on_is_read(cx: &mut gpui_kit::TestAppContext) {
        use crate::live::tests::{change, channel, section, written};

        let (view, window) = launch(signed_in(), cx);
        view.update_in(window, |this, window, cx| {
            this.open_channel("general".into(), window, cx);
        });
        let left = saved(&view, window);

        // Its row starts out unread, as in the cache.
        let (view, window) = launch(left, cx);
        assert_eq!(at(&view, window), ("t1".into(), "general".into()));
        let unread = |window: &mut gpui_kit::VisualTestContext| {
            view.read_with(window, |this, cx| {
                this.sidebar.read(cx).is_unread("general")
            })
        };
        assert!(!unread(window));

        view.update_in(window, |this, window, cx| {
            let rows = vec![channel("town", "O", 0, 0), channel("general", "O", 2, 1)];
            this.apply(&change::sidebar("t1", [section("c1", rows)]), window, cx);
            let post = matty_api::models::Post {
                create_at: 1_700_000_000_000,
                ..written("p1", "general", "ada", "hello")
            };
            this.apply(&change::posts("general", [post]), window, cx);
        });
        window.run_until_parked();
        assert!(unread(window), "the window is behind another one");
        window.update(|window, _| window.activate_window());
        window.run_until_parked();
        assert!(!unread(window));
    }

    /// Threads is a place too; a channel the user has left is not.
    #[gpui_kit::test]
    fn a_launch_opens_threads_again_but_not_a_channel_that_is_gone(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (view, window) = launch(signed_in(), cx);
        view.update_in(window, |this, window, cx| {
            this.open_channel("general".into(), window, cx);
            this.show_threads(cx);
        });
        let mut left = saved(&view, window);
        let (view, window) = launch(left.clone(), cx);
        assert_eq!(at(&view, window), ("t1".into(), super::THREADS_ID.into()));

        view.update_in(window, |this, window, cx| {
            assert_eq!(
                this.sidebar.read(cx).model().selected.as_deref(),
                Some(super::THREADS_ID)
            );
            assert!(this.sidebar.read(cx).is_unread("general"));
            this.search("".into(), window, cx);
            let sidebar = this.sidebar.read(cx);
            assert_eq!(sidebar.model().selected.as_deref(), Some("general"));
            assert!(sidebar.is_unread("general"));
            assert_eq!(this.channel.read(cx).model().unwrap().id, "general");
        });

        let last = left.last_places.get_mut(&account().data_key()).unwrap();
        last.team = "gone".into();
        last.places.insert("t1".into(), "left".into());
        let (view, window) = launch(left, cx);
        assert_eq!(at(&view, window), ("t1".into(), "town".into()));
    }
}
