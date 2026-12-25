//! Whose tray an upload's progress lands in, with several on screen.

use gpui_kit::TestAppContext;

use super::thread_unread_tests::in_thread;
use crate::attachments::{AttachmentStatus, UploadSource};
use crate::fields::TextEntity as _;
use crate::live::tests::{change, written};
use crate::right_pane::RightPaneContent;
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

/// A reply's draft shows in Threads and the right pane at once: a file still
/// uploading finishes in both, and a reply waiting for it in both goes once.
#[gpui_kit::test]
fn a_file_in_a_reply_open_twice_finishes_in_both(cx: &mut TestAppContext) {
    let (view, _engine, cx) = in_thread(cx);
    let thread = change::thread("root", vec![written("root", "general", "ada", "Plan?")]);
    let (detail, id) = view.update_in(cx, |this, window, cx| {
        this.apply(&thread, window, cx);
        let detail = this.threads.read(cx).detail().clone();
        let id = detail.update(cx, |pane, cx| {
            pane.composer.set_text("The plan", window, cx);
            pane.add_sources(file("/tmp/notes.txt"), cx);
            pane.save_draft(cx);
            pane.tray.uploads()[0].id.clone()
        });
        (detail, id)
    });
    view.update_in(cx, |this, window, cx| {
        this.open_channel("general".into(), window, cx);
        this.open_thread("root".into(), cx);
        this.apply(&thread, window, cx);
    });
    cx.run_until_parked();
    view.update_in(cx, |this, window, cx| {
        let panes = [this.right_pane.clone(), detail];
        let uploads = |cx: &gpui_kit::App| {
            panes.each_ref().map(|pane| {
                let uploads = pane.read(cx).tray.uploads();
                uploads
                    .iter()
                    .map(|upload| upload.status)
                    .collect::<Vec<_>>()
            })
        };
        let half = AttachmentStatus::Uploading(0.5);
        this.set_upload_status(&id, half, window, cx);
        assert_eq!(uploads(cx), [[half], [half]]);

        for pane in &panes {
            pane.update(cx, |pane, cx| pane.send("The plan".into(), window, cx));
        }
        this.set_upload_status(&id, AttachmentStatus::Ready, window, cx);
        assert_eq!(uploads(cx), [[], []]);
        let sent = panes.each_ref().map(|pane| {
            let pane = pane.read(cx);
            assert_eq!(pane.composer.read(cx).value(cx).as_ref(), "");
            match pane.content() {
                Some(RightPaneContent::Thread(thread)) => thread.replies.len(),
                _ => 0,
            }
        });
        assert_eq!(sent, [1, 0], "from the pane in front only");
    });
}
