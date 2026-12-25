//! The viewer itself, over Blood PDF's view for GPUI.

use std::sync::Arc;
use std::time::Duration;

use blood_pdf_gpui::actions::Print;
use blood_pdf_gpui::blood_pdf::Request;
use blood_pdf_gpui::{Fit, PdfEvent, PdfSidebar, PdfTheme, PdfView, PdfWords, PrintWords};
use gpui_icons::LucideIcon;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, EventEmitter, FocusHandle,
    Focusable as _, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    div, hsla, prelude::FluentBuilder as _, rgb, transparent_black, white,
};

use crate::actions::{FocusSearch, HistoryBack, HistoryForward, ResetZoom, ZoomIn, ZoomOut};
use crate::confirm::Confirm;
use crate::fields::{TextEntity as _, focus_once};
use crate::style::{glyph, primary, row};
use crate::t;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    dialog::{Dialog, DialogHandle, modal_focus},
    input::{Input, InputEvent, InputState},
    theme::{
        UiText, UiTheme, locale,
        primitives::{dismiss, surface, window_content},
    },
    title_bar::{traffic_light_inset, window_drag_area},
    tooltip::{AnchoredTooltip as _, text_tooltip},
};

/// How long the file may take to open, or a page to draw, before the viewer
/// gives up on it: some files are made to keep a reader busy for ever.
const BUDGET: Duration = Duration::from_secs(10);

/// The most a page opens at: fitted to a wide window, its text would be far
/// larger than it was made to be read. The lightbox's strips open so too.
const OPEN_ZOOM: f64 = 1.25;

/// Blood PDF prints through `lp`, which Windows doesn't have.
const CAN_PRINT: bool = cfg!(not(windows));

/// How long a message at the bottom stays.
const MESSAGE: Duration = Duration::from_secs(6);

/// What the viewer asks of the pane it is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PdfViewerEvent {
    Download,
    CopyPublicLink,
}

/// The document, once its bytes are here.
struct Shown {
    pdf: Entity<PdfView>,
    sidebar: Entity<PdfSidebar>,
    _subscriptions: [Subscription; 2],
}

/// A PDF attachment open over the window.
pub(crate) struct PdfViewer {
    file: SharedString,
    name: SharedString,
    caption: SharedString,
    handle: DialogHandle,
    shown: Option<Shown>,
    /// The bytes can't be had.
    unavailable: bool,
    /// The part that shows takes the focus on the next frame: the pages, the
    /// password field, or [`Self::root`] when there is neither.
    focus: bool,
    /// The whole viewer. It holds the focus when no part of it does, so that
    /// the window's shortcuts reach the document and not the channel behind.
    root: FocusHandle,
    /// The dialog around it, once drawn.
    dialog: Option<FocusHandle>,
    /// The pages have not been laid out yet.
    opening: bool,
    pages_listed: bool,
    finding: bool,
    focus_find: bool,
    find: Entity<InputState>,
    password: Entity<InputState>,
    /// What happened, at the bottom for a while.
    message: Option<(SharedString, Task<()>)>,
    /// A copy is being written, or the reader is asked where it goes.
    saving: bool,
    /// Something changed since that copy was written.
    changed: bool,
    /// Asks before what was filled in is lost.
    leave: DialogHandle,
    _subscriptions: [Subscription; 3],
}

#[cfg(test)]
#[derive(Debug)]
pub(crate) struct State {
    pub(crate) page: usize,
    pub(crate) pages: usize,
    pub(crate) zoom: f64,
    pub(crate) finding: bool,
    pub(crate) summary: String,
    pub(crate) notice: Option<SharedString>,
    pub(crate) edited: bool,
    pub(crate) asks_to_leave: bool,
}

impl EventEmitter<PdfViewerEvent> for PdfViewer {}

