//! Browse channels (PLAN §3 M1 "Finding people and channels"): the team's
//! public channels in a dialog, with search and Join.

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, prelude::FluentBuilder as _,
};

use crate::profile::UserProfile;
use crate::sidebar::Presence;
use crate::style::{self, Palette, TypeStyleExt as _, metrics, scaled};
use crate::t;
use crate::ui::{
    avatar::{Avatar, AvatarSize},
    button::{Button, ButtonSize, ButtonVariant},
    checkbox::Checkbox,
    dialog::{DialogHandle, dialog_description, dialog_title},
    field::Field,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    input_group::{InputGroup, InputGroupAddon, InputGroupText},
    radio_group::{RadioGroup, RadioItem},
    select::{Select, SelectEvent, SelectItem, SelectState},
    tag::Tag,
    theme::UiTheme,
};

/// A public channel the user may browse to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryChannel {
    pub id: SharedString,
    pub name: SharedString,
    pub purpose: Option<SharedString>,
    pub members: usize,
    /// Already in the user's sidebar: the row opens it instead of joining.
    pub joined: bool,
    /// The channel's URL name, which `~` links by.
    pub handle: SharedString,
    /// Archived (#965): it opens to read, and nobody joins it.
    pub archived: bool,
    /// Private: listed only when the user is in it, or was (archived).
    pub private: bool,
    /// When the user last opened it, in Unix milliseconds, for a channel
    /// they are in; 0 for one they never opened (#1514).
    pub last_viewed_at: Option<i64>,
    /// Muted, for a channel the user is in.
    pub muted: bool,
    /// When it was made, and its newest message, in Unix milliseconds,
    /// for sorting (#1832); 0 when unknown.
    pub created_at: i64,
    pub last_post_at: i64,
}

/// How Browse channels orders its list (#1832), for this dialog only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BrowseSort {
    #[default]
    Name,
    Members,
    Newest,
    Active,
}

impl BrowseSort {
    const ALL: [Self; 4] = [Self::Name, Self::Members, Self::Newest, Self::Active];

    fn id(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Members => "members",
            Self::Newest => "newest",
            Self::Active => "active",
        }
    }

    fn label(self) -> SharedString {
        match self {
            Self::Name => t!("browse-sort-name"),
            Self::Members => t!("browse-sort-members"),
            Self::Newest => t!("browse-sort-newest"),
            Self::Active => t!("browse-sort-active"),
        }
    }

    /// Puts `channels` in this order; ties keep their order by name.
    fn sort(self, channels: &mut [&DirectoryChannel]) {
        match self {
            Self::Name => {}
            Self::Members => channels.sort_by_key(|channel| std::cmp::Reverse(channel.members)),
            Self::Newest => channels.sort_by_key(|channel| std::cmp::Reverse(channel.created_at)),
            Self::Active => channels.sort_by_key(|channel| std::cmp::Reverse(channel.last_post_at)),
        }
    }
}

/// How long a channel goes unopened before "Not opened lately" lists it.
pub(crate) const STALE_AFTER_MS: i64 = 60 * 24 * 60 * 60 * 1000;

/// Whether "Not opened lately" lists `channel` at `now` (Unix ms): one the
/// user is in and has not opened for [`STALE_AFTER_MS`], leaving out the
/// channels everyone is in and a private one they alone hold, which leaving
/// would strand.
fn stale(channel: &DirectoryChannel, now: i64) -> bool {
    channel.joined
        && !channel.archived
        && !matches!(channel.handle.as_ref(), "town-square" | "off-topic")
        && !(channel.private && channel.members == 1)
        && channel
            .last_viewed_at
            .is_some_and(|seen| now - seen >= STALE_AFTER_MS)
}

/// Whether the browse search (lowercased) finds `channel`.
fn matches_query(channel: &DirectoryChannel, query: &str) -> bool {
    channel.name.to_lowercase().contains(query)
        || channel
            .purpose
            .as_ref()
            .is_some_and(|purpose| purpose.to_lowercase().contains(query))
}

/// "Last opened August 3", or "Never opened" (#1514).
fn last_opened(at: i64, now: &jiff::Zoned) -> SharedString {
    let Some(then) = (at > 0)
        .then(|| jiff::Timestamp::from_millisecond(at).ok())
        .flatten()
        .map(|then| then.to_zoned(now.time_zone().clone()))
    else {
        return t!("browse-never-opened");
    };
    let format = if then.year() == now.year() {
        "%B %-d"
    } else {
        "%B %-d, %Y"
    };
    t!(
        "browse-last-opened",
        date = then.strftime(format).to_string()
    )
}

/// Which channels Browse lists, as the official client's channel type
/// filter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum BrowseKind {
    #[default]
    Public,
    /// The private channels the user is in (#1010).
    Private,
    /// Archived channels (#965).
    Archived,
    /// Channels the user is in but has not opened lately, to leave or mute
    /// several at once (#1514).
    Stale,
}

impl BrowseKind {
    fn id(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
            Self::Archived => "archived",
            Self::Stale => "stale",
        }
    }

    fn of_id(id: &str) -> Self {
        match id {
            "private" => Self::Private,
            "archived" => Self::Archived,
            "stale" => Self::Stale,
            _ => Self::Public,
        }
    }

    fn lists(self, channel: &DirectoryChannel, now: i64) -> bool {
        match self {
            Self::Public => !channel.archived && !channel.private,
            Self::Private => !channel.archived && channel.private,
            Self::Archived => channel.archived,
            Self::Stale => stale(channel, now),
        }
    }
}

/// What the browse dialog asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectoryEvent {
    /// Join the channel and open it; the dialog already shows it joined.
    Join(SharedString),
    /// Open a channel the user is already in.
    Open(SharedString),
    /// Leave these channels (#1514); the dialog already shows them left.
    Leave(Vec<SharedString>),
    /// Mute these channels (#1514).
    Mute(Vec<SharedString>),
    /// Start or open a direct message with this person.
    Message(Box<UserProfile>),
    /// Start or open the group message with these people (2 to
    /// [`GROUP_MAX_OTHERS`], the user left out).
    MessageGroup(Vec<UserProfile>),
    /// Create a channel; sync owns the server side and the window adds
    /// the row meanwhile.
    Create {
        name: SharedString,
        /// The end of its address, `…/channels/{url}`.
        url: SharedString,
        purpose: Option<SharedString>,
        private: bool,
        /// The channel it was started from, if any (#1688).
        like: Option<Like>,
    },
    /// "Create channel" in Browse channels: the create dialog instead.
    OpenCreate,
    /// Ask the server for people matching this name: New message lists
    /// only a first batch, and a big server has more.
    FindPeople(SharedString),
}

/// The browse-channels dialog body; the window wraps it in `dialog`.
pub struct BrowseView {
    channels: Vec<DirectoryChannel>,
    team_name: SharedString,
    search: Entity<InputState>,
    kind: BrowseKind,
    /// Leaves out the channels the user is already in (#1010).
    hide_joined: bool,
    /// The user may make a channel here (#1282), so Create shows.
    can_create: bool,
    /// The channels ticked under "Not opened lately".
    ticked: Vec<SharedString>,
    /// Leave was pressed: the footer asks once for the whole batch.
    confirm_leave: bool,
    handle: DialogHandle,
    focus_search: bool,
    sort: BrowseSort,
    sort_select: Entity<SelectState>,
    list: gpui_kit::ListState,
    list_key: (String, BrowseKind, bool, BrowseSort),
    _subscription: gpui_kit::Subscription,
    _sort_subscription: gpui_kit::Subscription,
}

impl EventEmitter<DirectoryEvent> for BrowseView {}

impl BrowseView {
    pub fn new(
        team_name: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("directory-search-channels")));
        let subscription = cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify());
        let sort_select = cx.new(|cx| {
            let items = BrowseSort::ALL
                .iter()
                .map(|sort| SelectItem::new(sort.id(), sort.label()));
            let mut state = SelectState::new(items, window, cx);
            state.set_value(Some(BrowseSort::Name.id().into()), window, cx);
            state
        });
        let sort_subscription = cx.subscribe(&sort_select, |this, _, event: &SelectEvent, cx| {
            if let SelectEvent::Change(Some(value)) = event {
                this.sort = BrowseSort::ALL
                    .into_iter()
                    .find(|sort| sort.id() == value.as_ref())
                    .unwrap_or_default();
                cx.notify();
            }
        });
        Self {
            channels: Vec::new(),
            team_name: team_name.into(),
            search,
            kind: BrowseKind::default(),
            hide_joined: false,
            can_create: true,
            ticked: Vec::new(),
            confirm_leave: false,
            handle: DialogHandle::new(false),
            focus_search: false,
            sort: BrowseSort::default(),
            sort_select,
            list: gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, gpui_kit::px(500.)),
            list_key: (
                String::new(),
                BrowseKind::default(),
                false,
                BrowseSort::default(),
            ),
            _subscription: subscription,
            _sort_subscription: sort_subscription,
        }
    }

    /// Whether the team's roles let the user make a channel (#1282).
    pub fn set_can_create(&mut self, can_create: bool, cx: &mut Context<Self>) {
        self.can_create = can_create;
        cx.notify();
    }

    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    pub fn set_channels(&mut self, channels: Vec<DirectoryChannel>, cx: &mut Context<Self>) {
        self.channels = channels;
        self.ticked = self.ticked_shown(cx);
        cx.notify();
    }

    pub fn set_team_name(&mut self, name: impl Into<SharedString>, cx: &mut Context<Self>) {
        let name = name.into();
        if self.team_name != name {
            self.team_name = name;
            cx.notify();
        }
    }

    /// Opens the dialog with an empty search and the field focused.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.kind = BrowseKind::default();
        self.ticked.clear();
        self.confirm_leave = false;
        self.handle.open(window, cx);
        self.focus_search = true;
        cx.notify();
    }

    /// Sync confirmed or reverted a join.
    pub fn set_joined(&mut self, id: &str, joined: bool, cx: &mut Context<Self>) {
        if let Some(channel) = self.channels.iter_mut().find(|c| c.id.as_ref() == id) {
            channel.joined = joined;
            cx.notify();
        }
    }

    fn join(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.set_joined(&id, true, cx);
        self.handle.close(window, cx);
        cx.emit(DirectoryEvent::Join(id));
    }

    fn tick(&mut self, id: SharedString, ticked: bool, cx: &mut Context<Self>) {
        self.ticked.retain(|other| *other != id);
        if ticked {
            self.ticked.push(id);
        }
        self.confirm_leave = false;
        cx.notify();
    }

    /// The ticked channels still listed under "Not opened lately" and the
    /// search: what Mute and Leave act on.
    fn ticked_shown(&self, cx: &App) -> Vec<SharedString> {
        let now = crate::clock::now().timestamp().as_millisecond();
        let query = self.search.read(cx).value().trim().to_lowercase();
        self.ticked
            .iter()
            .filter(|id| {
                self.channels.iter().any(|channel| {
                    channel.id == **id
                        && stale(channel, now)
                        && (query.is_empty() || matches_query(channel, &query))
                })
            })
            .cloned()
            .collect()
    }

    /// Leaves the ticked channels; they drop off the list at once.
    fn leave_ticked(&mut self, cx: &mut Context<Self>) {
        let ids = self.ticked_shown(cx);
        self.ticked.clear();
        self.confirm_leave = false;
        for channel in self.channels.iter_mut() {
            if ids.contains(&channel.id) {
                channel.joined = false;
                channel.last_viewed_at = None;
            }
        }
        if !ids.is_empty() {
            cx.emit(DirectoryEvent::Leave(ids));
        }
        cx.notify();
    }

    fn mute_ticked(&mut self, cx: &mut Context<Self>) {
        let ids = self.ticked_shown(cx);
        self.ticked.clear();
        self.confirm_leave = false;
        for channel in self.channels.iter_mut() {
            if ids.contains(&channel.id) {
                channel.muted = true;
            }
        }
        if !ids.is_empty() {
            cx.emit(DirectoryEvent::Mute(ids));
        }
        cx.notify();
    }

    fn open_channel(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.handle.close(window, cx);
        cx.emit(DirectoryEvent::Open(id));
    }

    /// A channel's row; `picking` (now) under "Not opened lately", where the
    /// row ticks the channel and says when it was last opened.
    fn row(
        &self,
        channel: &DirectoryChannel,
        picking: Option<&jiff::Zoned>,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let id = channel.id.clone();
        let (row_id, button_id, tick_id) = (id.clone(), id.clone(), id.clone());
        let picking_row = picking.is_some();
        let ticked = picking_row && self.ticked.contains(&id);
        let tick_view = cx.entity().downgrade();
        let detail = match picking {
            Some(now) => channel.last_viewed_at.map(|at| last_opened(at, now)),
            None => channel.purpose.clone(),
        };
        // An archived channel opens to read, as a joined one does.
        let joined = channel.joined || channel.archived;
        let members = t!("browse-members", count = channel.members);
        let icon = match (channel.archived, channel.private) {
            (true, _) => LucideIcon::Archive,
            (false, true) => LucideIcon::Lock,
            (false, false) => LucideIcon::Hash,
        };
        let button = if joined {
            Button::new(gpui_kit::ElementId::Name(
                format!("browse.{id}.view").into(),
            ))
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm)
            .label(t!("browse-view"))
            .w(theme.space(16.))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_channel(button_id.clone(), window, cx)
            }))
        } else {
            Button::new(gpui_kit::ElementId::Name(
                format!("browse.{id}.join").into(),
            ))
            .variant(ButtonVariant::Default)
            .size(ButtonSize::Sm)
            .label(t!("browse-join"))
            .w(theme.space(16.))
            .on_click(
                cx.listener(move |this, _, window, cx| this.join(button_id.clone(), window, cx)),
            )
        };
        div()
            .id(gpui_kit::ElementId::Name(format!("browse.{id}").into()))
            .role(gpui_kit::Role::Button)
            .aria_label(if picking.is_some() {
                t!("browse-tick-channel", channel = channel.name.to_string())
            } else if joined {
                t!("browse-open-channel", channel = channel.name.to_string())
            } else {
                t!("browse-join-channel", channel = channel.name.to_string())
            })
            .px(theme.space(2.))
            .py(theme.space(1.5))
            .rounded(theme.radius.md)
            .flex()
            .items_center()
            .gap(theme.space(3.))
            .cursor_pointer()
            .hover(|style| style.bg(theme.colors.accent))
            .on_click(cx.listener(move |this, _, window, cx| {
                if picking_row {
                    this.tick(row_id.clone(), !ticked, cx)
                } else if joined {
                    this.open_channel(row_id.clone(), window, cx)
                } else {
                    this.join(row_id.clone(), window, cx)
                }
            }))
            .when(picking_row, |row| {
                row.child(
                    Checkbox::new(gpui_kit::ElementId::Name(
                        format!("browse.{id}.tick").into(),
                    ))
                    .checked(ticked)
                    .aria_label(t!(
                        "browse-tick-channel",
                        channel = channel.name.to_string()
                    ))
                    .on_change(move |&next, _, cx| {
                        tick_view
                            .update(cx, |this, cx| this.tick(tick_id.clone(), next, cx))
                            .ok();
                    }),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .gap_x(theme.space(1.5))
                    .gap_y(theme.space(0.5))
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme.space(1.5))
                            .min_w_0()
                            .child(
                                lucide(icon)
                                    .size(scaled(&theme, metrics::ICON_SMALL))
                                    .text_color(muted),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .type_style(style::UI_STRONG, &theme)
                                    .text_color(theme.colors.foreground)
                                    .child(channel.name.clone()),
                            )
                            .when(compact, |row| row.w_full()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(theme.space(1.5))
                            // No count is known offline; every channel has
                            // at least one member.
                            .when(channel.members > 0, |row| {
                                row.child(
                                    div()
                                        .flex_shrink_0()
                                        .type_style(style::META, &theme)
                                        .text_color(muted)
                                        .child(members),
                                )
                            })
                            .when(picking_row && channel.muted, |row| {
                                row.child(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .gap(theme.space(0.5))
                                        .type_style(style::META, &theme)
                                        .text_color(muted)
                                        .child(
                                            lucide(LucideIcon::BellOff)
                                                .size(scaled(&theme, metrics::ICON_SMALL))
                                                .text_color(muted),
                                        )
                                        .child(t!("browse-muted")),
                                )
                            })
                            .when(channel.joined && !channel.archived && !picking_row, |row| {
                                row.child(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .gap(theme.space(0.5))
                                        .type_style(style::META, &theme)
                                        .text_color(theme.colors.success)
                                        .child(
                                            lucide(LucideIcon::Check)
                                                .size(scaled(&theme, metrics::ICON_SMALL))
                                                .text_color(theme.colors.success),
                                        )
                                        .child(t!("browse-joined")),
                                )
                            }),
                    )
                    .children(detail.map(|purpose| {
                        div()
                            .w_full()
                            .truncate()
                            .type_style(style::META, &theme)
                            .text_color(muted)
                            .child(purpose)
                    })),
            )
            .child(button)
    }
}

