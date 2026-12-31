//! Keyboard triage (#223): Alt+Shift+Up/Down walk the unread channels of
//! the team on screen, round the end of the list, then its unread threads,
//! and only then the next team with unreads and the next server. While a channel reached that way is open, Escape
//! reads it and moves on to the next unread one. Cmd/Ctrl+Shift+A shows
//! the unread digest.

use gpui_kit::{Context, SharedString, Window};

use super::MainWindow;
use crate::channel::{NextUnread, UnreadPlace};
use crate::right_pane::RightPaneContent;
use crate::sidebar::{Step, THREADS_ID};
use crate::t;

impl MainWindow {
    /// Goes where [`Self::unread_destination`] says; with nothing left to
    /// show but what this walk already reached, starts over in this team.
    pub(super) fn step_unread(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let mut destination = self.unread_destination(step, cx);
        match destination {
            Some(Destination::Channel(id)) => return self.triage_to(id, window, cx),
            Some(Destination::Threads) => return self.triage_to_threads(cx),
            _ => {}
        }
        if let Some(Destination::Team(..)) = destination {
            if self.triage_other_team(step, window, cx) {
                return;
            }
            destination = self.unread_server(step, cx).map(Destination::Server);
        }
        if let Some(Destination::Server(index)) = destination {
            self.switch_server(index, window, cx);
            // A server whose session is gone asks to sign in instead.
            if crate::settings::get(cx).current_server() == Some(index) {
                self.triage_on_load = Some(step);
                return;
            }
        }
        let wrapped = self.sidebar.read(cx).shown().next_unread(step, |_| false);
        if let Some(id) = wrapped {
            self.triage_walk.clear();
            self.triage_to(id, window, cx);
        } else if self.threads_wait(cx) {
            self.triage_to_threads(cx);
        }
    }

    /// Opens Threads on the walk; coming to it a second time starts the
    /// walk over.
    fn triage_to_threads(&mut self, cx: &mut Context<Self>) {
        if self.has_walked(THREADS_ID, cx) {
            self.triage_walk.clear();
        }
        self.walked(THREADS_ID.into(), cx);
        self.show_threads(cx);
    }

    /// Whether this team has unread threads and Threads is not open.
    fn threads_wait(&self, cx: &gpui_kit::App) -> bool {
        let shown = self.sidebar.read(cx).shown();
        shown.unread_threads.max(shown.thread_mentions) > 0 && !self.threads_open
    }

    /// Whether this walk reached `id` in the team on screen.
    fn has_walked(&self, id: &str, cx: &gpui_kit::App) -> bool {
        let team = self.current_team(cx);
        self.triage_walk
            .iter()
            .any(|(in_team, seen)| *in_team == team && seen.as_ref() == id)
    }

    /// Where the next (or previous) unread step goes, in the one order the
    /// shortcut and the end of the channel's Next unread button share
    /// (#2168): the nearest unread channel of this team in that direction,
    /// round the end of the list; its unread threads; the nearest other
    /// team with unreads; the nearest other server with unreads.
    ///
    /// What this walk reached and is still unread (kept unread by hand, or
    /// Threads, which reads nothing by itself) comes last, so it never
    /// keeps the walk from moving on.
    pub(super) fn unread_destination(&self, step: Step, cx: &gpui_kit::App) -> Option<Destination> {
        let shown = self.sidebar.read(cx).shown();
        if let Some(id) = shown.next_unread(step, |id| self.has_walked(id, cx)) {
            return Some(Destination::Channel(id));
        }
        if self.threads_wait(cx) && !self.has_walked(THREADS_ID, cx) {
            return Some(Destination::Threads);
        }
        if let Some(team) = self.unread_team(step, cx) {
            return Some(Destination::Team(team));
        }
        if let Some(index) = self.unread_server(step, cx) {
            return Some(Destination::Server(index));
        }
        shown
            .next_unread(step, |_| false)
            .map(Destination::Channel)
            .or_else(|| self.threads_wait(cx).then_some(Destination::Threads))
    }

    /// Notes that this walk reached `id` in the team on screen.
    fn walked(&mut self, id: SharedString, cx: &gpui_kit::App) {
        let place = (self.current_team(cx), id);
        if !self.triage_walk.contains(&place) {
            self.triage_walk.push(place);
        }
    }

    /// Drops what has been read since the walk reached it, so what comes in
    /// there later counts again.
    fn settle_walk(&mut self, cx: &gpui_kit::App) {
        if self.triage_walk.is_empty() {
            return;
        }
        let team = self.current_team(cx);
        let model = self.sidebar.read(cx).model();
        self.triage_walk.retain(|(in_team, id)| {
            *in_team != team
                || if id.as_ref() == THREADS_ID {
                    model.unread_threads.max(model.thread_mentions) > 0
                } else {
                    model.row(id).is_some_and(|row| row.unread)
                }
        });
    }

    /// Passes [`Self::next_unread_offer`] to the open channel.
    pub(super) fn offer_next_unread(&mut self, cx: &mut Context<Self>) {
        self.settle_walk(cx);
        let next = self.next_unread_offer(cx);
        self.channel
            .update(cx, |view, cx| view.set_next_unread(next, cx));
    }