impl PdfViewer {
    pub(crate) fn new(
        file: SharedString,
        name: SharedString,
        caption: SharedString,
        handle: DialogHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let find = cx.new(|cx| InputState::new(window, cx).placeholder(t!("pdf-find")));
        let password = cx.new(|cx| InputState::new(window, cx).masked(true));
        let root = cx.focus_handle();
        let subscriptions = [
            // Tab past the last link lands on the dialog's own edge, where
            // it would go on behind the dialog.
            cx.on_focus_out(&root, window, |this, _, window, cx| {
                // The question before closing takes it for itself.
                if let Some(dialog) = &this.dialog
                    && !this.leave.is_open()
                    && dialog.contains_focused(window, cx)
                {
                    window.focus(&this.root, cx);
                }
            }),
            cx.subscribe_in(&find, window, |this, find, event, window, cx| {
                let Some(shown) = &this.shown else { return };
                shown.pdf.update(cx, |pdf, cx| match event {
                    InputEvent::Change => {
                        let text = find.read(cx).value().to_string();
                        pdf.search_for(&text, window, cx);
                    }
                    InputEvent::PressEnter { shift: true, .. } => pdf.previous_hit(cx),
                    InputEvent::PressEnter { .. } => pdf.next_hit(cx),
                    _ => {}
                });
            }),
            cx.subscribe_in(&password, window, |this, _, event, _, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.unlock(cx);
                }
            }),
        ];
        Self {
            file,
            name,
            caption,
            handle,
            shown: None,
            unavailable: false,
            focus: true,
            root,
            dialog: None,
            opening: true,
            pages_listed: false,
            finding: false,
            focus_find: false,
            find,
            password,
            message: None,
            saving: false,
            changed: false,
            leave: DialogHandle::new(false),
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn file(&self) -> &SharedString {
        &self.file
    }

    /// The file's bytes, or that they can't be had.
    pub(crate) fn load(
        &mut self,
        bytes: Option<Arc<[u8]>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        // Whatever size the server said the file has.
        let Some(bytes) = bytes.filter(|bytes| bytes.len() as u64 <= super::MAX_BYTES) else {
            self.unavailable = true;
            return;
        };
        let pdf = cx.new(|cx| {
            let mut pdf = PdfView::new(bytes, window, cx);
            pdf.set_words(words(), cx);
            pdf.set_host_controls(true, cx);
            pdf.set_fill_in_only(true, cx);
            pdf.set_time_limit(Some(BUDGET), cx);
            pdf.set_theme(theme(), cx);
            pdf.on_open_address(|address, _, cx| {
                if crate::links::opens_directly(address) {
                    cx.open_url(address);
                }
            });
            pdf
        });
        let sidebar = cx.new(|cx| PdfSidebar::new(pdf.clone(), cx));
        self.focus = true;
        self.shown = Some(Shown {
            _subscriptions: [
                cx.observe(&pdf, |_, _, cx| cx.notify()),
                cx.subscribe_in(&pdf, window, |this, pdf, event, window, cx| match event {
                    // From the password field to the pages, or the other way.
                    PdfEvent::Opened | PdfEvent::PasswordNeeded => {
                        this.focus = true;
                        cx.notify();
                    }
                    PdfEvent::ZoomChanged if std::mem::take(&mut this.opening) => {
                        pdf.update(cx, |pdf, cx| {
                            if pdf.fit() == Fit::Width && pdf.zoom() > OPEN_ZOOM {
                                pdf.set_zoom(OPEN_ZOOM, cx);
                            }
                        })
                    }
                    PdfEvent::Failed(_) => this.focus = true,
                    PdfEvent::TooSlow => {
                        this.focus = true;
                        super::note_too_slow(this.file.clone(), cx);
                    }
                    PdfEvent::Edited => this.changed = true,
                    PdfEvent::NotFilled(_) => this.say(t!("pdf-not-filled"), cx),
                    PdfEvent::Printed => this.say(t!("pdf-printed"), cx),
                    PdfEvent::Asked(request) => this.asked(request, window, cx),
                    _ => {}
                }),
            ],
            pdf,
            sidebar,
        });
    }

    /// The document, when its pages show.
    fn open_pdf(&self, cx: &App) -> Option<&Entity<PdfView>> {
        let pdf = &self.shown.as_ref()?.pdf;
        pdf.read(cx).notice().is_none().then_some(pdf)
    }

    /// What shows, for tests.
    #[cfg(test)]
    pub(crate) fn state(&self, cx: &App) -> State {
        let pdf = self
            .shown
            .as_ref()
            .expect("the bytes are here")
            .pdf
            .read(cx);
        State {
            page: pdf.current_page(),
            pages: pdf.page_count(),
            zoom: pdf.zoom(),
            finding: self.finding,
            summary: pdf.search_summary(),
            notice: pdf.notice(),
            edited: pdf.is_edited(),
            asks_to_leave: self.leave.is_open(),
        }
    }

    fn unlock(&mut self, cx: &mut Context<Self>) {
        let password = self.password.read(cx).value().to_string();
        if let Some(shown) = &self.shown {
            shown.pdf.update(cx, |pdf, cx| pdf.unlock(&password, cx));
        }
    }

    fn show_find(&mut self, cx: &mut Context<Self>) {
        if self.open_pdf(cx).is_some() {
            self.finding = true;
            self.focus_find = true;
            cx.notify();
        }
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finding = false;
        self.find.set_text("", window, cx);
        if let Some(shown) = &self.shown {
            shown.pdf.update(cx, |pdf, cx| pdf.close_search(window, cx));
        }
        self.focus = true;
        cx.notify();
    }

    fn with_pdf(
        &mut self,
        change: impl FnOnce(&mut PdfView, &mut Context<PdfView>),
        cx: &mut Context<Self>,
    ) {
        if let Some(pdf) = self.open_pdf(cx).cloned() {
            pdf.update(cx, change);
        }
    }

    /// Says `text` at the bottom for a while.
    fn say(&mut self, text: SharedString, cx: &mut Context<Self>) {
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MESSAGE).await;
            this.update(cx, |this, cx| {
                this.message = None;
                cx.notify();
            })
            .ok();
        });
        self.message = Some((text, timer));
        cx.notify();
    }

    /// What a button of the form wants. The file decides what that is, so
    /// nothing is sent or opened for it.
    fn asked(&mut self, request: &Request, window: &mut Window, cx: &mut Context<Self>) {
        match request {
            Request::Alert(text) => self.say(text.clone().into(), cx),
            Request::Print => self.print(window, cx),
            Request::Open(address) => {
                self.say(t!("pdf-not-opened", address = address.clone()), cx);
            }
            Request::Submit(_) => self.say(t!("pdf-not-sent"), cx),
            _ => {}
        }
    }

    fn print(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if CAN_PRINT {
            self.with_pdf(|pdf, cx| pdf.show_print(window, cx), cx);
        }
    }

    /// Asks where to put a copy with what was filled in, and writes it.
    fn save_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pdf) = self.open_pdf(cx).cloned().filter(|_| !self.saving) else {
            return;
        };
        self.saving = true;
        let copy = pdf.update(cx, |pdf, cx| pdf.save(window, cx));
        cx.spawn(async move |this, cx| {
            let copy = copy.await;
            let Ok(answer) = this.update(cx, |this, cx| {
                this.changed = false;
                // The server names the file, so no folder of its choosing.
                let name = std::path::Path::new(this.name.as_ref())
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                copy.ok()
                    .map(|copy| crate::channel::save_as(&name, copy, cx))
            }) else {
                return;
            };
            let saved = match answer {
                Some(answer) => answer.await,
                None => Some(Err(())),
            };
            this.update(cx, |this, cx| {
                this.saving = false;
                // The button goes away with the focus once all is saved.
                this.focus = true;
                match saved {
                    Some(Ok(file)) => {
                        if !this.changed {
                            pdf.update(cx, |pdf, cx| pdf.mark_saved(cx));
                        }
                        this.say(t!("pdf-saved", file = file), cx);
                    }
                    Some(Err(())) => this.say(t!("pdf-not-saved"), cx),
                    None => cx.notify(),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Closes the viewer, or asks first when what was filled in would be
    /// lost.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.with_pdf(|pdf, cx| pdf.leave_field(window, cx), cx);
        if self
            .open_pdf(cx)
            .is_some_and(|pdf| pdf.read(cx).is_edited())
        {
            self.leave.open(window, cx);
            cx.notify();
        } else {
            self.handle.close(window, cx);
        }
    }

    /// Fits the pages to the width, or shows them at 100% when they are.
    fn switch_fit(&mut self, cx: &mut Context<Self>) {
        self.with_pdf(
            |pdf, cx| match pdf.fit() {
                Fit::Width => pdf.set_zoom(1., cx),
                _ => pdf.fit_width(cx),
            },
            cx,
        );
    }

    /// The name, where the reader is, and the buttons, as in the lightbox.
    fn bar(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = UiTheme::read(cx).clone();
        let dir = theme.direction;
        let dim = hsla(0., 0., 1., 0.7);
        let button = |part: &'static str, label: SharedString, icon: LucideIcon| {
            Button::new(part)
                .size(ButtonSize::Icon)
                .variant(ButtonVariant::Ghost)
                .aria_label(label)
                .child(glyph(icon, 18., white(), &theme))
        };
        // Test hooks for the buttons, which carry no selector of their own.
        let hook = |selector: &'static str, button: Button| {
            div()
                .flex_none()
                .debug_selector(move || selector.into())
                .child(button)
        };
        let pages = self.open_pdf(cx).map(|pdf| {
            let pdf = pdf.read(cx);
            let percent = (pdf.zoom() * 100.).round() as u32;
            let position = UiText::Position {
                index: pdf.current_page() + 1,
                count: pdf.page_count(),
            };
            let (zoom, tip) = match pdf.fit() {
                Fit::Width => (UiText::ZoomActualSize(percent), UiText::ActualSize),
                _ => (UiText::ZoomFitWidth(percent), UiText::FitWidth),
            };
            let tip = locale::text(cx, tip);
            row(&theme, 2.)
                .flex_none()
                .child(
                    div()
                        .text_color(dim)
                        .text_size(theme.text(13.))
                        .child(locale::text(cx, position)),
                )
                .child(
                    button(
                        "pdf.zoom-out",
                        locale::text(cx, UiText::ZoomOut),
                        LucideIcon::ZoomOut,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.with_pdf(PdfView::zoom_out, cx))),
                )
                .child(
                    div()
                        .flex_none()
                        .anchored_tooltip(move |_, cx| text_tooltip(tip.clone(), cx))
                        .child(
                            Button::new("pdf.zoom")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .aria_label(locale::text(cx, zoom))
                                .style_with({
                                    let (width, size) = (theme.space(14.), theme.text(13.));
                                    move |base| {
                                        base.min_w(width)
                                            .justify_center()
                                            .text_size(size)
                                            .text_color(white())
                                    }
                                })
                                .child(format!("{percent}%"))
                                .on_click(cx.listener(|this, _, _, cx| this.switch_fit(cx))),
                        ),
                )
                .child(
                    button(
                        "pdf.zoom-in",
                        locale::text(cx, UiText::ZoomIn),
                        LucideIcon::ZoomIn,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.with_pdf(PdfView::zoom_in, cx))),
                )
                .child(hook(
                    "pdf-find",
                    button("pdf.find", t!("pdf-find"), LucideIcon::Search).on_click(cx.listener(
                        |this, _, window, cx| {
                            if this.finding {
                                this.close_find(window, cx);
                            } else {
                                this.show_find(cx);
                            }
                        },
                    )),
                ))
                .child(hook(
                    "pdf-pages",
                    button("pdf.pages", t!("pdf-sidebar"), LucideIcon::PanelLeft).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.pages_listed = !this.pages_listed;
                            cx.notify();
                        }),
                    ),
                ))
        });
        let edited = self.open_pdf(cx).is_some_and(|pdf| {
            let pdf = pdf.read(cx);
            pdf.is_edited() || pdf.in_field()
        });
        let save = edited.then(|| {
            hook(
                "pdf-save",
                primary("pdf.save", t!("pdf-save"))
                    .on_click(cx.listener(|this, _, window, cx| this.save_copy(window, cx))),
            )
        });
        let print = (CAN_PRINT && self.open_pdf(cx).is_some()).then(|| {
            hook(
                "pdf-print",
                button("pdf.print", t!("pdf-print"), LucideIcon::Printer)
                    .on_click(cx.listener(|this, _, window, cx| this.print(window, cx))),
            )
        });
        let public_link = crate::priority::Features::read(cx).public_links.then(|| {
            button(
                "pdf.public-link",
                t!("chan-copy-public-link"),
                LucideIcon::Link,
            )
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PdfViewerEvent::CopyPublicLink)))
        });
        let bar = div()
            .id("pdf.bar")
            .flex_none()
            .h(theme.space(14.))
            .map(|bar| locale::DirectionalStyled::flex_row_in(bar, dir))
            .items_center()
            .gap(theme.space(2.))
            .px(theme.space(4.))
            // Clear of macOS's traffic lights, which sit over the window's
            // top left whatever covers it.
            .pl(theme.space(4.) + traffic_light_inset(window))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(theme.text(12.))
                            .text_color(dim)
                            .child(self.caption.clone()),
                    ),
            )
            .children(pages)
            .children(save)
            .children(print)
            .children(public_link)
            .child(hook(
                "pdf-download",
                button("pdf.download", t!("chan-download"), LucideIcon::Download)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PdfViewerEvent::Download))),
            ))
            .child(
                button("pdf.close", locale::text(cx, UiText::Close), LucideIcon::X)
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            );
        // The bar moves the window as a title bar does: the viewer covers
        // the window's own title area.
        window_drag_area("pdf.drag", bar, window, cx).into_any_element()
    }

    /// The search box, over the pages' top corner.
    fn find_box(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pdf = self.open_pdf(cx).filter(|_| self.finding)?;
        let theme = UiTheme::read(cx).clone();
        let summary = pdf.read(cx).search_summary();
        let button = |part: &'static str, label: SharedString, icon: LucideIcon| {
            Button::new(part)
                .size(ButtonSize::IconSm)
                .variant(ButtonVariant::Ghost)
                .aria_label(label)
                .child(glyph(icon, 16., theme.colors.popover_foreground, &theme))
        };
        let find = div()
            .occlude()
            .absolute()
            .top(theme.space(2.))
            .right(theme.space(4.))
            .w(theme.space(96.))
            .max_w_full()
            .p(theme.space(2.))
            .flex()
            .items_center()
            .gap(theme.space(1.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.find).aria_label(t!("pdf-find"))),
            )
            .child(
                div()
                    .id("pdf.find.summary")
                    .role(Role::Status)
                    .aria_label(SharedString::from(summary.clone()))
                    .flex_none()
                    .min_w(theme.space(16.))
                    .text_center()
                    .text_color(theme.colors.muted_foreground)
                    .child(summary),
            )
            .child(
                button(
                    "pdf.find.previous",
                    t!("pdf-find-previous"),
                    LucideIcon::ChevronUp,
                )
                .on_click(cx.listener(|this, _, _, cx| this.with_pdf(PdfView::previous_hit, cx))),
            )
            .child(
                button(
                    "pdf.find.next",
                    t!("pdf-find-next"),
                    LucideIcon::ChevronDown,
                )
                .on_click(cx.listener(|this, _, _, cx| this.with_pdf(PdfView::next_hit, cx))),
            )
            .child(
                button("pdf.find.close", t!("pdf-find-close"), LucideIcon::X)
                    .on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))),
            );
        Some(surface::popover(find, &theme).into_any_element())
    }

    /// What happened, over the bottom of the pages.
    fn message_box(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (text, _) = self.message.as_ref()?;
        let theme = UiTheme::read(cx).clone();
        let message = div()
            .id("pdf.message")
            .role(Role::Status)
            .aria_label(text.clone())
            .max_w(theme.space(120.))
            .px(theme.space(4.))
            .py(theme.space(2.))
            .child(text.clone());
        Some(
            div()
                .absolute()
                .bottom(theme.space(6.))
                .left_0()
                .w_full()
                .flex()
                .justify_center()
                .child(surface::popover(message, &theme))
                .into_any_element(),
        )
    }

    /// In place of the pages: that the file is on its way, what is wrong
    /// with it, or the field for its password.
    fn notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = UiTheme::read(cx).clone();
        let pdf = self.shown.as_ref().map(|shown| shown.pdf.read(cx));
        let (text, locked, wrong) = match pdf {
            None if self.unavailable => (t!("pdf-unavailable"), false, false),
            None => (t!("pdf-opening"), false, false),
            Some(pdf) => (pdf.notice()?, pdf.is_locked(), pdf.is_password_wrong()),
        };
        // Once the file is known not to show, it can still be saved.
        let failed = !locked && text != t!("pdf-opening");
        let notice = div()
            .id("pdf.notice")
            .role(Role::Status)
            .aria_label(text.clone())
            .max_w(theme.space(96.))
            .flex()
            .flex_col()
            .items_center()
            .gap(theme.space(4.))
            .text_center()
            .child(text)
            .when(failed, |notice| {
                notice.child(
                    primary("pdf.notice.download", t!("chan-download"))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PdfViewerEvent::Download))),
                )
            });
        let notice = if locked {
            surface::popover(notice, &theme)
                .p(theme.space(6.))
                .w(theme.space(96.))
                .child(
                    Input::new(&self.password)
                        .invalid(wrong)
                        .aria_label(t!("pdf-password")),
                )
                .when(wrong, |notice| {
                    notice.child(
                        div()
                            .text_color(theme.colors.destructive)
                            .child(t!("pdf-password-wrong")),
                    )
                })
                .child(
                    primary("pdf.unlock", t!("pdf-unlock"))
                        .on_click(cx.listener(|this, _, _, cx| this.unlock(cx))),
                )
        } else {
            notice
        };
        Some(
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(notice)
                .into_any_element(),
        )
    }
}

