//! The account menu in the sidebar's footer (PLAN §3 M1 "Presence and
//! typing": set own status; §4.5: signing out confirms): presence, a custom
//! status, the user's profile, security, custom emoji and user groups,
//! Preferences, Add a server, Help and Sign out.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, ElementId, Entity, EventEmitter, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};
use matty_model::custom_status::DEFAULT_EMOJI;

use gpui_icons::LucideIcon;

use crate::actions::{AddServer, OpenSettings};
use crate::channel::ChannelCommand;
use crate::confirm::Confirm;
use crate::custom_status::{self, Duration, StatusLine};
use crate::dnd::{self, DURATIONS, DndDuration};
use crate::fields::{FocusSoon as _, TextEntity as _};
use crate::menu_commands::{self, Recording};
use crate::settings::{ClockFormat, STATUS_PRESETS_MAX, StatusPreset};
use crate::sidebar::Presence;
use crate::style::{
    self, Palette, TypeStyleExt as _, actions_row, closes, ghost, ghost_icon, metrics, muted_icon,
    one_line, outline, primary, row, scaled,
};
use crate::ui::checkbox::Checkbox;
use crate::ui::date_time_picker::{DateTimeEvent, DateTimeState};
use crate::ui::theme::locale::DirectionalStyled as _;
use crate::ui::{
    avatar::{Avatar, AvatarSize},
    button::{Button, ButtonSize, ButtonVariant, style_button},
    date_time_picker::DateTimePicker,
    dialog::{DialogHandle, dialog, dialog_description, dialog_popup, dialog_title},
    emoji_picker::{EmojiPicker, EmojiPickerEvent, EmojiPickerState},
    field::Field,
    input::{InputEvent, InputState},
    menu::{Menu, MenuItem, MenuState},
    popover::popover,
    select::{Select, SelectItem, SelectState},
    theme::UiTheme,
};
use crate::{clock, emoji, settings, t, when};
use jiff::Timestamp;
use matty_api::models::CustomStatus;

/// The signed-in user as the menu shows them; sync fills it from the
/// session and keeps presence current.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// The user's id, for their profile picture.
    pub user_id: SharedString,
    pub display_name: SharedString,
    pub username: SharedString,
    pub presence: Presence,
    /// The custom status, when set and not expired (#221).
    pub status: Option<StatusLine>,
    /// When Do not disturb ends, in seconds since the epoch; `None` while
    /// it has no end or another presence is set.
    pub dnd_end: Option<i64>,
}

/// What the menu asks of sync; the view already shows the change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountEvent {
    /// A presence, and for Do not disturb when it ends.
    SetPresence(Presence, Option<i64>),
    /// A custom status, or `None` to clear it (#221).
    SetStatus(Option<CustomStatus>),
    /// "Edit profile…" (#212).
    EditProfile,
    /// "Security…" (#964).
    Security,
    /// "Custom emoji…" (#209).
    CustomEmoji,
    /// "User groups…" (#1063), on a server with user groups.
    UserGroups,
    /// "Turn off automatic replies", shown while Out of office.
    TurnOffAutoReply,
    SignOut,
}

const PRESENCES: [(Presence, &str); 4] = [
    (Presence::Online, "online"),
    (Presence::Away, "away"),
    (Presence::Dnd, "dnd"),
    (Presence::Offline, "offline"),
];

/// The status menu's mark for `presence`, colored like the dot on the
/// user's picture, as in Mattermost's menu.
fn with_presence_mark(item: MenuItem, presence: Presence) -> MenuItem {
    item.leading(move |_, cx| {
        let theme = UiTheme::read(cx);
        let palette = Palette::read(cx);
        let (glyph, color) = match presence {
            Presence::Online => (LucideIcon::CircleCheck, palette.sidebar_online),
            Presence::Away => (LucideIcon::Clock, palette.sidebar_away),
            Presence::Dnd => (LucideIcon::CircleMinus, palette.sidebar_dnd),
            Presence::Offline | Presence::OutOfOffice => {
                (LucideIcon::Circle, theme.colors.muted_foreground)
            }
        };
        style::glyph(glyph, metrics::ICON_SMALL, color, theme).into_any_element()
    })
}

pub fn presence_label(presence: Presence) -> SharedString {
    match presence {
        Presence::Online => t!("presence-online"),
        Presence::Away => t!("presence-away"),
        Presence::Dnd => t!("presence-dnd"),
        Presence::Offline => t!("presence-offline"),
        Presence::OutOfOffice => t!("presence-out-of-office"),
    }
}

/// The end Do not disturb has after the server reports `presence`: the
/// reported end, or the one already shown when the report has none.
fn server_dnd_end(shown: &Account, presence: Presence, reported: Option<i64>) -> Option<i64> {
    match presence {
        Presence::Dnd if reported.is_some() => reported,
        Presence::Dnd if shown.presence == Presence::Dnd => shown.dnd_end,
        _ => None,
    }
}

