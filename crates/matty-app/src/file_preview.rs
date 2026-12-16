//! Preview text, code and desktop media in the file dialog.

use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};

use crate::style::{self, TypeStyleExt as _};
use crate::t;
use crate::ui::{
    button::{Button, ButtonVariant},
    dialog::{DialogHandle, dialog_description, dialog_title},
    markdown::markdown,
    theme::UiTheme,
};

/// Match the media extensions Matty already allows opening externally.
#[cfg(not(target_family = "wasm"))]
fn audio_only(path: &std::path::Path) -> Option<bool> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "mp3" | "m4a" | "wav" | "ogg" => Some(true),
        "mp4" | "mov" | "webm" => Some(false),
        _ => None,
    }
}

/// A composer preview uses only a local file. Server-only drafts and
/// popouts without a preview owner keep the regular lightbox.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn preview_upload(
    owner: &Option<gpui_kit::WeakEntity<FilePreviewView>>,
    upload: &crate::attachments::Upload,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) -> bool {
    let crate::attachments::UploadSource::Path(path) = &upload.source else {
        return false;
    };
    let Some(owner) = owner.as_ref().and_then(|weak| weak.upgrade()) else {
        return false;
    };
    owner.update(cx, |preview, cx| {
        if !preview.show_media(path, cx) {
            return false;
        }
        preview.open_pending(window, cx);
        true
    })
}

/// Larger files open with the system instead.
pub const MAX_BYTES: u64 = 512 * 1024;
/// The preview stops here; the file itself keeps the rest.
const MAX_LINES: usize = 2000;

/// The fence language for a file previewed as text, or `None` when the
/// file is not text Matty previews.
pub fn language(path: &std::path::Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "txt" | "log" | "csv" | "tsv" | "ini" | "conf" | "cfg" | "env" | "diff" | "patch" => "",
        "md" | "markdown" => "markdown",
        "rs" => "rust",
        "py" => "python",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "tsx" => "typescript",
        "go" => "go",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => "cpp",
        "cs" => "cs",
        "rb" => "ruby",
        "php" => "php",
        "sh" | "bash" | "zsh" => "bash",
        "sql" => "sql",
        "json" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "xml" | "svg" | "plist" => "xml",
        "html" | "htm" => "html",
        "css" | "scss" => "css",
        "lua" => "lua",
        "dart" => "dart",
        _ => return None,
    })
}

/// Rows a spreadsheet preview shows (#1508): a table draws every cell, so
/// it stops well before [`MAX_LINES`].
const MAX_ROWS: usize = 200;
/// Columns a spreadsheet preview shows; the rest are left out.
const MAX_COLUMNS: usize = 20;
/// Characters a cell shows; a longer one ends in "…".
const MAX_CELL_CHARS: usize = 300;
/// The widest a column is laid out for, in characters; longer cells wrap.
const MAX_WIDTH_CHARS: usize = 40;
/// Cells a spreadsheet preview draws: every cell is a text view of its own,
/// and a few thousand make the dialog slow to scroll, so a wide table
/// shows fewer rows.
const MAX_CELLS: usize = 1500;

/// The cell separator for a spreadsheet file previewed as a table
/// (#1508): `,` for `.csv`, a tab for `.tsv`.
fn table_delimiter(path: &std::path::Path) -> Option<char> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "csv" => Some(','),
        "tsv" => Some('\t'),
        _ => None,
    }
}

/// The rows of a CSV or TSV text, as RFC 4180 reads them: a field in
/// double quotes may hold the separator, line breaks and `""` for a quote.
/// TSV has no quoting, so there a quote is only a character. Blank lines
/// are skipped. Stops after `limit` rows; the flag says whether there
/// were more.
fn read_rows(text: &str, delimiter: char, limit: usize) -> (Vec<Vec<String>>, bool) {
    const QUOTE: char = '\u{22}';
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                QUOTE if chars.peek() == Some(&QUOTE) => {
                    chars.next();
                    field.push(QUOTE);
                }
                QUOTE => quoted = false,
                _ => field.push(c),
            }
            continue;
        }
        match c {
            QUOTE if field.is_empty() && delimiter != '\t' => quoted = true,
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                let row = std::mem::take(&mut row);
                if row.len() == 1 && row[0].trim().is_empty() {
                    continue;
                }
                rows.push(row);
                if rows.len() > limit {
                    rows.truncate(limit);
                    return (rows, true);
                }
            }
            c if c == delimiter => row.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    let cut = rows.len() > limit;
    rows.truncate(limit);
    (rows, cut)
}

