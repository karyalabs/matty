//! Whose tray an upload's progress lands in, with several on screen.

use gpui_kit::TestAppContext;

use super::thread_unread_tests::in_thread;
use crate::attachments::{AttachmentStatus, UploadSource};
use crate::live::tests::{change, written};
use crate::surface::PostHost as _;
use crate::window_host::WindowHost as _;

fn file(name: &str) -> Vec<UploadSource> {
    vec![UploadSource::Path(name.into())]
}

/// The Threads view has its own reply box, beside the right pane's.
#[gpui_kit::test]
fn a_file_added_in_threads_finishes_there(cx: &mut TestAppContext) {
    let (view, _engine, cx) = in_thread(cx);
    view.update_in(cx, |this, window, cx| {
        let posts = vec![written("root", "general", "ada", "Plan?")];
        this.apply(&change::thread("root", posts), window, cx);
        let detail = this.threads.read(cx).detail().clone();
        let id = detail.update(cx, |pane, cx| {
            pane.add_sources(file("/tmp/notes.txt"), cx);
            pane.tray.uploads()[0].id.clone()
        });
        this.set_upload_status(&id, AttachmentStatus::Ready, window, cx);
        let status = |cx: &gpui_kit::App| detail.read(cx).tray.uploads()[0].status;
        assert_eq!(status(cx), AttachmentStatus::Ready);
        this.set_upload_status(&id, AttachmentStatus::Uploading(0.), window, cx);
        this.set_upload_queued(&id, window, cx);
        assert_eq!(
            status(cx),
            AttachmentStatus::Ready,
            "waits for the connection"
        );
    });
}