pub struct AccountView {
    account: Account,
    /// The account is still loading, so its presence is not known yet.
    loading: bool,
    menu: Entity<MenuState>,
    /// What the menu offers, for the command palette.
    commands: Vec<ChannelCommand>,
    status: DialogHandle,
    status_input: Entity<InputState>,
    /// The emoji the status dialog will set, and its picker.
    status_emoji: SharedString,
    /// The emoji is a status without any text: it was picked here, or the
    /// status in the dialog has none.
    emoji_alone: bool,
    status_picker: Entity<EmojiPickerState>,
    status_picker_open: bool,
    /// When the status clears.
    status_duration: Entity<SelectState>,
    /// When a status with "Choose date and time" clears.
    status_end: Entity<DateTimeState>,
    /// The statuses the user set lately, newest first, from the server.
    recent: Vec<StatusLine>,
    sign_out: DialogHandle,
    /// The custom Do not disturb picker: a date and time still ahead.
    custom: DialogHandle,
    custom_end: Entity<DateTimeState>,
    /// Set when the status dialog opens: the next frame moves the cursor
    /// into the field, after the dialog has taken focus for itself.
    focus_status_input: bool,
    /// The dialog's "Pause notifications" tick (#1802).
    status_pauses: bool,
    /// This build updates itself, so Help offers Check for updates.
    updates_itself: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<AccountEvent> for AccountView {}

impl AccountView {
    pub fn new(account: Account, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| MenuState::new([], cx).compact().consume_dismissing_press());
        let status_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("status-placeholder")));
        let status_picker = cx.new(|cx| emoji::new_picker(window, cx));
        let status_duration = cx.new(|cx| {
            SelectState::new(
                Duration::ALL
                    .map(|duration| SelectItem::new(duration.server_name(), duration.label())),
                window,
                cx,
            )
        });
        let custom_end = cx.new(DateTimeState::new);
        let status_end = cx.new(DateTimeState::new);
        let subscriptions = vec![
            // The picker shows while "Choose date and time" is picked.
            cx.observe(&status_duration, |_, _, cx| cx.notify()),
            cx.subscribe(&status_end, |_, _, _: &DateTimeEvent, cx| cx.notify()),
            cx.subscribe_in(
                &status_input,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.save_status(window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &status_picker,
                window,
                |this, _, event: &EmojiPickerEvent, window, cx| match event {
                    EmojiPickerEvent::Pick(name) => {
                        emoji::record_pick(name, cx);
                        this.status_emoji = name.clone();
                        this.emoji_alone = true;
                        this.close_status_picker(window, cx);
                    }
                    EmojiPickerEvent::Cancel => this.close_status_picker(window, cx),
                    EmojiPickerEvent::SkinTone(tone) => emoji::save_skin_tone(*tone, cx),
                },
            ),
            // The suggestions show while the field is empty.
            cx.subscribe(&status_input, |_, _, _: &InputEvent, cx| cx.notify()),
            // The Done button follows whether the pick is still ahead.
            cx.subscribe(&custom_end, |_, _, _: &DateTimeEvent, cx| cx.notify()),
        ];
        let mut this = Self {
            account,
            loading: false,
            menu,
            commands: Vec::new(),
            status: DialogHandle::new(false),
            status_input,
            status_emoji: DEFAULT_EMOJI.into(),
            emoji_alone: false,
            status_picker,
            status_picker_open: false,
            status_duration,
            recent: Vec::new(),
            sign_out: DialogHandle::new(false),
            custom: DialogHandle::new(false),
            custom_end,
            status_end,
            focus_status_input: false,
            status_pauses: false,
            updates_itself: false,
            _subscriptions: subscriptions,
        };
        this.refresh_items(cx);
        this
    }

    /// Whether this build updates itself; Help offers Check for updates
    /// only then, not where a package manager or the web page brings new
    /// versions.
    pub fn set_updates_itself(&mut self, updates_itself: bool, cx: &mut Context<Self>) {
        if self.updates_itself != updates_itself {
            self.updates_itself = updates_itself;
            self.refresh_items(cx);
        }
    }

    pub fn account(&self) -> &Account {
        &self.account
    }

    /// Replaces the account; sync calls this when presence or the status
    /// changes on the server.
    pub fn set_account(&mut self, account: Account, cx: &mut Context<Self>) {
        if self.account != account {
            self.account = account;
            self.refresh_items(cx);
            cx.notify();
        }
    }

    /// Whether the footer waits for the account to load before it names a
    /// presence.
    pub fn set_loading(&mut self, loading: bool, cx: &mut Context<Self>) {
        if self.loading != loading {
            self.loading = loading;
            cx.notify();
        }
    }

    /// Takes the user's presence from the server. A `status_change` event
    /// carries no end time, so Do not disturb keeps the end it had; the
    /// server's own reply to setting it does carry one.
    pub fn set_server_presence(
        &mut self,
        presence: Presence,
        dnd_end: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        if presence != Presence::Dnd {
            self.set_paused_by_status(false, cx);
        }
        let mut account = self.account.clone();
        account.dnd_end = server_dnd_end(&account, presence, dnd_end);
        account.presence = presence;
        self.set_account(account, cx);
    }

    /// Sets a presence, as the status menu does, and asks sync to save it.
    pub(crate) fn set_presence(
        &mut self,
        presence: Presence,
        dnd_end: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        self.set_paused_by_status(false, cx);
        let dnd_end = dnd_end.filter(|_| presence == Presence::Dnd);
        if self.account.presence != presence || self.account.dnd_end != dnd_end {
            self.account.presence = presence;
            self.account.dnd_end = dnd_end;
            self.refresh_items(cx);
            cx.emit(AccountEvent::SetPresence(presence, dnd_end));
            cx.notify();
        }
    }

    /// Whether Do not disturb was turned on with the status that still
    /// shows, so clearing the status turns it off again.
    fn paused_by_status(&self, cx: &App) -> bool {
        let now = Timestamp::now().as_second();
        let status = self.account.status.as_ref();
        self.account.presence == Presence::Dnd
            && status.is_some_and(|status| status.until.is_none_or(|until| until > now))
            && settings::get(cx)
                .paused_by_status
                .iter()
                .any(|user| user == self.account.user_id.as_ref())
    }

    /// Keeps whether the status turned Do not disturb on, for the other
    /// servers too when the status goes to all of them.
    fn set_paused_by_status(&self, paused: bool, cx: &mut App) {
        if !paused && settings::get(cx).paused_by_status.is_empty() {
            return;
        }
        let shown = self.account.user_id.to_string();
        settings::change(cx, move |s| {
            let mut users = vec![shown];
            if s.status_everywhere {
                users.extend(s.servers.iter().map(|server| server.user_id.clone()));
            }
            for user in &users {
                settings::list(&mut s.paused_by_status, user, paused);
            }
        });
    }

    fn set_dnd(&mut self, duration: DndDuration, cx: &mut Context<Self>) {
        let end = dnd::end_time(duration, &clock::now());
        self.set_presence(Presence::Dnd, end, cx);
    }

    /// "Until 14:30" while Do not disturb has an end still ahead.
    fn until(&self, cx: &App) -> Option<SharedString> {
        let end = self
            .account
            .dnd_end
            .filter(|_| self.account.presence == Presence::Dnd)?;
        let now = clock::now();
        if end <= now.timestamp().as_second() {
            return None;
        }
        dnd::until_label(end, &now, ClockFormat::current(cx))
    }

    fn open_custom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = clock::now();
        let clock = ClockFormat::current(cx);
        when::reset(&self.custom_end, None, &now, clock, cx);
        self.custom.open(window, cx);
        cx.notify();
    }

    /// The custom pick in seconds since the epoch, if it is still ahead.
    fn custom_end(&self, cx: &App) -> Option<i64> {
        when::picked(&self.custom_end, &clock::now(), cx)
    }

    /// Takes the user's own custom status and recent ones from the server.
    pub fn set_server_status(
        &mut self,
        status: Option<StatusLine>,
        recent: Vec<StatusLine>,
        cx: &mut Context<Self>,
    ) {
        if self.recent != recent {
            self.recent = recent;
            cx.notify();
        }
        if self.account.status != status {
            self.account.status = status;
            self.refresh_items(cx);
            cx.notify();
        }
    }

    fn set_status(&mut self, status: Option<CustomStatus>, cx: &mut Context<Self>) {
        let paused = self.paused_by_status(cx);
        self.account.status = status
            .as_ref()
            .and_then(|status| StatusLine::from_server(status, Timestamp::now()));
        self.refresh_items(cx);
        cx.emit(AccountEvent::SetStatus(status));
        // A status that paused notifications lets them back when it goes.
        if self.account.status.is_none() && paused {
            self.set_presence(Presence::Online, None, cx);
        }
        cx.notify();
    }

    pub(crate) fn open_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (emoji, text, duration, until) = match &self.account.status {
            Some(status) => (
                status.emoji.clone(),
                status.text.clone(),
                status.duration,
                status.until,
            ),
            None => (
                DEFAULT_EMOJI.into(),
                SharedString::default(),
                Duration::Today,
                None,
            ),
        };
        self.fill_status(emoji, text, duration, window, cx);
        self.emoji_alone &= self.account.status.is_some();
        let now = clock::now();
        let at = until
            .filter(|_| duration == Duration::DateAndTime)
            .and_then(|at| Timestamp::from_second(at).ok())
            .map(|at| at.to_zoned(now.time_zone().clone()));
        when::reset(
            &self.status_end,
            at.as_ref(),
            &now,
            ClockFormat::current(cx),
            cx,
        );
        self.status_pauses = self.paused_by_status(cx);
        self.status.open(window, cx);
        self.focus_status_input = true;
        cx.notify();
    }

    /// Puts a status in the dialog's fields: an opened one, or a picked
    /// suggestion.
    fn fill_status(
        &mut self,
        emoji: SharedString,
        text: SharedString,
        duration: Duration,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.status_emoji = emoji;
        self.emoji_alone = text.is_empty();
        self.status_input.set_text(text, window, cx);
        self.status_duration.update(cx, |select, cx| {
            select.set_value(Some(duration.server_name().into()), window, cx)
        });
    }

    fn picked_duration(&self, cx: &App) -> Duration {
        let picked = self.status_duration.read(cx).value();
        picked
            .map(|name| Duration::from_server(name))
            .unwrap_or_default()
    }

    /// Keeps the status in the dialog's fields as a preset (#1834). A picked
    /// date means nothing next time, so it keeps as Today.
    fn keep_preset(&mut self, cx: &mut Context<Self>) {
        let text = self.status_input.typed(cx);
        if text.is_empty() {
            return;
        }
        let duration = self.picked_duration(cx).reusable();
        let preset = StatusPreset {
            emoji: self.status_emoji.to_string(),
            text,
            duration: duration.server_name().to_string(),
            pauses: self.status_pauses,
        };
        update_status_presets(cx, move |presets| {
            if presets.len() < STATUS_PRESETS_MAX
                && !presets.iter().any(|kept| kept.text == preset.text)
            {
                presets.push(preset);
            }
        });
        cx.notify();
    }

    fn close_status_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.status_picker_open {
            self.status_picker_open = false;
            let focus = self.status_input.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.notify();
        }
    }

    fn save_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.status.is_open() {
            return;
        }
        let text = self.status_input.typed(cx);
        let duration = self.picked_duration(cx);
        let now = clock::now();
        let picked = when::picked(&self.status_end, &now, cx);
        let sets = !text.is_empty() || self.emoji_alone;
        if duration == Duration::DateAndTime && picked.is_none() && sets {
            return;
        }
        let paused = self.paused_by_status(cx);
        let status = sets
            .then(|| custom_status::to_server(&self.status_emoji, &text, duration, picked, &now));
        // An emptied field clears the status, as Clear does.
        let pauses = self.status_pauses && status.is_some();
        if status.is_some() || self.account.status.is_some() {
            self.set_status(status, cx);
        }
        // Do not disturb for as long as the status lasts (#1802).
        if pauses {
            let until = self.account.status.as_ref().and_then(|status| status.until);
            self.set_presence(Presence::Dnd, until, cx);
            self.set_paused_by_status(true, cx);
        } else if paused {
            self.set_presence(Presence::Online, None, cx);
        }
        self.status.close(window, cx);
    }

    /// The menu's items follow the account and whether the server has user
    /// groups, so they are rebuilt when either changes rather than on every
    /// frame.
    pub fn refresh_items(&mut self, cx: &mut Context<Self>) {
        let recording = Recording::start();
        let view = cx.entity().downgrade();
        let account = self.account.clone();
        let mut items = vec![MenuItem::label(
            "account.who",
            format!("{} · @{}", account.display_name, account.username),
        )];
        let emits = |id: &'static str, label: SharedString, event: AccountEvent, icon| {
            let view = view.clone();
            menu_commands::act(id, label, move |_, _, cx| {
                view.update(cx, |_, cx| cx.emit(event.clone())).ok();
            })
            .icon(icon)
        };
        // Only the server sets Out of office, from the automatic reply, so
        // the way back is to turn the reply off, as in Mattermost.
        if account.presence == Presence::OutOfOffice {
            items.push(emits(
                "account.auto-reply-off",
                t!("account-auto-reply-off"),
                AccountEvent::TurnOffAutoReply,
                LucideIcon::MessageSquareOff,
            ));
            items.push(MenuItem::separator());
        }
        for (presence, name) in PRESENCES {
            let label = presence_label(presence);
            let id = SharedString::from(format!("account.presence.{name}"));
            if presence == Presence::Dnd {
                items.push(with_presence_mark(
                    self.dnd_submenu(id, &label, cx)
                        .description(t!("dnd-disables-notifications")),
                    presence,
                ));
                continue;
            }
            let view = view.clone();
            items.push(with_presence_mark(
                menu_commands::act_in(&t!("palette-status"), id, label, move |_, _, cx| {
                    view.update(cx, |this, cx| this.set_presence(presence, None, cx))
                        .ok();
                })
                .radio(account.presence == presence),
                presence,
            ));
        }
        items.push(MenuItem::separator());
        if !crate::priority::Features::read(cx).no_custom_status {
            let status_view = view.clone();
            items.push(
                menu_commands::act(
                    "account.status",
                    match &account.status {
                        Some(status) => t!("account-status-item", status = status.label()),
                        None => t!("account-set-status-item"),
                    },
                    move |_, window, cx| {
                        status_view
                            .update(cx, |this, cx| this.open_status(window, cx))
                            .ok();
                    },
                )
                .icon(LucideIcon::FaceSlightlySmiling),
            );
            items.push(MenuItem::separator());
        }
        items.push(emits(
            "account.profile",
            t!("account-edit-profile"),
            AccountEvent::EditProfile,
            LucideIcon::User,
        ));
        items.push(emits(
            "account.security",
            t!("account-security"),
            AccountEvent::Security,
            LucideIcon::Lock,
        ));
        items.push(emits(
            "account.emoji",
            t!("account-custom-emoji"),
            AccountEvent::CustomEmoji,
            LucideIcon::FaceSlightlySmilingPlus,
        ));
        if crate::user_groups::UserGroups::available(cx) {
            items.push(emits(
                "account.user-groups",
                t!("account-user-groups"),
                AccountEvent::UserGroups,
                LucideIcon::Users,
            ));
        }
        let settings = menu_commands::dispatch(
            "account.preferences",
            t!("account-preferences"),
            OpenSettings,
        )
        .icon(LucideIcon::Settings);
        let keys = crate::actions::keys_for("Settings"); // i18n-ignore: a keymap row's label
        items.push(match keys {
            Some(keys) => settings.shortcut(keys),
            None => settings,
        });
        items.push(MenuItem::separator());
        items.push(
            menu_commands::dispatch("account.add-server", t!("account-add-server"), AddServer)
                .icon(LucideIcon::ServerPlus),
        );
        items.push(help_item(self.updates_itself, cx));
        let sign_out = self.sign_out.clone();
        items.push(
            menu_commands::act(
                "account.sign-out",
                t!("account-sign-out-item"),
                move |_, window, cx| sign_out.open(window, cx),
            )
            .icon(LucideIcon::LogOut),
        );
        // A menu item's click runs while the menu itself is being updated,
        // so rebuilding it then would lease it twice and panic (#613).
        self.commands = recording.finish();
        let menu = self.menu.clone();
        cx.defer(move |cx| menu.update(cx, |menu, cx| menu.set_items(items, cx)));
    }

    /// The account menu's items, for the command palette.
    pub fn commands(&self) -> &[ChannelCommand] {
        &self.commands
    }

    /// Do not disturb opens its durations; the label carries the end.
    fn dnd_submenu(&self, id: SharedString, label: &str, cx: &mut Context<Self>) -> MenuItem {
        let view = cx.entity().downgrade();
        let mut durations: Vec<MenuItem> = DURATIONS
            .iter()
            .map(|(duration, name)| {
                let duration = *duration;
                menu_commands::act_in(
                    label,
                    format!("account.dnd.{name}"),
                    crate::i18n::text(&format!("dnd-{name}"), &[]),
                    cx.listener(move |this, _, _, cx| this.set_dnd(duration, cx)),
                )
            })
            .collect();
        durations.push(MenuItem::separator());
        durations.push(menu_commands::act_in(
            label,
            "account.dnd.custom",
            t!("dnd-custom"),
            move |_, window, cx| {
                let view = view.clone();
                window.defer(cx, move |window, cx| {
                    view.update(cx, |this, cx| this.open_custom(window, cx))
                        .ok();
                });
            },
        ));
        let label = match self.until(cx) {
            Some(until) => format!("{label} · {until}"),
            None => label.to_string(),
        };
        MenuItem::submenu(ElementId::Name(id), label, durations)
            .radio(self.account.presence == Presence::Dnd)
    }

    fn custom_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let end = self.custom_end(cx);
        let popup = dialog_popup("account.dnd.custom.popup", t!("dnd-custom-title"), cx)
            .child(dialog_title("account.dnd.custom.title", cx).child(t!("dnd-custom-title")))
            .child(
                dialog_description("account.dnd.custom.description", cx)
                    .child(t!("dnd-custom-hint")),
            )
            .child(
                div().pt(theme.space(2.)).child(
                    DateTimePicker::new("account.dnd.custom.when", &self.custom_end)
                        .aria_label(t!("dnd-custom-end")),
                ),
            )
            .child(
                actions_row(&theme)
                    .child(
                        outline("account.dnd.custom.cancel", t!("account-cancel"))
                            .on_click(closes(&self.custom)),
                    )
                    .child(
                        primary("account.dnd.custom.save", t!("account-done"))
                            .disabled(end.is_none())
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(end) = this.custom_end(cx) {
                                    this.set_presence(Presence::Dnd, Some(end), cx);
                                    this.custom.close(window, cx);
                                }
                            })),
                    ),
            );
        dialog("account.dnd.custom", &self.custom, popup, window, cx)
    }

    /// The presence the footer shows: Offline while the app is, whatever
    /// the user chose (#2158), and none until the account has loaded.
    fn shown_presence(&self, cx: &App) -> Option<Presence> {
        if style::PresenceStale::read(cx) {
            Some(Presence::Offline)
        } else {
            (!self.loading).then_some(self.account.presence)
        }
    }

    fn shown_label(&self, cx: &App) -> SharedString {
        self.shown_presence(cx)
            .map_or_else(|| t!("presence-connecting"), presence_label)
    }

    /// The sidebar footer's account button (spec §2.6): the avatar with
    /// its presence dot, the name, and under it the custom status, its
    /// emoji before its text as the web app shows it, or the presence
    /// word. An emoji set alone is the status.
    fn trigger(&self, cx: &App) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let initial = self.account.display_name.to_string();
        let offline = style::PresenceStale::read(cx);
        let presence = self.shown_presence(cx);
        let known = presence.is_some() && !offline;
        // Others see the user offline while the app is (#2158), so the
        // footer shows the presence word alone then.
        let status = self.account.status.as_ref().filter(|_| known);
        let emoji = status.map(|status| {
            custom_status::emoji(&status.emoji, scaled(&theme, metrics::ICON_SMALL), cx)
        });
        // The line says the status's text, or the presence word without a
        // status; a lone emoji leaves it empty.
        let line: SharedString = match status {
            Some(status) => status.text.clone(),
            None => match self.until(cx).filter(|_| known) {
                Some(until) => format!("{} · {until}", self.shown_label(cx)).into(),
                None => self.shown_label(cx),
            },
        };
        // What the line reads as: a lone emoji stands for itself.
        let label: SharedString = match status {
            Some(status) => status.label().into(),
            None => line.clone(),
        };
        let avatar = style::with_sidebar_presence(
            crate::avatars::with_picture(
                Avatar::new("account.avatar")
                    .size(AvatarSize::Sm)
                    .w(scaled(&theme, 26.))
                    .h(scaled(&theme, 26.))
                    .initials(initial),
                &self.account.user_id,
                cx,
            ),
            26.,
            presence,
            theme.colors.sidebar,
            cx,
        );
        row(&theme, 2.5).min_w_0().child(avatar).child(
            v_flex()
                .min_w_0()
                .text_start(theme.direction)
                .child(
                    div()
                        .truncate()
                        .text(style::UI_STRONG, theme.colors.sidebar_foreground, &theme)
                        .child(self.account.display_name.clone()),
                )
                .child(
                    row(&theme, 1.)
                        .id("account.status.line")
                        .role(gpui_kit::Role::Status)
                        .aria_label(label)
                        .test_support()
                        .min_w_0()
                        .text(style::META, theme.colors.sidebar_muted_foreground(), &theme)
                        .children(emoji)
                        .when_some((!line.is_empty()).then_some(line), |this, line| {
                            this.child(one_line(line))
                        }),
                ),
        )
    }

    fn status_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let has_status = self.account.status.is_some();
        let picker = self.status_picker.clone();
        let picker_open = self.status_picker_open;
        let emoji_size = scaled(&theme, 18.);
        let emoji_name = self.status_emoji.clone();
        let emoji_popover = popover("account.status.emoji.popover")
            .open(picker_open)
            .offset(px(6.))
            .trigger_with(move |_, _, cx| {
                Button::new("account.status.emoji")
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Icon)
                    .aria_label(t!("status-emoji", name = emoji_name.replace('_', " ")))
                    .child(custom_status::emoji(&emoji_name, emoji_size, cx))
                    .into_any_element()
            })
            .on_open_change(cx.listener(|this, open: &bool, window, cx| {
                if *open {
                    this.status_picker.update(cx, emoji::prepare_picker);
                    this.status_picker_open = true;
                    cx.notify();
                } else {
                    this.close_status_picker(window, cx);
                }
            }))
            .content(move |_, window, cx| {
                picker.update(cx, |picker, cx| picker.open(window, cx));
                crate::channel::emoji_popup(EmojiPicker::new(&picker).bordered(false), cx)
            });
        let picks_date = self.picked_duration(cx) == Duration::DateAndTime;
        let picked_end = when::picked(&self.status_end, &clock::now(), cx);
        // With nothing typed, the recent statuses and Mattermost's
        // suggestions offer a one-click start.
        let empty = self.status_input.read(cx).value().trim().is_empty();
        let mut offers: Vec<(SharedString, SharedString, Duration)> = self
            .recent
            .iter()
            .take(5)
            // A recent picked date has passed or means nothing now; it
            // comes back as Today, as a start.
            .map(|status| {
                let duration = status.duration.reusable();
                (status.emoji.clone(), status.text.clone(), duration)
            })
            .collect();
        let presets = status_presets(cx);
        offers.retain(|(_, text, _)| !presets.iter().any(|preset| preset.text == text.as_ref()));
        let recent_count = offers.len();
        for (emoji, text, duration) in custom_status::suggestions() {
            if presets.iter().any(|preset| preset.text == text.as_ref()) {
                continue;
            }
            if !offers.iter().any(|(_, shown, _)| *shown == text) {
                offers.push((emoji.into(), text, duration));
            }
        }
        let offer = |index: usize,
                     (emoji, text, duration): (SharedString, SharedString, Duration),
                     pauses: Option<bool>,
                     cx: &mut Context<Self>| {
            let theme = UiTheme::read(cx).clone();
            let label = t!(
                "status-offer",
                text = text.to_string(),
                duration = duration.label().to_lowercase()
            );
            let (fill_emoji, fill_text) = (emoji.clone(), text.clone());
            Button::new(ElementId::NamedInteger(
                "account.status.offer".into(),
                index as u64,
            ))
            .variant(ButtonVariant::Ghost)
            .aria_label(label)
            .w_full()
            .mirror_row(theme.direction)
            .justify_reading_start(&theme)
            .gap(theme.space(2.))
            .child(custom_status::emoji(&emoji, scaled(&theme, 16.), cx))
            .child(
                div()
                    .fill_w()
                    .truncate()
                    .text_start(theme.direction)
                    .child(text),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(theme.colors.muted_foreground)
                    .child(duration.label()),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.fill_status(fill_emoji.clone(), fill_text.clone(), duration, window, cx);
                this.status_pauses = pauses.unwrap_or(this.status_pauses);
                let focus = this.status_input.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
                cx.notify();
            }))
        };
        let heading = |label: SharedString| {
            div()
                .pt(theme.space(2.))
                .px(theme.space(3.))
                .text(crate::style::LABEL, theme.colors.muted_foreground, &theme)
                .child(label.to_uppercase())
        };
        let mut suggestions = v_flex();
        if empty && !presets.is_empty() {
            suggestions = suggestions.child(heading(t!("status-presets")));
            for (index, preset) in presets.iter().enumerate() {
                let duration = Duration::from_server(&preset.duration);
                let item = (
                    SharedString::from(preset.emoji.clone()),
                    SharedString::from(preset.text.clone()),
                    duration,
                );
                let pauses = Some(preset.pauses);
                let text = preset.text.clone();
                suggestions = suggestions.child(
                    style::row(&theme, 1.)
                        .child(
                            div()
                                .fill_w()
                                .child(offer(PRESET_OFFSET + index, item, pauses, cx)),
                        )
                        .child(
                            ghost_icon(
                                ElementId::NamedInteger(
                                    "account.status.preset.remove".into(),
                                    index as u64,
                                ),
                                t!("status-preset-remove", text = text.clone()),
                            )
                            .child(muted_icon(LucideIcon::X, 14., &theme))
                            .on_click(cx.listener(
                                move |_, _, _, cx| {
                                    let text = text.clone();
                                    update_status_presets(cx, move |presets| {
                                        presets.retain(|preset| preset.text != text)
                                    });
                                    cx.notify();
                                },
                            )),
                        ),
                );
            }
        }
        if empty {
            for (index, item) in offers.into_iter().enumerate() {
                if index == 0 && recent_count > 0 {
                    suggestions = suggestions.child(heading(t!("status-recent")));
                }
                if index == recent_count {
                    suggestions = suggestions.child(heading(t!("status-suggestions")));
                }
                suggestions = suggestions.child(offer(index, item, None, cx));
            }
        }
        let typed = self.status_input.typed(cx);
        let can_keep = !typed.is_empty()
            && !presets.iter().any(|preset| preset.text == typed)
            && presets.len() < STATUS_PRESETS_MAX;
        let popup = dialog_popup("account.status.popup", t!("status-title"), cx)
            .child(dialog_title("account.status.title", cx).child(t!("status-title")))
            .child(dialog_description("account.status.description", cx).child(t!("status-hint")))
            .child(
                div()
                    .pt(theme.space(2.))
                    .flex()
                    .mirror_row(theme.direction)
                    .items_end()
                    .gap(theme.space(2.))
                    .child(emoji_popover)
                    .child(
                        div().flex_1().child(
                            Field::new("account.status.input", &self.status_input)
                                .label(t!("status-field")),
                        ),
                    ),
            )
            .child(suggestions)
            .child(
                style::row(&theme, 2.)
                    .pt(theme.space(2.))
                    .child(
                        div()
                            .type_style(crate::style::UI, &theme)
                            .child(t!("status-clear-after")),
                    )
                    .child(div().w(scaled(&theme, metrics::FIELD_NARROW_WIDTH)).child(
                        Select::new(&self.status_duration).aria_label(t!("status-clear-after")),
                    )),
            )
            .when(picks_date, |popup| {
                popup.child(
                    DateTimePicker::new("account.status.when", &self.status_end)
                        .aria_label(t!("status-clears-at")),
                )
            })
            .child(
                div().pt(theme.space(2.)).child(
                    Field::from_control(
                        "account.status.pause",
                        Checkbox::new("account.status.pause.box")
                            .checked(self.status_pauses)
                            .on_change(cx.listener(|this, &next: &bool, _, cx| {
                                this.status_pauses = next;
                                cx.notify();
                            })),
                    )
                    .label(t!("status-pause"))
                    .description(t!("status-pause-detail")),
                ),
            )
            // With more than one server signed in (#1785).
            .children(
                Some(settings::get(cx))
                    .filter(|settings| settings.servers.len() > 1)
                    .map(|settings| {
                        let everywhere = settings.status_everywhere;
                        div().pt(theme.space(2.)).child(
                            Field::from_control(
                                "account.status.everywhere",
                                Checkbox::new("account.status.everywhere.box")
                                    .checked(everywhere)
                                    .on_change(move |&next, _, cx| {
                                        settings::change(cx, |s| s.status_everywhere = next);
                                    }),
                            )
                            .label(t!("status-everywhere"))
                            .description(t!("status-everywhere-detail")),
                        )
                    }),
            )
            .child(
                actions_row(&theme)
                    .child(
                        div().flex_1().child(
                            ghost("account.status.keep", t!("status-preset-keep"))
                                .disabled(!can_keep)
                                .on_click(cx.listener(|this, _, _, cx| this.keep_preset(cx))),
                        ),
                    )
                    .when(has_status, |row| {
                        row.child(
                            ghost("account.status.clear-button", t!("status-clear")).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.set_status(None, cx);
                                    this.status.close(window, cx);
                                }),
                            ),
                        )
                    })
                    .child(
                        outline("account.status.cancel", t!("account-cancel"))
                            .on_click(closes(&self.status)),
                    )
                    .child(
                        primary("account.status.save", t!("account-done"))
                            .disabled(picks_date && picked_end.is_none())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_status(window, cx);
                            })),
                    ),
            );
        let element = dialog("account.status", &self.status, popup, window, cx);
        if self.focus_status_input && self.status.is_open() {
            self.focus_status_input = false;
            self.status_input.focus_soon(window, cx);
        }
        element
    }

    fn sign_out_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Confirm {
            id: "account.sign-out".into(),
            name: Some(t!("account-sign-out")),
            title: sign_out_title(cx),
            detail: t!("account-sign-out-hint"),
            cancel: t!("account-cancel"),
            action: t!("account-sign-out"),
            destructive: true,
            ..Default::default()
        }
        .ask(&self.sign_out, window, cx, |_, _, cx| {
            cx.emit(AccountEvent::SignOut)
        })
    }
}