/// A spreadsheet file read for the preview (#1508).
#[derive(Debug)]
pub(crate) struct Table {
    /// The rows as a Markdown table, the first row its header.
    pub markdown: String,
    /// Rows shown under the header.
    pub rows: usize,
    pub rows_cut: bool,
    pub columns_cut: bool,
    /// The widest cell of each shown column, in characters, so the preview
    /// can scroll sideways instead of squeezing a wide table.
    pub widths: Vec<usize>,
}

/// A CSV or TSV text as a Markdown table (#1508); `None` when it does not
/// read as a table of at least two columns.
pub(crate) fn table(text: &str, delimiter: char) -> Option<Table> {
    // Excel's "CSV UTF-8" starts with a byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (mut rows, mut rows_cut) = read_rows(text, delimiter, MAX_ROWS + 1);
    let columns = rows.iter().map(Vec::len).max()?;
    if columns < 2 || rows.is_empty() {
        return None;
    }
    let shown = columns.min(MAX_COLUMNS);
    let row_limit = (MAX_CELLS / shown).min(MAX_ROWS) + 1;
    if rows.len() > row_limit {
        rows.truncate(row_limit);
        rows_cut = true;
    }
    let cell = |text: &str| {
        let mut out = String::with_capacity(text.len().min(MAX_CELL_CHARS * 2));
        let mut chars = text.trim().chars();
        for c in chars.by_ref().take(MAX_CELL_CHARS) {
            match c {
                '\n' | '\r' | '\t' => out.push(' '),
                '\\' | '|' | '*' | '_' | '`' | '[' | ']' | '<' | '>' | '#' | '~' | '!' | '&' => {
                    out.push('\\');
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        if chars.next().is_some() {
            out.push('…');
        }
        out.trim().to_string()
    };
    let line = |row: &[String]| {
        let cells: Vec<String> = (0..shown)
            .map(|at| row.get(at).map_or(String::new(), |text| cell(text)))
            .collect();
        format!("| {} |", cells.join(" | "))
    };
    let mut lines = vec![line(&rows[0]), format!("|{}", " --- |".repeat(shown))];
    lines.extend(rows[1..].iter().map(|row| line(row)));
    let widths = (0..shown)
        .map(|at| {
            rows.iter()
                .filter_map(|row| row.get(at))
                .map(|text| text.trim().chars().count().min(MAX_WIDTH_CHARS))
                .max()
                .unwrap_or(0)
        })
        .collect();
    Some(Table {
        markdown: lines.join("\n"),
        rows: rows.len() - 1,
        rows_cut,
        columns_cut: columns > MAX_COLUMNS,
        widths,
    })
}

/// `text` laid out with two-space indents when it is valid JSON (#1797);
/// `None` otherwise, or when it is laid out that way already. Keys keep
/// their order and numbers their spelling: only the space between tokens
/// changes.
fn pretty_json(text: &str) -> Option<String> {
    serde_json::from_str::<serde::de::IgnoredAny>(text).ok()?;
    let mut out = String::with_capacity(text.len() * 2);
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '{' | '[' => {
                // An empty object or array stays on one line.
                while chars.peek().is_some_and(|next| next.is_whitespace()) {
                    chars.next();
                }
                if chars.peek().is_some_and(|next| matches!(next, '}' | ']')) {
                    out.push(c);
                } else {
                    out.push(c);
                    depth += 1;
                    newline(&mut out, depth);
                }
            }
            '}' | ']' => {
                if !matches!(out.chars().last(), Some('{' | '[')) {
                    depth = depth.saturating_sub(1);
                    newline(&mut out, depth);
                }
                out.push(c);
            }
            ',' => {
                out.push(c);
                newline(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    (out.trim() != text.trim()).then_some(out)
}

/// The Markdown that shows `text` as one fenced block, with a fence longer
/// than any run of backticks in it, and whether it was cut short.
fn fenced(text: &str, language: &str) -> (String, bool) {
    let lines: Vec<&str> = text.lines().collect();
    let cut = lines.len() > MAX_LINES;
    let body = lines[..lines.len().min(MAX_LINES)].join("\n");
    let longest = body.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    (format!("{fence}{language}\n{body}\n{fence}"), cut)
}

pub struct FilePreviewView {
    expected_download: Option<SharedString>,
    #[cfg(not(target_family = "wasm"))]
    media: gpui_av_player::AttachmentPlayer<()>,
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
    /// The file's text as far as the preview reads it, for Copy (#1779).
    text: SharedString,
    /// Copy was pressed since the preview opened.
    copied: bool,
    handle: DialogHandle,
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
            text: SharedString::default(),
            copied: false,
            expected_download: None,
            #[cfg(not(target_family = "wasm"))]
            media: gpui_av_player::AttachmentPlayer::default().release_on_close(),
            handle: DialogHandle::new(false),
            pending: false,
        }
    }

    pub fn handle(&self) -> &DialogHandle {
        &self.handle
    }

    /// Shows `text`, read from `path`, on the next frame.
    pub fn show(
        &mut self,
        path: std::path::PathBuf,
        text: &str,
        language: &str,
        cx: &mut Context<Self>,
    ) {
        #[cfg(not(target_family = "wasm"))]
        self.media.close(cx);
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
            .flatten();
        self.json = pretty.is_some();
        self.rendered = match (table, pretty) {
            (Some(table), _) => Some(table.markdown.into()),
            (None, Some(pretty)) => Some(fenced(&pretty, "json").0.into()),
            (None, None) => (language == "markdown").then(|| {
                let lines: Vec<&str> = text.lines().take(MAX_LINES).collect();
                lines.join("\n").into()
            }),
        };
        self.code = false;
        self.cut = cut;
        self.text = text
            .lines()
            .take(MAX_LINES)
            .collect::<Vec<_>>()
            .join("\n")
            .into();
        self.copied = false;
        self.pending = true;
        cx.notify();
    }

    pub(crate) fn expect_download(&mut self, id: SharedString) {
        self.expected_download = Some(id);
    }

    // A slow download must not interrupt a newer preview. The saved
    // attachment remains on the card for an explicit open.
    pub(crate) fn accept_download(&mut self, id: &SharedString) -> bool {
        if self.expected_download.as_ref() == Some(id) {
            self.expected_download = None;
            return true;
        }
        cfg!(target_family = "wasm")
    }

    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn show_media(&mut self, path: &std::path::Path, cx: &mut Context<Self>) -> bool {
        let Some(voice) = audio_only(path) else {
            return false;
        };
        if !path.is_file() {
            return false;
        }
        self.expected_download = None;
        self.name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
            .into();
        self.path = path.to_owned();
        let source = gpui_av_player::Source::file(path);
        self.media
            .open((), if voice { source.audio_only() } else { source }, cx);
        self.pending = true;
        cx.notify();
        true
    }

    pub(crate) fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.expected_download = None;
        #[cfg(not(target_family = "wasm"))]
        if self.media.view_for(&()).is_some() {
            self.pending = false;
            self.media.close(cx);
            self.handle.close(window, cx);
        }
        #[cfg(target_family = "wasm")]
        let _ = (window, cx);
    }

    /// Opens the dialog when [`Self::show`] asked for it.
    pub fn open_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.pending) {
            self.handle.open(window, cx);
        }
        #[cfg(not(target_family = "wasm"))]
        if !self.handle.is_open() {
            self.media.close(cx);
        }
    }
}