impl Render for PdfViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.focus) {
            let to = match (self.open_pdf(cx), &self.shown) {
                (Some(pdf), _) => pdf.focus_handle(cx),
                (None, Some(shown)) if shown.pdf.read(cx).is_locked() => {
                    self.password.focus_handle(cx)
                }
                _ => self.root.clone(),
            };
            window.focus(&to, cx);
        }
        focus_once(&mut self.focus_find, &self.find, window, cx);
        let theme = UiTheme::read(cx).clone();
        let bar = self.bar(window, cx);
        let leave = Confirm {
            id: "pdf.leave".into(),
            title: t!("pdf-leave"),
            detail: t!("pdf-leave-detail"),
            cancel: t!("pdf-leave-stay"),
            action: t!("pdf-leave-close"),
            destructive: true,
            ..Confirm::default()
        }
        .ask(&self.leave.clone(), window, cx, |this, window, cx| {
            // From the question, which goes with the viewer, the focus
            // would not find its way back to the channel.
            window.focus(&this.root, cx);
            this.handle.close(window, cx);
        });
        let body = match (self.notice(cx), &self.shown) {
            (Some(notice), _) => notice,
            (None, Some(shown)) => div()
                .size_full()
                .flex()
                .when(self.pages_listed, |body| {
                    body.child(
                        div()
                            .flex_none()
                            .w(theme.space(52.))
                            .h_full()
                            .child(shown.sidebar.clone()),
                    )
                })
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(shown.pdf.clone())
                        .children(self.find_box(cx)),
                )
                .into_any_element(),
            (None, None) => div().into_any_element(),
        };
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .text_color(white())
            .track_focus(&self.root)
            // Not the window's own: letters typed here stay out of the
            // composer behind.
            .key_context("PdfViewer") // i18n-ignore: a key context
            // Matty's own keys for these, on the document while it shows.
            .on_action(cx.listener(|this, _: &FocusSearch, _, cx| this.show_find(cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.with_pdf(PdfView::zoom_in, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.with_pdf(PdfView::zoom_out, cx)))
            .on_action(cx.listener(|this, _: &ResetZoom, _, cx| {
                this.with_pdf(|pdf, cx| pdf.set_zoom(1., cx), cx)
            }))
            // Back from a link, never to another channel behind the viewer.
            .on_action(
                cx.listener(|this, _: &HistoryBack, _, cx| this.with_pdf(PdfView::go_back, cx)),
            )
            .on_action(|_: &HistoryForward, _, _| {})
            .on_action(cx.listener(|this, _: &Print, window, cx| this.print(window, cx)))
            .child(bar)
            .child(div().flex_1().min_h_0().child(body))
            .children(self.message_box(cx))
            .child(leave)
    }
}

