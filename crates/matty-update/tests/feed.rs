//! The updater against a local stand-in for GitHub Releases.

#![allow(clippy::unwrap_used)]

use aws_lc_rs::digest;
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use matty_update::{Channel, UpdateError, Updater, Version};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const ARCHIVE: &[u8] = b"PK not really a zip";

struct Feed {
    server: MockServer,
    key: Ed25519KeyPair,
}

impl Feed {
    async fn start() -> Self {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        Self {
            server: MockServer::start().await,
            key: Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap(),
        }
    }

    fn public_key(&self) -> String {
        BASE64.encode(self.key.public_key().as_ref())
    }

    fn manifest(&self, version: &str) -> String {
        let sha: String = digest::digest(&digest::SHA256, ARCHIVE)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        serde_json::json!({
            "version": version,
            "platforms": {
                "macos-universal": {
                    "url": format!("{}/download/Matty.zip", self.server.uri()),
                    "sha256": sha,
                    "size": ARCHIVE.len(),
                }
            }
        })
        .to_string()
    }

    /// Serves one release tagged `v{version}` whose manifest is `manifest`
    /// and whose signature covers `signed`.
    async fn release(&self, version: &str, prerelease: bool, manifest: &str, signed: &str) {
        let base = self.server.uri();
        let list = serde_json::json!([{
            "tag_name": format!("v{version}"),
            "draft": false,
            "prerelease": prerelease,
            "assets": [
                {"name": "matty-update.json", "browser_download_url": format!("{base}/download/manifest")},
                {"name": "matty-update.json.sig", "browser_download_url": format!("{base}/download/sig")},
            ]
        }]);
        Mock::given(method("GET"))
            .and(path("/repos/karyalabs/matty/releases"))
            .respond_with(ResponseTemplate::new(200).set_body_json(list))
            .mount(&self.server)
            .await;
        Mock::given(path("/download/manifest"))
            .respond_with(ResponseTemplate::new(200).set_body_string(manifest.to_owned()))
            .mount(&self.server)
            .await;
        let signature = BASE64.encode(self.key.sign(signed.as_bytes()).as_ref());
        Mock::given(path("/download/sig"))
            .respond_with(ResponseTemplate::new(200).set_body_string(signature + "\n"))
            .mount(&self.server)
            .await;
    }

    fn updater(&self, current: &str) -> Updater {
        Updater::new(
            &self.server.uri(),
            "karyalabs/matty",
            &self.public_key(),
            current,
            "macos-universal",
        )
        .unwrap()
    }
}

