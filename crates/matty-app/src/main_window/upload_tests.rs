//! Whose tray an upload's progress lands in, with several on screen.

use std::sync::Arc;

use gpui_kit::TestAppContext;
use matty_api::models::FileInfo;
use matty_api::ws::ConnectionState as Ws;
use matty_sync::{ChangeSet, Command, Connection, ImageSize};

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

/// A message sent from another tab leaves the composers that still hold it
/// as a draft, whichever of the post and the draft's end comes first. What is
/// being written, or another message sent there, stays (#1913).
#[gpui_kit::test]
fn a_draft_sent_in_another_tab_leaves_the_composer(cx: &mut TestAppContext) {
    use matty_api::models::{Draft, Post};

    let (view, _engine, cx) = in_thread(cx);
    let draft = |message: Option<&str>| ChangeSet::Draft {
        channel_id: "general".into(),
        root_id: String::new(),
        draft: message.map(|message| {
            Arc::new(Draft {
                channel_id: "general".into(),
                message: message.into(),
                ..Default::default()
            })
        }),
        saved_here: false,
    };
    let sent = |message: &str| {
        ChangeSet::SentElsewhere(Arc::new(Post {
            channel_id: "general".into(),
            message: message.into(),
            ..Default::default()
        }))
    };
    view.update_in(cx, |this, window, cx| {
        this.open_channel("general".into(), window, cx);
        let text = |this: &super::MainWindow, cx: &gpui_kit::App| {
            this.channel.read(cx).composer.read(cx).value(cx)
        };
        let key = DraftKey::channel("general");
        for changes in [
            [draft(None), sent("Lunch at noon?")],
            [sent("Lunch at noon?"), draft(None)],
        ] {
            this.apply(&draft(Some("Lunch at noon?")), window, cx);
            assert_eq!(text(this, cx), "Lunch at noon?");
            for change in changes {
                this.apply(&change, window, cx);
            }
            assert_eq!(text(this, cx), "");
            assert!(DraftBook::get(cx, &key).is_none());
        }
        this.apply(&draft(Some("Lunch")), window, cx);
        this.apply(&draft(None), window, cx);
        this.apply(&sent("On my way"), window, cx);
        assert_eq!(text(this, cx), "Lunch");
        // Written on since it was saved.
        this.channel.update(cx, |view, cx| {
            view.composer.set_text("Lunch at one", window, cx);
        });
        this.apply(&sent("Lunch"), window, cx);
        assert_eq!(text(this, cx), "Lunch at one");
        // A file on its way here was no part of what was sent.
        this.channel.update(cx, |view, cx| {
            view.composer.set_text("Lunch", window, cx);
            view.add_sources(file("/tmp/menu.pdf"), cx);
        });
        this.apply(&sent("Lunch"), window, cx);
        assert_eq!(text(this, cx), "Lunch");
        assert_eq!(this.channel.read(cx).tray.uploads().len(), 1);
    });
}

/// A draft written elsewhere comes with its files' ids only: the tray that
/// shows it, and the book for the places not on screen, get each file's name,
/// size and picture as the server says them.
#[gpui_kit::test]
fn a_file_of_a_stored_draft_is_named(cx: &mut TestAppContext) {
    let picture = include_bytes!("../../assets/preview/mockup.png");
    let (view, _engine, cx) = in_thread(cx);
    let draft = |channel: &str, file: &str| ChangeSet::Draft {
        channel_id: channel.into(),
        root_id: String::new(),
        draft: Some(Arc::new(matty_api::models::Draft {
            channel_id: channel.into(),
            message: "The view".into(),
            file_ids: vec![file.into()],
            ..Default::default()
        })),
        saved_here: false,
    };
    view.update_in(cx, |this, window, cx| {
        this.open_channel("general".into(), window, cx);
        this.apply(&draft("general", "f1"), window, cx);
        this.apply(&draft("elsewhere", "f2"), window, cx);
        // Deleted before its file was named, and put back after.
        let key = DraftKey::channel("elsewhere");
        let deleted = DraftBook::get(cx, &key).unwrap();
        let files = ["f1", "f2"].map(|id| FileInfo {
            id: id.into(),
            name: format!("{id}.png"),
            size: 2048,
            ..FileInfo::default()
        });
        this.apply(&ChangeSet::FileInfos(Arc::from(files)), window, cx);
        for id in ["f1", "f2"] {
            this.apply(&change::image(id, ImageSize::Preview, picture), window, cx);
        }
        let shown = this.channel.read(cx).tray.uploads()[0].clone();
        let kept = |cx: &gpui_kit::App| DraftBook::get(cx, &key).unwrap().uploads[0].clone();
        let filled = kept(cx);
        DraftBook::put(key.clone(), Kept::default(), cx);
        this.undo_drafts(vec![(key.clone(), deleted)], window, cx);
        for (upload, name) in [(shown, "f1.png"), (filled, "f2.png"), (kept(cx), "f2.png")] {
            assert_eq!((upload.name.as_ref(), upload.size), (name, 2048));
            assert!(matches!(upload.source, UploadSource::Image(_)), "{name}");
        }
    });
    // It opens at its own size.
    view.update_in(cx, |this, window, cx| {
        this.channel
            .update(cx, |view, cx| view.preview_upload(&"f1".into(), window, cx));
    });
    cx.run_until_parked();
    let size = view.read_with(cx, |this, cx| {
        let lightbox = this.channel.read(cx).lightbox.clone();
        lightbox.read(cx).current().unwrap().size
    });
    let drawn = image::load_from_memory(picture).unwrap();
    let drawn = gpui_kit::size(
        gpui_kit::px(drawn.width() as f32),
        gpui_kit::px(drawn.height() as f32),
    );
    assert_eq!(size, Some(drawn));
}

/// A plugin that refuses a file, or has anything else to say, says it in a
/// notice.
#[gpui_kit::test]
fn a_plugins_words_show_in_a_notice(cx: &mut TestAppContext) {
    use matty_api::ws::PluginNotice;
    let (view, _engine, cx) = in_thread(cx);
    for (notice, shown) in [
        (
            PluginNotice::Said("The export is ready.".into()),
            "The export is ready.",
        ),
        (
            PluginNotice::UploadBlocked("it holds a card number".into()),
            "Upload blocked: it holds a card number",
        ),
        (
            PluginNotice::FileBlocked("you need clearance".into()),
            "The server blocked this file: you need clearance",
        ),
    ] {
        view.update_in(cx, |this, window, cx| {
            this.apply(&ChangeSet::PluginNotice(notice), window, cx);
            let id = format!("plugin.{shown}");
            assert!(this.toasts.read(cx).contains(&id), "{shown}");
        });
    }
}