/// The viewer over the whole window, with the lightbox's dark behind it.
/// Escape and its close button close it; focus returns to where it was.
pub(crate) fn dialog(
    id: ElementId,
    handle: &DialogHandle,
    viewer: &Entity<PdfViewer>,
    window: &mut Window,
    cx: &mut App,
) -> Dialog {
    let theme = UiTheme::read(cx).clone();
    let focus = modal_focus::prepare(id.clone(), handle.is_open(), window, cx);
    viewer.update(cx, |viewer, _| viewer.dialog = Some(focus.clone()));
    let scope = modal_focus::ModalFocus::new(id.clone());
    let content = window_content(window);
    let corners = gpui_kit::component::window_corner_radii(window, cx);
    // Tab stays in the question before closing while that shows.
    let asking = viewer.read(cx).leave.is_open();
    let searched = viewer.clone();
    let popup = dismiss::on_escape(scope.trap(div(), !asking), move |window, cx| {
        // An open search closes first, wherever the focus is.
        match searched.read(cx).finding {
            true => searched.update(cx, |viewer, cx| viewer.close_find(window, cx)),
            false => searched.update(cx, |viewer, cx| viewer.close(window, cx)),
        }
        true
    })
    .id(id)
    .role(Role::Dialog)
    .aria_label(viewer.read(cx).name.clone())
    .track_focus(&focus)
    .absolute()
    .left(content.origin.x)
    .top(content.origin.y)
    .w(content.size.width)
    .h(content.size.height)
    .occlude()
    .font_family(theme.fonts.body.clone())
    .text_size(theme.text(14.))
    .child(scope.boundary(false))
    .child(scope.boundary(true))
    .child(viewer.clone());
    Dialog::new(cx)
        .handle(handle.clone())
        .close_on_escape(false)
        .close_on_backdrop_press(false)
        .backdrop(
            div()
                .absolute()
                .left(content.origin.x)
                .top(content.origin.y)
                .w(content.size.width)
                .h(content.size.height)
                // Rounded as the window's frame is.
                .rounded_tl(corners.top_left)
                .rounded_tr(corners.top_right)
                .rounded_bl(corners.bottom_left)
                .rounded_br(corners.bottom_right)
                .bg(hsla(0., 0., 0., 0.92))
                .occlude(),
        )
        .popup(popup)
}

