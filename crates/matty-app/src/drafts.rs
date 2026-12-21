//! The Drafts view (PLAN §4.3): every unsent message the user left in a
//! composer, newest first, so nothing written gets lost. It replaces the
//! channel view when the sidebar's Drafts row is chosen.

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    App, AppContext as _, Context, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, prelude::FluentBuilder as _,
};

use crate::style::{self, TypeStyleExt as _, metrics, scaled};
use crate::t;
use crate::ui::{
    alert_dialog::{alert_dialog, alert_dialog_action, alert_dialog_cancel},
    button::{Button, ButtonSize, ButtonVariant},
    dialog::{DialogHandle, dialog_description, dialog_popup, dialog_title},
    input::{Input, InputEvent, InputState},
    input_group::{InputGroup, InputGroupAddon, InputGroupAddonAlignment, InputGroupButton},
    menu::{MenuItem, MenuState},
    theme::UiTheme,
};

/// One unsent message, as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub channel_id: SharedString,
    pub channel_name: SharedString,
    /// A direct or group message, shown with a person icon.
    pub direct: bool,
    /// The thread the draft replies in, when it is a reply.
    pub thread_root: Option<SharedString>,
    /// Markdown, as typed.
    pub body: SharedString,
    /// When it was last edited ("Today 10:12", "Yesterday 16:40").
    pub updated: SharedString,
    /// Untouched for [`STALE_DAYS`] and with no files: what "Delete old"
    /// clears. A draft being typed is fresh, so the open composer's never is.
    pub stale: bool,
    /// Set aside from its composer on this computer (#1886), by when.
    pub aside: Option<i64>,
}

/// A draft set aside so the composer is free for something else (#1886),
/// kept on this computer until it is opened, sent or deleted.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AsideDraft {
    /// The server and user it was written as (the account's data key).
    pub account: String,
    pub channel_id: String,
    pub message: String,
    /// When it was set aside (ms); also its id.
    pub at: i64,
}

/// How many drafts can wait aside; the oldest goes past it.
pub const ASIDE_DRAFTS: usize = 50;

/// Sets `draft` aside, newest last, keeping at most [`ASIDE_DRAFTS`].
pub fn set_aside(aside: &mut Vec<AsideDraft>, draft: AsideDraft) {
    aside.push(draft);
    let over = aside.len().saturating_sub(ASIDE_DRAFTS);
    aside.drain(..over);
}

/// Sets `message` aside in the settings, for `channel_id` on `account`.
pub(crate) fn put_aside(
    account: String,
    channel_id: String,
    message: String,
    cx: &mut gpui_kit::App,
) {
    let store = crate::settings::SettingsStore::global(cx);
    // Two set aside in the same millisecond still get their own ids.
    let latest = store
        .read(cx)
        .get()
        .drafts_aside
        .iter()
        .map(|draft| draft.at)
        .max();
    let at = crate::clock::now()
        .timestamp()
        .as_millisecond()
        .max(latest.map_or(0, |latest| latest + 1));
    let draft = AsideDraft {
        account,
        channel_id,
        message,
        at,
    };
    store.update(cx, |store, cx| {
        store.update(cx, |settings| set_aside(&mut settings.drafts_aside, draft))
    });
}

/// Takes the draft set aside at `at` back out.
pub fn take_aside(aside: &mut Vec<AsideDraft>, at: i64) -> Option<AsideDraft> {
    let index = aside.iter().position(|draft| draft.at == at)?;
    Some(aside.remove(index))
}

/// How long a draft sits untouched before "Delete old" offers to clear it.
pub const STALE_DAYS: i64 = 30;

/// Whether a draft last edited at `update_at` (ms) is old enough at `now`
/// (ms) for "Delete old". A draft with no time is never old.
pub fn is_stale(update_at: i64, now: i64) -> bool {
    update_at > 0 && now - update_at >= STALE_DAYS * 24 * 60 * 60 * 1000
}

/// The user's drafts, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DraftsModel {
    pub drafts: Vec<Draft>,
}