/// "Sign out of chat.example.com?", naming the signed-in server, or
/// "Sign out of Matty?" when there is none on file.
fn sign_out_title(cx: &App) -> SharedString {
    let server = settings::get(cx)
        .account
        .clone()
        .map(|account| crate::live::url_host(&account.server).to_owned());
    t!(
        "account-sign-out-title",
        server = server.unwrap_or_else(|| "Matty".to_owned()) // i18n-ignore
    )
}

impl Render for AccountView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let name = self.account.display_name.to_string();
        let presence = self.shown_label(cx).to_lowercase();
        let label = match self.until(cx).filter(|_| !style::PresenceStale::read(cx)) {
            Some(until) => t!(
                "account-trigger-until",
                name = name,
                presence = presence,
                until = until.to_lowercase()
            ),
            None => t!("account-trigger", name = name, presence = presence),
        };
        h_flex()
            .mirror_row(theme.direction)
            .fill_w()
            .child(
                // The whole row up to the footer's buttons opens the menu,
                // not just the avatar and name.
                Menu::new(&self.menu, label)
                    .fill_w()
                    .trigger(self.trigger(cx))
                    .trigger_style_with(move |button| {
                        style_button(
                            button,
                            false,
                            ButtonVariant::Sidebar,
                            ButtonSize::Sm,
                            &theme,
                        )
                        .w_full()
                        .min_w_0()
                        .h(scaled(&theme, 40.))
                        .px(theme.space(1.5))
                        .mirror_row(theme.direction)
                        .justify_reading_start(&theme)
                    }),
            )
            .child(self.status_dialog(window, cx))
            .child(self.custom_dialog(window, cx))
            .child(self.sign_out_dialog(window, cx))
    }
}