impl BrowseView {
    /// "3 selected · Mute · Leave", and Leave asks once for the batch.
    fn stale_footer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let shown = self.ticked_shown(cx);
        let count = shown.len();
        let private = self
            .channels
            .iter()
            .filter(|channel| channel.private && shown.contains(&channel.id))
            .count();
        let none = count == 0;
        let row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(theme.space(2.))
            .pt(theme.space(3.))
            .border_t_1()
            .border_color(theme.colors.border);
        if self.confirm_leave {
            return row
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .type_style(style::UI, &theme)
                        .text_color(theme.colors.foreground)
                        .child(t!("browse-leave-confirm", count = count, private = private)),
                )
                .child(
                    div()
                        .flex()
                        .gap(theme.space(2.))
                        .child(
                            Button::new("browse.stale.cancel")
                                .variant(ButtonVariant::Outline)
                                .size(ButtonSize::Sm)
                                .label(t!("browse-cancel"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.confirm_leave = false;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("browse.stale.leave-confirm")
                                .variant(ButtonVariant::Destructive)
                                .size(ButtonSize::Sm)
                                .label(t!("browse-leave", count = count))
                                .on_click(cx.listener(|this, _, _, cx| this.leave_ticked(cx))),
                        ),
                );
        }
        row.child(
            div()
                .type_style(style::META, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(t!("browse-selected", count = count)),
        )
        .child(
            div()
                .flex()
                .gap(theme.space(2.))
                .child(
                    Button::new("browse.stale.mute")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .label(t!("browse-mute", count = count))
                        .disabled(none)
                        .on_click(cx.listener(|this, _, _, cx| this.mute_ticked(cx))),
                )
                .child(
                    Button::new("browse.stale.leave")
                        .variant(ButtonVariant::Destructive)
                        .size(ButtonSize::Sm)
                        .label(t!("browse-leave", count = count))
                        .disabled(none)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirm_leave = true;
                            cx.notify();
                        })),
                ),
        )
    }
}

/// Keep room for the controls and virtualize longer directories.
fn directory_virtual_list(
    id: &'static str,
    state: &gpui_kit::ListState,
    is_empty: bool,
    empty: impl FnOnce() -> SharedString,
    window: &Window,
    theme: &UiTheme,
    render_item: impl Fn(usize, &mut Window, &mut gpui_kit::App) -> gpui_kit::AnyElement + 'static,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let max_h = (window.viewport_size().height * 0.5).min(scaled(theme, metrics::ROW_HEIGHT * 12.));
    if is_empty {
        return div().id(id).max_h(max_h).flex().flex_col().child(
            div()
                .w_full()
                .py(theme.space(6.))
                .text_center()
                .type_style(style::UI, theme)
                .text_color(theme.colors.muted_foreground)
                .child(empty()),
        );
    }
    // As the unvirtualized list was: rows reach into the dialog's padding
    // (their hover fills it, clipped at the list's edge) and stand apart.
    let (count, gap) = (state.item_count(), theme.space(0.5));
    div().id(id).overflow_hidden().child(
        gpui_kit::list(state.clone(), move |ix, window, cx| {
            div()
                .when(ix + 1 < count, |row| row.pb(gap))
                .child(render_item(ix, window, cx))
                .into_any_element()
        })
        .with_sizing_behavior(gpui_kit::ListSizingBehavior::Infer)
        .max_h(max_h)
        .mx(theme.space(-2.)),
    )
}