/// What the view asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftsEvent {
    /// Open the channel (and thread) the draft belongs to, draft in the composer.
    Open(Draft),
    /// Send the draft as it is; the view already removed it.
    Send(Draft),
    /// Throw the draft away; the view already removed it.
    Delete(Draft),
    /// Pick another channel for the draft (#1588).
    Move(Draft),
    /// Copied the draft's Markdown to the clipboard (#1599).
    Copied,
    /// Schedule the draft for `at` (ms); the view already removed it.
    Schedule { draft: Draft, at: i64 },
}

pub struct DraftsView {
    /// Its part in the window's chrome (`crate::chrome`).
    chrome: crate::chrome::PaneChrome,
    model: DraftsModel,
    /// Precomputed single-line plain-text previews kept 1:1 with `model.drafts`.
    previews: Vec<SharedString>,
    /// The Scheduled tab's list, where the server allows scheduling
    /// (#220).
    scheduled: Option<gpui_kit::Entity<crate::scheduled::ScheduledView>>,
    /// The Scheduled tab is on screen.
    scheduled_tab: bool,
    /// Send and Delete ask first, as Mattermost's Drafts does.
    confirm: DialogHandle,
    confirming: Option<Confirm>,
    actions: Option<gpui_kit::Entity<MenuState>>,
    /// Schedule's time picker, made on first use, and the draft it is for.
    schedule: Option<(
        gpui_kit::Entity<crate::scheduled::ScheduleDialog>,
        gpui_kit::Subscription,
    )>,
    scheduling: Option<Draft>,
    /// Only an open filter can narrow the list (#1631).
    filter: Option<(gpui_kit::Entity<InputState>, gpui_kit::Subscription)>,
    sort: DraftSort,
}

/// How the Drafts list is ordered (#1848), for this window only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum DraftSort {
    #[default]
    Newest,
    Oldest,
    Channel,
}

impl DraftSort {
    const ALL: [Self; 3] = [Self::Newest, Self::Oldest, Self::Channel];

    fn id(self) -> &'static str {
        match self {
            Self::Newest => "drafts.sort.newest",
            Self::Oldest => "drafts.sort.oldest",
            Self::Channel => "drafts.sort.channel",
        }
    }

    fn label(self) -> SharedString {
        match self {
            Self::Newest => t!("drafts-sort-newest"),
            Self::Oldest => t!("drafts-sort-oldest"),
            Self::Channel => t!("drafts-sort-channel"),
        }
    }

    /// Orders `drafts`, which come newest first; a channel's drafts keep
    /// that order among themselves.
    fn sort(self, drafts: &mut [(usize, Draft)]) {
        match self {
            Self::Newest => {}
            Self::Oldest => drafts.reverse(),
            Self::Channel => {
                drafts.sort_by_key(|(_, draft)| draft.channel_name.to_lowercase());
            }
        }
    }
}

