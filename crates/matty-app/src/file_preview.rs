//! A text or code file's contents in a dialog (#1002), as the official
//! client previews them, instead of handing a source file to the OS.

use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use matty_model::file_text::{MAX_COLUMNS, MAX_LINES, fenced, pretty_json, table, table_delimiter};

use crate::style::{self, TypeStyleExt as _, closes, col, outline, primary};
use crate::t;
use crate::ui::{dialog::DialogHandle, markdown::markdown, theme::UiTheme};

pub use matty_model::file_text::{MAX_BYTES, language};

pub struct FilePreviewView {
    name: SharedString,
    path: std::path::PathBuf,
    source: SharedString,
    /// A Markdown file's own text, shown rendered unless `code` is on, as
    /// the official client's Code and Preview switch.
    rendered: Option<SharedString>,
    /// `rendered` is a spreadsheet's table (#1508), not Markdown.
    table: bool,
    /// `rendered` is the JSON laid out (#1797), a code block with its
    /// own copy button.
    json: bool,
    /// The table left rows out after this many.
    rows_cut: Option<usize>,
    /// The table left columns out.
    columns_cut: bool,
    /// How wide the table is drawn, so a wide one scrolls sideways.
    table_width: Option<Pixels>,
    code: bool,
    cut: bool,
    /// The laid out JSON has more lines than the preview shows.
    json_cut: bool,
    /// The file's text as far as the preview reads it, for Copy (#1779).
    text: SharedString,
    /// Copy was pressed since the preview opened.
    copied: bool,
    pub(crate) handle: DialogHandle,
    /// Opens on the next render, which has the window.
    pending: bool,
}

impl Default for FilePreviewView {
    fn default() -> Self {
        Self::new()
    }
}

impl FilePreviewView {
    pub fn new() -> Self {
        Self {
            name: SharedString::default(),
            path: std::path::PathBuf::new(),
            source: SharedString::default(),
            rendered: None,
            table: false,
            json: false,
            rows_cut: None,
            columns_cut: false,
            table_width: None,
            code: false,
            cut: false,
            json_cut: false,
            text: SharedString::default(),
            copied: false,
            handle: DialogHandle::new(false),
            pending: false,
        }
    }

    /// Shows `text`, read from `path`, on the next frame.
    pub fn show(
        &mut self,
        path: std::path::PathBuf,
        text: &str,
        language: &str,
        cx: &mut Context<Self>,
    ) {
        let (source, cut) = fenced(text, language);
        self.name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned().into())
            .unwrap_or_default();
        let table = table_delimiter(&path).and_then(|delimiter| table(text, delimiter));
        self.path = path;
        self.source = source.into();
        self.table = table.is_some();
        self.rows_cut = table
            .as_ref()
            .filter(|table| table.rows_cut)
            .map(|table| table.rows);
        self.columns_cut = table.as_ref().is_some_and(|table| table.columns_cut);
        // An upper bound on the drawn width: gpuicn squeezes a table to its
        // container, so the container is made this wide and scrolls.
        self.table_width = table.as_ref().map(|table| {
            px(table
                .widths
                .iter()
                .map(|chars| (*chars).max(1) as f32 * 8.5 + 30.)
                .sum::<f32>())
        });
        // A preview cut short isn't whole JSON, so it stays as sent.
        let pretty = (language == "json" && !cut)
            .then(|| pretty_json(text))
            .flatten()
            .map(|pretty| fenced(&pretty, "json"));
        self.json = pretty.is_some();
        self.json_cut = pretty.as_ref().is_some_and(|(_, cut)| *cut);
        let lines: Vec<&str> = text.lines().take(MAX_LINES).collect();
        self.text = lines.join("\n").into();
        self.rendered = match (table, pretty) {
            (Some(table), _) => Some(table.markdown.into()),
            (None, Some((pretty, _))) => Some(pretty.into()),
            (None, None) => (language == "markdown").then(|| self.text.clone()),
        };
        self.code = false;
        self.cut = cut;
        self.copied = false;
        self.pending = true;
        cx.notify();
    }

    /// The line under the file's name: whether the view shown is all of it.
    fn detail(&self) -> SharedString {
        if self.table && !self.code {
            match (self.rows_cut, self.columns_cut) {
                (Some(rows), true) => {
                    t!("file-preview-table-cut", rows = rows, columns = MAX_COLUMNS)
                }
                (Some(rows), false) => t!("file-preview-rows-cut", rows = rows),
                (None, true) => {
                    t!("file-preview-columns-cut", columns = MAX_COLUMNS)
                }
                (None, false) => t!("file-preview-detail"),
            }
        } else if self.cut || (self.json_cut && !self.code) {
            t!("file-preview-cut", lines = MAX_LINES)
        } else {
            t!("file-preview-detail")
        }
    }

    /// Opens the dialog when [`Self::show`] asked for it.
    pub fn open_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.pending) {
            self.handle.open(window, cx);
        }
    }
}