/// Preset rows' ids follow the recent and suggested ones'.
const PRESET_OFFSET: usize = 1000;

/// The status presets kept on this computer (#1834).
fn status_presets(cx: &App) -> Vec<StatusPreset> {
    settings::get(cx).status_presets.clone()
}

fn update_status_presets(cx: &mut App, change: impl FnOnce(&mut Vec<StatusPreset>) + 'static) {
    settings::change(cx, |settings| change(&mut settings.status_presets));
}

/// The help pages the signed-in server links to (#1105).
#[derive(Clone, Default)]
pub struct ServerHelp(pub matty_api::HelpLinks);

impl gpui_kit::Global for ServerHelp {}

/// Help: messaging help, the keyboard shortcuts, and where the server's
/// admin set them, its own help, problem report, terms and privacy pages,
/// as the official client's Help menu offers them. The macOS menu bar has
/// the logs folder and Check for updates; Linux and Windows draw no menu
/// bar, so they are here. The browser has neither.
fn help_item(updates_itself: bool, cx: &App) -> MenuItem {
    let links = cx
        .try_global::<ServerHelp>()
        .map(|help| help.0.clone())
        .unwrap_or_default();
    let any_link = links.any();
    let mut items = vec![
        menu_commands::dispatch(
            "account.help.messaging",
            t!("help-label"),
            crate::messaging_help::ShowMessagingHelp,
        )
        .icon(LucideIcon::BookOpen),
        menu_commands::dispatch(
            "account.help.shortcuts",
            t!("account-help-shortcuts"),
            crate::actions::ShowShortcuts,
        )
        .icon(LucideIcon::Keyboard),
        menu_commands::dispatch(
            "account.help.welcome",
            t!("account-help-welcome"),
            crate::welcome::ShowWelcome,
        )
        .icon(LucideIcon::Sparkles),
        menu_commands::act(
            "account.help.guide",
            t!("account-help-guide"),
            |_, _, cx| {
                crate::browser::open(crate::welcome::GUIDE_URL, cx);
            },
        )
        .icon(LucideIcon::ExternalLink),
        menu_commands::dispatch(
            "account.help.report-matty",
            t!("account-help-report-matty"),
            crate::menu::ReportProblem,
        )
        .icon(LucideIcon::Bug),
    ];
    if !cfg!(any(target_os = "macos", target_family = "wasm")) {
        items.push(
            menu_commands::dispatch(
                "account.help.logs",
                t!("menu-open-logs"),
                crate::menu::OpenLogs,
            )
            .icon(LucideIcon::FolderOpen),
        );
        if updates_itself {
            items.push(
                menu_commands::dispatch(
                    "account.help.check-updates",
                    t!("menu-check-updates"),
                    crate::menu::CheckForUpdates,
                )
                .icon(LucideIcon::RefreshCw),
            );
        }
    }
    if any_link {
        items.push(MenuItem::separator());
    }
    for (id, label, link) in [
        (
            "account.help.resources",
            t!("account-help-resources"),
            links.help,
        ),
        (
            "account.help.report",
            t!("account-help-report"),
            links.report_problem,
        ),
        ("account.help.terms", t!("account-help-terms"), links.terms),
        (
            "account.help.privacy",
            t!("account-help-privacy"),
            links.privacy,
        ),
    ] {
        if let Some(link) = link {
            items.push(
                menu_commands::act(id, label, move |_, _, cx| crate::browser::open(&link, cx))
                    .icon(LucideIcon::ExternalLink),
            );
        }
    }
    // About Matty covers this build and every server, so it needs no
    // server to have answered first.
    items.push(MenuItem::separator());
    items.push(menu_commands::dispatch(
        "account.help.about",
        t!("about-menu"),
        crate::about::ShowAbout,
    ));
    MenuItem::submenu("account.help", t!("account-help-menu"), items)
        .icon(LucideIcon::CircleQuestionMark)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::draw;

    /// A menu item's click runs inside the menu's own update; choosing a
    /// presence from it must not panic (#613).
    #[gpui_kit::test]
    fn choosing_a_presence_from_the_menu_does_not_crash(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::init_for_tests);
        let window =
            cx.add_window(|window, cx| AccountView::new(shown(Presence::Online, None), window, cx));
        let view = window.root(cx).unwrap();
        cx.run_until_parked();
        for presence in [Presence::Away, Presence::Offline, Presence::Online] {
            cx.update(|cx| {
                let menu = view.read(cx).menu.clone();
                menu.update(cx, |_, cx| {
                    view.update(cx, |this, cx| this.set_presence(presence, None, cx));
                });
            });
            cx.run_until_parked();
            cx.update(|cx| assert_eq!(view.read(cx).account.presence, presence));
        }
    }

    type View = Entity<AccountView>;
    type Cx = gpui_kit::VisualTestContext;

    fn view_of(account: Account, cx: &mut gpui_kit::TestAppContext) -> (View, &mut Cx) {
        cx.update(crate::init_for_tests);
        cx.add_window_view(|window, cx| AccountView::new(account, window, cx))
    }

    /// Runs `act` with the status dialog open, then presses Done.
    fn set_a_status(
        view: &View,
        cx: &mut Cx,
        act: impl FnOnce(&mut AccountView, &mut Window, &mut Context<AccountView>),
    ) {
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.open_status(window, cx);
                act(this, window, cx);
            });
        });
        // An emoji picked lands before Done does.
        cx.run_until_parked();
        cx.update(|window, cx| view.update(cx, |this, cx| this.save_status(window, cx)));
        cx.run_until_parked();
    }

    fn lunch(this: &mut AccountView, window: &mut Window, cx: &mut Context<AccountView>) {
        this.status_input.set_text("Lunch", window, cx);
    }

    fn presence(view: &View, cx: &mut Cx) -> Presence {
        cx.update(|_, cx| view.read(cx).account.presence)
    }

    #[gpui_kit::test]
    fn clearing_a_status_ends_its_pause_after_a_restart(cx: &mut gpui_kit::TestAppContext) {
        let (view, cx) = view_of(shown(Presence::Online, None), cx);
        set_a_status(&view, cx, |this, window, cx| {
            lunch(this, window, cx);
            this.status_pauses = true;
        });
        assert_eq!(presence(&view, cx), Presence::Dnd);
        let restarted = cx.update(|window, cx| {
            let account = view.read(cx).account.clone();
            cx.new(|cx| AccountView::new(account, window, cx))
        });
        cx.update(|_, cx| restarted.update(cx, |this, cx| this.set_status(None, cx)));
        assert_eq!(presence(&restarted, cx), Presence::Online);
    }

    #[gpui_kit::test]
    fn a_later_do_not_disturb_is_not_the_old_statuss(cx: &mut gpui_kit::TestAppContext) {
        let (view, cx) = view_of(shown(Presence::Online, None), cx);
        set_a_status(&view, cx, |this, window, cx| {
            lunch(this, window, cx);
            this.status_pauses = true;
        });
        // The status and its pause ran out, and the user picks Do not
        // disturb from the menu.
        cx.update(|_, cx| {
            view.update(cx, |this, cx| {
                this.set_server_status(None, Vec::new(), cx);
                this.set_server_presence(Presence::Online, None, cx);
                this.set_presence(Presence::Dnd, None, cx);
            })
        });
        set_a_status(&view, cx, |this, window, cx| {
            assert!(!this.status_pauses);
            lunch(this, window, cx);
        });
        assert_eq!(presence(&view, cx), Presence::Dnd);
        cx.update(|_, cx| view.update(cx, |this, cx| this.set_status(None, cx)));
        assert_eq!(presence(&view, cx), Presence::Dnd);
    }

    #[gpui_kit::test]
    fn an_emoji_alone_is_a_status(cx: &mut gpui_kit::TestAppContext) {
        let (view, cx) = view_of(shown(Presence::Online, None), cx);
        let status = |cx: &mut Cx| {
            cx.update(|_, cx| {
                let status = view.read(cx).account.status.as_ref()?;
                Some((status.emoji.to_string(), status.text.to_string()))
            })
        };
        // Nothing picked or typed sets nothing.
        set_a_status(&view, cx, |_, _, _| {});
        assert_eq!(status(cx), None);
        set_a_status(&view, cx, |this, _, cx| {
            this.status_picker.update(cx, |_, cx| {
                cx.emit(EmojiPickerEvent::Pick("tada".into()));
            });
        });
        assert_eq!(status(cx), Some(("tada".into(), String::new())));
        // Opened again, Done keeps it.
        set_a_status(&view, cx, |_, _, _| {});
        assert_eq!(status(cx), Some(("tada".into(), String::new())));
        // Emptying a status that had text clears it.
        set_a_status(&view, cx, lunch);
        assert_eq!(status(cx), Some(("tada".into(), "Lunch".into())));
        set_a_status(&view, cx, |this, window, cx| {
            this.status_input.set_text("", window, cx);
        });
        assert_eq!(status(cx), None);
    }

    #[gpui_kit::test]
    fn a_preset_picked_with_the_keyboard_pauses_too(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestQueryExt as _;
        let (view, cx) = view_of(shown(Presence::Online, None), cx);
        cx.update(|window, cx| {
            update_status_presets(cx, |presets| {
                presets.push(StatusPreset {
                    emoji: "tada".into(),
                    text: "Focus time".into(),
                    duration: "today".into(),
                    pauses: true,
                });
            });
            view.update(cx, |this, cx| this.open_status(window, cx));
        });
        draw(cx);
        let on_preset = |cx: &mut Cx| {
            cx.update(|window, _| {
                window.elements().iter().any(|element| {
                    element.focused() == Some(true)
                        && element
                            .label()
                            .is_some_and(|label| label.starts_with("Focus time"))
                })
            })
        };
        for _ in 0..40 {
            if on_preset(cx) {
                break;
            }
            cx.simulate_keystrokes("tab");
            draw(cx);
        }
        assert!(on_preset(cx));
        // A button clicks when the key comes up.
        cx.simulate_keystrokes("enter");
        cx.simulate_event(gpui_kit::KeyUpEvent {
            keystroke: gpui_kit::Keystroke::parse("enter").unwrap(),
        });
        cx.update(|_, cx| {
            let this = view.read(cx);
            assert_eq!(this.status_input.typed(cx), "Focus time");
            assert!(this.status_pauses);
        });
    }

    /// The emoji leads the line, also when the status has no text.
    #[gpui_kit::test]
    fn the_footer_shows_the_status_emoji(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::init_for_tests);
        let status = |emoji: &str, text: &str| StatusLine {
            emoji: emoji.into(),
            text: text.into(),
            until: None,
            duration: Duration::DontClear,
        };
        let (view, cx) = cx.add_window_view(|window, cx| {
            let mut account = shown(Presence::Online, None);
            account.status = Some(status("anonymous", ""));
            AccountView::new(account, window, cx)
        });
        // What the footer's line reads as, by its element's path.
        let line = |cx: &mut gpui_kit::VisualTestContext| {
            use gpui_kit::test::TestQueryExt as _;
            cx.update(|window, _| {
                window
                    .elements()
                    .into_iter()
                    .find(|element| {
                        element.path().last()
                            == Some(&gpui_kit::ElementId::Name("account.status.line".into()))
                    })
                    .and_then(|element| element.label().map(str::to_owned))
            })
        };
        draw(cx);
        // A custom emoji reads as its name until its image lands.
        assert_eq!(line(cx).as_deref(), Some(":anonymous:"));
        let set = |cx: &mut gpui_kit::VisualTestContext, status: Option<StatusLine>| {
            cx.update(|_, cx| {
                view.update(cx, |this, cx| {
                    this.account.status = status;
                    cx.notify();
                })
            });
            draw(cx);
        };
        set(cx, Some(status("calendar", "Till Friday")));
        assert_eq!(line(cx), Some(status("calendar", "Till Friday").label()));
        set(cx, None);
        assert_eq!(line(cx), Some(presence_label(Presence::Online).to_string()));
    }

    fn shown(presence: Presence, dnd_end: Option<i64>) -> Account {
        Account {
            user_id: "u-arya".into(),
            display_name: "Arya".into(),
            username: "arya".into(),
            presence,
            status: None,
            dnd_end,
        }
    }

    #[test]
    fn a_reported_end_wins() {
        let account = shown(Presence::Online, None);
        assert_eq!(server_dnd_end(&account, Presence::Dnd, Some(10)), Some(10));
    }

    #[test]
    fn a_status_change_keeps_the_end() {
        let account = shown(Presence::Dnd, Some(10));
        assert_eq!(server_dnd_end(&account, Presence::Dnd, None), Some(10));
    }

    #[test]
    fn leaving_dnd_drops_the_end() {
        let account = shown(Presence::Dnd, Some(10));
        assert_eq!(server_dnd_end(&account, Presence::Online, None), None);
        let account = shown(Presence::Away, None);
        assert_eq!(server_dnd_end(&account, Presence::Dnd, None), None);
    }
}