/// Whether a draft matches every word of `query` (lowercase), in its text
/// or the name of where it goes (#1631).
pub fn draft_matches(draft: &Draft, query: &str) -> bool {
    let text = format!("{} {}", draft.body, draft.channel_name).to_lowercase();
    query.split_whitespace().all(|word| text.contains(word))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Confirm {
    Send(Draft),
    Delete(Draft),
    /// "Delete all" (#1564): every draft the list shows.
    DeleteAll,
    /// "Delete old": every stale draft.
    DeleteOld,
}

impl EventEmitter<DraftsEvent> for DraftsView {}

impl DraftsView {
    pub fn new(model: DraftsModel) -> Self {
        let previews = model
            .drafts
            .iter()
            .map(|draft| preview_text(&draft.body))
            .collect();
        Self {
            chrome: Default::default(),
            model,
            previews,
            scheduled: None,
            scheduled_tab: false,
            confirm: DialogHandle::new(false),
            confirming: None,
            actions: None,
            schedule: None,
            scheduling: None,
            filter: None,
            sort: DraftSort::default(),
        }
    }

    fn toggle_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.filter.take().is_some() {
            cx.notify();
            return;
        }
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("drafts-filter-placeholder")));
        let subscription = cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        self.filter = Some((input.clone(), subscription));
        window.on_next_frame(move |window, cx| {
            input.update(cx, |input, cx| input.focus(window, cx));
        });
        cx.notify();
    }

    /// Adds the Scheduled tab with this list (#220).
    pub fn set_scheduled(
        &mut self,
        scheduled: gpui_kit::Entity<crate::scheduled::ScheduledView>,
        cx: &mut Context<Self>,
    ) {
        self.scheduled = Some(scheduled);
        cx.notify();
    }

    /// The Scheduled tab's list, once added.
    pub fn scheduled(&self) -> Option<&gpui_kit::Entity<crate::scheduled::ScheduledView>> {
        self.scheduled.as_ref()
    }

    /// Shows the Drafts or the Scheduled tab.
    pub fn show_scheduled(&mut self, scheduled: bool, cx: &mut Context<Self>) {
        self.scheduled_tab = scheduled;
        cx.notify();
    }

    /// The Scheduled tab, while the server allows scheduling.
    fn scheduled_tab(&self, cx: &App) -> Option<gpui_kit::Entity<crate::scheduled::ScheduledView>> {
        self.scheduled
            .clone()
            .filter(|_| crate::priority::Features::read(cx).scheduled)
    }

    pub fn model(&self) -> &DraftsModel {
        &self.model
    }

    pub fn set_model(&mut self, model: DraftsModel, cx: &mut Context<Self>) {
        self.previews = model
            .drafts
            .iter()
            .map(|draft| preview_text(&draft.body))
            .collect();
        self.model = model;
        cx.notify();
    }

    fn remove(&mut self, draft: &Draft, cx: &mut Context<Self>) {
        let mut idx = 0;
        self.model.drafts.retain(|d| {
            let keep = d != draft;
            if !keep && idx < self.previews.len() {
                self.previews.remove(idx);
            } else {
                idx += 1;
            }
            keep
        });
        cx.notify();
    }

    fn ask(&mut self, confirm: Confirm, window: &mut Window, cx: &mut Context<Self>) {
        self.confirming = Some(confirm);
        self.confirm.open(window, cx);
        cx.notify();
    }

    /// Opens the time picker for `draft`, as Mattermost's "Schedule draft".
    fn pick_time(&mut self, draft: Draft, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = match &self.schedule {
            Some((dialog, _)) => dialog.clone(),
            None => {
                let dialog = cx.new(|cx| crate::scheduled::ScheduleDialog::new(window, cx));
                let subscription = cx.subscribe(
                    &dialog,
                    |this: &mut Self, _, event: &crate::scheduled::ScheduleDialogEvent, cx| {
                        let crate::scheduled::ScheduleDialogEvent::Confirm { at, .. } = event;
                        if let Some(draft) = this.scheduling.take() {
                            cx.emit(DraftsEvent::Schedule { draft, at: *at });
                        }
                    },
                );
                self.schedule = Some((dialog.clone(), subscription));
                dialog
            }
        };
        self.scheduling = Some(draft);
        dialog.update(cx, |dialog, cx| dialog.open(None, None, window, cx));
        cx.notify();
    }

    fn confirmed(&mut self, cx: &mut Context<Self>) {
        let Some(confirm) = self.confirming.take() else {
            return;
        };
        match confirm {
            Confirm::Send(draft) => {
                cx.emit(DraftsEvent::Send(draft));
            }
            Confirm::Delete(draft) => {
                self.remove(&draft, cx);
                cx.emit(DraftsEvent::Delete(draft));
            }
            Confirm::DeleteAll => {
                self.previews.clear();
                for draft in std::mem::take(&mut self.model.drafts) {
                    cx.emit(DraftsEvent::Delete(draft));
                }
                cx.notify();
            }
            Confirm::DeleteOld => {
                let (old, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.model.drafts)
                    .into_iter()
                    .partition(|draft| draft.stale);
                self.previews = kept.iter().map(|draft| preview_text(&draft.body)).collect();
                self.model.drafts = kept;
                for draft in old {
                    cx.emit(DraftsEvent::Delete(draft));
                }
                cx.notify();
            }
        }
    }

    /// "Delete draft" or "Send message now", naming where it goes.
    fn confirm_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let name = |draft: &Draft| draft.channel_name.to_string();
        let (title, text, button, variant) = match &self.confirming {
            Some(Confirm::DeleteAll) => (
                t!("drafts-delete-all-title"),
                t!("drafts-delete-all-text", count = self.model.drafts.len()),
                t!("drafts-delete-all-confirm"),
                ButtonVariant::Destructive,
            ),
            Some(Confirm::DeleteOld) => {
                let count = self.model.drafts.iter().filter(|draft| draft.stale).count();
                (
                    t!("drafts-delete-old-title"),
                    t!("drafts-delete-old-text", count = count, days = STALE_DAYS),
                    t!("drafts-delete-old-confirm", count = count),
                    ButtonVariant::Destructive,
                )
            }
            Some(Confirm::Send(draft)) => (
                t!("drafts-send-title"),
                t!("drafts-send-text", name = name(draft)),
                t!("drafts-send-confirm"),
                ButtonVariant::Default,
            ),
            Some(Confirm::Delete(draft)) => (
                t!("drafts-delete-title"),
                t!("drafts-delete-text", name = name(draft)),
                t!("drafts-delete-confirm"),
                ButtonVariant::Destructive,
            ),
            None => (
                t!("drafts-delete-title"),
                SharedString::default(),
                t!("drafts-delete-confirm"),
                ButtonVariant::Destructive,
            ),
        };
        let popup = dialog_popup("drafts.confirm.popup", title.clone(), cx)
            .child(dialog_title("drafts.confirm.title", cx).child(title))
            .child(dialog_description("drafts.confirm.description", cx).child(text))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.space(2.))
                    .pt(theme.space(2.))
                    .child(
                        alert_dialog_cancel("drafts.confirm.cancel")
                            .variant(ButtonVariant::Outline)
                            .label(t!("drafts-cancel")),
                    )
                    .child(
                        alert_dialog_action("drafts.confirm.ok")
                            .variant(variant)
                            .label(button),
                    ),
            );
        let view = cx.entity().downgrade();
        alert_dialog("drafts.confirm", &self.confirm, popup, window, cx).on_ok(move |_, _, cx| {
            view.update(cx, |this, cx| this.confirmed(cx)).ok();
            true
        })
    }

    /// Gives the view its part in the window's chrome.
    pub fn set_chrome(&mut self, chrome: crate::chrome::PaneChrome, cx: &mut Context<Self>) {
        if self.chrome != chrome {
            self.chrome = chrome;
            cx.notify();
        }
    }

    fn open_actions(
        &self,
        draft: Option<&Draft>,
        event: &gpui_kit::ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut items = Vec::new();
        if let Some(draft) = draft {
            let open = draft.clone();
            let send = draft.clone();
            items.push(
                MenuItem::new("draft.open", t!("drafts-resume"))
                    .icon(LucideIcon::Pencil)
                    .on_click(
                        cx.listener(move |_, _, _, cx| cx.emit(DraftsEvent::Open(open.clone()))),
                    ),
            );
            items.push(
                MenuItem::new("draft.send", t!("drafts-send"))
                    .icon(LucideIcon::Send)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ask(Confirm::Send(send.clone()), window, cx)
                    })),
            );
            let body = draft.body.clone();
            items.push(
                MenuItem::new("draft.copy", t!("drafts-copy"))
                    .icon(LucideIcon::Copy)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                            body.to_string(),
                        ));
                        cx.emit(DraftsEvent::Copied);
                    })),
            );
            if draft.aside.is_none() {
                if draft.thread_root.is_none() {
                    let moving = draft.clone();
                    items.push(
                        MenuItem::new("draft.move", t!("drafts-move"))
                            .icon(LucideIcon::MoveRight)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(DraftsEvent::Move(moving.clone()))
                            })),
                    );
                }
                if crate::priority::Features::read(cx).scheduled {
                    let schedule = draft.clone();
                    items.push(
                        MenuItem::new("draft.schedule", t!("drafts-schedule"))
                            .icon(LucideIcon::CalendarClock)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.pick_time(schedule.clone(), window, cx)
                            })),
                    );
                }
            }
            let delete = draft.clone();
            items.push(MenuItem::separator());
            items.push(
                MenuItem::new("draft.delete", t!("drafts-delete"))
                    .icon(LucideIcon::Trash2)
                    .destructive()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ask(Confirm::Delete(delete.clone()), window, cx)
                    })),
            );
        } else {
            items.push(MenuItem::label("drafts.sort", t!("drafts-sort")));
            for sort in DraftSort::ALL {
                items.push(
                    MenuItem::new(sort.id(), sort.label())
                        .radio(self.sort == sort)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sort = sort;
                            cx.notify();
                        })),
                );
            }
            // Bulk actions affect hidden drafts too. Keep sorting available
            // while filtering, even when only one draft remains.
            if self
                .filter
                .as_ref()
                .is_none_or(|(input, _)| input.read(cx).value().trim().is_empty())
            {
                items.push(MenuItem::separator());
                let stale = self.model.drafts.iter().filter(|draft| draft.stale).count();
                if stale > 0 {
                    items.push(
                        MenuItem::new("drafts.delete-old", t!("drafts-delete-old", count = stale))
                            .icon(LucideIcon::Trash2)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.ask(Confirm::DeleteOld, window, cx)
                            })),
                    );
                }
                items.push(
                    MenuItem::new("drafts.delete-all", t!("drafts-delete-all"))
                        .icon(LucideIcon::Trash2)
                        .destructive()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.ask(Confirm::DeleteAll, window, cx)
                        })),
                );
            }
        }
        if let Some(menu) = &self.actions {
            // One menu per draft, and the header's for all of them.
            let target = draft.map_or_else(
                || "drafts".to_string(),
                |draft| format!("{}.{:?}", draft.channel_id, draft.thread_root),
            );
            crate::pointer_menu::open_at(menu, target, items, event.position(), window, cx);
        }
    }

    fn options(
        &self,
        draft: Option<(usize, &Draft)>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (id, label, draft) = match draft {
            Some((i, draft)) => (
                format!("drafts.{i}.options"),
                t!("draft-options"),
                Some(draft.clone()),
            ),
            None => ("drafts.options".to_string(), t!("drafts-options"), None),
        };
        let theme = UiTheme::read(cx);
        style::tipped(
            gpui_kit::ElementId::Name(format!("{id}.tip").into()),
            label.clone(),
            Button::new(gpui_kit::ElementId::Name(id.into()))
                .size(ButtonSize::IconSm)
                .variant(ButtonVariant::Ghost)
                .aria_label(label)
                .child(
                    lucide(LucideIcon::Ellipsis)
                        .size(scaled(theme, metrics::ICON))
                        .text_color(theme.colors.muted_foreground),
                )
                .opens_menu()
                .on_click(cx.listener(move |this, event, window, cx| {
                    this.open_actions(draft.as_ref(), event, window, cx)
                })),
        )
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let count = self.model.drafts.len();
        let tabs = self.scheduled_tab(cx).map(|scheduled| {
            let scheduled = scheduled.read(cx).rows().len();
            let view = cx.entity().downgrade();
            crate::ui::tabs::Tabs::new("drafts.tabs")
                .when(self.chrome.stacked, |tabs| {
                    tabs.size(crate::ui::tabs::TabsSize::Sm)
                })
                .aria_label(t!("drafts-tabs"))
                .selected(if self.scheduled_tab {
                    "scheduled"
                } else {
                    "drafts"
                })
                .item(crate::ui::tabs::Tab::new(
                    "drafts.tabs.drafts",
                    "drafts",
                    match count {
                        0 => t!("drafts-title"),
                        n => t!("drafts-tab-count", count = n),
                    },
                ))
                .item(crate::ui::tabs::Tab::new(
                    "drafts.tabs.scheduled",
                    "scheduled",
                    match scheduled {
                        0 => t!("drafts-scheduled"),
                        n => t!("drafts-scheduled-count", count = n),
                    },
                ))
                .on_change(move |value, _, cx| {
                    view.update(cx, |this, cx| this.show_scheduled(value == "scheduled", cx))
                        .ok();
                })
        });
        let tabbed = tabs.is_some();
        div()
            .flex_shrink_0()
            .min_h(scaled(&theme, metrics::HEADER_HEIGHT))
            .px(if self.chrome.stacked {
                theme.space(3.)
            } else {
                scaled(&theme, metrics::GUTTER)
            })
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme.space(2.))
            .border_b(style::hairline())
            .border_color(theme.colors.border)
            .when(!tabbed, |header| {
                header
                    .child(
                        div()
                            .type_style(style::TITLE, &theme)
                            .child(t!("drafts-title")),
                    )
                    .child(
                        div()
                            .type_style(style::META, &theme)
                            .text_color(theme.colors.muted_foreground)
                            .child(match count {
                                0 => SharedString::default(),
                                n => t!("drafts-unsent", count = n),
                            }),
                    )
            })
            .children(tabs.map(|tabs| crate::chrome::exclude_from_drag(div()).child(tabs)))
            .when(count > 0 && !(tabbed && self.scheduled_tab), |header| {
                let open = self.filter.is_some();
                let label = if open {
                    t!("drafts-filter-close")
                } else {
                    t!("drafts-filter-placeholder")
                };
                header.child(
                    crate::chrome::exclude_from_drag(div())
                        .ml_auto()
                        .flex()
                        .items_center()
                        .when(count > 1 || open, |row| {
                            row.child(style::tipped(
                                "drafts.filter.toggle.tip",
                                label.clone(),
                                Button::new("drafts.filter.toggle")
                                    .size(ButtonSize::IconSm)
                                    .variant(if open {
                                        ButtonVariant::Secondary
                                    } else {
                                        ButtonVariant::Ghost
                                    })
                                    .aria_label(label)
                                    .child(
                                        lucide(LucideIcon::Search)
                                            .size(scaled(&theme, metrics::ICON))
                                            .text_color(if open {
                                                theme.colors.foreground
                                            } else {
                                                theme.colors.muted_foreground
                                            }),
                                    )
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_filter(window, cx)
                                    })),
                            ))
                        })
                        .child(self.options(None, cx)),
                )
            })
    }

    fn row(&self, index: usize, draft: &Draft, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let open = draft.clone();
        let preview = self
            .previews
            .get(index)
            .map(SharedString::as_ref)
            .unwrap_or("");
        MessageRow {
            destination: &draft.channel_name,
            direct: draft.direct,
            thread: draft.thread_root.is_some(),
            preview,
            when: match draft.aside {
                Some(_) => t!("drafts-set-aside-when", when = draft.updated.to_string()),
                None => draft.updated.clone(),
            },
            failed: false,
            details: String::new(),
        }
        .render(
            format!("drafts.{index}.open"),
            t!("drafts-resume"),
            self.options(Some((index, draft)), cx),
            cx,
            cx.listener(move |_, _, _, cx| cx.emit(DraftsEvent::Open(open.clone()))),
        )
    }

    fn empty(cx: &App) -> impl IntoElement + use<> {
        style::centered_empty(
            LucideIcon::FilePenLine,
            t!("drafts-empty"),
            t!("drafts-empty-hint"),
            cx,
        )
    }
}