impl Render for BrowseView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if self.focus_search {
            self.focus_search = false;
            let focus = self.search.read(cx).focus_handle(cx);
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
        let query = self.search.read(cx).value().trim().to_lowercase();
        let archived_shown = !crate::priority::Features::read(cx).no_archived_channels;
        let kind = match self.kind {
            BrowseKind::Archived if !archived_shown => BrowseKind::Public,
            kind => kind,
        };
        let now = crate::clock::now();
        let now_ms = now.timestamp().as_millisecond();
        let picking = kind == BrowseKind::Stale;
        let hide_joined =
            self.hide_joined && !matches!(kind, BrowseKind::Archived | BrowseKind::Stale);
        let mut matching: Vec<&DirectoryChannel> = self
            .channels
            .iter()
            .filter(|channel| kind.lists(channel, now_ms))
            .filter(|channel| !(hide_joined && channel.joined))
            .filter(|channel| query.is_empty() || matches_query(channel, &query))
            .collect();
        // Longest unopened first; never opened before all.
        if picking {
            matching.sort_by_key(|channel| channel.last_viewed_at);
        } else {
            self.sort.sort(&mut matching);
        }
        // Reserve room for the channel name before fitting metadata beside it.
        let compact = window.viewport_size().width < scaled(&theme, 520. * theme.text_scale);
        let matching_rows: std::rc::Rc<Vec<DirectoryChannel>> =
            std::rc::Rc::new(matching.iter().map(|channel| (*channel).clone()).collect());
        let matching_empty = matching_rows.is_empty();
        let next_key = (query.clone(), kind, hide_joined, self.sort);
        if self.list_key != next_key {
            self.list_key = next_key;
            self.list.reset(matching_rows.len());
        } else {
            crate::right_pane::fit_list(&self.list, matching_rows.len());
        }
        let listed = self
            .channels
            .iter()
            .filter(|channel| kind.lists(channel, now_ms))
            .count();
        let any_stale = self.channels.iter().any(|c| stale(c, now_ms));
        let any_private = self.channels.iter().any(|c| !c.archived && c.private);
        let any_archived = archived_shown && self.channels.iter().any(|c| c.archived);
        let view = cx.entity().downgrade();
        let filter = crate::ui::toggle_group::ToggleGroup::new("browse.filter")
            .aria_label(t!("browse-filter"))
            .segmented(true)
            .value([SharedString::from(kind.id())])
            .item(
                crate::ui::toggle_group::ToggleGroupItem::new("browse.filter.public", "public")
                    .child(t!("browse-filter-public")),
            )
            .when(any_private, |group| {
                group.item(
                    crate::ui::toggle_group::ToggleGroupItem::new(
                        "browse.filter.private",
                        "private",
                    )
                    .child(t!("browse-filter-private")),
                )
            })
            .when(any_archived, |group| {
                group.item(
                    crate::ui::toggle_group::ToggleGroupItem::new(
                        "browse.filter.archived",
                        "archived",
                    )
                    .child(t!("browse-filter-archived")),
                )
            })
            .when(any_stale, |group| {
                group.item(
                    crate::ui::toggle_group::ToggleGroupItem::new("browse.filter.stale", "stale")
                        .child(t!("browse-filter-stale")),
                )
            })
            .on_change(move |next, _, cx| {
                let kind = next
                    .first()
                    .map_or(BrowseKind::Public, |value| BrowseKind::of_id(value));
                view.update(cx, |this, cx| {
                    this.kind = kind;
                    this.ticked.clear();
                    this.confirm_leave = false;
                    cx.notify();
                })
                .ok();
            });
        let hide_view = cx.entity().downgrade();
        let hide_joined_box = div()
            .flex()
            .items_center()
            .gap(theme.space(2.))
            .child(
                Checkbox::new("browse.hide-joined")
                    .checked(self.hide_joined)
                    .disabled(matches!(kind, BrowseKind::Archived | BrowseKind::Stale))
                    .aria_label(t!("browse-hide-joined"))
                    .on_change(move |&next, _, cx| {
                        hide_view
                            .update(cx, |this, cx| {
                                this.hide_joined = next;
                                cx.notify();
                            })
                            .ok();
                    }),
            )
            .child(
                div()
                    .type_style(style::UI, &theme)
                    .text_color(theme.colors.foreground)
                    .child(t!("browse-hide-joined")),
            );
        let create_view = cx.entity().downgrade();
        div()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .gap(theme.space(2.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(theme.space(1.))
                            .min_w_0()
                            .child(dialog_title("browse.title", cx).child(t!("browse-title")))
                            .child(dialog_description("browse.description", cx).child(
                                match kind {
                                    BrowseKind::Archived => t!(
                                        "browse-description-archived",
                                        count = listed,
                                        team = self.team_name.to_string()
                                    ),
                                    BrowseKind::Stale => {
                                        t!("browse-description-stale", count = listed)
                                    }
                                    BrowseKind::Private => t!(
                                        "browse-description-private",
                                        count = listed,
                                        team = self.team_name.to_string()
                                    ),
                                    BrowseKind::Public => t!(
                                        "browse-description",
                                        count = listed,
                                        team = self.team_name.to_string()
                                    ),
                                },
                            )),
                    )
                    .when(self.can_create, |row| {
                        row.child(
                            Button::new("browse.create")
                                .variant(ButtonVariant::Outline)
                                .size(ButtonSize::Sm)
                                .label(t!("create-channel-title"))
                                .on_click(move |_, window, cx| {
                                    create_view
                                        .update(cx, |this, cx| {
                                            this.handle.close(window, cx);
                                            cx.emit(DirectoryEvent::OpenCreate);
                                        })
                                        .ok();
                                }),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(2.))
                    .flex_wrap()
                    .child(
                        div()
                            .flex_grow(1.)
                            .flex_basis(theme.text(180.))
                            .min_w_0()
                            .child(
                                Input::new(&self.search)
                                    .aria_label(t!("directory-search-channels")),
                            ),
                    )
                    .when(!picking, |row| {
                        row.child(
                            div().flex_grow(1.).flex_basis(theme.text(150.)).child(
                                Select::new(&self.sort_select).aria_label(t!("browse-sort")),
                            ),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .justify_between()
                    .gap(theme.space(2.))
                    .when(any_private || any_archived || any_stale, |row| {
                        row.child(
                            div()
                                .id("browse.types")
                                .max_w_full()
                                .overflow_x_scroll()
                                .child(filter),
                        )
                    })
                    .when(!picking, |row| row.child(hide_joined_box)),
            )
            .child(directory_virtual_list(
                "browse.list",
                &self.list,
                matching_empty,
                || {
                    if !query.is_empty() {
                        t!("browse-no-match", query = query.to_string())
                    } else if hide_joined {
                        t!("browse-all-joined")
                    } else {
                        t!("browse-none")
                    }
                },
                window,
                &theme,
                {
                    let rows = std::rc::Rc::clone(&matching_rows);
                    let row_gap = theme.space(0.5);
                    let row_now = now.clone();
                    cx.processor(move |this, index: usize, _, cx| {
                        let Some(channel) = rows.get(index) else {
                            return div().into_any_element();
                        };
                        div()
                            .pb(row_gap)
                            .child(this.row(channel, picking.then_some(&row_now), compact, cx))
                            .into_any_element()
                    })
                },
            ))
            .when(picking && !matching_empty, |body| {
                body.child(self.stale_footer(cx))
            })
    }
}

/// The most people a group message holds besides the user: Mattermost
/// groups have 3 to 8 members.
pub const GROUP_MAX_OTHERS: usize = 7;

/// The longest channel name the server takes.
pub const CHANNEL_NAME_MAX: usize = 64;

/// The "New message" dialog: pick a person to message, or tick several
/// for a group message.
pub struct NewMessageView {
    profiles: Vec<UserProfile>,
    /// The people ticked for a group message, in the order picked.
    selected: Vec<UserProfile>,
    search: Entity<InputState>,
    list: gpui_kit::ListState,
    list_key: String,
    handle: DialogHandle,
    focus_search: bool,
    _subscription: gpui_kit::Subscription,
}

impl EventEmitter<DirectoryEvent> for NewMessageView {}

impl NewMessageView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("directory-search-people")));
        let subscription = cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.enter(window, cx);
                } else {
                    if matches!(event, InputEvent::Change) {
                        let term = this.search.read(cx).value().trim().to_string();
                        if !term.is_empty() {
                            cx.emit(DirectoryEvent::FindPeople(term.into()));
                        }
                    }
                    cx.notify();
                }
            },
        );
        Self {
            profiles: Vec::new(),
            selected: Vec::new(),
            search,
            list: gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, gpui_kit::px(500.)),
            list_key: String::new(),
            handle: DialogHandle::new(false),
            focus_search: false,
            _subscription: subscription,
        }
    }

    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    pub fn set_profiles(&mut self, profiles: Vec<UserProfile>, cx: &mut Context<Self>) {
        self.profiles = profiles;
        cx.notify();
    }

    /// Adds the people the server found for a search to the list, so
    /// someone past the first batch can still be messaged.
    pub fn add_found(&mut self, found: Vec<UserProfile>, cx: &mut Context<Self>) {
        let before = self.profiles.len();
        for person in found {
            if !self
                .profiles
                .iter()
                .any(|known| known.user_id == person.user_id)
            {
                self.profiles.push(person);
            }
        }
        if self.profiles.len() != before {
            cx.notify();
        }
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_with(Vec::new(), window, cx);
    }

    /// Opens the dialog with `people` already ticked: "Add members" on a
    /// group message, whose members are fixed, starts a bigger group.
    pub fn open_with(
        &mut self,
        people: Vec<UserProfile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = people;
        self.selected.truncate(GROUP_MAX_OTHERS);
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.handle.open(window, cx);
        self.focus_search = true;
        cx.notify();
    }

    /// The people the search matches, in list order.
    fn matches(&self, cx: &gpui_kit::App) -> Vec<UserProfile> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        self.profiles
            .iter()
            .filter(|profile| {
                query.is_empty()
                    || profile.display_name.to_lowercase().contains(&query)
                    || profile.username.to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    }

    fn is_selected(&self, user_id: &str) -> bool {
        self.selected
            .iter()
            .any(|person| person.user_id.as_ref() == user_id)
    }

    fn is_full(&self) -> bool {
        self.selected.len() >= GROUP_MAX_OTHERS
    }

    /// Enter in the search: with nobody ticked it messages the first match,
    /// as before groups; while picking a group it ticks the first match, and
    /// on an empty search it starts the conversation.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query_empty = self.search.read(cx).value().trim().is_empty();
        if self.selected.is_empty() {
            if let Some(first) = self.matches(cx).first().cloned() {
                self.message(first, window, cx);
            }
        } else if query_empty {
            self.go(window, cx);
        } else if let Some(first) = self
            .matches(cx)
            .into_iter()
            .find(|profile| !self.is_selected(&profile.user_id))
        {
            self.toggle(first, cx);
            self.search
                .update(cx, |search, cx| search.set_value("", window, cx));
        }
    }

    fn toggle(&mut self, profile: UserProfile, cx: &mut Context<Self>) {
        match self
            .selected
            .iter()
            .position(|person| person.user_id == profile.user_id)
        {
            Some(index) => {
                self.selected.remove(index);
            }
            None if !self.is_full() => self.selected.push(profile),
            None => {}
        }
        cx.notify();
    }

    /// A click on a person: messages them straight away, unless a group is
    /// being picked, when it ticks them.
    fn pick(&mut self, profile: UserProfile, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.message(profile, window, cx);
        } else {
            self.toggle(profile, cx);
        }
    }

    fn message(&mut self, profile: UserProfile, window: &mut Window, cx: &mut Context<Self>) {
        self.handle.close(window, cx);
        cx.emit(DirectoryEvent::Message(Box::new(profile)));
    }

    /// Opens the conversation with everyone ticked: one person is a direct
    /// message, more a group message.
    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut people = std::mem::take(&mut self.selected);
        match people.len() {
            0 => {}
            1 => {
                if let Some(person) = people.pop() {
                    self.message(person, window, cx);
                }
            }
            _ => {
                self.handle.close(window, cx);
                cx.emit(DirectoryEvent::MessageGroup(people));
            }
        }
    }

    fn row(
        &self,
        profile: &UserProfile,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let palette = Palette::read(cx);
        let dot = match profile.presence {
            Presence::Online => palette.online,
            Presence::Away => palette.away,
            Presence::Dnd => palette.dnd,
            Presence::Offline | Presence::OutOfOffice => theme.colors.muted_foreground,
        };
        let initial = profile.display_name.to_string();
        let username = profile.username.clone();
        let chosen = profile.clone();
        let ticked = profile.clone();
        let checked = self.is_selected(&profile.user_id);
        let box_view = cx.weak_entity();
        div()
            .id(gpui_kit::ElementId::Name(
                format!("new-message.{username}").into(),
            ))
            .role(gpui_kit::Role::Button)
            .aria_label(t!(
                "new-message-person",
                name = profile.display_name.to_string()
            ))
            .py(theme.space(1.5))
            .flex_shrink_0()
            .px(theme.space(2.))
            .rounded(theme.radius.md)
            .flex()
            .items_center()
            .gap(theme.space(3.))
            .cursor_pointer()
            .hover(|style| style.bg(theme.colors.accent))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(chosen.clone(), window, cx)))
            // Ticking someone never also messages them from the row.
            .child(
                div()
                    .id(gpui_kit::ElementId::Name(
                        format!("new-message.{username}.tick").into(),
                    ))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        Checkbox::new(gpui_kit::ElementId::Name(
                            format!("new-message.{username}.checkbox").into(),
                        ))
                        .checked(checked)
                        .disabled(!checked && self.is_full())
                        .aria_label(t!(
                            "new-message-add-to-group",
                            name = profile.display_name.to_string()
                        ))
                        .on_change(move |_, _, cx| {
                            box_view
                                .update(cx, |this, cx| this.toggle(ticked.clone(), cx))
                                .ok();
                        }),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .child(crate::avatars::with_picture(
                        Avatar::new(gpui_kit::ElementId::Name(
                            format!("new-message.{username}.avatar").into(),
                        ))
                        .size(AvatarSize::Sm)
                        .initials(initial)
                        .aria_label(profile.display_name.clone()),
                        &profile.user_id,
                        cx,
                    ))
                    .child(
                        div()
                            .absolute()
                            .bottom(gpui_kit::px(-1.))
                            .right(gpui_kit::px(-1.))
                            .size(gpui_kit::px(9.))
                            .rounded_full()
                            .bg(dot)
                            .border_2()
                            .border_color(theme.colors.popover),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .flex_col()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .type_style(style::UI_STRONG, &theme)
                            .text_color(theme.colors.foreground)
                            .child(profile.display_name.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .type_style(style::META, &theme)
                            .text_color(theme.colors.muted_foreground)
                            .child(format!("@{username}")),
                    ),
            )
            .when(!compact, |row| {
                row.when_some(profile.position.clone(), |row, position| {
                    row.child(
                        div()
                            .ml_auto()
                            .max_w(gpui_kit::relative(0.35))
                            .truncate()
                            .type_style(style::META, &theme)
                            .text_color(theme.colors.muted_foreground)
                            .child(position),
                    )
                })
            })
    }

    /// The ticked people as removable tags above the list.
    fn picked(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let view = cx.weak_entity();
        div()
            .flex()
            .flex_wrap()
            .gap(theme.space(1.5))
            .children(self.selected.iter().map(|person| {
                let view = view.clone();
                let removed = person.clone();
                Tag::new(
                    gpui_kit::ElementId::Name(
                        format!("new-message.picked.{}", person.username).into(),
                    ),
                    person.display_name.clone(),
                )
                .on_remove(move |_, _, cx| {
                    view.update(cx, |this, cx| this.toggle(removed.clone(), cx))
                        .ok();
                })
            }))
    }
}

impl Render for NewMessageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if self.focus_search {
            self.focus_search = false;
            let focus = self.search.read(cx).focus_handle(cx);
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
        let query = self.search.read(cx).value().trim().to_lowercase();
        let compact = window.viewport_size().width < scaled(&theme, 420. * theme.text_scale);
        let matched: std::rc::Rc<Vec<UserProfile>> = std::rc::Rc::new(self.matches(cx));
        let next_key = query.clone();
        if self.list_key != next_key {
            self.list_key = next_key;
            self.list.reset(matched.len());
        } else {
            crate::right_pane::fit_list(&self.list, matched.len());
        }
        let count = self.selected.len();
        let note = if count == 0 {
            t!("new-message-description")
        } else if self.is_full() {
            t!("new-message-group-full")
        } else {
            t!("new-message-group-room", count = GROUP_MAX_OTHERS - count)
        };
        div()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(1.))
                    .child(dialog_title("new-message.title", cx).child(t!("new-message-title")))
                    .child(dialog_description("new-message.description", cx).child(note)),
            )
            .when(count > 0, |this| this.child(self.picked(cx)))
            .child(Input::new(&self.search).aria_label(t!("directory-search-people")))
            .child(directory_virtual_list(
                "new-message.list",
                &self.list,
                matched.is_empty(),
                || t!("directory-nobody-matches", query = query.to_string()),
                window,
                &theme,
                {
                    let row_gap = theme.space(0.5);
                    cx.processor(move |this, index: usize, _, cx| {
                        let Some(profile) = matched.get(index) else {
                            return div().into_any_element();
                        };
                        div()
                            .pb(row_gap)
                            .child(this.row(profile, compact, cx))
                            .into_any_element()
                    })
                },
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(2.))
                    .flex_wrap()
                    .justify_end()
                    .child(
                        Button::new("new-message.cancel")
                            .variant(ButtonVariant::Outline)
                            .label(t!("directory-cancel"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.handle.close(window, cx);
                            })),
                    )
                    .when(count > 0, |row| {
                        row.child(
                            Button::new("new-message.go")
                                .variant(ButtonVariant::Default)
                                .label(t!("new-message-go", count = count))
                                .on_click(cx.listener(|this, _, window, cx| this.go(window, cx))),
                        )
                    }),
            )
    }
}

