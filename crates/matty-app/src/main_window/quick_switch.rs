//! The quick switcher across teams and servers (#90, #206): as it opens,
//! the window hands it the user's other teams and their channels, the
//! channels opened lately and the other saved servers' channels; picking
//! one from elsewhere switches team or server first.

use crate::window_host::WindowHost as _;
use gpui_kit::{Context, SharedString, Window};

use super::MainWindow;
use crate::switcher::{Elsewhere, FoundPerson, Pick, RECENT, SwitcherEvent, TeamChannels};
use crate::ui::toast::Notice;

/// How many closed conversations the switcher offers again.
const CLOSED_KEPT: usize = 8;

impl MainWindow {
    /// Cmd/Ctrl+K: the switcher, with what it lists beyond the shown team.
    pub(super) fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The welcome says to press this key. Left open, it would lie over the
        // channel picked here.
        let welcome = self.welcome.read(cx).handle.clone();
        welcome.close(window, cx);
        let elsewhere = self.elsewhere(cx);
        self.switcher_follows_sidebar(cx);
        self.switcher.update(cx, |switcher, cx| {
            switcher.set_elsewhere(elsewhere, cx);
            switcher.open(window, cx);
        });
    }

    /// Gives the switcher the sidebar as it is now. The sidebar moves its
    /// selection and clears unread marks by itself, ahead of sync, whose
    /// snapshot then changes nothing and is not passed on.
    pub(super) fn switcher_follows_sidebar(&self, cx: &mut Context<Self>) {
        let model = self.sidebar.read(cx).model();
        if self.switcher.read(cx).model() != model {
            let model = model.clone();
            self.switcher
                .update(cx, |switcher, cx| switcher.set_model(&model, cx));
        }
    }

    pub(super) fn elsewhere(&self, cx: &Context<Self>) -> Elsewhere {
        // Back's history, latest first, each channel once.
        let mut recent: Vec<SharedString> = Vec::new();
        let visited = self.history.get(..=self.history_at).unwrap_or_default();
        for id in visited.iter().rev() {
            if !recent.contains(id) {
                recent.push(id.clone());
                // Ranking skips the selected channel, so keep one spare.
                if recent.len() > RECENT {
                    break;
                }
            }
        }
        let (teams, servers) = match &self.live {
            Some(live) => (live.other_teams(), self.other_server_channels(cx)),
            None if crate::preview::enabled() => {
                let rail = self.teams_model.read(cx);
                let current = rail.current();
                let teams = rail
                    .teams()
                    .iter()
                    .filter(|team| Some(&team.id) != current)
                    .map(|team| TeamChannels {
                        id: team.id.clone(),
                        name: team.name.clone(),
                        rows: crate::preview::team_sidebar(&team.id)
                            .categories
                            .into_iter()
                            .flat_map(|category| category.rows)
                            .collect(),
                    })
                    .collect();
                let shown = rail
                    .current_server()
                    .and_then(|index| rail.servers().get(index))
                    .map(|server| server.key.clone());
                let servers = crate::preview::other_servers()
                    .into_iter()
                    .filter(|server| Some(&server.key) != shown.as_ref())
                    .collect();
                (teams, servers)
            }
            None => Default::default(),
        };
        // Recent threads, named by where they are (#1636).
        let threads = self
            .recent_threads
            .iter()
            .filter_map(|thread| {
                let name = match &self.live {
                    Some(live) => live.row_on_any_team(&thread.channel).0?.name,
                    None => SharedString::default(),
                };
                (!thread.excerpt.is_empty()).then(|| crate::switcher::RecentThread {
                    channel_name: name,
                    ..thread.clone()
                })
            })
            .collect();
        Elsewhere {
            teams,
            recent,
            servers,
            threads,
            closed: self.reopenable(cx),
            can_create: self.team_rights(cx).create(),
            unlisted: self.unlisted_conversations(cx),
            can_find: self.can_find_people(),
        }
    }

    /// Whether a name can be looked up: not offline, and the preview has
    /// people of its own.
    fn can_find_people(&self) -> bool {
        match &self.live {
            Some(live) => !self.connection.is_offline() && !live.is_offline(),
            None => crate::preview::enabled(),
        }
    }

    /// The conversations the sidebar has no room for.
    fn unlisted_conversations(&self, cx: &Context<Self>) -> Vec<crate::sidebar::ChannelRow> {
        let Some(live) = &self.live else {
            return Vec::new();
        };
        let model = self.sidebar.read(cx).model();
        live.unlisted_conversations(&model.rows().map(|row| row.id.as_ref()).collect())
    }

    /// Asks who has the name typed in the switcher. Offline nobody new can
    /// be found.
    fn find_people(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.live.is_none() {
            let people = crate::preview::people_named(name);
            return self.people_found(name, people, cx);
        }
        if self.can_find_people() {
            self.ask_for_people(name, cx);
        } else {
            self.people_found(name, Vec::new(), cx);
        }
    }

    /// Asks for the team's public channels the user is not in, once a team.
    pub(super) fn want_channels(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = &self.live
            && let Some(team) = live.team()
            && self.others_asked.as_deref() != Some(team)
        {
            self.others_asked = Some(team.into());
            live.send(matty_sync::Command::Browse {
                team_id: team.to_string(),
            });
            self.switcher
                .update(cx, |switcher, cx| switcher.await_channels(cx));
        }
    }

    /// The server's answer for the switcher, without the people the user
    /// hid.
    pub(super) fn people_found(
        &mut self,
        name: &str,
        mut people: Vec<FoundPerson>,
        cx: &mut Context<Self>,
    ) {
        people.retain(|person| !crate::hidden_users::hidden(person.id(), cx));
        self.switcher
            .update(cx, |switcher, cx| switcher.people_found(name, people, cx));
        // Their statuses, which come with nothing else on screen.
        let ids: Vec<String> = self.switcher.read(cx).people().map(str::to_owned).collect();
        if !ids.is_empty() {
            self.send(matty_sync::Command::WatchUsers { ids });
        }
    }

    /// The switcher's people follow their presence, as its other rows do
    /// with the sidebar.
    pub(super) fn show_found_presence(&mut self, cx: &mut Context<Self>) {
        let Some(live) = &self.live else { return };
        if self.switcher.read(cx).people().next().is_none() {
            return;
        }
        self.switcher.update(cx, |switcher, cx| {
            switcher.set_presence(|user| live.presence_of(user), cx)
        });
    }

    /// Opens the direct message with a person picked in the switcher, with
    /// the caret in its box: now, or once the server has made it.
    fn message_picked(&mut self, user: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if self.live.is_none() {
            let mut people = crate::preview::others().into_iter();
            if let Some(person) = people.find(|person| person.user_id == user) {
                self.message(&person, window, cx);
                self.focus_composer_in_pane(window, cx);
            }
            return;
        }
        let here = self.direct_channel(&user, cx).is_some();
        self.picked_person = (!here).then(|| user.clone());
        self.open_direct(user, window, cx);
        if here {
            self.focus_composer_in_pane(window, cx);
        }
    }

    /// Opens `channel`, just made or joined, when it is the one last picked in
    /// the switcher, or the direct message with the person last picked there.
    pub(super) fn open_picked(
        &mut self,
        channel: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.picked_channel.as_ref() == Some(channel) {
            self.picked_channel = None;
        } else {
            let person = self
                .live
                .as_ref()
                .and_then(|live| live.row_on_any_team(channel).0?.person);
            if person.is_none() || self.picked_person != person {
                return false;
            }
            self.picked_person = None;
        }
        self.open_in_focused_pane(channel.clone(), window, cx);
        self.focus_composer_in_pane(window, cx);
        true
    }

    /// Direct messages closed this session that are still closed, the
    /// latest first (#1736).
    fn reopenable(&self, cx: &Context<Self>) -> Vec<(SharedString, SharedString)> {
        let model = self.sidebar.read(cx).model();
        let open: std::collections::HashSet<&SharedString> =
            model.rows().filter_map(|row| row.person.as_ref()).collect();
        self.recently_closed
            .iter()
            .rev()
            .filter(|(user, _)| !open.contains(user))
            .cloned()
            .collect()
    }

    /// Keeps the direct messages among `rows` for "Recently closed" in
    /// the switcher (#1736): this session only, at most a few.
    pub(super) fn remember_closed<'a>(
        &mut self,
        rows: impl IntoIterator<Item = &'a crate::sidebar::ChannelRow>,
    ) {
        for row in rows {
            let (crate::sidebar::ChannelKind::Direct { .. }, Some(user)) = (&row.kind, &row.person)
            else {
                continue;
            };
            self.recently_closed.retain(|(other, _)| other != user);
            let name = row.own_name().clone();
            self.recently_closed.push((user.clone(), name));
        }
        crate::settings::keep_newest(&mut self.recently_closed, CLOSED_KEPT);
    }

    /// The copy of a message just sent, for "Send here and to…" (#1737):
    /// posted as text, saying when its files stayed behind.
    pub(super) fn send_also_to(
        &mut self,
        channel: SharedString,
        name: SharedString,
        text: String,
        files: bool,
        cx: &mut Context<Self>,
    ) {
        if text.trim().is_empty() {
            return;
        }
        self.send_from_switcher(channel, name, text, cx);
        if files {
            self.push_error(crate::t!("chan-also-send-no-files").to_string(), cx);
        }
    }

    /// "Send to …" from the quick switcher (#1702): posts `text` in
    /// `channel` and leaves the user where they were, with a notice that
    /// opens it.
    fn send_from_switcher(
        &mut self,
        channel: SharedString,
        name: SharedString,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = &self.live else {
            return;
        };
        if self.connection.is_offline() || live.is_offline() {
            self.push_error(crate::t!("switcher-send-offline").to_string(), cx);
            return;
        }
        if text.chars().count() > live.max_post_size() {
            self.push_error(crate::t!("switcher-send-too-long").to_string(), cx);
            return;
        }
        live.send(crate::send_online::send_command(&channel, text));
        let open = Self::pressed(cx, move |this, window, cx| {
            this.open_in_focused_pane(channel.clone(), window, cx)
        });
        self.show_notice(
            "switcher-sent",
            Notice::new(crate::t!("switcher-sent", name = name.to_string()))
                .action(crate::t!("switcher-sent-open"), open)
                .timeout(std::time::Duration::from_secs(8)),
            cx,
        );
    }

    pub(super) fn on_switcher_event(
        &mut self,
        event: &SwitcherEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SwitcherEvent::Prepare(id) => self.send(matty_sync::Command::Prefetch {
                channel_id: id.to_string(),
            }),
            // Another team's channel shows its team first (`show_channel`);
            // with split view it opens in the focused pane. Either way the
            // caret lands in its composer, as in the official clients: left
            // to the dialog, focus would go back to whatever held it before
            // Cmd+K, often nothing, and Up, Shift+Up and typing would miss.
            SwitcherEvent::Open(id) => {
                self.open_in_focused_pane(id.clone(), window, cx);
                self.focus_composer_in_pane(window, cx);
            }
            SwitcherEvent::Team(team) => self.switch_team(team.clone(), window, cx),
            SwitcherEvent::CreateChannel(name) => self.open_create_channel_named(name, window, cx),
            SwitcherEvent::PopOut(id) => self.pop_out_channel(id.clone(), window, cx),
            SwitcherEvent::OpenInSplit(id) => self.open_in_split(id.clone(), window, cx),
            SwitcherEvent::Message(user) => self.message_picked(user.clone(), window, cx),
            SwitcherEvent::FindPeople(name) => self.find_people(name, cx),
            SwitcherEvent::WantChannels => self.want_channels(cx),
            SwitcherEvent::Join(id) => {
                self.picked_channel = Some(id.clone());
                self.join_channel(id.clone(), window, cx);
            }
            SwitcherEvent::OpenThread { channel, root } => {
                self.open_recent_thread(channel.clone(), root.clone(), window, cx)
            }
            SwitcherEvent::OpenOnServer { server, channel } => {
                self.open_on_server(server, channel.clone(), window, cx);
                self.focus_composer_in_pane(window, cx);
            }
            SwitcherEvent::Search(query) => self.search(query.clone(), window, cx),
            SwitcherEvent::SendTo {
                channel,
                name,
                text,
            } => self.send_from_switcher(channel.clone(), name.clone(), text.to_string(), cx),
            SwitcherEvent::Picked { pick, channel } => {
                self.picked(pick.clone(), channel.clone(), window, cx)
            }
            SwitcherEvent::ForwardToServer {
                post,
                server,
                channel,
            } => self.ask_forward_to_server(
                post.clone(),
                server.clone(),
                channel.clone(),
                window,
                cx,
            ),
            SwitcherEvent::OpenLink(url) => self.open_link(url.clone(), window, cx),
        }
    }

    fn picked(
        &mut self,
        pick: Pick,
        channel: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match pick {
            Pick::Forward(post) => self.ask_forward(post, channel, None, window, cx),
            Pick::MoveThread { post, .. } => self.ask_move_thread(post, channel, window, cx),
            Pick::MoveMine { post, .. } => self.repost_mine(post, channel, None, cx),
            Pick::MoveDraft(from) => self.move_draft(from, channel, window, cx),
            Pick::AddTo(user) => self.add_to_channel(&user, &channel, cx),
            Pick::AlsoSend(from) => {
                let asked = self.also_from.take().and_then(|view| view.upgrade());
                let row = self.sidebar.read(cx).model().row(&channel);
                let name = row.map(|row| row.own_name().clone());
                if let (Some(view), Some(name)) = (asked, name)
                    && view.read(cx).model().is_some_and(|model| model.id == from)
                {
                    crate::popout::in_its_window(&view, window, cx, |window, cx| {
                        view.update(cx, |view, cx| view.send_also(channel, name, window, cx))
                    });
                }
            }
        }
    }

    /// Adds `user` to `channel`, as the profile card's "Add to channel"
    /// asked (#212), and says so in a toast.
    fn add_to_channel(
        &mut self,
        user: &crate::profile::UserProfile,
        channel: &SharedString,
        cx: &mut Context<Self>,
    ) {
        if self.refused_offline("add members", cx) {
            return;
        }
        self.send(matty_sync::Request::AddMembers {
            channel_id: channel.to_string(),
            user_ids: vec![user.user_id.to_string()],
        });
        let name = self
            .sidebar
            .read(cx)
            .model()
            .row(channel)
            .map(|row| row.name.to_string());
        let person = user.display_name.to_string();
        let added = match name {
            Some(channel) => crate::t!("person-added", person = person, channel = channel),
            None => crate::t!("person-added-unnamed", person = person),
        };
        self.show_notice(
            "add-to-channel",
            crate::ui::toast::Notice::new(added).timeout(std::time::Duration::from_secs(4)),
            cx,
        );
    }

    /// Shows the server with rail key `server`, then its `channel`: at
    /// once when its cache already holds the channel, else once its
    /// sidebar does. A server that needs signing in again asks for that
    /// instead.
    fn open_on_server(
        &mut self,
        server: &SharedString,
        channel: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = self
            .teams_model
            .read(cx)
            .servers()
            .iter()
            .position(|candidate| &candidate.key == server);
        let Some(index) = index else {
            return;
        };
        self.switch_server(index, window, cx);
        if crate::preview::enabled() {
            if self.teams_model.read(cx).current_server() == Some(index) {
                self.open_channel(channel, window, cx);
            }
            return;
        }
        if !self.is_shown(server, cx) {
            return;
        }
        let Some(live) = self.live.as_mut() else {
            return;
        };
        if live.team_of(&channel).is_some() {
            self.open_channel(channel, window, cx);
        } else {
            live.open_when_ready(channel.to_string());
        }
    }
}