#[tokio::test]
async fn an_alpha_finds_downloads_and_checks_the_next_beta() {
    let feed = Feed::start().await;
    let manifest = feed.manifest("0.1.0-alpha.2");
    feed.release("0.1.0-alpha.2", true, &manifest, &manifest)
        .await;
    Mock::given(path("/download/Matty.zip"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(ARCHIVE))
        .mount(&feed.server)
        .await;
    let updater = feed.updater("0.1.0-alpha.1");

    let update = updater.check(Channel::Beta).await.unwrap().unwrap();
    assert_eq!(update.version, Version::parse("0.1.0-alpha.2").unwrap());
    // Stable never sees a pre-release.
    assert_eq!(updater.check(Channel::Stable).await.unwrap(), None);

    let dir = tempfile::tempdir().unwrap();
    let file = updater.download(&update, dir.path()).await.unwrap();
    assert_eq!(std::fs::read(file).unwrap(), ARCHIVE);
}

#[tokio::test]
async fn a_tampered_manifest_from_the_feed_is_rejected() {
    let feed = Feed::start().await;
    let signed = feed.manifest("0.1.0-alpha.2");
    let served = signed.replace("/download/Matty.zip", "/download/Evil.zip");
    feed.release("0.1.0-alpha.2", true, &served, &signed).await;
    let error = feed
        .updater("0.1.0-alpha.1")
        .check(Channel::Beta)
        .await
        .unwrap_err();
    assert!(matches!(error, UpdateError::BadSignature), "{error:?}");
}

#[tokio::test]
async fn a_download_that_does_not_match_is_deleted() {
    let feed = Feed::start().await;
    let manifest = feed.manifest("0.2.0");
    feed.release("0.2.0", false, &manifest, &manifest).await;
    Mock::given(path("/download/Matty.zip"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"PK not really a zjp".as_slice()))
        .mount(&feed.server)
        .await;
    let updater = feed.updater("0.1.0");
    let update = updater.check(Channel::Stable).await.unwrap().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let error = updater.download(&update, dir.path()).await.unwrap_err();
    assert!(matches!(error, UpdateError::Checksum), "{error:?}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// What an update put off with "Later" left in its folder, and how many
/// downloads the next start then needs.
async fn downloads_with(kept: impl FnOnce(&std::path::Path)) -> (usize, tempfile::TempDir) {
    let feed = Feed::start().await;
    let manifest = feed.manifest("0.2.0");
    feed.release("0.2.0", false, &manifest, &manifest).await;
    Mock::given(path("/download/Matty.zip"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(ARCHIVE))
        .mount(&feed.server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    kept(dir.path());
    let updater = feed.updater("0.1.0");
    let update = updater.check(Channel::Stable).await.unwrap().unwrap();
    let file = updater.download(&update, dir.path()).await.unwrap();
    assert_eq!(std::fs::read(file).unwrap(), ARCHIVE);
    let requests = feed.server.received_requests().await.unwrap();
    let downloads = requests
        .iter()
        .filter(|request| request.url.path() == "/download/Matty.zip")
        .count();
    (downloads, dir)
}

#[tokio::test]
async fn an_update_put_off_is_downloaded_once() {
    let (downloads, dir) = downloads_with(|_| ()).await;
    assert_eq!(downloads, 1, "a first download");
    let kept = std::fs::read(dir.path().join("Matty-0.2.0.zip")).unwrap();
    let (downloads, _dir) =
        downloads_with(|dir| std::fs::write(dir.join("Matty-0.2.0.zip"), kept).unwrap()).await;
    assert_eq!(downloads, 0, "the next start has it");
}

#[tokio::test]
async fn a_kept_update_that_is_not_the_signed_one_is_downloaded_again() {
    let mut tampered = ARCHIVE.to_vec();
    tampered[10] ^= 1;
    let longer = [ARCHIVE, b"more"].concat();
    for (what, name, bytes) in [
        ("one bit changed", "Matty-0.2.0.zip", tampered.as_slice()),
        ("cut short", "Matty-0.2.0.zip", &ARCHIVE[..10]),
        ("empty", "Matty-0.2.0.zip", b""),
        ("longer", "Matty-0.2.0.zip", &longer),
        ("half written", "Matty-0.2.0.zip.part", &ARCHIVE[..10]),
        ("whole but not checked", "Matty-0.2.0.zip.part", ARCHIVE),
        ("another version", "Matty-0.1.9.zip", ARCHIVE),
    ] {
        let (downloads, dir) =
            downloads_with(|dir| std::fs::write(dir.join(name), bytes).unwrap()).await;
        assert_eq!(downloads, 1, "{what}");
        assert!(!dir.path().join("Matty-0.2.0.zip.part").exists(), "{what}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn other_users_cannot_reach_a_kept_update() {
    use std::os::unix::fs::PermissionsExt as _;
    let open = std::fs::Permissions::from_mode(0o777);
    let (_, dir) = downloads_with(|dir| std::fs::set_permissions(dir, open).unwrap()).await;
    let mode = std::fs::metadata(dir.path()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[tokio::test]
async fn stable_update_behind_a_full_page_of_prereleases() {
    let feed = Feed::start().await;
    let manifest = feed.manifest("1.0.1");
    feed.release("1.0.1", false, &manifest, &manifest).await;
    let betas: Vec<_> = (1..=30)
        .map(|n| serde_json::json!({"tag_name": format!("v1.1.0-beta.{n}"), "prerelease": true}))
        .collect();
    Mock::given(path("/repos/karyalabs/matty/releases"))
        .respond_with(ResponseTemplate::new(200).set_body_json(betas))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&feed.server)
        .await;

    let update = feed
        .updater("1.0.0")
        .check(Channel::Stable)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(update.version, Version::parse("1.0.1").unwrap());
    let requests = feed.server.received_requests().await.unwrap();
    assert!(
        requests[1]
            .url
            .query_pairs()
            .any(|(key, value)| key == "page" && value == "2")
    );
}
