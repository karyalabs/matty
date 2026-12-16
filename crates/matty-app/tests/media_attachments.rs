//! Desktop playback contract for Mattermost attachments (#1987).
#![cfg(not(target_family = "wasm"))]
#![allow(clippy::unwrap_used)]

#[path = "../../matty-sync/tests/common/mod.rs"]
mod common;

use gpui_av_platform::{
    PlaybackState, PlayerEvent, Source, VideoPlayer, audio_player, media_player,
};
use gpui_kit::{Entity, TestAppContext};
use matty_sync::{ChangeSet, Command, DownloadState};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use wiremock::{
    Mock, ResponseTemplate,
    matchers::{header, method, path},
};

async fn saved_attachment(folder: &Path, name: &str, bytes: Vec<u8>) -> PathBuf {
    let server = common::server().await;
    Mock::given(method("GET"))
        .and(path("/api/v4/files/movie"))
        .and(header("authorization", "Bearer token"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes))
        .expect(1)
        .mount(&server)
        .await;
    let (sync, changes) = common::connected(&server).await;
    sync.send(Command::Download {
        file_id: "movie".into(),
        folder: folder.to_owned(),
        name: name.into(),
    });
    let result = common::next(&changes, |change| {
        matches!(change, ChangeSet::Download { file_id, state }
            if file_id == "movie" && !matches!(state, DownloadState::Progress { .. }))
    })
    .await;
    let ChangeSet::Download {
        state: DownloadState::Done(saved),
        ..
    } = result
    else {
        panic!("expected a completed attachment download");
    };
    assert_eq!(saved, folder.join(name));
    saved
}

// Runs in ordinary CI without any desktop decoder. A saved file can
// travel through the player API without passing a token or a server URL.
#[tokio::test]
async fn saved_media_stays_local() {
    let folder = tempfile::tempdir().unwrap();
    let bytes = b"attachment";
    let path = saved_attachment(folder.path(), "voice.wav", bytes.to_vec()).await;
    let source = Source::file(&path).audio_only();
    assert_eq!(source.path(), Some(path.as_path()));
    assert!(source.headers().is_empty());
    assert_eq!(std::fs::read(path).unwrap(), bytes);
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
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[gpui_kit::test]
#[ignore = "needs a desktop decoder, MATTY_VIDEO_CLIP (MP4) and MATTY_AUDIO_CLIP (WAV), each over 5 s"]
fn play_saved_attachments(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let folder = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    for (variable, name, voice) in [
        ("MATTY_VIDEO_CLIP", "clip.mp4", false),
        ("MATTY_AUDIO_CLIP", "voice.wav", true),
    ] {
        let bytes = std::fs::read(std::env::var_os(variable).expect(variable)).unwrap();
        let path = runtime.block_on(saved_attachment(folder.path(), name, bytes));
        let source = Source::file(path);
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
    }
}
