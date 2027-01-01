//! Tick tasks in your own message (#1734): a dialog lists the
//! checklist's tasks with checkboxes, and saving edits the message so the
//! boxes change for everyone. Only the `[ ]` / `[x]` marks change; the
//! rest of the text stays byte for byte.

use gpui_kit::{
    App, AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};

pub(crate) use matty_model::tasks::{Task, add_task, retick, tasks, unfinished};

use super::{Post, PostKind, PostStatus, editable_now};
use crate::style::{self, TypeStyleExt as _, actions_row, cancel, col, primary};
use crate::surface::PostHost;
use crate::t;
use crate::ui::{
    dialog::{DialogHandle, dialog_description, dialog_popup, dialog_title},
    input::{Input, InputState},
    theme::UiTheme,
};

/// The message being ticked and its boxes as they stand in the dialog.
struct Ticking {
    post: SharedString,
    body: SharedString,
    tasks: Vec<Task>,
    ticks: Vec<bool>,
    /// A task to add at the end (#1749).
    adding: gpui_kit::Entity<InputState>,
}

/// A view's Tick tasks dialog.
pub(crate) struct Ticks {
    dialog: DialogHandle,
    ticking: Option<Ticking>,
}

impl Default for Ticks {
    fn default() -> Self {
        Self {
            dialog: DialogHandle::new(false),
            ticking: None,
        }
    }
}

impl Ticks {
    pub(crate) fn is_open(&self) -> bool {
        self.dialog.is_open()
    }
}

/// Whether the menu offers "Tick tasks…" on this post: the user's own
/// sent message, still editable, with a checklist.
pub(crate) fn can_tick(post: &Post, cx: &App) -> bool {
    post.mine
        && post.status == PostStatus::Sent
        && post.kind == PostKind::Regular
        && editable_now(post, cx)
        && !tasks(&post.body).is_empty()
}

/// Opens the dialog for `post`.
pub(crate) fn start<H: PostHost>(
    host: &mut H,
    post: &Post,
    window: &mut Window,
    cx: &mut Context<H>,
) {
    if !can_tick(post, cx) {
        return;
    }
    let tasks = tasks(&post.body);
    let adding =
        cx.new(|cx| InputState::new(window, cx).placeholder(t!("chan-tick-tasks-add-placeholder")));
    let ticks = &mut host.ticks;
    ticks.ticking = Some(Ticking {
        adding,
        post: post.id.clone(),
        body: post.body.clone(),
        ticks: tasks.iter().map(|task| task.ticked).collect(),
        tasks,
    });
    ticks.dialog.open(window, cx);
    cx.notify();
}

fn save<H: PostHost>(host: &mut H, window: &mut Window, cx: &mut Context<H>) {
    let ticks = &mut host.ticks;
    let Some(ticking) = ticks.ticking.take() else {
        return;
    };
    ticks.dialog.close(window, cx);
    let ticked = retick(&ticking.body, &ticking.ticks);
    let added = ticking.adding.read(cx).value().to_string();
    let body: SharedString = add_task(&ticked, &added).unwrap_or(ticked).into();
    if body != ticking.body {
        host.save_ticked(ticking.post, body, cx);
    }
}

pub(crate) fn dialog<H: PostHost>(
    host: &mut H,
    window: &mut Window,
    cx: &mut Context<H>,
) -> impl IntoElement + use<H> {
    let ticks = &mut host.ticks;
    let theme = UiTheme::read(cx).clone();
    let mut list = col(&theme, 2.)
        .id("tick-tasks.list")
        .max_h(gpui_kit::px(320.))
        .overflow_y_scroll();
    if let Some(ticking) = ticks.ticking.as_ref() {
        for (index, task) in ticking.tasks.iter().enumerate() {
            let checked = ticking.ticks.get(index).copied().unwrap_or(false);
            list = list.child(
                crate::ui::field::Field::from_control(
                    SharedString::from(format!("tick-tasks.{index}")),
                    crate::ui::checkbox::Checkbox::new(SharedString::from(format!(
                        "tick-tasks.{index}.box"
                    )))
                    .checked(checked)
                    .on_change(cx.listener(move |this, &next, _, cx| {
                        if let Some(tick) = this
                            .ticks
                            .ticking
                            .as_mut()
                            .and_then(|ticking| ticking.ticks.get_mut(index))
                        {
                            *tick = next;
                            cx.notify();
                        }
                    })),
                )
                .label(SharedString::from(task.text.clone())),
            );
        }
    }
    let popup = dialog_popup("tick-tasks.popup", t!("chan-tick-tasks-title"), cx)
        .child(dialog_title("tick-tasks.title", cx).child(t!("chan-tick-tasks-title")))
        .child(
            dialog_description("tick-tasks.description", cx)
                .child(t!("chan-tick-tasks-description")),
        )
        .child(list)
        .when_some(
            ticks.ticking.as_ref().map(|ticking| ticking.adding.clone()),
            |popup, adding| {
                popup.child(
                    div()
                        .pt(theme.space(2.))
                        .child(Input::new(&adding).aria_label(t!("chan-tick-tasks-add"))),
                )
            },
        )
        .child(
            actions_row(&theme)
                .type_style(style::UI, &theme)
                .child(cancel("tick-tasks.cancel", &ticks.dialog))
                .child(
                    primary("tick-tasks.save", t!("word-save"))
                        .on_click(cx.listener(|this, _, window, cx| save(this, window, cx))),
                ),
        );
    crate::ui::dialog::dialog("tick-tasks", &ticks.dialog, popup, window, cx)
}
