//! Files: uploads ahead of the post that carries them, and thumbnails.

use crate::common::{
    self, connect, connected, made, on, refused, request, server, server_slow_account, spawned,
    times_asked, wait_for,
};
use matty_sync::{ChangeSet, Command, ImageSize, Picture, SyncHandle, UploadState};
use serde_json::json;
use wiremock::ResponseTemplate;

/// An engine that keeps its database and media in `dir`.
fn kept(dir: &std::path::Path) -> (SyncHandle, async_channel::Receiver<ChangeSet>) {
    let sync = matty_sync::spawn_at(dir.join("db.sqlite"), Some(dir.join("media"))).unwrap();
    let changes = sync.subscribe();
    (sync, changes)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_upload_reports_progress_then_its_file_id() {
    let server = server().await;
    request("POST", "files")
        .respond_with(made(json!({
            "file_infos": [{"id": "f1", "name": "notes.txt", "size": 200000}],
            "client_ids": ["u1"]
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    on(&server, "POST", "files")
        .answer(ResponseTemplate::new(413))
        .await;

    let (sync, changes) = connected(&server).await;

    sync.send(Command::Upload {
        upload_id: "u1".into(),
        channel_id: "c1".into(),
        file_name: "notes.txt".into(),
        contents: matty_api::Contents::Bytes(vec![b'x'; 200_000]),
    });
    let fraction = wait_for!(
        changes, ChangeSet::Upload { state: UploadState::Sending(fraction), .. } => fraction
    );
    assert!((0.0..1.0).contains(&fraction));
    let (upload_id, state) = wait_for!(
        changes, ChangeSet::Upload { upload_id, state: state @ UploadState::Done { .. } }
            => (upload_id, state)
    );
    assert_eq!(upload_id, "u1");
    assert_eq!(
        state,
        UploadState::Done {
            file_id: "f1".into()
        }
    );

    // The server refuses the next one.
    sync.send(Command::Upload {
        upload_id: "u2".into(),
        channel_id: "c1".into(),
        file_name: "huge.bin".into(),
        contents: matty_api::Contents::Bytes(vec![0; 10]),
    });
    let reason = wait_for!(
        changes, ChangeSet::Upload { upload_id, state: UploadState::Failed(reason) }
            if upload_id == "u2" => reason
    );
    assert_eq!(reason, "The file is too big for this server.");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thumbnail_comes_from_the_server_once_then_the_cache() {
    use matty_sync::Connection;

    let server = server().await;
    on(&server, "GET", "files/f1/thumbnail")
        .answer(
            ResponseTemplate::new(200)
                .insert_header("content-type", "image/jpeg")
                .set_body_bytes(b"jpeg".to_vec()),
        )
        .await;
    let dir = tempfile::tempdir().unwrap();
    let (sync, changes) = kept(dir.path());
    sync.send(connect(&server));
    wait_for!(changes, ChangeSet::Connection(Connection::Loaded));

    for _ in 0..2 {
        sync.send(Command::LoadImage {
            file_id: "f1".into(),
            size: ImageSize::Thumbnail,
        });
        let (file_id, size, bytes, content_type) = wait_for!(
            changes,
            ChangeSet::Image { file_id, size, bytes, content_type }
                => (file_id, size, bytes, content_type)
        );
        assert_eq!(
            (file_id.as_str(), &*bytes, content_type.as_str()),
            ("f1", &b"jpeg"[..], "image/jpeg")
        );
        assert_eq!(size, ImageSize::Thumbnail);
    }
    assert_eq!(times_asked(&server, "/thumbnail").await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_lands_in_the_folder_with_the_servers_bytes() {
    use matty_sync::DownloadState;

    let server = server().await;
    on(&server, "GET", "files/f1")
        .answer(ResponseTemplate::new(200).set_body_bytes(b"%PDF-1.7 notes".to_vec()))
        .await;
    let (sync, changes) = connected(&server).await;
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("notes.pdf"), b"older").unwrap();

    sync.send(Command::Download {
        file_id: "f1".into(),
        folder: folder.path().to_path_buf(),
        name: "notes.pdf".into(),
    });
    let (file_id, state) = wait_for!(
        changes, ChangeSet::Download { file_id, state } => (file_id, state)
    );
    // Progress comes first, counting up to the whole file.
    assert_eq!(file_id, "f1");
    assert_eq!(
        state,
        DownloadState::Progress {
            received: 14,
            total: Some(14)
        }
    );
    let state = wait_for!(
        changes,
        ChangeSet::Download { state: state @ (DownloadState::Done(_) | DownloadState::Failed(_)), .. }
            => state
    );
    let saved = folder.path().join("notes (1).pdf");
    assert_eq!(state, DownloadState::Done(saved.clone()));
    assert_eq!(std::fs::read(saved).unwrap(), b"%PDF-1.7 notes");
    assert_eq!(
        std::fs::read(folder.path().join("notes.pdf")).unwrap(),
        b"older"
    );
    // Nothing half-written is left beside them.
    let mut names: Vec<_> = std::fs::read_dir(folder.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["notes (1).pdf", "notes.pdf"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_download_says_why_and_leaves_nothing_behind() {
    use matty_sync::DownloadState;

    let server = server().await;
    on(&server, "GET", "files/f2")
        .answer(refused(
            404,
            "app.file_info.get.app_error",
            "Unable to get the file.",
        ))
        .await;
    let (sync, changes) = connected(&server).await;
    let folder = tempfile::tempdir().unwrap();
    sync.send(Command::Download {
        file_id: "f2".into(),
        folder: folder.path().to_path_buf(),
        name: "gone.pdf".into(),
    });
    let (file_id, state) = wait_for!(
        changes, ChangeSet::Download { file_id, state } => (file_id, state)
    );
    assert_eq!(file_id, "f2");
    assert!(
        matches!(&state, DownloadState::Failed(why) if why == "It's no longer there."),
        "{state:?}"
    );
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_outside_image_is_fetched_directly_once_then_cached() {
    use matty_sync::Connection;

    let server = server().await;
    let outside = wiremock::MockServer::start().await;
    on(&outside, "GET", "/og.png")
        .answer(
            ResponseTemplate::new(200)
                .insert_header("content-type", "image/png")
                .set_body_bytes(b"png".to_vec()),
        )
        .await;
    let dir = tempfile::tempdir().unwrap();
    let (sync, changes) = kept(dir.path());
    sync.send(connect(&server));
    wait_for!(changes, ChangeSet::Connection(Connection::Loaded));

    let url = format!("{}/og.png", outside.uri());
    for _ in 0..2 {
        sync.send(Command::LoadRemoteImage { url: url.clone() });
        let (answered, bytes, content_type) = wait_for!(
            changes,
            ChangeSet::RemoteImage { url: answered, bytes, content_type }
                => (answered, bytes, content_type)
        );
        assert_eq!(
            (answered.as_str(), &*bytes, content_type.as_str()),
            (url.as_str(), &b"png"[..], "image/png")
        );
    }
    // The server has no image proxy, so it never saw the request.
    assert_eq!(outside.received_requests().await.unwrap().len(), 1);
    assert!(
        !common::requested(&server)
            .await
            .iter()
            .any(|path| path.contains("/image"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn with_the_image_proxy_on_an_outside_image_comes_through_the_server() {
    use matty_sync::Connection;

    let server = common::server_with_config(json!({"HasImageProxy": "true"})).await;
    let outside = wiremock::MockServer::start().await;
    let url = format!("{}/og.png", outside.uri());
    on(&server, "GET", "image")
        .and(wiremock::matchers::query_param("url", url.as_str()))
        .and(wiremock::matchers::header("authorization", "Bearer token"))
        .once(
            ResponseTemplate::new(200)
                .insert_header("content-type", "image/png")
                .set_body_bytes(b"proxied".to_vec()),
        )
        .await;
    let dir = tempfile::tempdir().unwrap();
    let (sync, changes) = kept(dir.path());
    sync.send(connect(&server));
    wait_for!(changes, ChangeSet::Connection(Connection::Loaded));

    sync.send(Command::LoadRemoteImage { url: url.clone() });
    let bytes = wait_for!(changes, ChangeSet::RemoteImage { bytes, .. } => bytes);
    assert_eq!(&*bytes, b"proxied");
    // The outside host never hears from Matty.
    assert!(outside.received_requests().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_profile_picture_is_fetched_once_per_version_and_kept() {
    use matty_sync::Connection;

    let server = server().await;
    on(&server, "GET", "users/u2/image")
        .answer(
            ResponseTemplate::new(200)
                .insert_header("content-type", "image/png")
                .set_body_bytes(b"\x89PNGface".to_vec()),
        )
        .await;
    on(&server, "GET", "users/gone/image")
        .answer(ResponseTemplate::new(404))
        .await;
    let dir = tempfile::tempdir().unwrap();
    let avatar = |user_id: &str, version| Command::LoadPicture {
        picture: Picture::Avatar,
        id: user_id.into(),
        version: Some(version),
    };

    {
        let (sync, changes) = kept(dir.path());
        sync.send(connect(&server));
        wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
        for _ in 0..2 {
            sync.send(avatar("u2", 10));
            let (user_id, version, image) = answer(&changes).await;
            assert_eq!((user_id.as_str(), version), ("u2", 10));
            let (bytes, content_type) = image.unwrap();
            assert_eq!(
                (&*bytes, content_type.as_str()),
                (&b"\x89PNGface"[..], "image/png")
            );
        }
        assert_eq!(
            times_asked(&server, "/u2/image").await,
            1,
            "the second ask came from the cache"
        );
        // A new picture time is a new picture.
        sync.send(avatar("u2", 20));
        assert_eq!(answer(&changes).await.1, 20);
        assert_eq!(times_asked(&server, "/u2/image").await, 2);
        // No picture: an empty answer, so the app keeps the initials.
        sync.send(avatar("gone", 1));
        let (user_id, _, image) = answer(&changes).await;
        assert_eq!((user_id.as_str(), image), ("gone", None));
    }

    // Offline, with no session at all, the kept picture still shows.
    let (sync, changes) = kept(dir.path());
    sync.send(avatar("u2", 20));
    let (_, version, image) = answer(&changes).await;
    assert_eq!(version, 20);
    assert!(image.is_some());
    sync.send(avatar("u3", 1));
    assert_eq!(answer(&changes).await.2, None);
    assert_eq!(times_asked(&server, "/u2/image").await, 2);
}

type Answer = (String, i64, Option<(bytes::Bytes, String)>);

/// The next picture answer.
async fn answer(changes: &async_channel::Receiver<ChangeSet>) -> Answer {
    let (id, version, image) = wait_for!(
        changes, ChangeSet::Picture { id, version, image, .. } => (id, version, image)
    );
    (id, version, image)
}

#[tokio::test(flavor = "multi_thread")]
async fn emoji_images_and_team_icons_are_fetched_once_per_version_and_kept() {
    let server = common::server_with_config(json!({"EnableCustomEmoji": "true"})).await;
    on(&server, "GET", "emoji")
        .instead(json!([
            {"id": "e1", "name": "partyparrot", "creator_id": "u2", "update_at": 5}
        ]))
        .await;
    for (route, body) in [
        ("/api/v4/emoji/e1/image", &b"GIF89aparrot"[..]),
        ("/api/v4/teams/t1/image", &b"\x89PNGteam"[..]),
    ] {
        on(&server, "GET", route)
            .answer(ResponseTemplate::new(200).set_body_bytes(body.to_vec()))
            .await;
    }
    let dir = tempfile::tempdir().unwrap();
    let load = |picture, id: &str, version| Command::LoadPicture {
        picture,
        id: id.into(),
        version,
    };

    {
        let (sync, changes) = kept(dir.path());
        sync.send(connect(&server));
        // The emoji list reaches the app, so it can map names to ids.
        let emoji = wait_for!(changes, ChangeSet::CustomEmoji(emoji) if !emoji.is_empty() => emoji);
        assert_eq!(
            (emoji[0].id.as_str(), emoji[0].name.as_str()),
            ("e1", "partyparrot")
        );

        // No version: sync uses the emoji's stored update_at.
        for _ in 0..2 {
            sync.send(load(Picture::Emoji, "e1", None));
            let (id, version, image) = answer(&changes).await;
            assert_eq!((id.as_str(), version), ("e1", 5));
            assert_eq!(
                image.unwrap().1,
                "image/png",
                "an untyped answer is taken as PNG; GPUI sniffs the bytes"
            );
        }
        assert_eq!(
            times_asked(&server, "/emoji/e1/image").await,
            1,
            "the second ask came from the cache"
        );

        for _ in 0..2 {
            sync.send(load(Picture::TeamIcon, "t1", Some(30)));
            let (id, version, image) = answer(&changes).await;
            assert_eq!((id.as_str(), version), ("t1", 30));
            assert_eq!(&*image.unwrap().0, &b"\x89PNGteam"[..]);
        }
        assert_eq!(times_asked(&server, "/teams/t1/image").await, 1);
        // A new icon time is a new icon.
        sync.send(load(Picture::TeamIcon, "t1", Some(40)));
        assert_eq!(answer(&changes).await.1, 40);
        assert_eq!(times_asked(&server, "/teams/t1/image").await, 2);
        // A team that never set an icon asks the server nothing.
        sync.send(load(Picture::TeamIcon, "t2", Some(0)));
        assert_eq!(answer(&changes).await, ("t2".into(), 0, None));
        assert_eq!(times_asked(&server, "/teams/t2/image").await, 0);
    }

    // Offline, the kept pictures still show without a request.
    let (sync, changes) = kept(dir.path());
    sync.send(load(Picture::Emoji, "e1", None));
    assert!(answer(&changes).await.2.is_some());
    sync.send(load(Picture::TeamIcon, "t1", Some(40)));
    assert!(answer(&changes).await.2.is_some());
    assert_eq!(times_asked(&server, "/emoji/e1/image").await, 1);
    assert_eq!(times_asked(&server, "/teams/t1/image").await, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_image_without_a_preview_loads_the_file_itself() {
    let server = server().await;
    on(&server, "GET", "files/f1/preview")
        .answer(refused(
            400,
            "api.file.get_file_preview.no_preview.app_error",
            "File doesn't have a preview image.",
        ))
        .await;
    on(&server, "GET", "files/f1")
        .answer(
            ResponseTemplate::new(200)
                .insert_header("content-type", "image/png")
                .set_body_bytes(b"png".to_vec()),
        )
        .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Command::LoadImage {
        file_id: "f1".into(),
        size: ImageSize::Preview,
    });
    let (size, bytes) = wait_for!(changes, ChangeSet::Image { size, bytes, .. } => (size, bytes));
    assert_eq!((size, &*bytes), (ImageSize::Preview, &b"png"[..]));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_image_the_server_will_not_give_is_reported_missing() {
    let server = server().await;
    on(&server, "GET", "files/f1/preview")
        .answer(ResponseTemplate::new(404))
        .await;
    on(&server, "GET", "files/f1")
        .answer(ResponseTemplate::new(404))
        .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Command::LoadImage {
        file_id: "f1".into(),
        size: ImageSize::Preview,
    });
    let (file_id, size) = wait_for!(
        changes, ChangeSet::ImageMissing { file_id, size } => (file_id, size)
    );
    assert_eq!((file_id.as_str(), size), ("f1", ImageSize::Preview));
}

/// At launch the window asks for the images of the posts it has cached
/// before the account has loaded; they still come once it has.
#[tokio::test(flavor = "multi_thread")]
async fn an_image_asked_for_before_the_account_loads_still_comes() {
    let server = server_slow_account(std::time::Duration::from_millis(500)).await;
    on(&server, "GET", "files/f1/preview")
        .answer(
            ResponseTemplate::new(200)
                .insert_header("content-type", "image/png")
                .set_body_bytes(b"png".to_vec()),
        )
        .await;
    let (sync, changes) = spawned(&server);
    sync.send(Command::LoadImage {
        file_id: "f1".into(),
        size: ImageSize::Preview,
    });
    let (file_id, bytes) = wait_for!(
        changes, ChangeSet::Image { file_id, bytes, .. } => (file_id, bytes)
    );
    assert_eq!((file_id.as_str(), &*bytes), ("f1", &b"png"[..]));
}

/// The same for images from elsewhere, such as a webhook's picture.
#[tokio::test(flavor = "multi_thread")]
async fn an_outside_image_asked_for_before_the_account_loads_still_comes() {
    let server = server_slow_account(std::time::Duration::from_millis(500)).await;
    let outside = wiremock::MockServer::start().await;
    on(&outside, "GET", "/og.png")
        .answer(
            ResponseTemplate::new(200)
                .insert_header("content-type", "image/png")
                .set_body_bytes(b"png".to_vec()),
        )
        .await;
    let (sync, changes) = spawned(&server);
    let url = format!("{}/og.png", outside.uri());
    sync.send(Command::LoadRemoteImage { url: url.clone() });
    let answered = wait_for!(changes, ChangeSet::RemoteImage { url, .. } => url);
    assert_eq!(answered, url);
}

/// A partial file from a run that ended in the middle of a download does not
/// stop the next one.
#[tokio::test(flavor = "multi_thread")]
async fn a_download_cut_off_by_a_crash_starts_over() {
    use matty_sync::DownloadState;

    let server = server().await;
    on(&server, "GET", "files/f1")
        .answer(ResponseTemplate::new(200).set_body_bytes(b"notes".to_vec()))
        .await;
    let (sync, changes) = connected(&server).await;
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join(".f1.partial"), b"half of some notes").unwrap();
    sync.send(Command::Download {
        file_id: "f1".into(),
        folder: folder.path().to_path_buf(),
        name: "notes.txt".into(),
    });
    let state = wait_for!(
        changes,
        ChangeSet::Download { state: state @ (DownloadState::Done(_) | DownloadState::Failed(_)), .. }
            => state
    );
    let saved = folder.path().join("notes.txt");
    assert_eq!(state, DownloadState::Done(saved.clone()));
    assert_eq!(std::fs::read(saved).unwrap(), b"notes");
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
}
