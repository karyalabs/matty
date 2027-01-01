//! The viewer where Karya PDF isn't built: nothing opens in it.

use std::sync::Arc;

use gpui_kit::{App, Context, ElementId, Entity, EventEmitter, SharedString, Window};

use crate::ui::dialog::{Dialog, DialogHandle};

/// Nobody makes one: [`super::opens`] is false for every file.
pub(crate) struct PdfViewer(std::convert::Infallible);

#[allow(dead_code)]
pub(crate) enum PdfViewerEvent {
    Download,
    CopyPublicLink,
}

impl EventEmitter<PdfViewerEvent> for PdfViewer {}

impl PdfViewer {
    pub(crate) fn new(
        _: SharedString,
        _: SharedString,
        _: SharedString,
        _: DialogHandle,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Self {
        unreachable!("no file opens in the viewer in this build") // i18n-ignore: a panic
    }

    pub(crate) fn file(&self) -> &SharedString {
        match self.0 {}
    }

    pub(crate) fn load(&mut self, _: Option<Arc<[u8]>>, _: &mut Window, _: &mut Context<Self>) {
        match self.0 {}
    }
}

pub(crate) fn dialog(
    _: ElementId,
    handle: &DialogHandle,
    _: &Entity<PdfViewer>,
    _: &mut Window,
    cx: &mut App,
) -> Dialog {
    Dialog::new(cx).handle(handle.clone())
}
