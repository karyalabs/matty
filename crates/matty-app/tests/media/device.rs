//! Explicit desktop decoder check. Rust's default test harness runs
//! tests on worker threads, but AVFoundation requires the main thread.
#![allow(clippy::unwrap_used)]

fn main() {
    // Even cargo test --all-targets must never upload local fixtures.
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--play")) {
        #[cfg(not(target_family = "wasm"))]
        desktop::run();
        #[cfg(target_family = "wasm")]
        panic!("attachment playback check requires a desktop");
    } else {
        eprintln!("skipped media_device (pass --play to run the desktop decoder check)");
    }
}

#[cfg(not(target_family = "wasm"))]
mod download;

#[cfg(not(target_family = "wasm"))]
mod desktop {
    use super::download::{common, download, saved_attachment};
    use gpui_av_platform::{
        PlaybackState, PlayerEvent, Source, VideoPlayer, audio_player, media_player,
    };
    use gpui_kit::{Entity, TestAppContext};
    use matty_sync::{ChangeSet, Command};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    pub(super) fn run() {
        play_saved_attachments(&mut TestAppContext::single());
        eprintln!("video and standalone audio passed attachment playback, switching and cleanup");
    }

    // Only opt into writes on a disposable, seeded loopback server. A normal
    // MATTY_TEST_SERVER setting must never post the developer's media files.
    async fn posted_attachment(port: u16, folder: &Path, name: &str, bytes: Vec<u8>) -> PathBuf {
        use matty_api::{Client, Credentials, NewPost, Upload};
        use matty_sync::Connection;
        use std::sync::Arc;

        let anonymous = Client::new(format!("http://127.0.0.1:{port}")).unwrap();
        let credentials = Credentials {
            login_id: "tester".into(),
            password: std::env::var("MATTY_TEST_PASSWORD").expect("seed password"),
            ..Default::default()
        };
        let publisher = anonymous.login(&credentials).await.unwrap().client;
        let team = publisher.my_teams().await.unwrap().remove(0);
        let channel = publisher
            .my_channels(&team.id)
            .await
            .unwrap()
            .into_iter()
            .find(|channel| channel.kind == "O")
            .unwrap();
        let uploaded = publisher
            .upload_file(
                Upload {
                    channel_id: channel.id.clone(),
                    client_id: "media-check".into(),
                    file_name: name.into(),
                    bytes: bytes.clone(),
                },
                Arc::new(|_, _| {}),
            )
            .await
            .unwrap();
        let file = &uploaded.file_infos[0];
        let post = publisher
            .create_post(&NewPost {
                channel_id: channel.id.clone(),
                message: "Matty desktop playback test".into(),
                file_ids: vec![file.id.clone()],
                ..Default::default()
            })
            .await
            .unwrap();
        let id = &post.file_ids[0];
        assert!(matches!(
            anonymous.file(id, None).await,
            Err(matty_api::ApiError::Server {
                status: 401 | 403,
                ..
            })
        ));

        // Keep the post available while we revoke the download session.
        let client = anonymous.login(&credentials).await.unwrap().client;
        let sync = matty_sync::spawn(matty_store::Store::open_in_memory().unwrap()).unwrap();
        let changes = sync.subscribe();
        sync.send(Command::OpenChannel {
            channel_id: channel.id,
        });
        sync.send(Command::Connect {
            client: client.clone(),
        });
        common::next(&changes, |change| {
            matches!(change, ChangeSet::Connection(Connection::Loaded))
        })
        .await;
        let saved = download(&sync, &changes, id, folder, &file.name).await;
        drop(sync);
        client.logout().await.unwrap();
        let denied = client.file(id, None).await;
        let available = publisher.file(id, None).await;
        publisher.delete_post(&post.id).await.unwrap();
        publisher.logout().await.unwrap();
        assert!(
            matches!(denied, Err(matty_api::ApiError::Server { status: 401, .. })),
            "expected HTTP 401 when reusing the logged-out download session"
        );
        assert!(
            matches!(available, Ok(matty_api::Fetched::Fresh { bytes: body, .. }) if body == bytes),
            "the publishing session should still have the original attachment"
        );
        assert_eq!(std::fs::read(&saved).unwrap(), bytes);
        saved
    }