/// White on the viewer's dark, whatever Matty's own theme.
fn theme() -> PdfTheme {
    PdfTheme {
        background: transparent_black(),
        panel: rgb(0x1c1c1f).into(),
        text: white(),
        border: hsla(0., 0., 1., 0.15),
        ..PdfTheme::dark()
    }
}

/// Every text of the view that can show here.
fn words() -> PdfWords {
    PdfWords {
        searching: t!("pdf-searching"),
        no_matches: t!("pdf-no-matches"),
        matches: t!("pdf-matches", at = "{at}", count = "{count}"),
        figure: t!("pdf-figure"),
        required: t!("pdf-required"),
        locked: t!("pdf-locked"),
        opening: t!("pdf-opening"),
        no_pages: t!("pdf-no-pages"),
        unreadable: t!("pdf-unreadable"),
        unsupported: t!("pdf-unsupported"),
        too_large: t!("pdf-too-large"),
        too_slow: t!("pdf-too-slow"),
        internal: t!("pdf-failed"),
        bad_page: t!("pdf-bad-page"),
        pages: t!("pdf-pages"),
        outline: t!("pdf-outline"),
        layers: t!("pdf-layers"),
        results: t!("pdf-results"),
        attachments: t!("pdf-attachments"),
        to_page: t!("pdf-to-page", page = "{page}"),
        not_opened: t!("pdf-not-opened", address = "{address}"),
        other_file: t!("pdf-other-file", path = "{path}"),
        print: PrintWords {
            printer: t!("pdf-print-printer"),
            pages: t!("pdf-pages"),
            which: t!("pdf-print-which"),
            this_page: t!("pdf-print-this-page"),
            copies: t!("pdf-print-copies"),
            sides: t!("pdf-print-sides"),
            any_side: t!("pdf-print-any-side"),
            one_side: t!("pdf-print-one-side"),
            long_edge: t!("pdf-print-long-edge"),
            short_edge: t!("pdf-print-short-edge"),
            per_side: t!("pdf-print-per-side"),
            size: t!("pdf-print-size"),
            fit: t!("pdf-print-fit"),
            true_size: t!("pdf-print-true-size"),
            color: t!("pdf-print-color"),
            as_it_is: t!("pdf-print-as-it-is"),
            gray: t!("pdf-print-gray"),
            cancel: t!("pdf-print-cancel"),
            print: t!("pdf-print"),
            not_allowed: t!("pdf-print-not-allowed"),
            looking: t!("pdf-print-looking"),
            none: t!("pdf-print-none"),
            bad_pages: t!("pdf-print-bad-pages", count = "{count}"),
            sending: t!("pdf-print-sending"),
            failed: t!("pdf-print-failed", reason = "{reason}"),
        },
        ..PdfWords::default()
    }
}