    /// What the end of the open channel offers as the next unread (#1857,
    /// #2168): where Alt+Shift+Down goes, named. Never the open channel.
    pub(super) fn next_unread_offer(&self, cx: &gpui_kit::App) -> Option<NextUnread> {
        let shown = self.sidebar.read(cx).shown();
        match self.unread_destination(Step::Next, cx)? {
            Destination::Channel(id) => {
                let row = shown.row(&id)?;
                (shown.selected.as_ref() != Some(&id)).then(|| NextUnread {
                    name: row.name.clone(),
                    mentions: row.mentions,
                    place: UnreadPlace::Channel,
                })
            }
            Destination::Threads => Some(NextUnread {
                name: t!("sidebar-threads"),
                mentions: shown.thread_mentions,
                place: UnreadPlace::Channel,
            }),
            Destination::Team(id) => {
                let rail = self.teams_model.read(cx);
                let team = rail.teams().iter().find(|team| team.id == id)?;
                Some(NextUnread {
                    name: team.name.clone(),
                    mentions: team.mentions,
                    place: UnreadPlace::Team,
                })
            }
            Destination::Server(index) => {
                let rail = self.teams_model.read(cx);
                let server = rail.servers().get(index)?;
                Some(NextUnread {
                    name: server.name.clone(),
                    mentions: server.mentions,
                    place: UnreadPlace::Server,
                })
            }
        }
    }

    /// After triage switched servers, once the new server's sidebar is
    /// here: its first (or last) unread channel, in the team it opens on
    /// or the nearest other one.
    pub(super) fn continue_triage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(step) = self.triage_on_load.take() else {
            return;
        };
        let mut shown = self.sidebar.read(cx).shown().into_owned();
        shown.selected = None;
        let first = shown.next_unread(step, |_| false);
        match first {
            Some(id) => self.triage_to(id, window, cx),
            None => {
                self.triage_other_team(step, window, cx);
            }
        }
    }

    /// Opens the first (or last) unread channel of the nearest other team
    /// with unreads; `false` when there is none.
    fn triage_other_team(
        &mut self,
        step: Step,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(team) = self.unread_team(step, cx) else {
            return false;
        };
        if !self.show_team(team, window, cx) {
            return false;
        }
        // The new team's sidebar is here from the cache: start at its
        // first (or last) unread channel.
        let mut shown = self.sidebar.read(cx).shown().into_owned();
        shown.selected = None;
        let first = shown.next_unread(step, |_| false);
        match first {
            Some(id) => {
                self.triage_to(id, window, cx);
                true
            }
            None => false,
        }
    }

    /// The nearest other saved server on the rail, in `step`'s direction,
    /// with an unread channel or a mention.
    fn unread_server(&self, step: Step, cx: &gpui_kit::App) -> Option<usize> {
        let rail = self.teams_model.read(cx);
        let servers = rail.servers();
        let current = servers.get(rail.current_server()?)?.key.clone();
        let key = next_unread_team(
            servers
                .iter()
                .map(|server| (&server.key, server.unread || server.mentions > 0)),
            Some(&current),
            step,
        )?;
        servers.iter().position(|server| server.key == key)
    }

    /// Cmd/Ctrl+Shift+A and the title bar's inbox (#223): the first
    /// unread messages of every unread channel in the team, in the right
    /// pane, channel by channel in sidebar order.
    pub(super) fn show_unreads(&mut self, cx: &mut Context<Self>) {
        let ids = self.sidebar.read(cx).model().digest_ids();
        self.show_listing(RightPaneContent::Unreads(Vec::new()), cx);
        if let Some(live) = self.live.as_mut() {
            live.show_unreads(ids.iter().map(ToString::to_string).collect());
            self.right_pane
                .update(cx, |pane, cx| pane.set_loading(true, cx));
        }
    }

    pub(super) fn triage_to(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.walked(id.clone(), cx);
        self.open_channel(id.clone(), window, cx);
        self.triaging = Some(id);
    }

    /// The nearest other team on the rail, in `step`'s direction and
    /// wrapping round, with an unread the walk can open.
    fn unread_team(&self, step: Step, cx: &gpui_kit::App) -> Option<SharedString> {
        let current = self.current_team(cx);
        let rail = self.teams_model.read(cx);
        next_unread_team(
            rail.teams().iter().map(|team| {
                let unread = team.unread && !self.only_hidden_unread(&team.id, cx);
                (&team.id, unread)
            }),
            current.as_ref(),
            step,
        )
    }

    /// Whether every unread channel of `team` is one the sidebar hides
    /// (#1676), so the walk would open nothing there. `false` when none is
    /// unread: the team's unread threads mark it too.
    fn only_hidden_unread(&self, team: &str, cx: &gpui_kit::App) -> bool {
        let Some(live) = &self.live else {
            return false;
        };
        let sidebar = self.sidebar.read(cx);
        let rows = live.team_rows(team);
        let mut unread = rows
            .iter()
            .filter(|row| row.unread && !row.muted)
            .peekable();
        unread.peek().is_some() && unread.all(|row| sidebar.out_of_sight(row))
    }
}