/// Single-line plain-text preview for draft and scheduled message rows.
pub(crate) fn preview_text(body: &str) -> SharedString {
    let plain = crate::channel::plain_text(body);
    let preview = if plain.trim().is_empty() {
        body
    } else {
        &plain
    };
    preview.trim().replace(['\n', '\r'], " ").into()
}

/// Both tabs use the same reading order and a separate menu hit target.
pub(crate) struct MessageRow<'a> {
    pub destination: &'a SharedString,
    pub direct: bool,
    pub thread: bool,
    pub preview: &'a str,
    pub when: SharedString,
    pub failed: bool,
    pub details: String,
}

impl MessageRow<'_> {
    pub fn render(
        self,
        id: String,
        action: SharedString,
        options: impl IntoElement,
        cx: &App,
        on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> gpui_kit::Div {
        let theme = UiTheme::read(cx);
        let destination = match (self.direct, self.thread) {
            (false, true) => t!("drafts-thread-in", channel = self.destination.to_string()),
            (true, true) => t!("drafts-thread-to", channel = self.destination.to_string()),
            _ => self.destination.clone(),
        };
        let icon = if self.thread {
            LucideIcon::MessageSquareReply
        } else if self.direct {
            LucideIcon::User
        } else {
            LucideIcon::Hash
        };
        let preview = self.preview.to_owned();
        let label = [
            action.as_ref(),
            destination.as_ref(),
            &self.when,
            &preview,
            &self.details,
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
        let muted = theme.colors.muted_foreground;
        let accent = theme.colors.accent;
        let ring = theme.colors.ring;
        let content = gpui_kit::base::Button::new(gpui_kit::ElementId::Name(id.into()))
            .accessibility_label(label)
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .gap(theme.space(1.))
            .px(theme.space(3.))
            .py(theme.space(3.))
            .border_1()
            .border_color(theme.colors.border.opacity(0.))
            .rounded(theme.radius.md)
            .cursor_pointer()
            .hover(move |s| s.bg(accent))
            .focus_visible(move |s| s.border_color(ring))
            .on_click(on_click)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_x(theme.space(2.))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(theme.space(1.))
                            .child(
                                lucide(icon)
                                    .flex_shrink_0()
                                    .size(scaled(theme, metrics::ICON_SMALL))
                                    .text_color(muted),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .type_style(style::UI_STRONG, theme)
                                    .text_color(theme.colors.foreground)
                                    .child(destination),
                            ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .type_style(style::META, theme)
                            .text_color(if self.failed {
                                theme.colors.destructive
                            } else {
                                muted
                            })
                            .child(self.when),
                    ),
            )
            .when(!preview.is_empty(), |el| {
                el.child(
                    div()
                        .type_style(style::BODY, theme)
                        .text_color(theme.colors.foreground)
                        .w_full()
                        .truncate()
                        .child(preview),
                )
            })
            .when(!self.details.is_empty(), |el| {
                el.child(
                    div()
                        .type_style(style::META, theme)
                        .text_color(muted)
                        .w_full()
                        .child(self.details),
                )
            });
        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .min_w_0()
            .mx(theme.space(2.))
            .pr(theme.space(1.))
            .border_b(style::hairline())
            .border_color(theme.colors.border)
            .child(content)
            .child(div().flex_shrink_0().child(options))
    }
}

