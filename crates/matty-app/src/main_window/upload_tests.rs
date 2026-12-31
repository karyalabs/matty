//! Whose tray an upload's progress lands in, with several on screen.

use gpui_kit::TestAppContext;
use matty_api::ws::ConnectionState as Ws;
use matty_sync::{ChangeSet, Command, Connection};

use super::thread_unread_tests::in_thread;
use crate::attachments::{AttachmentStatus, UploadSource};
use crate::composer_draft::{DraftBook, DraftKey, Kept};
use crate::fields::TextEntity as _;
use crate::live::UploadJob;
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

/// In the browser a pasted file comes to the page: with the caret in the
/// Threads view's reply box it goes there, not to the channel behind.
#[gpui_kit::test]
fn a_file_pasted_in_the_browser_joins_the_reply_in_threads(cx: &mut TestAppContext) {
    let (view, _engine, cx) = in_thread(cx);
    view.update_in(cx, |this, window, cx| {
        let posts = vec![written("root", "general", "ada", "Plan?")];
        this.apply(&change::thread("root", posts), window, cx);
    });
    cx.run_until_parked();
    let detail = view.read_with(cx, |this, cx| this.threads.read(cx).detail().clone());
    detail.update_in(cx, |pane, window, cx| {
        let reply = pane.composer.clone();
        reply.update(cx, |reply, cx| reply.focus(window, cx));
    });
    cx.run_until_parked();
    view.update_in(cx, |this, window, cx| {
        this.take_pasted_files(file("/tmp/notes.txt"), window, cx);
        assert_eq!(detail.read(cx).tray.uploads().len(), 1);
        assert!(this.channel.read(cx).tray.uploads().is_empty());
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
    // Back online before it was kept: it uploads.
    let id = start(true, cx);
    assert_eq!(
        status_after(id.clone(), cx),
        AttachmentStatus::Uploading(0.)
    );
    let sent = view.read_with(cx, |this, _| {
        let live = this.live.as_ref().unwrap();
        let uploads = |command: &&Command| matches!(command, Command::Upload { upload_id, .. } if *upload_id == *id);
        live.sent.borrow().iter().filter(uploads).count()
    });
    assert_eq!(sent, 1);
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