    fn wait_for(
        player: &Entity<VideoPlayer>,
        cx: &TestAppContext,
        ready: impl Fn(&VideoPlayer) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
            if player.read_with(cx, |p, _| {
                assert!(
                    Instant::now() < deadline && !matches!(p.state(), PlaybackState::Failed(_)),
                    "state {:?} at {:?}",
                    p.state(),
                    p.position()
                );
                ready(p)
            }) {
                return;
            }
            // AVFoundation delivers callbacks through the main run loop.
            #[cfg(target_os = "macos")]
            objc2_foundation::NSRunLoop::currentRunLoop().runUntilDate(
                &objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(0.01),
            );
            #[cfg(not(target_os = "macos"))]
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn play_saved_attachments(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let folder = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut saved = Vec::new();
        for (variable, name, voice) in [
            ("MATTY_VIDEO_CLIP", "clip.mp4", false),
            ("MATTY_AUDIO_CLIP", "voice.wav", true),
        ] {
            let bytes = std::fs::read(std::env::var_os(variable).expect(variable)).unwrap();
            let path = match std::env::var("MATTY_MEDIA_TEST_PORT") {
                Ok(port) => runtime.block_on(posted_attachment(
                    port.parse().expect("loopback port"),
                    folder.path(),
                    name,
                    bytes,
                )),
                Err(_) => runtime.block_on(saved_attachment(folder.path(), name, bytes)),
            };
            let source = Source::file(&path);
            let player = cx.update(|cx| {
                if voice {
                    audio_player(source, cx)
                } else {
                    media_player(source, cx)
                }
            });
            player.update(cx, |p, cx| {
                p.set_muted(true, cx);
                p.play();
            });
            wait_for(&player, cx, |p| {
                p.state() == &PlaybackState::Playing && p.position() > Duration::from_millis(150)
            });
            player.update(cx, |p, _| {
                assert_eq!(p.is_audio_only(), voice);
                assert_eq!(p.info().has_video, !voice);
                assert_eq!(p.info().has_audio, Some(true));
                p.pause();
            });
            wait_for(&player, cx, |p| p.state() == &PlaybackState::Paused);
            // Position may report the requested target before the seek finishes.
            let seeked = std::rc::Rc::new(std::cell::Cell::new(None));
            let _events = cx.update(|cx| {
                let seeked = seeked.clone();
                cx.subscribe(&player, move |_, event, _| {
                    if let PlayerEvent::Seeked(at) = event {
                        seeked.set(Some(*at));
                    }
                })
            });
            let target = Duration::from_secs(3);
            player.update(cx, |p, _| p.seek(target));
            wait_for(&player, cx, |p| {
                seeked
                    .get()
                    .is_some_and(|at| at.abs_diff(target) < Duration::from_millis(100))
                    && p.position().abs_diff(target) < Duration::from_millis(100)
            });
            player.update(cx, |p, _| p.play());
            wait_for(&player, cx, |p| {
                p.state() == &PlaybackState::Playing && p.position() > Duration::from_millis(3200)
            });
            let weak = player.downgrade();
            player.update(cx, |p, cx| {
                p.close(cx);
                assert_eq!(p.state(), &PlaybackState::Closed);
            });
            drop(player);
            cx.run_until_parked();
            assert!(weak.upgrade().is_none());

            saved.push((path, voice));
        }

        // Keep the old handle alive until the next attachment starts.
        let mut attachments = gpui_av_player::AttachmentPlayer::default().release_on_close();
        let mut retained: Option<Entity<VideoPlayer>> = None;
        for (path, voice) in saved {
            let next = cx.update(|cx| {
                let source = Source::file(path);
                attachments.open((), if voice { source.audio_only() } else { source }, cx);
                let view = attachments.view_for(&()).expect("active preview");
                let player = view.read(cx).player().clone();
                player.update(cx, |p, cx| p.set_muted(true, cx));
                player
            });
            if let Some(previous) = retained.replace(next.clone()) {
                previous.read_with(cx, |p, _| assert_eq!(p.state(), &PlaybackState::Closed));
            }
            wait_for(&next, cx, |p| {
                p.is_audio_only() == voice
                    && p.state() == &PlaybackState::Playing
                    && p.position() > Duration::from_millis(150)
            });
        }
        cx.update(|cx| attachments.close(cx));
        retained
            .expect("voice handle")
            .read_with(cx, |p, _| assert_eq!(p.state(), &PlaybackState::Closed));
    }
}
