//! Desktop playback contract for Mattermost attachments (#1987).
#![cfg(not(target_family = "wasm"))]
#![allow(clippy::unwrap_used)]

#[path = "media/download.rs"]
mod download;

use download::saved_attachment;
use gpui_av_platform::Source;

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
