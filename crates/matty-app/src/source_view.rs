//! "View source": a message's Markdown as stored, in a dialog, as a code
//! block the reader can select and copy.

use gpui_kit::InteractiveElement as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::{App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div};

use crate::t;
use crate::ui::dialog::{DialogHandle, dialog, dialog_close, dialog_popup, dialog_title};

/// `body` fenced so that nothing in it, backticks included, ends the
/// block early.
pub fn fenced(body: &str) -> String {
    let longest = body.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}\n{body}\n{fence}") // i18n-ignore: Markdown
}

/// The dialog, mounted every frame by its view; `body` is the message's
/// text while it is open.
pub fn source_dialog(
    id: &'static str,
    handle: &DialogHandle,
    body: Option<&SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let element_id = |part: &str| gpui_kit::ElementId::Name(format!("{id}.{part}").into());
    let source: SharedString = fenced(body.map_or("", |body| body.as_ref())).into();
    // Wider than a form: source lines are long.
    let popup = dialog_popup(element_id("popup"), t!("source-title"), cx)
        .w(gpui_kit::px(600.))
        .max_w(gpui_kit::relative(0.9))
        .child(dialog_title(element_id("title"), cx).child(t!("source-title")))
        .child(dialog_close(element_id("close"), cx))
        .child(
            div()
                .id(element_id("body"))
                .max_h(gpui_kit::px(480.))
                .overflow_y_scroll()
                .child(crate::links::message_body(
                    element_id("markdown"),
                    &source,
                    &[],
                    |_, _, _| {},
                    None,
                    &Default::default(),
                    None,
                    480.,
                    cx,
                )),
        );
    dialog(id, handle, popup, window, cx)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_fence_outlasts_backticks_in_the_body() {
        assert_eq!(super::fenced("a"), "```\na\n```");
        assert_eq!(
            super::fenced("```rust\nx\n```"),
            "````\n```rust\nx\n```\n````"
        );
    }
}