impl Render for FilePreviewView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let path = self.path.clone();
        #[cfg(not(target_family = "wasm"))]
        if let Some(view) = self.media.view_for(&()) {
            let voice = view.read(cx).player().read(cx).is_audio_only();
            let height = if voice {
                px(108.)
            } else {
                (_window.viewport_size().height * 0.62).min(px(500.))
            };
            return div()
                .flex()
                .flex_col()
                .gap(theme.space(3.))
                .child(dialog_title("file-preview.title", cx).child(self.name.clone()))
                .child(div().h(height).w_full().child(view))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(theme.space(2.))
                        .child(
                            Button::new("file-preview.external")
                                .variant(ButtonVariant::Outline)
                                .label(t!("file-preview-external"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.leave(window, cx);
                                    crate::main_window::open_download(&path, cx);
                                })),
                        )
                        .child(
                            Button::new("file-preview.close")
                                .variant(ButtonVariant::Default)
                                .label(t!("file-preview-close"))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.leave(window, cx)),
                                ),
                        ),
                );
        }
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
        div()
            .flex()
            .flex_col()
            .gap(theme.space(3.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme.space(1.))
                    .child(dialog_title("file-preview.title", cx).child(self.name.clone()))
                    .child(dialog_description("file-preview.description", cx).child(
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
                        } else if self.cut {
                            t!("file-preview-cut", lines = MAX_LINES)
                        } else {
                            t!("file-preview-detail")
                        },
                    )),
            )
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
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(theme.space(2.))
                    .children(switch)
                    .child(div().flex_1())
                    // Plain text and code show a code block, which has
                    // its own copy button.
                    .when(self.rendered.is_some() && !self.code && !self.json, |row| {
                        row.child(
                            Button::new("file-preview.copy")
                                .variant(ButtonVariant::Outline)
                                .label(match (self.copied, self.cut) {
                                    (true, _) => t!("file-preview-copied"),
                                    (false, true) => {
                                        t!("file-preview-copy-first", lines = MAX_LINES)
                                    }
                                    (false, false) => t!("file-preview-copy"),
                                })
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
                        Button::new("file-preview.reveal")
                            .variant(ButtonVariant::Outline)
                            .label(t!("file-preview-reveal"))
                            .on_click(move |_, _, cx| cx.reveal_path(&path)),
                    )
                    .child(
                        Button::new("file-preview.close")
                            .variant(ButtonVariant::Default)
                            .label(t!("file-preview-close"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.handle.close(window, cx);
                            })),
                    ),
            )
    }
}