/// Mattermost's channel name rules: 2 to 64 lowercase letters, digits,
/// dashes or underscores, derived from the display name.
pub fn channel_handle(name: &str) -> String {
    let mut handle = String::new();
    for c in name.trim().chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() || c == '_' {
            handle.push(c);
        } else if (c == ' ' || c == '-') && !handle.ends_with('-') && !handle.is_empty() {
            handle.push('-');
        }
    }
    while handle.contains("__") {
        handle = handle.replace("__", "_");
    }
    let mut handle = handle.trim_matches(['-', '_']).to_owned();
    handle.truncate(64);
    handle.trim_end_matches(['-', '_']).to_owned()
}

/// What "New channel like this" (#1688) carries over that the dialog
/// has no field for: the header, and the sidebar category to file the
/// new channel in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Like {
    /// The channel's name, for the line that says where things come from.
    pub name: SharedString,
    pub header: Option<SharedString>,
    pub purpose: Option<SharedString>,
    pub private: bool,
    /// A custom or favorites category; the default Channels needs no move.
    pub category: Option<SharedString>,
}

/// The "Create channel" dialog: name, purpose, public or private.
pub struct CreateChannelView {
    /// Started from another channel (#1688).
    like: Option<Like>,
    name: Entity<InputState>,
    /// The end of the address, once the user chose Edit: it stops
    /// following the name, as in Mattermost.
    url: Entity<InputState>,
    editing_url: bool,
    /// The address up to the handle, `{server}/{team}/channels/`.
    prefix: Option<SharedString>,
    purpose: Entity<InputState>,
    private: bool,
    /// Which kinds the team's roles let the user make (#1282).
    rights: crate::teams::TeamRights,
    handle: DialogHandle,
    focus_name: bool,
    _subscriptions: Vec<gpui_kit::Subscription>,
}

impl EventEmitter<DirectoryEvent> for CreateChannelView {}

impl CreateChannelView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. design-reviews"));
        let purpose = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("create-channel-purpose-placeholder"))
        });
        let url = cx.new(|cx| InputState::new(window, cx));
        let subscriptions = vec![
            cx.subscribe(&name, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe(&url, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe(&purpose, |_, _, _: &InputEvent, cx| cx.notify()),
        ];
        Self {
            like: None,
            name,
            url,
            editing_url: false,
            prefix: None,
            purpose,
            private: false,
            rights: crate::teams::TeamRights::default(),
            handle: DialogHandle::new(false),
            focus_name: false,
            _subscriptions: subscriptions,
        }
    }

    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    /// Opens the dialog empty; `prefix` is the address up to the handle,
    /// when the team is known.
    pub fn open(
        &mut self,
        prefix: Option<SharedString>,
        rights: crate::teams::TeamRights,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prefix = prefix;
        self.rights = rights;
        self.like = None;
        self.editing_url = false;
        self.name
            .update(cx, |field, cx| field.set_value(name, window, cx));
        self.purpose
            .update(cx, |purpose, cx| purpose.set_value("", window, cx));
        // Public unless only private channels are allowed.
        self.private = !rights.create_public && rights.create_private;
        self.handle.open(window, cx);
        self.focus_name = true;
        cx.notify();
    }

    /// The dialog filled in from another channel (#1688): its purpose
    /// and visibility where the team allows that kind, with the rest kept
    /// for when the channel exists.
    pub fn open_like(
        &mut self,
        prefix: Option<SharedString>,
        rights: crate::teams::TeamRights,
        like: Like,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open(prefix, rights, "", window, cx);
        if let Some(purpose) = like.purpose.clone() {
            self.purpose
                .update(cx, |field, cx| field.set_value(purpose, window, cx));
        }
        if (like.private && rights.create_private) || (!like.private && rights.create_public) {
            self.private = like.private;
        }
        self.like = Some(like);
        cx.notify();
    }

    fn handle_text(&self, cx: &App) -> String {
        if self.editing_url {
            self.url.read(cx).value().trim().to_string()
        } else {
            channel_handle(&self.name.read(cx).value())
        }
    }

    fn can_create(&self, cx: &App) -> bool {
        let handle = self.handle_text(cx);
        !self.name.read(cx).value().trim().is_empty()
            && crate::channel_settings::url_problem(&handle).is_none()
    }

    /// Edit beside the address: the handle becomes a box of its own.
    fn edit_url(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.handle_text(cx);
        self.editing_url = true;
        self.url.update(cx, |url, cx| {
            url.set_value(&handle, window, cx);
        });
        let focus = self.url.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Under the name: the address it gets and Edit, or the box to type
    /// one, as Mattermost's.
    fn address(&self, theme: &UiTheme, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let prefix = self.prefix.clone().unwrap_or_else(|| "~".into());
        if self.editing_url {
            let problem = crate::channel_settings::url_problem(&self.handle_text(cx));
            let group = InputGroup::new("create-channel.url.group", Input::new(&self.url)).addon(
                InputGroupAddon::new("create-channel.url.prefix").child(
                    InputGroupText::new()
                        .min_w_0()
                        .max_w(theme.space(64.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(div().truncate().child(prefix)),
                ),
            );
            let field = Field::from_control("create-channel.url", group)
                .label(t!("channel-edit-url-label"));
            return Some(
                match problem {
                    Some(problem) => field.error(problem),
                    None => field.description(t!("channel-edit-url-hint")),
                }
                .into_any_element(),
            );
        }
        let handle = self.handle_text(cx);
        if self.name.read(cx).value().trim().is_empty() {
            return None;
        }
        // A name with too few Latin letters or digits, such as one in
        // another script, needs an address typed by hand.
        if handle.chars().count() < 2 {
            return Some(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(1.))
                    .type_style(style::META, theme)
                    .text_color(theme.colors.destructive)
                    .child(t!("create-channel-url-needed"))
                    .child(
                        Button::new("create-channel.url.edit")
                            .variant(ButtonVariant::Link)
                            .size(ButtonSize::Sm)
                            .label(t!("create-channel-url-edit"))
                            .on_click(cx.listener(|this, _, window, cx| this.edit_url(window, cx))),
                    )
                    .into_any_element(),
            );
        }
        Some(
            div()
                .flex()
                .items_center()
                .gap(theme.space(1.))
                .min_w_0()
                .type_style(style::META, theme)
                .text_color(theme.colors.muted_foreground)
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(t!("create-channel-url", url = format!("{prefix}{handle}"))),
                )
                .child(
                    Button::new("create-channel.url.edit")
                        .variant(ButtonVariant::Link)
                        .size(ButtonSize::Sm)
                        .label(t!("create-channel-url-edit"))
                        .on_click(cx.listener(|this, _, window, cx| this.edit_url(window, cx))),
                )
                .into_any_element(),
        )
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_create(cx) {
            return;
        }
        let url: SharedString = self.handle_text(cx).into();
        let name: SharedString = self.name.read(cx).value().trim().to_string().into();
        let purpose = self.purpose.read(cx).value().trim().to_string();
        let purpose = (!purpose.is_empty()).then(|| purpose.into());
        self.handle.close(window, cx);
        cx.emit(DirectoryEvent::Create {
            name,
            url,
            purpose,
            private: self.private,
            like: self.like.take(),
        });
    }
}

impl Render for CreateChannelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if self.focus_name {
            self.focus_name = false;
            let focus = self.name.read(cx).focus_handle(cx);
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
        let address = self.address(&theme, cx);
        let can_create = self.can_create(cx);
        let view = cx.weak_entity();
        div()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(1.))
                    .child(
                        dialog_title("create-channel.title", cx).child(t!("create-channel-title")),
                    )
                    .when_some(self.like.as_ref(), |header, like| {
                        header.child(
                            dialog_description("create-channel.description", cx)
                                .child(t!("create-channel-like", channel = like.name.to_string())),
                        )
                    }),
            )
            .child(
                Field::new("create-channel.name", &self.name)
                    .label(t!("create-channel-name"))
                    .required(true)
                    .when(address.is_none(), |field| {
                        field.description(t!("create-channel-name-hint"))
                    }),
            )
            .children(address)
            .child(
                Field::new("create-channel.purpose", &self.purpose)
                    .label(t!("create-channel-purpose"))
                    .description(t!("create-channel-purpose-hint")),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(2.))
                    .child(
                        div()
                            .type_style(style::UI_STRONG, &theme)
                            .text_color(theme.colors.foreground)
                            .child(t!("create-channel-visibility")),
                    )
                    .child(
                        RadioGroup::new("create-channel.visibility")
                            .aria_label(t!("create-channel-visibility"))
                            .value(if self.private { "private" } else { "public" })
                            .item(
                                RadioItem::new("create-channel.public", "public")
                                    .label(t!("create-channel-public-label"))
                                    .disabled(!self.rights.create_public),
                            )
                            .item(
                                RadioItem::new("create-channel.private", "private")
                                    .label(t!("create-channel-private-label"))
                                    .disabled(!self.rights.create_private),
                            )
                            .on_change(move |value, _, cx| {
                                view.update(cx, |this, cx| {
                                    this.private = value.as_ref() == "private";
                                    cx.notify();
                                })
                                .ok();
                            }),
                    )
                    .child(
                        div()
                            .type_style(style::META, &theme)
                            .text_color(theme.colors.muted_foreground)
                            .child(if self.private {
                                t!("create-channel-private")
                            } else {
                                t!("create-channel-public")
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.space(2.))
                    .pt(theme.space(2.))
                    .child(
                        Button::new("create-channel.cancel")
                            .variant(ButtonVariant::Outline)
                            .label(t!("directory-cancel"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.handle.close(window, cx);
                            })),
                    )
                    .child(
                        Button::new("create-channel.create")
                            .variant(ButtonVariant::Default)
                            .disabled(!can_create)
                            .label(t!("create-channel-create"))
                            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                    ),
            )
    }
}

/// What the Add members dialog decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddMembersEvent {
    /// Add these people (by user id) to the channel the dialog was opened for.
    Add(Vec<UserProfile>),
    /// Invite people to the team the dialog was opened for (#962): those
    /// already on the server, and email invites.
    InviteToTeam {
        people: Vec<UserProfile>,
        emails: Vec<String>,
        /// Invite the emails as guests of these channels (#1275); empty
        /// invites them as members.
        guest_channels: Vec<String>,
        /// The guest invite's own words for its email; may be empty.
        message: String,
    },
    /// A user group was picked (#1069): its people, once the server says
    /// who they are, get ticked.
    GroupMembers(String),
    /// Nobody on the team matched the search: open the team's Invite people,
    /// as Mattermost's "Invite them to the team" link does.
    InviteToTeamInstead,
}

/// A channel Invite people can let guests into (#1275).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestChannel {
    pub id: SharedString,
    pub name: SharedString,
    pub private: bool,
}

/// What Invite people knows about the team it adds to (#962).
#[derive(Clone, Debug, Default)]
struct TeamInvite {
    /// The team's invite link, when the user may invite.
    link: Option<SharedString>,
    copied: bool,
    emails: Option<Entity<InputState>>,
    /// The team's channels a guest can be let into (#1275); empty when
    /// guests can't be invited.
    channels: Vec<GuestChannel>,
    /// Inviting guests rather than members.
    as_guest: bool,
    /// The channels ticked for the guests.
    guest_channels: Vec<SharedString>,
    /// A message for the guests' email, once "Set a custom message" is
    /// picked.
    message: Option<Entity<TextareaState>>,
}

