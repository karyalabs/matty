//! Whose tray an upload's progress lands in, with several on screen.

use gpui_kit::TestAppContext;
use matty_api::ws::ConnectionState as Ws;
use matty_sync::{ChangeSet, Connection};

use super::thread_unread_tests::in_thread;
use crate::attachments::{AttachmentStatus, UploadSource};
use crate::composer_draft::{DraftBook, DraftKey, Kept};
use crate::live::UploadJob;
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

/// Keeping a file for later may copy all of it, so the window does not
/// wait for that.
#[gpui_kit::test]
fn a_file_added_offline_is_kept_in_the_background(cx: &mut TestAppContext) {
    let (view, _engine, cx) = in_thread(cx);
    let socket = |state| ChangeSet::Connection(Connection::Socket(state));
    let stopped = socket(Ws::Stopped);
    let connected = socket(Ws::Connected {
        connection_id: "c".into(),
    });
    let start = |back_online: bool, cx: &mut gpui_kit::VisualTestContext| {
        view.update_in(cx, |this, window, cx| {
            this.apply(&stopped, window, cx);
            let source = file("/no/such/folder/notes.txt").remove(0);
            let id = this
                .channel
                .update(cx, |view, _| view.tray.add([source.clone()])[0].id.clone());
            let job = UploadJob::new("general", "notes.txt", source);
            this.start_upload(id.clone(), job, window, cx);
            assert_eq!(status(this, &id, cx), AttachmentStatus::Uploading(0.));
            if back_online {
                this.apply(&connected, window, cx);
            }
            id
        })
    };
    let status_after = |id: gpui_kit::SharedString, cx: &mut gpui_kit::VisualTestContext| {
        cx.run_until_parked();
        view.update_in(cx, |this, _, cx| status(this, &id, cx))
    };
    let id = start(false, cx);
    assert_eq!(status_after(id, cx), AttachmentStatus::Ready);
    // Back online before it was kept: it uploads, and there is no such file.
    let id = start(true, cx);
    assert_eq!(status_after(id, cx), AttachmentStatus::Failed);
    // The person moved on to another channel before it was kept.
    start(false, cx);
    let key = DraftKey::channel("elsewhere");
    view.update_in(cx, |this, _, cx| {
        let uploads = this.channel.update(cx, |view, _| view.tray.take());
        let kept = Kept {
            uploads,
            ..Kept::default()
        };
        DraftBook::put(key.clone(), kept, cx);
    });
    cx.run_until_parked();
    let kept = cx.update(|_, cx| DraftBook::get(cx, &key)).unwrap();
    assert_eq!(kept.uploads.last().unwrap().status, AttachmentStatus::Ready);
}

fn status(this: &super::MainWindow, id: &str, cx: &gpui_kit::App) -> AttachmentStatus {
    let tray = &this.channel.read(cx).tray;
    let upload = tray.uploads().iter().find(|upload| upload.id == id);
    upload.unwrap().status
}
