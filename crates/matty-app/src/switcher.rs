//! The quick switcher (Cmd/Ctrl+K): a command palette over the sidebar's
//! channels and people, DESIGN.md §4, with the user's other teams and
//! their channels (#90) and, on request, other servers' channels (#206).
//! Typing filters by name and keyword; Enter opens the highlighted row.

use gpui_icons::LucideIcon;
use gpui_kit::InteractiveElement as _;
use gpui_kit::base::actions::{Confirm, SelectDown};
use gpui_kit::base::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, EventEmitter, IntoElement, ParentElement as _, SharedString, Styled as _,
    Subscription, Window, div,
};

use matty_model::people::{Answer, Lookup, name_typed};

use crate::channel::OtherChannels;
use crate::later::Later as _;
use crate::palette::CommandList;
use crate::sidebar::{ChannelKind, ChannelRow, Presence, SidebarModel, TagLook as _};
use crate::style::{self, id, muted_icon, row};
use crate::t;
use crate::ui::{
    badge::Badge,
    button::{Button, ButtonSize, ButtonVariant},
    command::{CommandEvent, CommandItem},
    theme::UiTheme,
};

mod people;
mod places;

pub use people::FoundPerson;
use people::PERSON_PREFIX;
pub(crate) use places::RECENT;
use places::{ALL_SERVERS, NO_SERVER_MATCH, SERVER_PREFIX, TEAM_PREFIX, matches};
pub use places::{Elsewhere, RecentThread, ServerChannels, TeamChannels};

/// What the switcher asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitcherEvent {
    /// The reader rests on a channel they will likely open, by id.
    Prepare(SharedString),
    /// The user picked a channel by id, of any of their teams on the shown
    /// server.
    Open(SharedString),
    /// The user picked one of their other teams (#90).
    Team(SharedString),
    /// The user picked a channel of another saved server, by the server's
    /// key on the rail (#206).
    OpenOnServer {
        server: SharedString,
        channel: SharedString,
    },
    /// The user chose "Search messages for …" with this query.
    Search(SharedString),
    /// The user chose "Create channel …" with the typed name (#1658).
    CreateChannel(SharedString),
    /// The user picked the channel the switcher was opened to ask for.
    Picked { pick: Pick, channel: SharedString },
    /// The user picked a channel on another saved server, by its key on
    /// the rail, to forward `post` to as a quote (#1679).
    ForwardToServer {
        post: SharedString,
        server: SharedString,
        channel: SharedString,
    },
    /// The user pasted a link and chose "Open link" (#85).
    OpenLink(SharedString),
    /// The user picked a channel with Ctrl/Cmd+Enter: open it in a window
    /// of its own (#1559).
    PopOut(SharedString),
    /// The user picked a channel with Alt+Enter: open it in split view
    /// (#1561).
    OpenInSplit(SharedString),
    /// "Send to …" (#1702): post `text` in `channel` and stay put.
    SendTo {
        channel: SharedString,
        name: SharedString,
        text: SharedString,
    },
    /// The user picked a person by their id, whose direct message was
    /// closed this session (#1736) or may not exist yet.
    Message(SharedString),
    /// The typing paused on a name: ask the server who has it.
    /// [`Switcher::people_found`] takes the answer.
    FindPeople(String),
    /// The user typed before the team's other public channels came: the
    /// window asks for them, and [`OtherChannels`] keeps them.
    WantChannels,
    /// The user picked a public channel they are not in, by id: join it and
    /// open it.
    Join(SharedString),
    /// The user picked a recent thread (#1636).
    OpenThread {
        channel: SharedString,
        root: SharedString,
    },
}

/// What `list` holds for the row `value`.
fn of<T: Copy>(list: &[(SharedString, T)], value: &SharedString) -> Option<T> {
    let found = list.iter().find(|(of, _)| of == value);
    found.map(|(_, what)| *what)
}

/// The value of the search row; the query follows it.
const SEARCH_PREFIX: &str = "~search:";
const CREATE_PREFIX: &str = "~create:";
/// The value of a recent thread's row; its place in the list follows it.
const THREAD_PREFIX: &str = "~thread:";
/// The value of a closed conversation's row; the person's id follows it.
const CLOSED_PREFIX: &str = "~closed:";
/// The value of a channel the user can join; its id follows it.
const JOIN_PREFIX: &str = "~join:";

/// At most this many channels to join are listed.
const JOINABLE: usize = 8;

/// The value of the open-link row; the link follows it.
const LINK_PREFIX: &str = "~link:";
/// The value of a "Send to …" row: the channel id, `:`, then the text.
const SEND_PREFIX: &str = "~send:";

/// "ada: running late" (#1702): the one conversation the words before
/// the colon name, and the text after it. Only an unambiguous match
/// counts: one row named exactly that, or failing that, the only row
/// whose name starts with it. Channels that ask before a send, and
/// deactivated people, are never offered.
fn send_target<'a>(
    query: &str,
    model: &'a SidebarModel,
    guarded: impl Fn(&str) -> bool,
) -> Option<(&'a crate::sidebar::ChannelRow, String)> {
    if crate::links::looks_like_link(query) {
        return None;
    }
    let (target, text) = query.split_once(':')?;
    let target = target
        .trim()
        .trim_start_matches(['@', '~', '#'])
        .to_lowercase();
    let text = text.trim();
    if target.is_empty() || text.is_empty() || target.chars().count() > 64 {
        return None;
    }
    let rows: Vec<_> = model.channels().collect();
    let named = |fits: &dyn Fn(&String) -> bool| -> Vec<&'a crate::sidebar::ChannelRow> {
        let rows = rows.iter().copied();
        rows.filter(|row| row.names().iter().any(fits)).collect()
    };
    let mut found = named(&|name| *name == target);
    if found.is_empty() {
        found = named(&|name| name.starts_with(&target));
    }
    let [row] = found[..] else {
        return None;
    };
    (!row.deactivated && !guarded(&row.id)).then(|| (row, text.to_string()))
}

