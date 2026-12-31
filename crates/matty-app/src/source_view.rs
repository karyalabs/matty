//! "View source": a message's Markdown as stored, in a dialog, as a code
//! block the reader can select and copy.

use gpui_kit::InteractiveElement as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::{App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div};

use crate::style::id;
use crate::t;
use crate::ui::dialog::{DialogHandle, dialog, dialog_close, dialog_popup, dialog_title};

/// `body` fenced so that nothing in it, backticks included, ends the
/// block early.
pub fn fenced(body: &str) -> String {
    let fence = matty_markdown::code_fence(body);
    format!("{fence}\n{body}\n{fence}") // i18n-ignore: Markdown
}

/// The dialog, mounted every frame by its view; `body` is the message's
/// text while it is open. `wide`, it is a message's tables and code
/// blocks (#1664), shown rendered across most of the window instead.
pub fn source_dialog(
    id: SharedString,
    handle: &DialogHandle,
    body: Option<&SharedString>,
    wide: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    if !handle.is_open() {
        return dialog(id, handle, div(), window, cx);
    }
    let element_id = |part: &str| id!("{id}.{part}");
    let body = body.map_or("", |body| body.as_ref());
    let source: SharedString = if wide {
        body.to_string().into()
    } else {
        fenced(body).into()
    };
    let title = if wide {
        t!("wide-title")
    } else {
        t!("source-title")
    };
    let window_width = f32::from(window.viewport_size().width);
    let width = if wide {
        (window_width * 0.92).max(320.)
    } else {
        600.
    };
    // Wider than a form: source lines are long.
    let popup = dialog_popup(element_id("popup"), title.clone(), cx)
        .w(gpui_kit::px(width))
        .max_w(gpui_kit::relative(if wide { 0.96 } else { 0.9 }))
        .child(dialog_title(element_id("title"), cx).child(title))
        .child(dialog_close(element_id("close"), cx))
        .child(
            div()
                .id(element_id("body"))
                .max_h(gpui_kit::px(if wide {
                    (f32::from(window.viewport_size().height) * 0.7).max(320.)
                } else {
                    480.
                }))
                .overflow_y_scroll()
                .child(if crate::settings::get(cx).formatting {
                    crate::links::message_body(
                        element_id("markdown"),
                        &source,
                        &[],
                        |_, _, _| {},
                        None,
                        &Default::default(),
                        None,
                        &Default::default(),
                        &Default::default(),
                        if wide { width - 48. } else { 480. },
                        cx,
                    )
                    .into_any_element()
                } else {
                    // The block and the tables are Matty's to draw, also
                    // where messages show as typed.
                    crate::links::markdown_body(
                        element_id("markdown"),
                        &source,
                        &[],
                        |_, _, _| {},
                        None,
                        cx,
                    )
                    .into_any_element()
                }),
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
        // The source comes back whole from the block it is shown in.
        for body in [
            "````\n```\nx\n```\n````",
            "~~~~\n~~~\n@ana :tada:\n~~~~",
            "a `` b",
        ] {
            assert_eq!(
                matty_markdown::code_blocks(&super::fenced(body)),
                [(None, format!("{body}\n"))],
                "{body:?}"
            );
        }
    }
}
