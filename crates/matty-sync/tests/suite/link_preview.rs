//! The link preview while composing asks the server once per link (#188).
#![allow(clippy::unwrap_used)]

use crate::common::{self, connected, next, ok, on, server, spawned};
use matty_sync::{ChangeSet, Command};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn a_link_is_asked_about_once() {
    let server = server().await;
    on("POST", "/api/v4/opengraph")
        .respond_with(ok(json!({
            "type": "website",
            "url": "https://github.com/karyalabs/matty",
            "title": "karyalabs/matty",
            "description": "A native Mattermost client",
            "site_name": "GitHub",
        })))
        .expect(1)
        .mount(&server)
        .await;
    let (sync, changes) = connected(&server).await;
    let url = "https://github.com/karyalabs/matty".to_owned();

    for _ in 0..3 {
        sync.send(Command::LoadLinkPreview { url: url.clone() });
        let ChangeSet::LinkPreview {
            url: answered,
            graph,
        } = next(&changes, |c| matches!(c, ChangeSet::LinkPreview { .. })).await
        else {
            unreachable!()
        };
        assert_eq!(answered, url);
        let graph = graph.unwrap();
        assert_eq!(graph.title, "karyalabs/matty");
        assert_eq!(graph.site_name, "GitHub");
    }
    // The mock's expect(1) checks there was one request when it drops.
}

#[tokio::test(flavor = "multi_thread")]
async fn previews_follow_the_servers_setting() {
    for (setting, shown) in [("true", true), ("false", false)] {
        let server = common::server_with_config(json!({"EnableLinkPreviews": setting})).await;
        let (_sync, changes) = spawned(&server);
        next(
            &changes,
            |c| matches!(c, ChangeSet::LinkPreviews(on) if *on == shown),
        )
        .await;
    }
}