/// "Create channel “…”" for typed words no channel of the team is named,
/// by its name or its URL handle (#1658). A link or something too long
/// for a channel name gets none.
fn create_item(query: &str, model: &SidebarModel, others: &[ChannelRow]) -> Option<CommandItem> {
    // "~" and "#" only say a channel is meant (#1840).
    let name = query.trim().trim_start_matches(['~', '#']).trim_start();
    // "@" looks for people only (#1840): no channel to make.
    // One or two letters are a search for a channel, not a name for one
    // (#2170).
    if name.chars().count() < 3
        || name.starts_with('@')
        || name.chars().count() > crate::directory::CHANNEL_NAME_MAX
        || crate::links::looks_like_link(name)
    {
        return None;
    }
    let wanted = name.to_lowercase();
    let channels = model.rows().filter(|row| !row.kind.is_direct());
    let taken = channels.chain(others).any(|row| {
        row.name.to_lowercase() == wanted
            || row
                .handle
                .as_ref()
                .is_some_and(|handle| handle.to_lowercase() == wanted)
    });
    (!taken).then(|| {
        CommandItem::new(
            format!("{CREATE_PREFIX}{name}"),
            t!("switcher-create-channel", name = name.to_string()),
        )
        .group(t!("switcher-group-create"))
        .icon(LucideIcon::Plus)
    })
}

/// Keeps the rows of public and private channels: people join channels,
/// not conversations (#212).
fn only_channels(model: &SidebarModel, items: &mut Vec<CommandItem>) {
    let channels: std::collections::HashSet<&SharedString> = model
        .rows()
        .filter(|row| !row.kind.is_direct())
        .map(|row| &row.id)
        .collect();
    items.retain(|item| channels.contains(&item.value));
}

/// The row of keys under the switcher's list (#2170): what Enter and its
/// modified forms do, and the "name: message" quick send.
fn key_hints(theme: &UiTheme) -> impl IntoElement {
    let split = "Open result in split view"; // i18n-ignore: a keymap label
    let window = "Open result in new window"; // i18n-ignore: a keymap label
    let hints = [
        // The browser build's font has no Enter arrow, which drew as an
        // empty box there.
        Some((
            if cfg!(target_family = "wasm") {
                "Enter".into() // i18n-ignore: a key's name
            } else {
                "↵".into() // i18n-ignore
            },
            t!("switcher-hint-open"),
        )),
        crate::actions::shortcut_for(split).map(|keys| (keys, t!("switcher-hint-split"))),
        crate::actions::shortcut_for(window)
            .filter(|_| crate::popout::available())
            .map(|keys| (keys, t!("switcher-hint-window"))),
        Some((t!("switcher-hint-send-keys"), t!("switcher-hint-send"))),
    ];
    h_flex()
        .debug_selector(|| "switcher.hints".into())
        .flex_wrap()
        .gap_x(theme.space(3.))
        .gap_y(theme.space(1.))
        .px(theme.space(3.))
        .py(theme.space(2.))
        .border_t_1()
        .border_color(theme.colors.border)
        .text_size(theme.text(12.))
        .text_color(theme.colors.muted_foreground)
        .children(
            hints
                .into_iter()
                .flatten()
                .map(|(keys, what)| key_hint(keys, what, theme)),
        )
}

/// One key and what it does, in the switcher's key row. Not inlined: the
/// web build counts every byte (#2170).
#[inline(never)]
fn key_hint(keys: SharedString, what: SharedString, theme: &UiTheme) -> gpui_kit::AnyElement {
    row(theme, 1.)
        .child(crate::ui::kbd::Kbd::new(keys))
        .child(what)
        .into_any_element()
}

/// A channel the switcher picks for something other than opening it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Where to forward this post (#213).
    Forward(SharedString),
    /// A channel to add this person to (#212): the team's channels only.
    AddTo(Box<crate::profile::UserProfile>),
    /// Where to move this post's thread: anywhere but where it is.
    MoveThread {
        post: SharedString,
        from: SharedString,
    },
    /// Where to move the draft now in this channel.
    MoveDraft(SharedString),
    /// Where the user's own message goes, anywhere but where it is.
    MoveMine {
        post: SharedString,
        from: SharedString,
    },
    /// Where the message being sent in this channel also goes (#1737).
    AlsoSend(SharedString),
}

impl Pick {
    fn placeholder(&self) -> SharedString {
        match self {
            Self::Forward(_) => t!("switcher-forward-placeholder"),
            Self::MoveThread { .. } => t!("switcher-move-placeholder"),
            Self::MoveMine { .. } => t!("switcher-move-mine-placeholder"),
            Self::AlsoSend(_) => t!("switcher-also-send-placeholder"),
            Self::MoveDraft(_) => t!("switcher-move-draft-placeholder"),
            Self::AddTo(user) => t!(
                "switcher-add-to-placeholder",
                name = user.display_name.to_string()
            ),
        }
    }
}

/// The most lines the list shows at once, each `theme.space(8.)` high.
const LINES: usize = 9;

/// How long the typing rests before the server is asked for a name.
const PAUSE: std::time::Duration = std::time::Duration::from_millis(200);
/// How long a list with nothing but "Looking for people…" waits for the
/// server.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(1);

