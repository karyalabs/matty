//! Tick tasks in your own message (#1734): a dialog lists the
//! checklist's tasks with checkboxes, and saving edits the message so the
//! boxes change for everyone. Only the `[ ]` / `[x]` marks change; the
//! rest of the text stays byte for byte.

use gpui_kit::{
    AppContext as _, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _,
};

use super::{ChannelEvent, ChannelView, PostStatus, editable_now};
use crate::style::{self, TypeStyleExt as _};
use crate::t;
use crate::ui::{
    button::{Button, ButtonVariant},
    dialog::{dialog, dialog_description, dialog_popup, dialog_title},
    input::{Input, InputState},
    theme::UiTheme,
};

/// One task in a message: where its mark's `[` is in the text, whether
/// it is ticked, and what it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub at: usize,
    pub ticked: bool,
    pub text: String,
}

/// The tasks in `body`, in order. Tasks in code blocks don't count;
/// nested ones do.
pub fn tasks(body: &str) -> Vec<Task> {
    let mut found = Vec::new();
    let mut fences = matty_markdown::Fences::new();
    let mut start = 0;
    for raw in body.split_inclusive('\n') {
        let line_start = start;
        start += raw.len();
        let line = raw.trim_end_matches(['\n', '\r']);
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if fences.code_line(line) {
            continue;
        }
        let item = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
            .or_else(|| {
                let rest = trimmed.trim_start_matches(|c: char| c.is_ascii_digit());
                (rest.len() < trimmed.len())
                    .then(|| rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")))
                    .flatten()
            });
        let Some(item) = item else {
            continue;
        };
        let spaced = item.trim_start();
        let ticked = if spaced.starts_with("[ ]") {
            false
        } else if spaced.starts_with("[x]") || spaced.starts_with("[X]") {
            true
        } else {
            continue;
        };
        let after = &spaced[3..];
        if !after.is_empty() && !after.starts_with(' ') {
            continue;
        }
        let at = line_start + indent + (trimmed.len() - spaced.len());
        found.push(Task {
            at,
            ticked,
            text: after.trim().to_string(),
        });
    }
    found
}

/// `body` with each task's mark set from `ticks`, in order.
pub fn retick(body: &str, ticks: &[bool]) -> String {
    let mut text = body.to_string();
    for (task, &ticked) in tasks(body).iter().zip(ticks) {
        if task.ticked != ticked {
            let mark = if ticked { "x" } else { " " };
            text.replace_range(task.at + 1..task.at + 2, mark);
        }
    }
    text
}

/// The unticked tasks of `body` as a fresh checklist (#1738): each
/// line as written, Markdown and nesting kept, with the shallowest one
/// moved to the margin. `None` when every task is ticked or there are none.
pub fn unfinished(body: &str) -> Option<String> {
    let lines: Vec<&str> = tasks(body)
        .into_iter()
        .filter(|task| !task.ticked)
        .filter_map(|task| {
            let start = body[..task.at].rfind('\n').map_or(0, |newline| newline + 1);
            let end = body[task.at..]
                .find('\n')
                .map_or(body.len(), |newline| task.at + newline);
            body.get(start..end).map(|line| line.trim_end())
        })
        .collect();
    let indent = lines
        .iter()
        .map(|line| line.len() - line.trim_start().len())
        .min()?;
    Some(
        lines
            .iter()
            .map(|line| line.get(indent..).unwrap_or(line))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// `body` with a new unticked task after the last one (#1749): the
/// same indentation and bullet (the next number for a numbered list)
/// and the same line ending, the rest byte for byte. `None` when there
/// is no task to follow or nothing to add.
pub fn add_task(body: &str, text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains('\n') {
        return None;
    }
    let last = tasks(body).pop()?;
    let start = body[..last.at].rfind('\n').map_or(0, |newline| newline + 1);
    let end = body[last.at..]
        .find('\n')
        .map_or(body.len(), |newline| last.at + newline);
    let (end, newline) = if body[..end].ends_with('\r') {
        (end - 1, "\r\n")
    } else {
        (end, "\n")
    };
    let prefix = body.get(start..last.at)?;
    let trimmed = prefix.trim_start();
    let indent = &prefix[..prefix.len() - trimmed.len()];
    let digits = trimmed.len()
        - trimmed
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .len();
    let bullet = match trimmed[..digits].parse::<u64>() {
        Ok(number) => format!("{}{}", number + 1, &trimmed[digits..]),
        Err(_) => trimmed.to_string(),
    };
    let mut out = body.to_string();
    out.insert_str(end, &format!("{newline}{indent}{bullet}[ ] {text}"));
    Some(out)
}

/// The message being ticked and its boxes as they stand in the dialog.
pub(super) struct Ticking {
    post: SharedString,
    body: SharedString,
    tasks: Vec<Task>,
    ticks: Vec<bool>,
    /// A task to add at the end (#1749).
    adding: gpui_kit::Entity<InputState>,
}

impl ChannelView {
    /// Whether the menu offers "Tick tasks…" on this post: the user's own
    /// sent message, still editable, with a checklist.
    pub(super) fn can_tick(post: &super::Post, cx: &gpui_kit::App) -> bool {
        post.mine
            && post.status == PostStatus::Sent
            && post.kind == super::PostKind::Regular
            && editable_now(post, cx)
            && !tasks(&post.body).is_empty()
    }

    pub(super) fn start_ticking(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        let Some(post) = self.shown_post(&id).cloned() else {
            return;
        };
        if !Self::can_tick(&post, cx) {
            return;
        }
        let tasks = tasks(&post.body);
        let adding = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("chan-tick-tasks-add-placeholder"))
        });
        self.ticking = Some(Ticking {
            adding,
            post: id,
            body: post.body.clone(),
            ticks: tasks.iter().map(|task| task.ticked).collect(),
            tasks,
        });
        self.tick.open(window, cx);
        cx.notify();
    }

    fn save_ticks(&mut self, window: &mut Window, cx: &mut gpui_kit::Context<Self>) {
        let Some(ticking) = self.ticking.take() else {
            return;
        };
        self.tick.close(window, cx);
        let ticked = retick(&ticking.body, &ticking.ticks);
        let added = ticking.adding.read(cx).value().to_string();
        let body: SharedString = add_task(&ticked, &added).unwrap_or(ticked).into();
        if body == ticking.body || self.refused_offline("edit", cx) {
            return;
        }
        if body.chars().count() > self.max_post_size() {
            cx.emit(ChannelEvent::Notice(t!("chan-tick-tasks-too-long")));
            return;
        }
        let text = body.clone();
        self.mutate_post(
            &ticking.post,
            |post| {
                post.body = text.clone();
                post.edited = true;
            },
            cx,
        );
        cx.emit(ChannelEvent::SaveEdit {
            post: ticking.post,
            text: body,
            file_ids: None,
            uploads: Vec::new(),
        });
    }

    pub(super) fn tick_dialog(
        &self,
        window: &mut Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let mut list = div()
            .id("tick-tasks.list")
            .flex()
            .flex_col()
            .gap(theme.space(2.))
            .max_h(gpui_kit::px(320.))
            .overflow_y_scroll();
        if let Some(ticking) = self.ticking.as_ref() {
            for (index, task) in ticking.tasks.iter().enumerate() {
                let checked = ticking.ticks.get(index).copied().unwrap_or(false);
                let view = cx.entity().downgrade();
                list = list.child(
                    crate::ui::field::Field::from_control(
                        SharedString::from(format!("tick-tasks.{index}")),
                        crate::ui::checkbox::Checkbox::new(SharedString::from(format!(
                            "tick-tasks.{index}.box"
                        )))
                        .checked(checked)
                        .on_change(move |&next, _, cx| {
                            view.update(cx, |this, cx| {
                                if let Some(tick) = this
                                    .ticking
                                    .as_mut()
                                    .and_then(|ticking| ticking.ticks.get_mut(index))
                                {
                                    *tick = next;
                                    cx.notify();
                                }
                            })
                            .ok();
                        }),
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
                self.ticking.as_ref().map(|ticking| ticking.adding.clone()),
                |popup, adding| {
                    popup.child(
                        div()
                            .pt(theme.space(2.))
                            .child(Input::new(&adding).aria_label(t!("chan-tick-tasks-add"))),
                    )
                },
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.space(2.))
                    .pt(theme.space(2.))
                    .type_style(style::UI, &theme)
                    .child(
                        Button::new("tick-tasks.cancel")
                            .variant(ButtonVariant::Outline)
                            .label(t!("chan-cancel"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.ticking = None;
                                this.tick.close(window, cx);
                            })),
                    )
                    .child(
                        Button::new("tick-tasks.save")
                            .label(t!("chan-tick-tasks-save"))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_ticks(window, cx)),
                            ),
                    ),
            );
        dialog("tick-tasks", &self.tick, popup, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_in_a_long_fence_are_code() {
        let body = "````\n```\n- [ ] code\n```\n- [ ] still code\n````\n- [ ] Ship\n\
                    - a\n  - b\n    ```\n    - [ ] nested code\n    ```";
        let found = tasks(body);
        assert_eq!(
            found
                .iter()
                .map(|task| task.text.as_str())
                .collect::<Vec<_>>(),
            ["Ship"]
        );
    }

    #[test]
    fn reticking_changes_only_the_marks() {
        let body = "Launch:\n- [x] Notes\n  * [ ] Tag  \n```\n- [ ] code\n```\n1. [ ] Site\r\n";
        let found = tasks(body);
        assert_eq!(
            found
                .iter()
                .map(|task| (task.ticked, task.text.as_str()))
                .collect::<Vec<_>>(),
            [(true, "Notes"), (false, "Tag"), (false, "Site")]
        );
        assert_eq!(
            retick(body, &[false, true, true]),
            "Launch:\n- [ ] Notes\n  * [x] Tag  \n```\n- [ ] code\n```\n1. [x] Site\r\n"
        );
        assert_eq!(
            unfinished("Today:\n  - [x] done\n  - [ ] **Ship** it\n    - [ ] tag\n"),
            Some("- [ ] **Ship** it\n  - [ ] tag".to_string())
        );
        assert_eq!(unfinished("- [x] all done"), None);
        assert_eq!(
            add_task("List:\r\n1. [x] a\r\n2. [ ] b\r\nThanks", " c "),
            Some("List:\r\n1. [x] a\r\n2. [ ] b\r\n3. [ ] c\r\nThanks".to_string())
        );
        assert_eq!(
            add_task("- [ ] a\n  * [x] b", "c"),
            Some("- [ ] a\n  * [x] b\n  * [ ] c".to_string())
        );
        assert_eq!(add_task("- [ ] a", "  "), None);
    }
}