impl Render for DraftsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let actions = self
            .actions
            .get_or_insert_with(|| {
                cx.new(|cx| MenuState::new([], cx).compact().consume_dismissing_press())
            })
            .clone();
        let scheduled = self.scheduled_tab(cx).filter(|_| self.scheduled_tab);
        if self.model.drafts.is_empty() {
            self.filter = None;
        }
        let root = div()
            .size_full()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(theme.colors.background)
            .child(crate::pointer_menu::host(&actions, t!("drafts-menu")))
            .child(self.confirm_dialog(window, cx))
            .children(self.schedule.as_ref().map(|(dialog, _)| dialog.clone()))
            .child({
                let header = self.header(cx);
                crate::chrome::frame("drafts.header", self.chrome, header, window, cx)
            });
        if let Some(scheduled) = scheduled {
            return root.child(scheduled);
        }
        if self.model.drafts.is_empty() {
            return root.child(Self::empty(cx));
        }
        let filter = self.filter.as_ref().map(|(input, _)| input.clone());
        let query = filter
            .as_ref()
            .map(|input| input.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        // Rows keep their place in the whole list as their id, so a
        // filtered row keeps its hover and focus.
        let mut shown: Vec<(usize, Draft)> = self
            .model
            .drafts
            .iter()
            .enumerate()
            .filter(|(_, draft)| query.is_empty() || draft_matches(draft, &query))
            .map(|(i, draft)| (i, draft.clone()))
            .collect();
        self.sort.sort(&mut shown);
        let root = root.children(filter.map(|input| {
            let field = InputGroup::new("drafts.filter", Input::new(&input))
                .aria_label(t!("drafts-filter-placeholder"))
                .when(!query.is_empty(), |field| {
                    field.addon(
                        InputGroupAddon::new("drafts.filter.status")
                            .align(InputGroupAddonAlignment::InlineEnd)
                            .child(div().type_style(style::META, &theme).child(t!(
                                "drafts-filter-count",
                                shown = shown.len(),
                                total = self.model.drafts.len()
                            )))
                            .button(
                                InputGroupButton::new("drafts.filter.clear")
                                    .aria_label(t!("drafts-filter-clear"))
                                    .child(
                                        lucide(LucideIcon::X)
                                            .size(scaled(&theme, metrics::ICON_SMALL))
                                            .text_color(theme.colors.foreground),
                                    )
                                    .on_click(cx.listener(move |_, _, window, cx| {
                                        input.update(cx, |input, cx| {
                                            input.set_value("", window, cx);
                                            input.focus(window, cx);
                                        });
                                        cx.notify();
                                    })),
                            ),
                    )
                });
            div()
                .w_full()
                .max_w(scaled(&theme, metrics::DRAFTS_MAX_WIDTH))
                .ml_auto()
                .mr_auto()
                .px(scaled(&theme, metrics::GUTTER))
                .pt(theme.space(3.))
                .child(field)
        }));
        if shown.is_empty() {
            return root.child(style::centered_empty(
                LucideIcon::SearchX,
                t!("drafts-filter-empty"),
                t!("drafts-filter-empty-detail"),
                cx,
            ));
        }
        root.child(
            div()
                .id("drafts.list")
                .w_full()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .py(theme.space(1.))
                .flex()
                .flex_col()
                .max_w(scaled(&theme, metrics::DRAFTS_MAX_WIDTH))
                .ml_auto()
                .mr_auto()
                .children(
                    shown
                        .iter()
                        .map(|(index, draft)| self.row(*index, draft, cx)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn drafts_set_aside_keep_the_newest_and_come_back_by_id() {
        let draft = |at| AsideDraft {
            account: "a".into(),
            channel_id: "c".into(),
            message: format!("note {at}"),
            at,
        };
        let mut aside = Vec::new();
        for at in 0..(ASIDE_DRAFTS as i64 + 2) {
            set_aside(&mut aside, draft(at));
        }
        assert_eq!(aside.len(), ASIDE_DRAFTS);
        assert_eq!(aside.first().map(|draft| draft.at), Some(2));
        assert_eq!(
            take_aside(&mut aside, 10).map(|draft| draft.message),
            Some("note 10".into())
        );
        assert_eq!(take_aside(&mut aside, 10), None);
        assert_eq!(aside.len(), ASIDE_DRAFTS - 1);
    }
    use super::*;

    #[test]
    fn a_draft_matches_its_text_or_where_it_goes() {
        let draft = Draft {
            channel_id: "c".into(),
            channel_name: "Garden Club".into(),
            direct: false,
            thread_root: None,
            body: "Bring **seed trays** on Friday".into(),
            updated: "now".into(),
            stale: false,
            aside: None,
        };
        assert!(draft_matches(&draft, "seed"));
        assert!(draft_matches(&draft, "garden friday"));
        assert!(!draft_matches(&draft, "garden monday"));
    }

    #[test]
    fn drafts_sort_oldest_first_or_by_channel() {
        let draft = |channel: &str, body: &str| Draft {
            channel_id: channel.to_lowercase().into(),
            channel_name: channel.into(),
            direct: false,
            thread_root: None,
            body: body.into(),
            updated: "now".into(),
            stale: false,
            aside: None,
        };
        let drafts = vec![
            (0, draft("Random", "newest")),
            (1, draft("garden club", "middle")),
            (2, draft("Random", "oldest")),
        ];
        let order = |sort: DraftSort| {
            let mut drafts = drafts.clone();
            sort.sort(&mut drafts);
            drafts.iter().map(|(index, _)| *index).collect::<Vec<_>>()
        };
        assert_eq!(order(DraftSort::Newest), [0, 1, 2]);
        assert_eq!(order(DraftSort::Oldest), [2, 1, 0]);
        assert_eq!(order(DraftSort::Channel), [1, 0, 2]);
    }

    #[test]
    fn a_draft_is_old_after_thirty_days() {
        let day = 24 * 60 * 60 * 1000;
        let now = 1_000 * day;
        assert!(is_stale(now - 30 * day, now));
        assert!(!is_stale(now - 29 * day, now));
        assert!(!is_stale(0, now));
    }
}