pub struct Switcher {
    list: CommandList,
    /// The shown team's sidebar.
    model: SidebarModel,
    /// Other teams, recent channels and other servers, from the window.
    elsewhere: Elsewhere,
    /// "Search all servers" was chosen: other servers' channels list too.
    all_servers: bool,
    query: SharedString,
    /// What the switcher picks a channel for, instead of opening one.
    forwarding: Option<Pick>,
    /// The sidebar changed while closed: the rows wait for the next open.
    stale: bool,
    /// What the rows are drawn from, gathered once for a sidebar, the
    /// other teams and servers, and whether it lists other servers'
    /// channels and whether it is forwarding (#793).
    places: Option<((u8, bool), places::Places)>,
    /// The rows' own names last applied to `model` (#1591).
    aliases: std::collections::HashMap<String, SharedString>,
    /// The color tags last applied to `model` (#1598).
    tags: std::collections::HashMap<String, String>,
    /// The user's notes on people, which find their conversations
    /// (#1765).
    notes: std::collections::HashMap<String, SharedString>,
    /// Asks the server for the name typed.
    lookup: Lookup,
    /// Who it found last.
    people: Vec<FoundPerson>,
    /// Only "Looking for people…" is listed: what Enter picks meanwhile.
    held: Option<SharedString>,
    /// The server takes long, so the list no longer waits for it.
    waited: bool,
    /// The team's channels were asked for and have not come yet, for as long
    /// as the list waits for them.
    channels_awaited: Option<gpui_kit::Task<()>>,
    /// The rows that can be picked, in order.
    enabled: Vec<SharedString>,
    _pause: Option<gpui_kit::Task<()>>,
    /// The highlighted channel, fetched once the highlight has rested on it.
    preparing: Option<(SharedString, gpui_kit::Task<()>)>,
    /// The window the switcher is in, to put the highlight back.
    window: gpui_kit::AnyWindowHandle,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<SwitcherEvent> for Switcher {}

impl Switcher {
    pub fn new(model: &SidebarModel, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = CommandList::new(t!("switcher-placeholder"), window, cx);
        // The switcher matches and ranks the rows itself.
        list.command
            .update(cx, |state, cx| state.set_filter(false, cx));
        let subscription = cx.subscribe_in(
            &list.command,
            window,
            |this: &mut Self, _, event, window, cx| match event {
                CommandEvent::Confirm(value) => this.pick(value, window, cx),
                CommandEvent::Cancel => this.cancel(window, cx),
                CommandEvent::Query(query) => {
                    this.query = query.clone();
                    this.look(cx);
                    this.refresh(cx);
                }
            },
        );
        let moved = cx.observe(&list.command, |this, _, cx| this.prepare(cx));
        let mut switcher = Self {
            list,
            model: model.clone(),
            elsewhere: Elsewhere::default(),
            all_servers: false,
            query: SharedString::default(),
            forwarding: None,
            stale: false,
            places: None,
            aliases: Default::default(),
            tags: Default::default(),
            notes: Default::default(),
            lookup: Lookup::default(),
            people: Vec::new(),
            held: None,
            waited: false,
            channels_awaited: None,
            enabled: Vec::new(),
            _pause: None,
            preparing: None,
            window: window.window_handle(),
            _subscriptions: [subscription, moved],
        };
        switcher.refresh(cx);
        switcher
    }

    /// The label of the highlighted row.
    #[cfg(test)]
    pub(crate) fn highlighted_for_tests(&self, cx: &App) -> Option<String> {
        let highlighted = self.list.command.read(cx).highlighted()?;
        Some(highlighted.label.to_string())
    }

    /// How many of the people found are online.
    #[cfg(test)]
    pub(crate) fn online_for_tests(&self) -> usize {
        let online = ChannelKind::Direct {
            presence: Presence::Online,
        };
        let people = self.people.iter();
        people.filter(|person| person.row.kind == online).count()
    }

    /// The row `value` was picked: the switcher closes on it.
    fn pick(&mut self, value: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if value.as_ref() == ALL_SERVERS {
            // Stays open, now listing the other servers' channels.
            self.all_servers = true;
            return self.refresh_keeping(None, cx);
        }
        if value.as_ref() == NO_SERVER_MATCH {
            return;
        }
        self.list.handle.close(window, cx);
        if let Some(event) = self.event_for(value) {
            cx.emit(event);
        }
        self.reset(window, cx);
    }

    /// Follows the typing: a name is asked of the server once it pauses.
    fn look(&mut self, cx: &mut Context<Self>) {
        let query = self.query.trim();
        let looks = self.forwarding.is_none()
            && self.elsewhere.can_find
            && !crate::links::looks_like_link(query);
        // "~" or "#" says a channel is meant; else, once the typing pauses.
        if looks && query.starts_with(['~', '#']) {
            Self::want_channels(cx);
        }
        let name = name_typed(query).filter(|_| looks);
        if name.is_none() {
            self.people.clear();
            self._pause = None;
        }
        if self.lookup.typed(name) {
            self.waited = false;
            self._pause = Some(cx.after(PAUSE, |this, cx| {
                Self::want_channels(cx);
                let name = this.lookup.ask();
                this.find(name, cx);
                this._pause = Some(cx.after(PATIENCE, |this, cx| {
                    this.waited = true;
                    if this.held.is_some() {
                        this.relist(cx);
                    }
                }));
            }));
        }
    }

    fn want_channels(cx: &mut Context<Self>) {
        if OtherChannels::read(cx).is_empty() {
            cx.emit(SwitcherEvent::WantChannels);
        }
    }

    fn find(&self, name: Option<String>, cx: &mut Context<Self>) {
        if let Some(name) = name {
            cx.emit(SwitcherEvent::FindPeople(name));
        }
    }

    /// The window asked for the team's public channels: what is typed may be
    /// one of them, so the list waits a moment before it offers to search.
    pub fn await_channels(&mut self, cx: &mut Context<Self>) {
        self.channels_awaited = Some(cx.after(PATIENCE, |this, cx| {
            this.channels_awaited = None;
            if this.held.is_some() {
                this.relist(cx);
            }
        }));
        // Else the lookup of a name holds the list already.
        if self.query.trim_start().starts_with(['~', '#']) {
            self.refresh(cx);
        }
    }

    /// The team's public channels the user is not in have come.
    pub fn joinable_came(&mut self, cx: &mut Context<Self>) {
        self.channels_awaited = None;
        let matches = || !self.joinable(self.query.trim(), cx).is_empty();
        if self.list.handle.is_open() && (self.held.is_some() || matches()) {
            self.relist(cx);
        }
    }