enum AddEntry {
    Group(matty_api::models::Group),
    GuestChannel(GuestChannel),
    HandleList {
        ids: Vec<SharedString>,
        missing: Vec<String>,
    },
    Person(UserProfile),
    Member(UserProfile),
}

/// The "Add members" dialog: a searchable, multi-select people list.
pub struct AddMembersView {
    channel: SharedString,
    profiles: Vec<UserProfile>,
    /// People already in the channel, shown greyed out when a search
    /// finds them, as the official client does.
    members: Vec<UserProfile>,
    /// The people to offer are on their way from the server.
    loading: bool,
    selected: Vec<SharedString>,
    search: Entity<InputState>,
    handle: DialogHandle,
    focus_search: bool,
    /// Set while the dialog invites people to a team instead.
    team: Option<TeamInvite>,
    /// The user group whose people are on their way (#1069).
    group_pending: Option<String>,
    /// The channel's membership follows linked groups, so only their
    /// members can be added (#958).
    group_synced: bool,
    list: gpui_kit::ListState,
    list_key: (String, bool),
    _subscription: gpui_kit::Subscription,
    _emails_subscription: Option<gpui_kit::Subscription>,
}

impl EventEmitter<AddMembersEvent> for AddMembersView {}

/// The addresses in a comma or space separated list that look like email
/// addresses.
fn email_list(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(str::trim)
        .filter(|part| {
            part.split_once('@')
                .is_some_and(|(user, host)| !user.is_empty() && host.contains('.'))
        })
        .map(str::to_owned)
        .collect()
}

/// A pasted list of people such as `@ada, @grace bob` (#1862): the ids of
/// the `profiles` it names, in the list's order, and the names nobody
/// matches. A search is a list only when it names two or more people by
/// their exact username, so "ada lovelace" stays a plain search.
fn handle_list(
    query: &str,
    profiles: &[UserProfile],
    members: &[UserProfile],
) -> Option<(Vec<SharedString>, Vec<String>)> {
    let names: Vec<&str> = query
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(|name| name.trim().trim_start_matches('@'))
        .filter(|name| !name.is_empty())
        .collect();
    if names.len() < 2 {
        return None;
    }
    let find = |people: &[UserProfile], name: &str| {
        people
            .iter()
            .find(|person| person.username.eq_ignore_ascii_case(name))
            .map(|person| person.user_id.clone())
    };
    let mut found = Vec::new();
    let mut missing = Vec::new();
    let mut known = 0;
    for name in names {
        if let Some(id) = find(profiles, name) {
            known += 1;
            if !found.contains(&id) {
                found.push(id);
            }
        } else if find(members, name).is_some() {
            known += 1;
        } else if !missing
            .iter()
            .any(|missed: &String| missed.eq_ignore_ascii_case(name))
        {
            missing.push(name.to_owned());
        }
    }
    (known >= 2).then_some((found, missing))
}

impl AddMembersView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("directory-search-people")));
        let subscription = cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify());
        Self {
            channel: SharedString::default(),
            profiles: Vec::new(),
            members: Vec::new(),
            loading: false,
            selected: Vec::new(),
            search,
            handle: DialogHandle::new(false),
            focus_search: false,
            team: None,
            group_pending: None,
            group_synced: false,
            list: gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, gpui_kit::px(500.)),
            list_key: (String::new(), false),
            _subscription: subscription,
            _emails_subscription: None,
        }
    }

    /// Opens Invite people for `team` (#962): people on the server who
    /// are not on it, or `None` while the server finds them.
    pub fn open_for_team(
        &mut self,
        team: SharedString,
        profiles: Option<Vec<UserProfile>>,
        channels: Vec<GuestChannel>,
        group_synced: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let emails =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("invite-emails-placeholder")));
        self._emails_subscription =
            Some(cx.subscribe(&emails, |_, _, _: &InputEvent, cx| cx.notify()));
        self.open(team, profiles, window, cx);
        let features = crate::priority::Features::read(cx);
        // Without email invitations the server refuses every address,
        // guests' too.
        // A group-synced team takes only its groups' members, so no one
        // can join by email or as a guest.
        let email_invites = features.email_invites && !group_synced;
        let guest_invites = features.guest_invites && email_invites;
        self.team = Some(TeamInvite {
            emails: email_invites.then_some(emails),
            channels: if guest_invites { channels } else { Vec::new() },
            ..TeamInvite::default()
        });
        self.group_synced = group_synced;
    }

    fn inviting_guests(&self) -> bool {
        self.team.as_ref().is_some_and(|team| team.as_guest)
    }

    /// Switches Invite people between members and guests (#1275).
    fn set_as_guest(&mut self, as_guest: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(team) = self.team.as_mut() else {
            return;
        };
        if team.as_guest == as_guest {
            return;
        }
        team.as_guest = as_guest;
        let placeholder = if as_guest {
            t!("invite-guest-search-channels")
        } else {
            t!("directory-search-people")
        };
        self.search.update(cx, |search, cx| {
            search.set_value("", window, cx);
            search.set_placeholder(placeholder, window, cx);
        });
        cx.notify();
    }

    /// "Invite as: Member | Guest", as the official client offers it.
    fn invite_as(&self, as_guest: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let view = cx.weak_entity();
        div()
            .flex()
            .items_center()
            .gap(theme.space(3.))
            .child(
                div()
                    .type_style(style::UI, &theme)
                    .text_color(theme.colors.muted_foreground)
                    .child(t!("invite-as")),
            )
            .child(
                crate::ui::toggle_group::ToggleGroup::new("invite.as")
                    .aria_label(t!("invite-as"))
                    .segmented(true)
                    .value([SharedString::from(if as_guest {
                        "guest"
                    } else {
                        "member"
                    })])
                    .item(
                        crate::ui::toggle_group::ToggleGroupItem::new("invite.as.member", "member")
                            .child(t!("invite-as-member")),
                    )
                    .item(
                        crate::ui::toggle_group::ToggleGroupItem::new("invite.as.guest", "guest")
                            .child(t!("invite-as-guest")),
                    )
                    .on_change(move |next, window, cx| {
                        let Some(value) = next.first() else {
                            return;
                        };
                        let as_guest = value.as_ref() == "guest";
                        view.update(cx, |this, cx| this.set_as_guest(as_guest, window, cx))
                            .ok();
                    }),
            )
    }

    fn toggle_guest_channel(&mut self, channel_id: SharedString, cx: &mut Context<Self>) {
        let Some(team) = self.team.as_mut() else {
            return;
        };
        match team.guest_channels.iter().position(|id| *id == channel_id) {
            Some(index) => {
                team.guest_channels.remove(index);
            }
            None => team.guest_channels.push(channel_id),
        }
        cx.notify();
    }

    fn guest_channel_row(
        &self,
        channel: &GuestChannel,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let (id, name) = (&channel.id, &channel.name);
        let checked = self
            .team
            .as_ref()
            .is_some_and(|team| team.guest_channels.contains(id));
        let (row_id, box_id) = (id.clone(), id.clone());
        let box_view = cx.weak_entity();
        div()
            .id(gpui_kit::ElementId::Name(
                format!("invite.guest-channel.{id}").into(),
            ))
            .h(scaled(&theme, metrics::ROW_HEIGHT + 8.))
            .flex_shrink_0()
            .px(theme.space(2.))
            .rounded(theme.radius.md)
            .flex()
            .items_center()
            .gap(theme.space(3.))
            .cursor_pointer()
            .hover(|style| style.bg(theme.colors.accent))
            .on_click(
                cx.listener(move |this, _, _, cx| this.toggle_guest_channel(row_id.clone(), cx)),
            )
            .child(
                // The row toggles on a click too; a click on the box must
                // not reach it, or the box toggles twice.
                div()
                    .id(gpui_kit::ElementId::Name(
                        format!("invite.guest-channel.{id}.checkbox-cell").into(),
                    ))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        Checkbox::new(gpui_kit::ElementId::Name(
                            format!("invite.guest-channel.{id}.checkbox").into(),
                        ))
                        .checked(checked)
                        .aria_label(name.clone())
                        .on_change(move |_, _, cx| {
                            box_view
                                .update(cx, |this, cx| {
                                    this.toggle_guest_channel(box_id.clone(), cx)
                                })
                                .ok();
                        }),
                    ),
            )
            .child(
                lucide(if channel.private {
                    LucideIcon::Lock
                } else {
                    LucideIcon::Hash
                })
                .size(scaled(&theme, 14.))
                .text_color(theme.colors.muted_foreground),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .type_style(style::UI, &theme)
                    .text_color(theme.colors.foreground)
                    .child(name.clone()),
            )
    }

    /// The team's invite link, once the server answered.
    pub fn set_invite_link(&mut self, link: Option<SharedString>, cx: &mut Context<Self>) {
        if let Some(team) = self.team.as_mut() {
            team.link = link;
            cx.notify();
        }
    }

    fn copy_invite_link(&mut self, cx: &mut Context<Self>) {
        if let Some(team) = self.team.as_mut()
            && let Some(link) = &team.link
        {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(link.to_string()));
            team.copied = true;
            cx.notify();
        }
    }

    fn typed_emails(&self, cx: &App) -> Vec<String> {
        self.team
            .as_ref()
            .and_then(|team| team.emails.as_ref())
            .map(|emails| email_list(&emails.read(cx).value()))
            .unwrap_or_default()
    }

    /// The dialog's open state, for the window's `dialog` wrapper.
    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    /// Opens the dialog for `channel` with `profiles` to choose from:
    /// people not yet in it, or `None` while the server finds them.
    pub fn open(
        &mut self,
        channel: SharedString,
        profiles: Option<Vec<UserProfile>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.channel = channel;
        self.team = None;
        self.group_synced = false;
        self.members.clear();
        self.loading = profiles.is_none();
        self.profiles = profiles.unwrap_or_default();
        self.selected.clear();
        self.group_pending = None;
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.handle.open(window, cx);
        self.focus_search = true;
        cx.notify();
    }

    /// The people already in the channel, for searches that find them.
    pub fn set_members(&mut self, members: Vec<UserProfile>, cx: &mut Context<Self>) {
        self.members = members;
        cx.notify();
    }

    /// Says that only the linked groups' members can join (#958).
    pub fn set_group_synced(&mut self, group_synced: bool, cx: &mut Context<Self>) {
        self.group_synced = group_synced;
        cx.notify();
    }

    /// The people the server found to add (#208).
    pub fn set_profiles(&mut self, profiles: Vec<UserProfile>, cx: &mut Context<Self>) {
        self.profiles = profiles;
        self.loading = false;
        cx.notify();
    }

    /// Ticks the people of the group the user picked who can still be
    /// added; the others are in the channel already, or not on the team.
    pub fn set_group_members(
        &mut self,
        group_id: &str,
        user_ids: &[SharedString],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.group_pending.as_deref() != Some(group_id) {
            return;
        }
        self.group_pending = None;
        for profile in &self.profiles {
            if user_ids.contains(&profile.user_id) && !self.selected.contains(&profile.user_id) {
                self.selected.push(profile.user_id.clone());
            }
        }
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        cx.notify();
    }

    fn pick_group(&mut self, group_id: String, cx: &mut Context<Self>) {
        self.group_pending = Some(group_id.clone());
        cx.emit(AddMembersEvent::GroupMembers(group_id));
        cx.notify();
    }

    /// Ticks everyone a pasted list names (#1862) and clears the search.
    fn select_listed(
        &mut self,
        ids: Vec<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for id in ids {
            if !self.selected.contains(&id) {
                self.selected.push(id);
            }
        }
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.focus_search = true;
        cx.notify();
    }

    /// The row over a pasted list's people (#1862): one click ticks them
    /// all; the names nobody matched are listed under it.
    fn list_row(
        &self,
        ids: &[SharedString],
        missing: &[String],
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        let ids = ids.to_vec();
        let count = ids.len();
        let label = t!("add-members-list-select", count = count);
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("add-members.list-select")
                    .role(gpui_kit::Role::Button)
                    .aria_label(label.clone())
                    .h(scaled(&theme, metrics::ROW_HEIGHT + 8.))
                    .px(theme.space(2.))
                    .rounded(theme.radius.md)
                    .flex()
                    .items_center()
                    .gap(theme.space(3.))
                    .when(count > 0, |row| {
                        row.cursor_pointer()
                            .hover(|style| style.bg(theme.colors.accent))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_listed(ids.clone(), window, cx)
                            }))
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(scaled(&theme, 24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                lucide(LucideIcon::ListChecks)
                                    .size(scaled(&theme, 14.))
                                    .text_color(theme.colors.muted_foreground),
                            ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .type_style(style::UI, &theme)
                            .text_color(if count > 0 {
                                theme.colors.foreground
                            } else {
                                theme.colors.muted_foreground
                            })
                            .child(label),
                    ),
            )
            .when(!missing.is_empty(), |list| {
                list.child(
                    div()
                        .px(theme.space(2.))
                        .pb(theme.space(1.))
                        .type_style(style::META, &theme)
                        .text_color(theme.colors.muted_foreground)
                        .child(t!(
                            "add-members-list-missing",
                            count = missing.len(),
                            names = missing
                                .iter()
                                .map(|name| format!("@{name}"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )),
                )
            })
            .into_any_element()
    }

    fn group_row(
        &self,
        group: &matty_api::models::Group,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let group_id = group.id.clone();
        let pending = self.group_pending.as_deref() == Some(group.id.as_str());
        div()
            .id(gpui_kit::ElementId::Name(
                format!("add-members.group.{}", group.name).into(),
            ))
            .role(gpui_kit::Role::Button)
            .aria_label(t!("add-members-group", name = group.display_name.clone()))
            .h(scaled(&theme, metrics::ROW_HEIGHT + 8.))
            .px(theme.space(2.))
            .rounded(theme.radius.md)
            .flex()
            .items_center()
            .gap(theme.space(3.))
            .cursor_pointer()
            .hover(|style| style.bg(theme.colors.accent))
            .on_click(cx.listener(move |this, _, _, cx| this.pick_group(group_id.clone(), cx)))
            .child(
                div()
                    .flex_shrink_0()
                    .size(scaled(&theme, 24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        lucide(LucideIcon::Users)
                            .size(scaled(&theme, 14.))
                            .text_color(theme.colors.muted_foreground),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(scaled(&theme, 180.))
                    .truncate()
                    .type_style(style::UI, &theme)
                    .text_color(theme.colors.foreground)
                    .child(group.display_name.clone()),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .type_style(style::META, &theme)
                    .text_color(theme.colors.muted_foreground)
                    .child(format!("@{}", group.name)),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex_shrink_0()
                    .type_style(style::META, &theme)
                    .text_color(theme.colors.muted_foreground)
                    .child(if pending {
                        t!("add-members-group-finding")
                    } else {
                        t!("add-members-group-pick", count = group.member_count)
                    }),
            )
    }

    /// A guest invite's custom message: a link until picked, as the
    /// official Invite people offers it, then a box for the words.
    fn guest_message(&self, theme: &UiTheme, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        match self.team.as_ref().and_then(|team| team.message.clone()) {
            Some(message) => Field::from_control(
                "invite.guest-message",
                Textarea::new(&message).bg(theme.colors.popover.blend(theme.control().background)),
            )
            .label(t!("invite-guest-message-label"))
            .into_any_element(),
            None => div()
                .flex()
                .child(
                    Button::new("invite.guest-message-set")
                        .variant(ButtonVariant::Link)
                        .size(ButtonSize::Sm)
                        .px_0()
                        .label(t!("invite-guest-message-set"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            let message = cx.new(|cx| {
                                TextareaState::new(window, cx)
                                    .placeholder(t!("invite-guest-message-placeholder"))
                                    .rows(3)
                            });
                            // Typing redraws the dialog, whose render holds
                            // the box.
                            cx.observe(&message, |_, _, cx| cx.notify()).detach();
                            let focus = message.read(cx).focus_handle(cx);
                            if let Some(team) = this.team.as_mut() {
                                team.message = Some(message);
                            }
                            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
                            cx.notify();
                        })),
                )
                .into_any_element(),
        }
    }

    fn toggle(&mut self, user_id: SharedString, cx: &mut Context<Self>) {
        match self.selected.iter().position(|id| *id == user_id) {
            Some(index) => {
                self.selected.remove(index);
            }
            None => self.selected.push(user_id),
        }
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let emails = self.typed_emails(cx);
        if self.inviting_guests() {
            let guest_channels: Vec<String> = self
                .team
                .as_ref()
                .map(|team| {
                    team.guest_channels
                        .iter()
                        .map(|id| id.to_string())
                        .collect()
                })
                .unwrap_or_default();
            if emails.is_empty() || guest_channels.is_empty() {
                return;
            }
            let message = self
                .team
                .as_ref()
                .and_then(|team| team.message.as_ref())
                .map(|message| message.read(cx).value().trim().to_owned())
                .unwrap_or_default();
            self.handle.close(window, cx);
            cx.emit(AddMembersEvent::InviteToTeam {
                people: Vec::new(),
                emails,
                guest_channels,
                message,
            });
            return;
        }
        if self.selected.is_empty() && emails.is_empty() {
            return;
        }
        let people: Vec<UserProfile> = self
            .profiles
            .iter()
            .filter(|profile| self.selected.contains(&profile.user_id))
            .cloned()
            .collect();
        self.handle.close(window, cx);
        if self.team.is_some() {
            cx.emit(AddMembersEvent::InviteToTeam {
                people,
                emails,
                guest_channels: Vec::new(),
                message: String::new(),
            });
        } else {
            cx.emit(AddMembersEvent::Add(people));
        }
    }

    /// Channel members a search for `query` finds, who cannot be added
    /// again; none for an empty search or a team invite.
    fn already_in<'a>(&'a self, query: &'a str) -> impl Iterator<Item = &'a UserProfile> + 'a {
        self.members.iter().filter(move |member| {
            self.team.is_none()
                && !query.is_empty()
                && !self
                    .profiles
                    .iter()
                    .any(|profile| profile.user_id == member.user_id)
                && (member.display_name.to_lowercase().contains(query)
                    || member.username.to_lowercase().contains(query))
        })
    }

    /// A channel member a search found: greyed out, with why it cannot be
    /// ticked.
    fn member_row(
        &self,
        profile: &UserProfile,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let initial = profile.display_name.to_string();
        let username = profile.username.clone();
        div()
            .id(gpui_kit::ElementId::Name(
                format!("add-members.member.{username}").into(),
            ))
            .h(scaled(&theme, metrics::ROW_HEIGHT + 8.))
            .px(theme.space(2.))
            .flex()
            .items_center()
            .gap(theme.space(3.))
            .child(
                Checkbox::new(gpui_kit::ElementId::Name(
                    format!("add-members.member.{username}.checkbox").into(),
                ))
                .checked(true)
                .disabled(true)
                .aria_label(t!(
                    "add-members-already-in-label",
                    name = profile.display_name.to_string()
                )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(3.))
                    .min_w_0()
                    .flex_1()
                    .opacity(0.6)
                    .child(crate::avatars::with_picture(
                        Avatar::new(gpui_kit::ElementId::Name(
                            format!("add-members.member.{username}.avatar").into(),
                        ))
                        .size(AvatarSize::Sm)
                        .initials(initial)
                        .aria_label(profile.display_name.clone()),
                        &profile.user_id,
                        cx,
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .type_style(style::UI, &theme)
                            .text_color(theme.colors.foreground)
                            .child(profile.display_name.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .type_style(style::META, &theme)
                            .text_color(theme.colors.muted_foreground)
                            .child(format!("@{username}")),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .type_style(style::META, &theme)
                    .text_color(theme.colors.muted_foreground)
                    .child(t!("add-members-already-in")),
            )
    }

    fn row(&self, profile: &UserProfile, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let checked = self.selected.contains(&profile.user_id);
        let initial = profile.display_name.to_string();
        let username = profile.username.clone();
        let (row_id, box_id) = (profile.user_id.clone(), profile.user_id.clone());
        let box_view = cx.weak_entity();
        div()
            .id(gpui_kit::ElementId::Name(
                format!("add-members.{username}").into(),
            ))
            .h(scaled(&theme, metrics::ROW_HEIGHT + 8.))
            .px(theme.space(2.))
            .rounded(theme.radius.md)
            .flex()
            .items_center()
            .gap(theme.space(3.))
            .cursor_pointer()
            .hover(|style| style.bg(theme.colors.accent))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(row_id.clone(), cx)))
            .child(
                // The row toggles on a click too; a click on the box must
                // not reach it, or the box toggles twice.
                div()
                    .id(gpui_kit::ElementId::Name(
                        format!("add-members.{username}.checkbox-cell").into(),
                    ))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        Checkbox::new(gpui_kit::ElementId::Name(
                            format!("add-members.{username}.checkbox").into(),
                        ))
                        .checked(checked)
                        .aria_label(profile.display_name.clone())
                        .on_change(move |_, _, cx| {
                            box_view
                                .update(cx, |this, cx| this.toggle(box_id.clone(), cx))
                                .ok();
                        }),
                    ),
            )
            .child(crate::avatars::with_picture(
                Avatar::new(gpui_kit::ElementId::Name(
                    format!("add-members.{username}.avatar").into(),
                ))
                .size(AvatarSize::Sm)
                .initials(initial)
                .aria_label(profile.display_name.clone()),
                &profile.user_id,
                cx,
            ))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .type_style(style::UI, &theme)
                    .text_color(theme.colors.foreground)
                    .child(profile.display_name.clone()),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .type_style(style::META, &theme)
                    .text_color(theme.colors.muted_foreground)
                    .child(format!("@{username}")),
            )
    }
}