// Rust runs unit tests on worker threads. Exercise real GPUI preview ownership
// here and leave native playback to the main-thread media_device harness.
#[cfg(test)]
#[cfg(not(target_family = "wasm"))]
pub(crate) fn preview_files(cx: &mut gpui_kit::TestAppContext) -> tempfile::TempDir {
    use gpui_av_platform::{
        Backend, Error, EventSink, Placement, Session, Source, set_default_backend,
    };
    use gpui_kit::App;
    use std::time::Duration;

    struct Fixture;
    impl Backend for Fixture {
        fn name(&self) -> &'static str {
            "fixture"
        }
        fn open(&self, _: Source, _: EventSink, _: &mut App) -> Result<Box<dyn Session>, Error> {
            Ok(Box::new(Fixture))
        }
    }
    impl Session for Fixture {
        fn play(&mut self) {}
        fn pause(&mut self) {}
        fn seek(&mut self, _: Duration) {}
        fn set_volume(&mut self, _: f32) {}
        fn set_muted(&mut self, _: bool) {}
        fn set_looping(&mut self, _: bool) {}
        fn position(&self) -> Duration {
            Duration::ZERO
        }
        fn paint(&mut self, _: Placement, _: &mut Window, _: &mut App) {}
    }
    cx.update(|cx| set_default_backend(std::rc::Rc::new(Fixture), cx));
    let folder = tempfile::tempdir().expect("preview folder");
    for name in ["clip.mp4", "voice.wav"] {
        std::fs::File::create(folder.path().join(name)).expect("preview file");
    }
    folder
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn only_the_latest_requested_media_can_open_on_completion() {
        let mut preview = FilePreviewView::new();
        let video = std::path::Path::new("recording.MP4");
        let voice = std::path::Path::new("voice.Wav");
        assert_eq!(audio_only(video), Some(false));
        assert_eq!(audio_only(voice), Some(true));
        assert_eq!(audio_only(std::path::Path::new("movie.mp4.exe")), None);
        preview.expect_download("old".into());
        preview.expect_download("new".into());
        assert!(!preview.accept_download(&"old".into()));
        assert!(preview.accept_download(&"new".into()));
        assert!(!preview.accept_download(&"new".into()));
    }

    #[cfg(not(target_family = "wasm"))]
    #[gpui_kit::test]
    fn switching_and_dismissing_release_retained_players(cx: &mut gpui_kit::TestAppContext) {
        use gpui_av_player::PlaybackState;
        use gpui_kit::AppContext as _;
        let files = preview_files(cx);
        let preview = cx.new(|_| FilePreviewView::new());
        let open = |name: &str, cx: &mut gpui_kit::TestAppContext| {
            let path = files.path().join(name);
            preview.update(cx, |view, cx| {
                assert!(view.show_media(&path, cx));
                view.media
                    .view_for(&())
                    .expect("active preview")
                    .read(cx)
                    .player()
                    .clone()
            })
        };
        let first = open("clip.mp4", cx);
        let video = open("clip.mp4", cx);
        first.read_with(cx, |p, _| assert_eq!(p.state(), &PlaybackState::Closed));
        video.read_with(cx, |p, _| assert!(!p.is_audio_only()));
        let audio = open("voice.wav", cx);
        video.read_with(cx, |p, _| assert_eq!(p.state(), &PlaybackState::Closed));
        audio.read_with(cx, |p, _| assert!(p.is_audio_only()));
        cx.add_empty_window().update(|window, cx| {
            preview.update(cx, |view, cx| {
                view.open_pending(window, cx);
                view.handle.close(window, cx);
                view.open_pending(window, cx);
                assert!(view.media.view_for(&()).is_none());
            });
        });
        audio.read_with(cx, |p, _| assert_eq!(p.state(), &PlaybackState::Closed));
    }

    #[test]
    fn json_is_laid_out_keeping_its_order_and_strings() {
        assert_eq!(
            pretty_json(r#"{"b":1,"a":[1.50,{}],"s":"x, {y}: \"z\"","e":[]}"#).as_deref(),
            Some(
                "{\n  \"b\": 1,\n  \"a\": [\n    1.50,\n    {}\n  ],\n  \"s\": \"x, {y}: \\\"z\\\"\",\n  \"e\": []\n}"
            )
        );
        assert_eq!(pretty_json("{\"a\": 1"), None, "not JSON");
        assert_eq!(pretty_json("{\n  \"a\": 1\n}"), None, "already laid out");
        assert_eq!(pretty_json("3"), None);
    }

    #[test]
    fn code_files_have_a_language_and_others_none() {
        assert_eq!(language(std::path::Path::new("main.RS")), Some("rust"));
        assert_eq!(language(std::path::Path::new("notes.txt")), Some(""));
        assert_eq!(language(std::path::Path::new("photo.png")), None);
        assert_eq!(language(std::path::Path::new("Makefile")), None);
    }

    #[test]
    fn csv_reads_as_a_table_with_quotes_and_escapes() {
        let super::Table {
            markdown: table,
            rows_cut,
            columns_cut,
            widths,
            ..
        } = table(
            "name,note,qty\r\nAda,\"says \"\"hi\"\", ok\",2\nBob,a|b *c*\n",
            ',',
        )
        .unwrap();
        assert_eq!(
            table,
            "| name | note | qty |\n| --- | --- | --- |\n| Ada | says \"hi\", ok | 2 |\n| Bob | a\\|b \\*c\\* |  |"
        );
        assert!(!rows_cut && !columns_cut);
        assert_eq!(widths, [4, 13, 3]);
        let table = table_of("a\tb\n1\t2", '\t');
        assert_eq!(table, "| a | b |\n| --- | --- |\n| 1 | 2 |");
        assert!(super::table("just one column\nrow", ',').is_none());
        let long = "a,b\n".repeat(MAX_ROWS + 10);
        let long = super::table(&long, ',').unwrap();
        assert!(long.rows_cut && !long.columns_cut);
        assert_eq!(long.rows, MAX_ROWS);
        let wide = vec!["x"; MAX_COLUMNS + 5].join(",");
        let wide = super::table(&format!("{wide}\n{wide}"), ',').unwrap();
        assert!(!wide.rows_cut && wide.columns_cut);
        assert_eq!(wide.widths.len(), MAX_COLUMNS);
        let many = format!("{}\n", vec!["1"; MAX_COLUMNS].join(",")).repeat(MAX_ROWS);
        let many = super::table(&many, ',').unwrap();
        assert!(many.rows_cut);
        assert!((many.rows + 1) * MAX_COLUMNS <= MAX_CELLS + MAX_COLUMNS);
        let quoted_break = "a,b\n\"line one\nline two\",x\n";
        assert_eq!(
            table_of(quoted_break, ','),
            "| a | b |\n| --- | --- |\n| line one line two | x |"
        );
    }

    #[test]
    fn spreadsheet_quirks_read_sensibly() {
        // A byte order mark, a blank line and an unclosed quote in TSV.
        assert_eq!(
            table_of("\u{feff}\"a,b\",c\n\n1,2\n", ','),
            "| a,b | c |\n| --- | --- |\n| 1 | 2 |"
        );
        assert_eq!(
            table_of("a\tb\n\"x\ty & z\n", '\t'),
            "| a | b |\n| --- | --- |\n| \"x | y \\& z |"
        );
        let long = "x".repeat(MAX_CELL_CHARS + 10);
        let wide = super::table(&format!("a,b\n{long},1"), ',').unwrap();
        assert!(
            wide.markdown
                .contains(&format!("{}…", "x".repeat(MAX_CELL_CHARS)))
        );
        assert_eq!(wide.widths, [MAX_WIDTH_CHARS, 1]);
    }

    fn table_of(text: &str, delimiter: char) -> String {
        super::table(text, delimiter).unwrap().markdown
    }

    #[test]
    fn the_fence_outgrows_backticks_inside() {
        let (source, cut) = fenced("let a = ```b```;", "rust");
        assert!(source.starts_with("````rust\n"));
        assert!(source.ends_with("\n````"));
        assert!(!cut);
        let long = "x\n".repeat(MAX_LINES + 5);
        assert!(fenced(&long, "").1);
    }
}