    /// The server's answer to [`SwitcherEvent::FindPeople`]. One for a name
    /// no longer typed changes nothing.
    pub fn people_found(&mut self, name: &str, people: Vec<FoundPerson>, cx: &mut Context<Self>) {
        match self.lookup.answered(name, !people.is_empty()) {
            Answer::Shown => {
                self._pause = None;
                let nobody = self.people.is_empty() && people.is_empty();
                self.people = people;
                if !nobody || self.held.is_some() {
                    self.relist(cx);
                }
            }
            Answer::Late(next) => self.find(next, cx),
        }
    }

    /// The people found, for the window to follow their presence.
    pub fn people(&self) -> impl Iterator<Item = &str> {
        self.people.iter().map(FoundPerson::id)
    }

    /// Takes the presence the people found have now.
    pub fn set_presence(&mut self, of: impl Fn(&str) -> Option<Presence>, cx: &mut Context<Self>) {
        let mut changed = false;
        for person in &mut self.people {
            if let Some(now) = of(person.id()) {
                changed |= person.set_presence(now);
            }
        }
        if changed {
            self.relist(cx);
        }
    }

    /// Lists the rows again because of something other than typing: the
    /// highlighted row stays, and nothing new comes in above it.
    fn relist(&mut self, cx: &mut Context<Self>) {
        let command = self.list.command.read(cx);
        let kept = command.highlighted().map(|item| item.value.clone());
        self.refresh_keeping(kept.as_ref(), cx);
        let Some(kept) = kept else { return };
        // The list highlights its first row; the way down to the kept one
        // is the reader's own, as it can't be told which to highlight.
        let command = self.list.command.read(cx);
        let Some(at) = self.enabled.iter().position(|value| *value == kept) else {
            return;
        };
        if at == 0 || command.highlighted().is_none_or(|item| item.value == kept) {
            return;
        }
        let window = self.window;
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    for _ in 0..at {
                        window.dispatch_action(Box::new(SelectDown), cx);
                    }
                })
                .ok();
        });
    }

    /// What picking the row `value` asks of the window.
    fn event_for(&mut self, value: &SharedString) -> Option<SwitcherEvent> {
        let channel = value.clone();
        if let Some(pick) = self.forwarding.take() {
            if let Pick::Forward(post) = &pick
                && let Some(rest) = value.strip_prefix(SERVER_PREFIX)
                && rest.contains(':')
            {
                let (server, channel) = self.on_server(rest)?;
                return Some(SwitcherEvent::ForwardToServer {
                    post: post.clone(),
                    server,
                    channel,
                });
            }
            return Some(SwitcherEvent::Picked { pick, channel });
        }
        Some(if let Some(query) = value.strip_prefix(SEARCH_PREFIX) {
            SwitcherEvent::Search(query.into())
        } else if let Some(name) = value.strip_prefix(CREATE_PREFIX) {
            SwitcherEvent::CreateChannel(name.into())
        } else if let Some(rest) = value.strip_prefix(SEND_PREFIX) {
            let (channel, text) = rest.split_once(':')?;
            let name = self.model.row(channel)?.own_name().clone();
            SwitcherEvent::SendTo {
                channel: channel.to_string().into(),
                name,
                text: text.to_string().into(),
            }
        } else if let Some(user) = value
            .strip_prefix(CLOSED_PREFIX)
            .or_else(|| value.strip_prefix(PERSON_PREFIX))
        {
            SwitcherEvent::Message(user.to_string().into())
        } else if let Some(channel) = value.strip_prefix(JOIN_PREFIX) {
            SwitcherEvent::Join(channel.to_string().into())
        } else if let Some(index) = value.strip_prefix(THREAD_PREFIX) {
            let thread = self.elsewhere.threads.get(index.parse::<usize>().ok()?)?;
            SwitcherEvent::OpenThread {
                channel: thread.channel.clone(),
                root: thread.root.clone(),
            }
        } else if let Some(url) = value.strip_prefix(LINK_PREFIX) {
            SwitcherEvent::OpenLink(url.into())
        } else if let Some(team) = value.strip_prefix(TEAM_PREFIX) {
            SwitcherEvent::Team(team.into())
        } else if let Some(rest) = value.strip_prefix(SERVER_PREFIX) {
            let (server, channel) = self.on_server(rest)?;
            SwitcherEvent::OpenOnServer { server, channel }
        } else {
            SwitcherEvent::Open(value.clone())
        })
    }

    /// The server and channel that "index:channel" names.
    fn on_server(&self, value: &str) -> Option<(SharedString, SharedString)> {
        let (index, channel) = value.split_once(':')?;
        let server = self.elsewhere.servers.get(index.parse::<usize>().ok()?)?;
        Some((server.key.clone(), channel.to_string().into()))
    }

    /// Has the highlighted channel fetched before it opens, once the
    /// highlight rests on it.
    fn prepare(&mut self, cx: &mut Context<Self>) {
        let channel = (self.list.handle.is_open() && self.forwarding.is_none())
            .then(|| self.list.command.read(cx).highlighted())
            .flatten()
            .and_then(|item| match self.event_for(&item.value) {
                Some(SwitcherEvent::Open(id)) if self.model.row(&id).is_some() => Some(id),
                _ => None,
            });
        if self.preparing.as_ref().map(|(id, _)| id) == channel.as_ref() {
            return;
        }
        self.preparing = channel.map(|id| {
            let prepared = SwitcherEvent::Prepare(id.clone());
            let task = cx.spawn(async move |this, cx| {
                let rest = crate::sidebar::PREPARE_REST;
                cx.background_executor().timer(rest).await;
                this.update(cx, |_, cx| cx.emit(prepared)).ok();
            });
            (id, task)
        });
    }

    /// Ctrl/Cmd+Enter (#1559) and Alt+Enter (#1561): the highlighted
    /// channel opens in a window of its own or in split view. A row that
    /// is not a channel of the shown team, such as another team's or
    /// server's, a search or a link, does what Enter does.
    fn open_highlighted(
        &mut self,
        how: fn(SharedString) -> SwitcherEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let command = self.list.command.read(cx);
        let highlighted = command.highlighted().map(|item| item.value.clone());
        let Some(value) = highlighted.or_else(|| self.held.take()) else {
            return;
        };
        if value.as_ref() == ALL_SERVERS || value.as_ref() == NO_SERVER_MATCH {
            return;
        }
        self.list.handle.close(window, cx);
        let event = match self.event_for(&value) {
            Some(SwitcherEvent::Open(id)) if self.model.row(&id).is_some() => Some(how(id)),
            other => other,
        };
        if let Some(event) = event {
            cx.emit(event);
        }
        self.reset(window, cx);
    }

    /// Lists the rows for the query: the channels ranked, a pasted link's
    /// "Open link" first, and "Search messages for …" last.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.refresh_keeping(None, cx);
    }

    /// [`Self::refresh`], with people the server found below the row `kept`,
    /// which the reader is on.
    fn refresh_keeping(&mut self, kept: Option<&SharedString>, cx: &mut Context<Self>) {
        self.stale = false;
        let query = self.query.trim().to_string();
        let wanted = query.to_lowercase();
        // Picking a place looks among the shown team's conversations
        // alone, but a forward may also go to another server (#1679).
        let none = Elsewhere::default();
        let switching = self.forwarding.is_none();
        let (elsewhere, servers, pick) = match &self.forwarding {
            None => (&self.elsewhere, &self.elsewhere.servers, 0),
            Some(Pick::Forward(_)) => (&none, &self.elsewhere.servers, 1),
            Some(_) => (&none, &none.servers, 2),
        };
        let key = (pick, self.all_servers);
        if self.places.as_ref().is_none_or(|(built, _)| *built != key) {
            let places = places::Places::new(
                &self.model,
                elsewhere,
                servers,
                self.all_servers,
                &self.aliases,
                &self.tags,
                &self.notes,
            );
            self.places = Some((key, places));
        }
        let Some((_, places)) = &self.places else {
            return;
        };
        let places::Listed {
            mut items,
            trailing,
            scattered,
        } = places.items(self.model.selected.as_ref(), &elsewhere.recent, &query);
        let colors = places.colors();
        match &self.forwarding {
            Some(Pick::AddTo(_)) => only_channels(&self.model, &mut items),
            Some(
                Pick::MoveThread { from, .. } | Pick::MoveDraft(from) | Pick::MoveMine { from, .. },
            ) => items.retain(|item| item.value != *from),
            // Channels that ask before a send stay out: the copy goes
            // without asking (#1737).
            Some(Pick::AlsoSend(from)) => {
                let settings = crate::settings::get(cx);
                items.retain(|item| item.value != *from && !settings.guards(&item.value))
            }
            _ => {}
        }
        self.held = None;
        if switching {
            // As with channels, rows that only have the letters give way to
            // people who have the name.
            let gives_way = scattered && kept.is_none();
            let mut found = self.found(places, if gives_way { &[] } else { &items });
            found.extend(self.joinable(&query, cx));
            if gives_way && !found.is_empty() {
                let matches = t!("switcher-group-matches");
                items.retain(|item| item.group.as_ref() != Some(&matches));
            }
            let local = !scattered || items.iter().any(|item| item.value.starts_with(TEAM_PREFIX));
            let below = people::place(&items);
            let above = self.add_actions(&query, &wanted, &mut items, cx);
            // Nothing here has the name and the server is still asked: the
            // rest comes once it has answered, or Enter would miss the person
            // or the channel by a moment.
            let asked = (self.lookup.waiting() && !self.waited) || self.channels_awaited.is_some();
            let looking = !local && above == 0 && found.is_empty() && asked;
            if looking && kept.is_none() {
                self.held = items
                    .iter()
                    .find(|item| !item.disabled)
                    .map(|item| item.value.clone());
                items = vec![people::looking(&query)];
            } else {
                people::insert(found, below + above, &mut items, kept);
            }
        }
        self.enabled = items
            .iter()
            .filter(|item| !item.disabled)
            .map(|item| item.value.clone())
            .collect();
        self.list
            .command
            .update(cx, |state, cx| state.set_items(items, cx));
        self.install_slots(trailing, colors, cx);
    }

    /// The rows of the people the server found for what is typed, best
    /// matches first, after the conversations it found by a name their own
    /// rows don't show. Nobody in `listed` comes again.
    fn found(&self, places: &places::Places, listed: &[CommandItem]) -> Vec<CommandItem> {
        let Some(name) = name_typed(&self.query) else {
            return Vec::new();
        };
        let answered = !self.lookup.waiting();
        let (mut conversations, mut people) = (Vec::new(), Vec::new());
        for person in &self.people {
            // Until the server says who has the longer name now typed, those
            // of the shorter one that have it too.
            let rank = match person.rank(&name) {
                None if !answered => continue,
                rank => rank.unwrap_or(u8::MAX),
            };
            match places.conversation_with(person.id()) {
                Some(row) if listed.iter().any(|item| item.value == row.value) => {}
                Some(row) => conversations.push(row),
                None => people.push((rank, person)),
            }
        }
        people.sort_by_cached_key(|(rank, person)| (*rank, person.row.name.to_lowercase()));
        let people = people.into_iter().map(|(_, person)| person.item(&name));
        conversations.into_iter().chain(people).collect()
    }

    /// The team's public channels that have what is typed and that the user
    /// is not in, best matches first, as Mattermost's switcher lists them.
    fn joinable(&self, query: &str, cx: &App) -> Vec<CommandItem> {
        let wanted = query.trim_start_matches(['~', '#']).trim_start();
        if !self.elsewhere.can_find || wanted.is_empty() || wanted.starts_with('@') {
            return Vec::new();
        }
        let wanted = wanted.to_lowercase();
        let others = OtherChannels::read(cx);
        let mut found: Vec<(u8, &ChannelRow)> = (others.iter())
            .filter_map(|row| {
                let names = [Some(&row.name), row.handle.as_ref()].into_iter().flatten();
                let ranks = names.filter_map(|name| matches(&wanted, &name.to_lowercase()));
                Some((ranks.min().filter(|rank| *rank < 3)?, row))
            })
            .filter(|(_, row)| self.model.row(&row.id).is_none())
            .collect();
        found.sort_by_cached_key(|(rank, row)| (*rank, row.name.to_lowercase()));
        let found = found.into_iter().take(JOINABLE);
        found
            .map(|(_, row)| {
                CommandItem::new(format!("{JOIN_PREFIX}{}", row.id), row.name.clone())
                    .group(t!("switcher-group-joinable"))
                    .icon(LucideIcon::Hash)
            })
            .collect()
    }

    /// Adds what the switcher offers besides places when it is there to go
    /// somewhere: a link to open, a message to send, a channel to make,
    /// searches, and conversations and threads left lately. `wanted` is
    /// `query` in lowercase. Returns how many went above the places.
    fn add_actions(
        &self,
        query: &str,
        wanted: &str,
        items: &mut Vec<CommandItem>,
        cx: &mut Context<Self>,
    ) -> usize {
        let settings = crate::settings::get(cx);
        let mut above = 0;
        if crate::links::looks_like_link(query) {
            above += 1;
            items.insert(
                0,
                CommandItem::new(format!("{LINK_PREFIX}{query}"), t!("switcher-open-link"))
                    .group(t!("switcher-group-link"))
                    .icon(LucideIcon::Link),
            );
        }
        // "ada: running late" sends without going there (#1702).
        if let Some((row, text)) = send_target(query, &self.model, |id| settings.guards(id))
            && !(settings.secret_check && crate::channel::mentions_secret(&text))
        {
            above += 1;
            let id = format!("{SEND_PREFIX}{}:{text}", row.id);
            let name = row.real_name.as_ref().unwrap_or(&row.name).to_string();
            items.insert(
                0,
                CommandItem::new(id, t!("switcher-send-to", name = name, text = text))
                    .group(t!("switcher-group-send"))
                    .icon(LucideIcon::Send)
                    .description(t!("switcher-send-stay")),
            );
        }
        if !query.is_empty() {
            let label = t!("switcher-search-messages", query = query.to_string());
            items.push(
                CommandItem::new(format!("{SEARCH_PREFIX}{query}"), label)
                    .group(t!("switcher-group-messages"))
                    .icon(LucideIcon::Search),
            );
        }
        if self.elsewhere.can_create {
            items.extend(create_item(query, &self.model, &OtherChannels::read(cx)));
        }
        // Pinned searches, one Enter from running (#1592).
        for pin in &settings.pinned_searches {
            let (name, lower) = (settings.search_name(pin), pin.to_lowercase());
            // A named search is found by its name too (#1884).
            let named = name.is_some_and(|name| name.to_lowercase().contains(wanted));
            if lower == wanted || !(lower.contains(wanted) || named) {
                continue;
            }
            let pin = SharedString::from(pin.clone());
            let id = format!("{SEARCH_PREFIX}{pin}");
            let name = name.map(|name| SharedString::from(name.to_owned()));
            let label = name.clone().unwrap_or_else(|| pin.clone());
            let item = CommandItem::new(id, label)
                .group(t!("switcher-group-pinned-searches"))
                .icon(LucideIcon::Pin);
            items.push(match name {
                Some(_) => item.description(pin),
                None => item,
            });
        }
        if wanted.is_empty() {
            // Conversations closed this session, first in the empty
            // switcher (#1736); typing finds the person anyway.
            let closed = self.elsewhere.closed.iter().take(5).map(|(user, name)| {
                CommandItem::new(format!("{CLOSED_PREFIX}{user}"), name.clone())
                    .group(t!("switcher-group-closed"))
                    .icon(LucideIcon::RotateCcw)
            });
            items.splice(0..0, closed);
            return above;
        }
        // Recent searches the typed words find, once something is typed:
        // the empty switcher stays about channels.
        let pinned = |search: &str| {
            let mut pins = settings.pinned_searches.iter();
            pins.any(|pin| pin.to_lowercase() == search)
        };
        let recent = settings.recent_searches.iter().filter(|search| {
            let search = search.to_lowercase();
            search != wanted && search.contains(wanted) && !pinned(&search)
        });
        items.extend(recent.take(3).map(|search| {
            CommandItem::new(format!("{SEARCH_PREFIX}{search}"), search.clone())
                .group(t!("switcher-group-recent-searches"))
                .icon(LucideIcon::Clock)
        }));
        // Threads opened lately whose first words match (#1636).
        let threads = self.elsewhere.threads.iter().enumerate();
        let threads = threads.filter(|(_, thread)| {
            let words = thread.excerpt.to_lowercase();
            wanted.split_whitespace().all(|word| words.contains(word))
        });
        items.extend(threads.take(3).map(|(index, thread)| {
            CommandItem::new(format!("{THREAD_PREFIX}{index}"), thread.excerpt.clone())
                .group(t!("switcher-group-recent-threads"))
                .icon(LucideIcon::MessageSquareText)
                .description(thread.channel_name.clone())
        }));
        above
    }

    pub fn model(&self) -> &SidebarModel {
        &self.model
    }

    /// Takes a new sidebar snapshot. The rows are rebuilt now only while
    /// the switcher is open; closed, the next opening builds them (#787).
    pub fn set_model(&mut self, model: &SidebarModel, cx: &mut Context<Self>) {
        self.model = model.clone();
        self.places = None;
        if self.list.handle.is_open() {
            self.relist(cx);
        } else {
            self.stale = true;
        }
    }

    /// Takes what the window gathered of other teams, recent channels and
    /// other servers, as the switcher opens.
    pub fn set_elsewhere(&mut self, elsewhere: Elsewhere, cx: &mut Context<Self>) {
        // Opened again with nothing new to list: the rows are as they were
        // (#793).
        if self.elsewhere == elsewhere && !self.stale {
            return;
        }
        if self.elsewhere.teams != elsewhere.teams
            || self.elsewhere.servers != elsewhere.servers
            || self.elsewhere.unlisted != elsewhere.unlisted
        {
            self.places = None;
        }
        self.elsewhere = elsewhere;
        self.refresh(cx);
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Rows renamed, tagged (#1598) or noted (#1765) since the sidebar
        // last changed.
        let aliases = crate::user_notes::aliases(cx);
        let tags = crate::user_notes::tags(cx);
        let notes = crate::user_notes::person_notes(cx);
        if aliases != self.aliases || tags != self.tags || notes != self.notes {
            crate::sidebar::name_rows(&mut self.model, &aliases);
            crate::sidebar::tag_rows(&mut self.model, &tags);
            (self.aliases, self.tags, self.notes) = (aliases, tags, notes);
            self.places = None;
            self.stale = true;
        }
        if self.stale {
            self.refresh(cx);
        }
        self.list.open(window, cx);
        crate::perf::switcher_opened();
        cx.notify();
    }

    /// Opens the switcher to pick a channel for `pick`.
    pub fn open_to(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = pick.placeholder();
        self.forwarding = Some(pick);
        self.refresh(cx);
        self.list.command.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx)
        });
        self.open(window, cx);
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.list.handle.close(window, cx);
        self.forwarding = None;
        self.reset(window, cx);
    }

    /// Closes for a dialog that a shortcut opened.
    pub(crate) fn give_way(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.list.handle.is_open() {
            self.cancel(window, cx);
        }
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.all_servers = false;
        // Setting the field's text sends no query event, so the rows are
        // listed again here: the next opening shows them for no query, not
        // the last pick's matches.
        self.query = SharedString::default();
        self.lookup = Lookup::default();
        self.people.clear();
        self.held = None;
        self._pause = None;
        self.list.command.update(cx, |state, cx| {
            state.set_query("", window, cx);
            state.set_placeholder(t!("switcher-placeholder"), window, cx);
        });
        // Rebuilt at the next opening, not in the frame that switches
        // channel (#793): the pick changes the selection and the recent
        // channels, so those rows would be rebuilt again then anyway.
        self.stale = true;
    }

    /// Direct messages lead with the person's avatar; mention counts sit
    /// at the trailing edge, after the team a row from another names as its
    /// description.
    fn install_slots(
        &self,
        trailing: Vec<(SharedString, usize)>,
        colors: Vec<(SharedString, crate::sidebar::ColorTag)>,
        cx: &mut App,
    ) {
        let (command, model) = (&self.list.command, &self.model);
        let rows = || {
            let found = self.people.iter().map(|person| &person.row);
            model.rows().chain(&self.elsewhere.unlisted).chain(found)
        };
        // Direct messages lead with the person's avatar and presence (#135),
        // unless a draft's pencil stands in for it.
        let people: Vec<(SharedString, SharedString, Option<Presence>, SharedString)> = rows()
            .filter(|row| {
                !model.drafted.contains(&row.id) || model.selected.as_ref() == Some(&row.id)
            })
            .filter_map(|row| match row.kind {
                ChannelKind::Direct { presence } => Some((
                    row.id.clone(),
                    row.name.clone(),
                    style::shown_presence(presence, row.tag),
                    row.person.clone().unwrap_or_default(),
                )),
                _ => None,
            })
            .collect();
        // A bot or guest's direct message is tagged, as the official
        // switcher does.
        let tags: Vec<(SharedString, crate::profile::AuthorTag)> = rows()
            .filter_map(|row| Some((row.id.clone(), row.tag?)))
            .collect();
        command.update(cx, |state, cx| {
            state.set_leading(
                move |item, _, cx| {
                    let (id, name, presence, person) =
                        people.iter().find(|(id, ..)| *id == item.value)?;
                    let theme = UiTheme::read(cx);
                    let slot = style::scaled(theme, 18.);
                    Some(
                        div()
                            .relative()
                            .size(slot)
                            .flex_shrink_0()
                            .child(style::with_presence(
                                crate::avatars::small(
                                    id!("switcher.avatar.{id}"),
                                    name,
                                    person,
                                    cx,
                                )
                                .w(slot)
                                .h(slot)
                                .text_size(theme.text(9.)),
                                18.,
                                *presence,
                                theme.colors.popover,
                                cx,
                            ))
                            .into_any_element(),
                    )
                },
                cx,
            );
            state.set_trailing(
                move |item, _, cx| {
                    let theme = UiTheme::read(cx);
                    let tag = of(&tags, &item.value);
                    let mentions = of(&trailing, &item.value);
                    let color = of(&colors, &item.value);
                    if tag.is_none() && mentions.is_none() && color.is_none() {
                        return None;
                    }
                    Some(
                        style::row(theme, 1.5)
                            .children(color.map(|color| color.dot(theme)))
                            .children(tag.map(|tag| crate::profile::author_tag(tag, cx)))
                            .children(mentions.map(|mentions| {
                                style::count_pill(Badge::count(mentions, 99), theme)
                            }))
                            .into_any_element(),
                    )
                },
                cx,
            );
        });
    }

    /// Leaves the switcher for a search of the messages, for what is typed
    /// if anything is.
    fn search_messages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.query.clone();
        self.list.handle.close(window, cx);
        cx.emit(SwitcherEvent::Search(query));
        self.reset(window, cx);
    }

    /// "Search messages" under the empty switcher's list, always in view:
    /// the sidebar's one field opens this for channels and messages alike.
    fn search_row(theme: &UiTheme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let keys = crate::actions::shortcut_for("Search"); // i18n-ignore: a keymap label
        div()
            .p(theme.space(1.))
            .border_t_1()
            .border_color(theme.colors.border)
            .child(
                Button::new("switcher.search")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .w_full()
                    .justify_start()
                    .px(theme.space(2.))
                    .gap(theme.space(2.))
                    .font_weight(gpui_kit::FontWeight::NORMAL)
                    .aria_label(t!("switcher-search"))
                    .child(muted_icon(
                        LucideIcon::TextSearch,
                        style::metrics::ICON,
                        theme,
                    ))
                    .child(div().flex_1().text_left().child(t!("switcher-search")))
                    .when_some(keys.filter(|_| !gpui_kit::is_mobile()), |button, keys| {
                        button.child(crate::ui::kbd::Kbd::new(keys))
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.search_messages(window, cx))),
            )
    }

    /// The dialog element; the window mounts it every frame so focus
    /// returns to the right place when it closes.
    pub fn element(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let popup = self
            .list
            .popup("switcher.popup", cx)
            .key_context("Switcher") // i18n-ignore: a key context
            // While only "Looking for people…" shows, Enter does what it
            // would without it.
            .capture_action(cx.listener(|this, _: &Confirm, window, cx| {
                if let Some(value) = this.held.take() {
                    this.pick(&value, window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(
                |this, _: &crate::actions::OpenResultInNewWindow, window, cx| {
                    this.open_highlighted(SwitcherEvent::PopOut, window, cx)
                },
            ))
            .on_action(
                cx.listener(|this, _: &crate::actions::OpenResultInSplit, window, cx| {
                    this.open_highlighted(SwitcherEvent::OpenInSplit, window, cx)
                }),
            )
            .when(self.forwarding.is_none(), |popup| {
                popup
                    .on_action(cx.listener(|this, _: &crate::actions::Search, window, cx| {
                        this.search_messages(window, cx)
                    }))
                    // Typing adds "Search messages for …" to the list instead.
                    .when(self.query.is_empty(), |popup| {
                        popup.child(Self::search_row(&theme, cx))
                    })
                    .when(!gpui_kit::is_mobile(), |popup| {
                        popup.child(key_hints(&theme))
                    })
            });
        // The top stays where it is while the list grows and shrinks, a third
        // of the way down, or higher where the window has no room for the
        // longest list: the field, the keys, the padding and `LINES`.
        let height = window.viewport_size().height;
        let longest = theme.space(30.) + theme.space(8.) * LINES as f32;
        let margin = theme.space(4.);
        let top = (height / 3.).min(height - longest - margin).max(margin);
        let name = t!("keymap-quick-switcher");
        self.list
            .element("switcher", popup, name, window, cx)
            .items_start()
            .pt(top)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sidebar::{Category, ChannelRow, Presence};

    #[test]
    fn a_send_row_needs_exactly_one_conversation_before_the_colon() {
        let ada = ChannelRow::new(
            "d1",
            "Ada Lovelace",
            ChannelKind::Direct {
                presence: Presence::Online,
            },
        )
        .handle("ada");
        let model = SidebarModel {
            categories: vec![
                Category::new(
                    "channels",
                    "Channels",
                    vec![
                        ChannelRow::new("c1", "Design", ChannelKind::Public).handle("design"),
                        ChannelRow::new("c2", "Design Reviews", ChannelKind::Public)
                            .handle("design-reviews"),
                        ChannelRow::new("c3", "Town Square", ChannelKind::Public)
                            .handle("town-square"),
                        ada.clone(),
                    ],
                ),
                Category::new("favorites", "Favorites", vec![ada]),
            ],
            ..SidebarModel::default()
        };
        let target = |query: &str| {
            send_target(query, &model, |id| id == "c3")
                .map(|(row, text)| (row.id.to_string(), text))
        };
        assert_eq!(
            target("ada: running late"),
            Some(("d1".into(), "running late".into()))
        );
        assert_eq!(target("@ada:  hi "), Some(("d1".into(), "hi".into())));
        // "design" names one channel exactly, though two start with it.
        assert_eq!(
            target("design: ship it"),
            Some(("c1".into(), "ship it".into()))
        );
        assert_eq!(target("design rev: ok"), Some(("c2".into(), "ok".into())));
        assert_eq!(target("des: ambiguous"), None);
        assert_eq!(target("town: guarded"), None);
        assert_eq!(target("ada:"), None);
        assert_eq!(target("nobody: hi"), None);
        assert_eq!(target("https://example.com/a:b"), None);
    }

    #[test]
    fn typed_words_no_channel_has_offer_to_create_one() {
        let model = SidebarModel {
            categories: vec![Category::new(
                "channels",
                "Channels",
                vec![
                    ChannelRow::new("c1", "Town Square", ChannelKind::Public).handle("town-square"),
                ],
            )],
            ..SidebarModel::default()
        };
        let made = create_item(" design reviews ", &model, &[]).expect("offered");
        assert_eq!(made.value.as_ref(), "~create:design reviews");
        assert!(create_item("town square", &model, &[]).is_none());
        assert!(create_item("Town-Square", &model, &[]).is_none());
        assert!(create_item("  ", &model, &[]).is_none());
        assert!(create_item("https://example.com/x", &model, &[]).is_none());
        // #2170: one or two letters look for a channel; no Create row.
        assert!(create_item("la", &model, &[]).is_none());
        assert!(create_item("#ab", &model, &[]).is_none());
        assert!(create_item("lab", &model, &[]).is_some());
        assert!(create_item(&"x".repeat(65), &model, &[]).is_none());
    }

    #[test]
    fn adding_someone_to_a_channel_lists_channels_only() {
        let rows = vec![
            ChannelRow::new("c1", "design", ChannelKind::Public),
            ChannelRow::new("c2", "secret", ChannelKind::Private),
            ChannelRow::new(
                "d1",
                "Ada Lovelace",
                ChannelKind::Direct {
                    presence: Presence::Online,
                },
            ),
        ];
        let model = SidebarModel {
            categories: vec![Category::new("all", "Channels", rows)],
            ..SidebarModel::default()
        };
        let (mut items, _) = places::items(&model, &Elsewhere::default(), "", false);
        only_channels(&model, &mut items);
        let values: Vec<_> = items.iter().map(|item| item.value.to_string()).collect();
        assert_eq!(values.len(), 2, "{values:?}");
        assert!(values.contains(&"c1".to_string()) && values.contains(&"c2".to_string()));
    }
}