/// Where an unread step goes: a channel in the team on screen, its
/// Threads, another team, or another server.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Destination {
    Channel(SharedString),
    Threads,
    Team(SharedString),
    Server(usize),
}

/// From `teams` (or servers) in rail order with their unread flags, the
/// nearest one after (or before) `current` that is unread, wrapping round
/// and never `current` itself.
fn next_unread_team<'a>(
    teams: impl Iterator<Item = (&'a SharedString, bool)>,
    current: Option<&SharedString>,
    step: Step,
) -> Option<SharedString> {
    let teams: Vec<(&SharedString, bool)> = teams.collect();
    let at = teams.iter().position(|(id, _)| Some(*id) == current)?;
    let count = teams.len();
    (1..count)
        .map(|offset| match step {
            Step::Next => (at + offset) % count,
            Step::Previous => (at + count - offset) % count,
        })
        .find(|&index| teams[index].1)
        .map(|index| teams[index].0.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With every channel read, a walk that was in Threads already comes
    /// round to it again, and the end of a channel still offers it.
    #[gpui_kit::test]
    fn the_walk_comes_back_to_unread_threads(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::test_support::init);
        let window = cx.add_window(MainWindow::new);
        window
            .update(cx, |main, window, cx| {
                let general = SharedString::from("general");
                main.selected_channel = Some(general.clone());
                main.sidebar.update(cx, |sidebar, cx| {
                    let mut model = crate::preview::sidebar();
                    for row in model.categories.iter_mut().flat_map(|c| &mut c.rows) {
                        row.unread = false;
                        row.mentions = 0;
                    }
                    model.unread_threads = 1;
                    sidebar.set_model(model, cx);
                });
                for _ in 0..2 {
                    main.offer_next_unread(cx);
                    assert_eq!(
                        main.next_unread_offer(cx).map(|next| next.name),
                        Some(t!("sidebar-threads"))
                    );
                    main.step_unread(Step::Next, window, cx);
                    assert!(main.threads_open);
                    // In Threads there is nowhere else to go.
                    assert_eq!(main.unread_destination(Step::Next, cx), None);
                    main.open_channel(general.clone(), window, cx);
                    assert!(!main.threads_open);
                }
            })
            .unwrap();
    }

    /// A team whose only unread channel the user hid has nothing to open:
    /// the walk and the button at the end of a channel go past it.
    #[gpui_kit::test]
    fn the_walk_passes_a_team_with_only_hidden_unreads(cx: &mut gpui_kit::TestAppContext) {
        use crate::live::tests::{change, channel, section, team};
        let unread = |id: &str| matty_model::sidebar::TeamWithUnreads {
            has_unreads: true,
            ..team(id)
        };
        let sidebar = |id: &str, row| change::sidebar(id, [section("c", vec![row])]);
        let first = [
            matty_sync::ChangeSet::Unreads {
                teams: [team("t1"), unread("t2"), unread("t3")].into(),
            },
            sidebar("t1", channel("town", "O", 0, 0)),
            sidebar("t2", channel("noise", "O", 1, 0)),
            sidebar("t3", channel("design", "O", 1, 0)),
        ];
        let (view, _sender, _, cx) =
            crate::main_window::switch_tests::launch_over(None, &first, cx);
        view.update_in(cx, |main, window, cx| {
            main.open_channel("town".into(), window, cx);
            let key = crate::user_notes::hidden_key("noise");
            crate::user_notes::set(&key, crate::user_notes::HIDDEN, cx);
        });
        cx.run_until_parked();
        view.update_in(cx, |main, window, cx| {
            let offer = main.next_unread_offer(cx).map(|next| next.name);
            assert_eq!(offer.as_deref(), Some("Team t3"));
            main.step_unread(Step::Next, window, cx);
            assert_eq!(main.current_team(cx).as_deref(), Some("t3"));
            assert_eq!(main.selected_channel.as_deref(), Some("design"));
        });
    }

    #[test]
    fn triage_moves_to_the_nearest_team_with_unreads() {
        let ids: Vec<SharedString> = ["a", "b", "c", "d"].map(SharedString::from).into();
        let teams = |unread: [bool; 4]| ids.iter().zip(unread).collect::<Vec<_>>();
        let next = |unread, current: &str, step| {
            next_unread_team(teams(unread).into_iter(), Some(&current.into()), step)
                .map(|id| id.to_string())
        };
        assert_eq!(
            next([false, false, true, true], "a", Step::Next).as_deref(),
            Some("c")
        );
        assert_eq!(
            next([false, false, true, true], "a", Step::Previous).as_deref(),
            Some("d")
        );
        // Round the end of the rail.
        assert_eq!(
            next([true, false, false, false], "c", Step::Next).as_deref(),
            Some("a")
        );
        // The team on screen never counts, even when it is unread.
        assert_eq!(next([true, false, false, false], "a", Step::Next), None);
        assert_eq!(next([false; 4], "b", Step::Next), None);
    }
}