impl Render for AddMembersView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        if self.focus_search {
            self.focus_search = false;
            let focus = self.search.read(cx).focus_handle(cx);
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
        let query = self.search.read(cx).value().trim().to_lowercase();
        // A channel's Add members offers the user groups too (#1069).
        let group_query = query.trim_start_matches('@');
        let groups: Vec<_> = if self.team.is_none() && !query.is_empty() {
            crate::user_groups::UserGroups::read(cx)
                .iter()
                .filter(|group| {
                    group.name.to_lowercase().starts_with(group_query)
                        || group.display_name.to_lowercase().contains(group_query)
                })
                .take(3)
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let as_guest = self.inviting_guests();
        let guest_message = as_guest.then(|| self.guest_message(&theme, cx));
        let team = self.team.clone();
        let mut entries: Vec<AddEntry> = groups.into_iter().map(AddEntry::Group).collect();
        if as_guest {
            entries.extend(
                team.iter()
                    .flat_map(|team| team.channels.iter())
                    .filter(|channel| {
                        query.is_empty() || channel.name.to_lowercase().contains(&query)
                    })
                    .cloned()
                    .map(AddEntry::GuestChannel),
            );
        } else if let Some((ids, missing)) = handle_list(&query, &self.profiles, &self.members) {
            let people: Vec<UserProfile> = ids
                .iter()
                .filter_map(|id| {
                    self.profiles
                        .iter()
                        .find(|profile| profile.user_id == *id)
                        .cloned()
                })
                .collect();
            entries.push(AddEntry::HandleList { ids, missing });
            entries.extend(people.into_iter().map(AddEntry::Person));
        } else {
            entries.extend(
                self.profiles
                    .iter()
                    .filter(|profile| {
                        query.is_empty()
                            || profile.display_name.to_lowercase().contains(&query)
                            || profile.username.to_lowercase().contains(&query)
                    })
                    .cloned()
                    .map(AddEntry::Person),
            );
            entries.extend(self.already_in(&query).cloned().map(AddEntry::Member));
        }
        let entries = std::rc::Rc::new(entries);
        let next_key = (query.clone(), as_guest);
        if self.list_key != next_key {
            self.list_key = next_key;
            self.list.reset(entries.len());
        } else {
            crate::right_pane::fit_list(&self.list, entries.len());
        }
        let emails = self.typed_emails(cx).len();
        let guest_channels = team.as_ref().map_or(0, |team| team.guest_channels.len());
        let count = if as_guest { 0 } else { self.selected.len() };
        let can_send = if as_guest {
            emails > 0 && guest_channels > 0
        } else {
            count + emails > 0
        };
        let add_label = if as_guest {
            t!("invite-guest-send", count = emails)
        } else if team.is_some() {
            t!("invite-send", count = count + emails)
        } else {
            t!("add-members-add", count = count)
        };
        let (title, description) = if as_guest {
            (
                t!("invite-title", team = self.channel.to_string()),
                t!("invite-guest-description"),
            )
        } else if team.is_some() && self.group_synced {
            (
                t!("invite-title", team = self.channel.to_string()),
                t!("invite-description-synced", team = self.channel.to_string()),
            )
        } else if team.is_some() {
            (
                t!("invite-title", team = self.channel.to_string()),
                t!("invite-description", team = self.channel.to_string()),
            )
        } else if self.group_synced {
            (
                t!("add-members-title"),
                t!(
                    "add-members-description-synced",
                    channel = self.channel.to_string()
                ),
            )
        } else {
            (
                t!("add-members-title"),
                t!(
                    "add-members-description",
                    channel = self.channel.to_string()
                ),
            )
        };
        div()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(1.))
                    .child(dialog_title("add-members.title", cx).child(title))
                    .child(dialog_description("add-members.description", cx).child(description)),
            )
            .when(
                team.as_ref().is_some_and(|team| !team.channels.is_empty()),
                |dialog| dialog.child(self.invite_as(as_guest, cx)),
            )
            .child(Input::new(&self.search).aria_label(if as_guest {
                t!("invite-guest-search-channels")
            } else {
                t!("directory-search-people")
            }))
            .child(if entries.is_empty() {
                div()
                    .id("add-members.list")
                    .max_h(scaled(&theme, metrics::ROW_HEIGHT * 8.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .w_full()
                            .py(theme.space(6.))
                            .text_center()
                            .type_style(style::UI, &theme)
                            .text_color(theme.colors.muted_foreground)
                            .child(if self.loading {
                                t!("add-members-loading")
                            } else if as_guest && query.is_empty() {
                                t!("invite-guest-no-channels")
                            } else if as_guest {
                                t!("invite-guest-no-channel-matches", query = query.to_string())
                            } else if query.is_empty() && team.is_some() && self.group_synced {
                                t!("invite-everyone-in-groups")
                            } else if query.is_empty() && team.is_some() {
                                t!("invite-everyone-here")
                            } else if query.is_empty() && self.group_synced {
                                t!("add-members-everyone-in-groups")
                            } else if query.is_empty() {
                                t!("add-members-everyone-here")
                            } else {
                                t!("directory-nobody-matches", query = query.to_string())
                            })
                            .when(
                                !self.loading && !query.is_empty() && team.is_none(),
                                |empty| {
                                    empty.child(
                                        div().flex().justify_center().child(
                                            Button::new("add-members.invite-to-team")
                                                .variant(ButtonVariant::Link)
                                                .size(ButtonSize::Sm)
                                                .label(t!("add-members-invite-to-team"))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.handle.close(window, cx);
                                                    cx.emit(AddMembersEvent::InviteToTeamInstead);
                                                })),
                                        ),
                                    )
                                },
                            ),
                    )
            } else {
                let row_gap = theme.space(0.5);
                let max_h = scaled(&theme, metrics::ROW_HEIGHT * 8.);
                div().id("add-members.list").child(
                    gpui_kit::list(
                        self.list.clone(),
                        cx.processor(move |this, index: usize, _, cx| {
                            let Some(entry) = entries.get(index) else {
                                return div().into_any_element();
                            };
                            let child = match entry {
                                AddEntry::Group(group) => {
                                    this.group_row(group, cx).into_any_element()
                                }
                                AddEntry::GuestChannel(channel) => {
                                    this.guest_channel_row(channel, cx).into_any_element()
                                }
                                AddEntry::HandleList { ids, missing } => {
                                    this.list_row(ids, missing, cx)
                                }
                                AddEntry::Person(profile) => {
                                    this.row(profile, cx).into_any_element()
                                }
                                AddEntry::Member(profile) => {
                                    this.member_row(profile, cx).into_any_element()
                                }
                            };
                            div().pb(row_gap).child(child).into_any_element()
                        }),
                    )
                    .with_sizing_behavior(gpui_kit::ListSizingBehavior::Infer)
                    .max_h(max_h),
                )
            })
            .when_some(
                team.as_ref().and_then(|team| team.emails.clone()),
                |dialog, emails| {
                    dialog.child(
                        Field::new("invite.emails", &emails)
                            .label(if as_guest {
                                t!("invite-guest-emails-label")
                            } else {
                                t!("invite-emails-label")
                            })
                            .description(if as_guest {
                                t!("invite-guest-emails-hint")
                            } else {
                                t!("invite-emails-hint")
                            }),
                    )
                },
            )
            .children(guest_message)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.space(2.))
                    .when_some(
                        // The server turns invite links away on a
                        // group-synced team.
                        team.filter(|team| !team.as_guest && !self.group_synced)
                            .and_then(|team| team.link.map(|_| team.copied)),
                        |row, copied| {
                            row.child(
                                div().flex_1().flex().justify_start().child(
                                    Button::new("invite.copy-link")
                                        .variant(ButtonVariant::Ghost)
                                        .label(if copied {
                                            t!("invite-link-copied")
                                        } else {
                                            t!("invite-copy-link")
                                        })
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.copy_invite_link(cx)),
                                        ),
                                ),
                            )
                        },
                    )
                    .child(
                        Button::new("add-members.cancel")
                            .variant(ButtonVariant::Outline)
                            .label(t!("directory-cancel"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.handle.close(window, cx);
                            })),
                    )
                    .child(
                        Button::new("add-members.add")
                            .variant(ButtonVariant::Default)
                            .disabled(!can_send)
                            .label(add_label)
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    ),
            )
    }
}

