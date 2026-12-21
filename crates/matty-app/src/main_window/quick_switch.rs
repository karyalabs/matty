//! The quick switcher across teams and servers (#90, #206): as it opens,
//! the window hands it the user's other teams and their channels, the
//! channels opened lately and the other saved servers' channels; picking
//! one from elsewhere switches team or server first.

use gpui_kit::{Context, SharedString, Window};

use super::{ConnectionState, MainWindow};
use crate::switcher::{Elsewhere, RECENT, SwitcherEvent, TeamChannels};
use crate::ui::toast::Notice;

/// How many closed conversations the switcher offers again.
const CLOSED_KEPT: usize = 8;

impl MainWindow {
    /// Cmd/Ctrl+K: the switcher, with what it lists beyond the shown team.
    pub(super) fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let elsewhere = self.elsewhere(cx);
        self.switcher.update(cx, |switcher, cx| {
            switcher.set_elsewhere(elsewhere, cx);
            switcher.open(window, cx);
        });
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
                    Some(live) => live.row(&thread.channel)?.name,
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
        }
    }

    /// Direct messages closed this session that are still closed, the
    /// latest first (#1736).
    fn reopenable(&self, cx: &Context<Self>) -> Vec<(SharedString, SharedString)> {
        if self.recently_closed.is_empty() {
            return Vec::new();
        }
        let model = self.sidebar.read(cx).model();
        let open: std::collections::HashSet<&SharedString> = model
            .categories
            .iter()
            .flat_map(|category| category.rows.iter())
            .filter_map(|row| row.person.as_ref())
            .collect();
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
            let name = row.real_name.clone().unwrap_or_else(|| row.name.clone());
            self.recently_closed.push((user.clone(), name));
        }
        let extra = self.recently_closed.len().saturating_sub(CLOSED_KEPT);
        self.recently_closed.drain(..extra);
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
        if self.connection == ConnectionState::Offline || live.is_offline() {
            self.push_error(crate::t!("switcher-send-offline").to_string(), cx);
            return;
        }
        if text.chars().count() > live.max_post_size() {
            self.push_error(crate::t!("switcher-send-too-long").to_string(), cx);
            return;
        }
        live.send(matty_sync::Command::SendPost {
            pending_post_id: String::new(),
            channel_id: channel.to_string(),
            root_id: String::new(),
            message: text,
            file_ids: Vec::new(),
            local_files: Vec::new(),
            props: crate::embeds::send_props(true),
            kind: String::new(),
            priority: None,
        });
        let view = cx.weak_entity();
        self.toasts.update(cx, |toasts, cx| {
            toasts.push(
                "switcher-sent",
                Notice::new(crate::t!("switcher-sent", name = name.to_string()))
                    .action(crate::t!("switcher-sent-open"), move |window, cx| {
                        let channel = channel.clone();
                        view.update(cx, |this, cx| {
                            this.open_in_focused_pane(channel, window, cx)
                        })
                        .ok();
                    })
                    .timeout(std::time::Duration::from_secs(8)),
                cx,
            );
        });
    }

    pub(super) fn on_switcher_event(
        &mut self,
        event: &SwitcherEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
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
            SwitcherEvent::PopOut(id) => self.pop_out_channel(id.clone(), cx),
            SwitcherEvent::OpenInSplit(id) => self.open_in_split(id.clone(), window, cx),
            SwitcherEvent::AlsoSend {
                from,
                channel,
                name,
            } => {
                let asked = self.also_from.take().and_then(|view| view.upgrade());
                if let Some(view) = asked.filter(|view| {
                    let shown = view.read(cx).model().map(|model| &model.id);
                    shown == Some(from)
                }) {
                    let (channel, name) = (channel.clone(), name.clone());
                    crate::popout::in_its_window(&view, window, cx, |window, cx| {
                        view.update(cx, |view, cx| view.send_also(channel, name, window, cx))
                    });
                }
            }
            SwitcherEvent::Reopen(user) => self.open_direct(user.clone(), window, cx),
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
            SwitcherEvent::Forward { post, channel } => {
                self.ask_forward(post.clone(), channel.clone(), None, window, cx)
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
            SwitcherEvent::MoveThread { post, channel } => {
                self.ask_move_thread(post.clone(), channel.clone(), window, cx)
            }
            SwitcherEvent::MoveMine { post, channel } => {
                self.move_mine(post.clone(), channel.clone(), cx)
            }
            SwitcherEvent::MoveDraft { from, channel } => {
                self.move_draft(from.clone(), channel.clone(), window, cx)
            }
            SwitcherEvent::AddTo { user, channel } => self.add_to_channel(user, channel, cx),
            SwitcherEvent::OpenLink(url) => self.open_message_link(url.clone(), window, cx),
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
        if let Some(live) = &self.live {
            live.send(matty_sync::Command::AddMembers {
                channel_id: channel.to_string(),
                user_ids: vec![user.user_id.to_string()],
            });
        }
        let name = self
            .sidebar
            .read(cx)
            .model()
            .categories
            .iter()
            .flat_map(|category| category.rows.iter())
            .find(|row| &row.id == channel)
            .map(|row| row.name.clone())
            .unwrap_or_else(|| "the channel".into());
        self.toasts.update(cx, |toasts, cx| {
            toasts.push(
                format!("add-to.{}.{channel}", user.user_id),
                crate::ui::toast::Notice::new(format!("Added {} to #{name}", user.display_name))
                    .timeout(std::time::Duration::from_secs(4)),
                cx,
            );
        });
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