impl Render for FilePreviewView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let path = self.path.clone();
        let shown = match &self.rendered {
            Some(rendered) if !self.code => rendered.clone(),
            _ => self.source.clone(),
        };
        let switch = self.rendered.is_some().then(|| {
            use crate::ui::toggle_group::{ToggleGroup, ToggleGroupItem};
            let view = cx.weak_entity();
            ToggleGroup::new("file-preview.view")
                .aria_label(if self.table {
                    t!("file-preview-table-view")
                } else if self.json {
                    t!("file-preview-json-view")
                } else {
                    t!("file-preview-view")
                })
                .segmented(true)
                .value([SharedString::from(if self.code {
                    "code"
                } else {
                    "preview"
                })])
                .item(
                    ToggleGroupItem::new("file-preview.view.code", "code").child(if self.json {
                        t!("file-preview-json-as-sent")
                    } else {
                        t!("file-preview-code")
                    }),
                )
                .item(
                    ToggleGroupItem::new("file-preview.view.preview", "preview").child(
                        if self.json {
                            t!("file-preview-json-formatted")
                        } else {
                            t!("file-preview-rendered")
                        },
                    ),
                )
                .on_change(move |next, _, cx| {
                    let Some(value) = next.first() else {
                        return;
                    };
                    let code = value.as_ref() == "code";
                    view.update(cx, |this, cx| {
                        this.code = code;
                        cx.notify();
                    })
                    .ok();
                })
        });
        col(&theme, 3.)
            .child(crate::style::heading(
                &theme,
                "file-preview",
                self.name.clone(),
                self.detail(),
                cx,
            ))
            .child(
                div()
                    .id("file-preview.body")
                    .max_h(theme.space(120.))
                    .map(|body| match self.table_width.filter(|_| !self.code) {
                        Some(width) => {
                            body.overflow_scroll()
                                .child(div().min_w(width).child(markdown(
                                    "file-preview.markdown",
                                    shown.clone(),
                                    cx,
                                )))
                        }
                        None => body.overflow_y_scroll().child(markdown(
                            "file-preview.markdown",
                            shown.clone(),
                            cx,
                        )),
                    })
                    .type_style(style::UI, &theme),
            )
            .child(
                style::row(&theme, 2.)
                    .justify_end()
                    .children(switch)
                    .child(div().flex_1())
                    // Plain text and code show a code block, which has
                    // its own copy button.
                    .when(self.rendered.is_some() && !self.code && !self.json, |row| {
                        row.child(
                            outline(
                                "file-preview.copy",
                                match (self.copied, self.cut) {
                                    (true, _) => t!("file-preview-copied"),
                                    (false, true) => {
                                        t!("file-preview-copy-first", lines = MAX_LINES)
                                    }
                                    (false, false) => t!("file-preview-copy"),
                                },
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                    this.text.to_string(),
                                ));
                                this.copied = true;
                                cx.notify();
                            })),
                        )
                    })
                    .child(
                        outline("file-preview.reveal", t!("file-preview-reveal"))
                            .on_click(move |_, _, cx| cx.reveal_path(&path)),
                    )
                    .child(
                        primary("file-preview.close", t!("file-preview-close"))
                            .on_click(closes(&self.handle)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn long_laid_out_json_says_it_was_cut(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let view = cx.new(|_| FilePreviewView::new());
        let long = format!("[{}]", vec!["1"; MAX_LINES + 5].join(","));
        view.update(cx, |view, cx| {
            view.show("numbers.json".into(), &long, "json", cx);
            assert_eq!(view.detail(), t!("file-preview-cut", lines = MAX_LINES));
            // As sent, it is one line.
            view.code = true;
            assert_eq!(view.detail(), t!("file-preview-detail"));
        });
    }
}