// The tests sit at the end so the check for hard-coded strings reads the
// whole file above them.
/// A team the user may join (#745).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinableTeam {
    pub id: SharedString,
    pub name: SharedString,
    pub description: Option<SharedString>,
}

/// What the Join a team dialog shows in its list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum JoinableTeams {
    /// Sync is asking the server.
    #[default]
    Loading,
    /// The open teams the user is not in, by name.
    Loaded(Vec<JoinableTeam>),
    /// The server could not say; an invite link still works.
    Unavailable,
}

/// What the Join a team dialog asks the window to do; the dialog has
/// closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JoinTeamEvent {
    /// Join an open team.
    Join(SharedString),
    /// Join the team an invite link names.
    Invite(SharedString),
    /// Create an open team and join it (#971).
    Create {
        display_name: SharedString,
        name: String,
    },
}

/// A team's URL name for `display_name`, as the web app makes it:
/// lowercase letters, digits and dashes, starting with a letter, at most
/// 64 characters.
pub fn team_handle(display_name: &str) -> String {
    let mut handle = String::new();
    for c in display_name.trim().chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || (c.is_ascii_digit() && !handle.is_empty()) {
            handle.push(c);
        } else if !handle.is_empty() && !handle.ends_with('-') {
            handle.push('-');
        }
    }
    handle.truncate(64);
    while handle.ends_with('-') {
        handle.pop();
    }
    handle
}

/// What an invite link the user pasted names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InviteLink {
    /// An invite for this server: its `id`.
    Invite(String),
    /// A link to another server, by host.
    OtherServer(String),
    /// Not an invite link.
    Invalid,
}

/// Reads a pasted invite link, such as
/// `https://chat.example.com/signup_user_complete/?id=…`, against the
/// shown server's address. A bare invite id is taken as it is.
pub fn invite_link(text: &str, server: &str) -> InviteLink {
    let text = text.trim();
    let bare = |id: &str| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric());
    if bare(text) {
        return InviteLink::Invite(text.to_owned());
    }
    let Ok(link) = url::Url::parse(text) else {
        return InviteLink::Invalid;
    };
    let Some(id) = link
        .query_pairs()
        .find(|(key, _)| key == "id")
        .map(|(_, id)| id.into_owned())
        .filter(|id| bare(id))
    else {
        return InviteLink::Invalid;
    };
    let host = link.host_str().unwrap_or_default();
    let server_host = url::Url::parse(server)
        .ok()
        .and_then(|server| server.host_str().map(str::to_owned))
        .unwrap_or_default();
    if !server_host.is_empty() && !host.eq_ignore_ascii_case(&server_host) {
        return InviteLink::OtherServer(host.to_owned());
    }
    InviteLink::Invite(id)
}

/// The Join a team dialog body (#745): the server's open teams with
/// search and Join, then a field for an invite link. The window wraps it
/// in `dialog`.
pub struct JoinTeamView {
    teams: JoinableTeams,
    server_name: SharedString,
    server_url: SharedString,
    search: Entity<InputState>,
    invite: Entity<InputState>,
    /// Why the pasted link cannot join, until it changes.
    invite_error: Option<SharedString>,
    /// A new team's name (#971).
    create: Entity<InputState>,
    list: gpui_kit::ListState,
    list_key: String,
    handle: DialogHandle,
    focus_search: bool,
    _subscriptions: Vec<gpui_kit::Subscription>,
}

impl EventEmitter<JoinTeamEvent> for JoinTeamView {}

impl JoinTeamView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("teams-join-search")));
        let invite =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("teams-invite-placeholder")));
        let create =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("teams-create-placeholder")));
        let subscriptions = vec![
            cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe_in(
                &create,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.create_team(window, cx);
                    } else {
                        cx.notify();
                    }
                },
            ),
            cx.subscribe_in(
                &invite,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.join_invite(window, cx);
                    } else if this.invite_error.take().is_some() {
                        cx.notify();
                    }
                },
            ),
        ];
        Self {
            teams: JoinableTeams::Loading,
            server_name: SharedString::default(),
            server_url: SharedString::default(),
            search,
            invite,
            invite_error: None,
            create,
            list: gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, gpui_kit::px(500.)),
            list_key: String::new(),
            handle: DialogHandle::new(false),
            focus_search: false,
            _subscriptions: subscriptions,
        }
    }

    /// The dialog's open state, for the window's `dialog` wrapper.
    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    pub fn teams(&self) -> &JoinableTeams {
        &self.teams
    }

    pub fn set_teams(&mut self, teams: JoinableTeams, cx: &mut Context<Self>) {
        self.teams = teams;
        cx.notify();
    }

    /// Opens the dialog for the shown server, loading its teams, with both
    /// fields empty and the search focused.
    pub fn open(
        &mut self,
        server_name: impl Into<SharedString>,
        server_url: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.server_name = server_name.into();
        self.server_url = server_url.into();
        self.teams = JoinableTeams::Loading;
        self.invite_error = None;
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.invite
            .update(cx, |invite, cx| invite.set_value("", window, cx));
        self.create
            .update(cx, |create, cx| create.set_value("", window, cx));
        self.handle.open(window, cx);
        self.focus_search = true;
        cx.notify();
    }

    fn join(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.handle.close(window, cx);
        cx.emit(JoinTeamEvent::Join(id));
    }

    /// The typed team name and its URL name, once the URL name is long
    /// enough for the server.
    fn new_team(&self, cx: &App) -> Option<(SharedString, String)> {
        let display_name = self.create.read(cx).value().trim().to_owned();
        let name = team_handle(&display_name);
        (name.len() >= 2).then(|| (display_name.into(), name))
    }

    fn create_team(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((display_name, name)) = self.new_team(cx) else {
            return;
        };
        self.handle.close(window, cx);
        cx.emit(JoinTeamEvent::Create { display_name, name });
    }

    fn join_invite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.invite.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        match invite_link(&text, &self.server_url) {
            InviteLink::Invite(id) => {
                self.handle.close(window, cx);
                cx.emit(JoinTeamEvent::Invite(id.into()));
            }
            InviteLink::OtherServer(host) => {
                self.invite_error = Some(t!("teams-invite-other-server", host = host));
                cx.notify();
            }
            InviteLink::Invalid => {
                self.invite_error = Some(t!("teams-invite-invalid"));
                cx.notify();
            }
        }
    }

    /// "Create a team": its name, and the address the name gives it.
    fn create_section(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let new_team = self.new_team(cx);
        let typed = !self.create.read(cx).value().trim().is_empty();
        let hint = match &new_team {
            Some((_, name)) => Some((
                t!(
                    "teams-create-url",
                    url = format!("{}/{name}", self.server_url.trim_end_matches('/'))
                ),
                theme.colors.muted_foreground,
            )),
            None if typed => Some((t!("teams-create-short"), theme.colors.destructive)),
            None => None,
        };
        div()
            .pt(theme.space(3.))
            .border_t_1()
            .border_color(theme.colors.border)
            .flex()
            .flex_col()
            .gap(theme.space(1.5))
            .child(
                div()
                    .type_style(style::UI_STRONG, &theme)
                    .text_color(theme.colors.foreground)
                    .child(t!("teams-create-label")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(2.))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.create).aria_label(t!("teams-create-placeholder")),
                        ),
                    )
                    .child(
                        Button::new("join-team.create")
                            .variant(ButtonVariant::Outline)
                            .label(t!("teams-create-button"))
                            .disabled(new_team.is_none())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.create_team(window, cx)),
                            ),
                    ),
            )
            .children(hint.map(|(text, color)| {
                div()
                    .type_style(style::META, &theme)
                    .text_color(color)
                    .truncate()
                    .child(text)
            }))
    }

    fn row(&self, team: &JoinableTeam, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let id = team.id.clone();
        let (row_id, button_id) = (id.clone(), id.clone());
        let icon =
            crate::teams::team_icon(&crate::teams::Team::new(id.clone(), team.name.clone()), cx);
        div()
            .id(gpui_kit::ElementId::Name(format!("join-team.{id}").into()))
            .role(gpui_kit::Role::Button)
            .aria_label(t!("teams-join-team", team = team.name.to_string()))
            .px(theme.space(2.))
            .py(theme.space(1.5))
            .rounded(theme.radius.md)
            .flex()
            .items_center()
            .gap(theme.space(3.))
            .cursor_pointer()
            .hover(|style| style.bg(theme.colors.accent))
            .on_click(cx.listener(move |this, _, window, cx| this.join(row_id.clone(), window, cx)))
            .child(icon)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(theme.space(0.5))
                    .child(
                        div()
                            .truncate()
                            .type_style(style::UI_STRONG, &theme)
                            .text_color(theme.colors.foreground)
                            .child(team.name.clone()),
                    )
                    .children(team.description.clone().map(|description| {
                        div()
                            .truncate()
                            .type_style(style::META, &theme)
                            .text_color(muted)
                            .child(description)
                    })),
            )
            .child(
                Button::new(gpui_kit::ElementId::Name(
                    format!("join-team.{id}.join").into(),
                ))
                .variant(ButtonVariant::Default)
                .size(ButtonSize::Sm)
                .label(t!("teams-join-button"))
                .aria_label(t!("teams-join-team", team = team.name.to_string()))
                .w(theme.space(16.))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.join(button_id.clone(), window, cx)
                })),
            )
    }
}

