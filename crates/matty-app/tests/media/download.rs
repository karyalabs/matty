#[path = "../../../matty-sync/tests/common/mod.rs"]
pub(super) mod common;

use matty_sync::{ChangeSet, Command, DownloadState};
use std::path::{Path, PathBuf};

use wiremock::{
    Mock, ResponseTemplate,
    matchers::{header, method, path},
};

pub(super) async fn saved_attachment(folder: &Path, name: &str, bytes: Vec<u8>) -> PathBuf {
    let server = common::server().await;
    Mock::given(method("GET"))
        .and(path("/api/v4/files/movie"))
        .and(header("authorization", "Bearer token"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes))
        .expect(1)
        .mount(&server)
        .await;
    let (sync, changes) = common::connected(&server).await;
    download(&sync, &changes, "movie", folder, name).await
}

pub(super) async fn download(
    sync: &matty_sync::SyncHandle,
    changes: &async_channel::Receiver<ChangeSet>,
    id: &str,
    folder: &Path,
    name: &str,
) -> PathBuf {
    sync.send(Command::Download {
        file_id: id.into(),
        folder: folder.to_owned(),
        name: name.into(),
    });
    let result = common::next(changes, |change| {
        matches!(change, ChangeSet::Download { file_id, state }
            if file_id == id && !matches!(state, DownloadState::Progress { .. }))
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