impl Render for JoinTeamView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let query = self.search.read(cx).value().trim().to_lowercase();
        let server = self.server_name.to_string();
        let note = |text: SharedString| {
            // A block, not a centered flex row: a flex item takes its text's
            // one-line width, so a long note overflowed both edges unwrapped.
            div()
                .w_full()
                .py(theme.space(4.))
                .px(theme.space(2.))
                .text_center()
                .type_style(style::UI, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(text)
                .into_any_element()
        };
        let (empty_note, shown_teams, searchable): (
            Option<gpui_kit::AnyElement>,
            std::rc::Rc<Vec<JoinableTeam>>,
            bool,
        ) = match &self.teams {
            JoinableTeams::Loading => (
                Some(note(t!("teams-join-loading"))),
                Default::default(),
                false,
            ),
            JoinableTeams::Unavailable => (
                Some(note(t!("teams-join-unavailable"))),
                Default::default(),
                false,
            ),
            JoinableTeams::Loaded(teams) if teams.is_empty() => (
                Some(note(t!("teams-join-none", server = server.clone()))),
                Default::default(),
                false,
            ),
            JoinableTeams::Loaded(teams) => {
                let shown: Vec<JoinableTeam> = teams
                    .iter()
                    .filter(|team| {
                        query.is_empty()
                            || team.name.to_lowercase().contains(&query)
                            || team
                                .description
                                .as_ref()
                                .is_some_and(|text| text.to_lowercase().contains(&query))
                    })
                    .cloned()
                    .collect();
                if shown.is_empty() {
                    (
                        Some(note(t!("teams-join-no-match", query = query.clone()))),
                        Default::default(),
                        true,
                    )
                } else {
                    (None, std::rc::Rc::new(shown), true)
                }
            }
        };
        let next_key = query.clone();
        if self.list_key != next_key {
            self.list_key = next_key;
            self.list.reset(shown_teams.len());
        } else {
            crate::right_pane::fit_list(&self.list, shown_teams.len());
        }
        // Focus goes to a field that draws: the search only shows with
        // teams to search, so with none it is the invite link. Focusing the
        // hidden search left focus outside the dialog, where neither Escape
        // nor a click outside reached it (matty#941). While the teams load,
        // the dialog keeps focus, and a field the user picked keeps it. This
        // render follows the one where the dialog focuses its popup, so the
        // field is focused here rather than on the next frame.
        if self.focus_search && !matches!(self.teams, JoinableTeams::Loading) {
            self.focus_search = false;
            let invite = self.invite.read(cx).focus_handle(cx);
            let focus = if searchable {
                self.search.read(cx).focus_handle(cx)
            } else {
                invite.clone()
            };
            if !invite.is_focused(window) {
                window.focus(&focus, cx);
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(1.))
                    .child(dialog_title("join-team.title", cx).child(t!("teams-join-title")))
                    .child(
                        dialog_description("join-team.description", cx)
                            .child(t!("teams-join-description", server = server)),
                    ),
            )
            .when(searchable, |body| {
                body.child(Input::new(&self.search).aria_label(t!("teams-join-search")))
            })
            .child(if let Some(empty) = empty_note {
                div()
                    .id("join-team.list")
                    .max_h(scaled(&theme, metrics::ROW_HEIGHT * 8.))
                    .flex()
                    .flex_col()
                    .child(empty)
            } else {
                let row_gap = theme.space(0.5);
                let max_h = scaled(&theme, metrics::ROW_HEIGHT * 8.);
                div().id("join-team.list").child(
                    gpui_kit::list(
                        self.list.clone(),
                        cx.processor(move |this, index: usize, _, cx| {
                            let Some(team) = shown_teams.get(index) else {
                                return div().into_any_element();
                            };
                            div()
                                .pb(row_gap)
                                .child(this.row(team, cx))
                                .into_any_element()
                        }),
                    )
                    .with_sizing_behavior(gpui_kit::ListSizingBehavior::Infer)
                    .max_h(max_h),
                )
            })
            .child(
                div()
                    .pt(theme.space(3.))
                    .border_t_1()
                    .border_color(theme.colors.border)
                    .flex()
                    .flex_col()
                    .gap(theme.space(1.5))
                    .child(
                        div()
                            .type_style(style::UI_STRONG, &theme)
                            .text_color(theme.colors.foreground)
                            .child(t!("teams-invite-label")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme.space(2.))
                            .child(div().flex_1().min_w_0().child(
                                Input::new(&self.invite).aria_label(t!("teams-invite-placeholder")),
                            ))
                            .child(
                                Button::new("join-team.invite")
                                    .variant(ButtonVariant::Outline)
                                    .label(t!("teams-invite-join"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.join_invite(window, cx)
                                    })),
                            ),
                    )
                    .children(self.invite_error.clone().map(|error| {
                        div()
                            .type_style(style::META, &theme)
                            .text_color(theme.colors.destructive)
                            .child(error)
                    })),
            )
            .child(self.create_section(cx))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_pasted_list_picks_the_people_it_names() {
        use super::handle_list;
        use crate::{profile::UserProfile, sidebar::Presence};
        let person = |name: &str| UserProfile {
            user_id: format!("id-{name}").into(),
            username: name.to_string().into(),
            display_name: name.to_string().into(),
            position: None,
            presence: Presence::Offline,
            status: None,
            time_zone: None,
            tag: None,
            email: None,
            last_active: None,
            full_name: None,
            role: None,
            own: false,
            attributes: None,
        };
        let profiles = [person("ada"), person("grace"), person("alan")];
        let members = [person("linus")];
        assert_eq!(handle_list("ada", &profiles, &members), None);
        // A name search with a space is not a list.
        assert_eq!(handle_list("ada lovelace", &profiles, &members), None);
        assert_eq!(
            handle_list("@Grace, @ada  ada;@linus @bob", &profiles, &members),
            Some((
                vec!["id-grace".into(), "id-ada".into()],
                vec!["bob".to_string()]
            ))
        );
    }

    #[test]
    fn browse_sorts_by_members_newest_and_activity() {
        use super::{BrowseSort, DirectoryChannel};
        let channel =
            |name: &str, members: usize, created_at: i64, last_post_at: i64| DirectoryChannel {
                id: name.to_string().into(),
                name: name.to_string().into(),
                purpose: None,
                members,
                joined: false,
                handle: name.to_string().into(),
                archived: false,
                private: false,
                last_viewed_at: None,
                muted: false,
                created_at,
                last_post_at,
            };
        let all = [
            channel("art", 3, 10, 300),
            channel("books", 9, 30, 100),
            channel("cycling", 5, 20, 200),
        ];
        let order = |sort: BrowseSort| {
            let mut rows: Vec<&DirectoryChannel> = all.iter().collect();
            sort.sort(&mut rows);
            rows.iter()
                .map(|row| row.name.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(order(BrowseSort::Name), ["art", "books", "cycling"]);
        assert_eq!(order(BrowseSort::Members), ["books", "cycling", "art"]);
        assert_eq!(order(BrowseSort::Newest), ["books", "cycling", "art"]);
        assert_eq!(order(BrowseSort::Active), ["art", "cycling", "books"]);
    }

    #[test]
    fn not_opened_lately_lists_old_channels_and_spares_the_rest() {
        use super::{BrowseKind, DirectoryChannel, STALE_AFTER_MS, stale};
        let now = 1_800_000_000_000;
        let channel = |handle: &str, seen: Option<i64>| DirectoryChannel {
            id: handle.to_string().into(),
            name: handle.to_string().into(),
            purpose: None,
            members: 5,
            joined: seen.is_some(),
            handle: handle.to_string().into(),
            archived: false,
            private: false,
            last_viewed_at: seen,
            muted: false,
            created_at: 0,
            last_post_at: 0,
        };
        let old = now - STALE_AFTER_MS;
        assert!(stale(&channel("book-swap", Some(old)), now));
        assert!(stale(&channel("never", Some(0)), now));
        assert!(!stale(&channel("recent", Some(old + 1)), now));
        assert!(!stale(&channel("not-in", None), now));
        assert!(!stale(&channel("town-square", Some(0)), now));
        assert!(!stale(&channel("off-topic", Some(0)), now));
        let alone = DirectoryChannel {
            private: true,
            members: 1,
            ..channel("mine", Some(0))
        };
        assert!(!stale(&alone, now));
        let archived = DirectoryChannel {
            archived: true,
            ..channel("gone", Some(0))
        };
        assert!(!stale(&archived, now));
        assert!(BrowseKind::Stale.lists(&channel("book-swap", Some(old)), now));
        assert_eq!(BrowseKind::of_id(BrowseKind::Stale.id()), BrowseKind::Stale);
    }

    #[test]
    fn email_invites_take_only_addresses() {
        assert_eq!(
            super::email_list("ada@example.com, sam@example.org;bad, @x.y lena@host"),
            ["ada@example.com", "sam@example.org"]
        );
    }

    use super::channel_handle;
    use crate::t;

    #[test]
    fn team_urls_start_with_a_letter() {
        use super::team_handle;
        assert_eq!(team_handle("Design Guild"), "design-guild");
        assert_eq!(team_handle("  2026 Offsite!  "), "offsite");
        assert_eq!(team_handle("R&D_team"), "r-d-team");
    }

    #[test]
    fn handles_follow_mattermost_rules() {
        assert_eq!(channel_handle("Design Reviews"), "design-reviews");
        assert_eq!(channel_handle("  release -- 2026  "), "release-2026");
        assert_eq!(channel_handle("ok_name!"), "ok_name");
        assert_eq!(channel_handle("-"), "");
        assert_eq!(channel_handle("_a__b_"), "a_b");
        assert_eq!(channel_handle("设计"), "");
    }

    #[test]
    fn the_add_button_counts_who_it_adds() {
        assert_eq!(t!("add-members-add", count = 0), "Add");
        assert_eq!(t!("add-members-add", count = 1), "Add 1 person");
        assert_eq!(t!("add-members-add", count = 3), "Add 3 people");
        assert_eq!(t!("browse-members", count = 1), "1 member");
    }

    #[test]
    fn invite_links_name_their_invite_on_this_server() {
        use super::{InviteLink, invite_link};
        let server = "https://chat.example.com";
        assert_eq!(
            invite_link(
                "https://chat.example.com/signup_user_complete/?id=abc123XYZ",
                server
            ),
            InviteLink::Invite("abc123XYZ".into())
        );
        assert_eq!(
            invite_link("  abc123  ", server),
            InviteLink::Invite("abc123".into()),
            "a bare invite id works too"
        );
        assert_eq!(
            invite_link(
                "https://other.example.org/signup_user_complete/?id=abc",
                server
            ),
            InviteLink::OtherServer("other.example.org".into())
        );
        assert_eq!(
            invite_link("https://chat.example.com/town-square", server),
            InviteLink::Invalid
        );
        assert_eq!(invite_link("not a link", server), InviteLink::Invalid);
    }
}
