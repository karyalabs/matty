//! Uploads with progress and cancellation, downloads, and the redirect rule
//! (#18), against mock servers.

use crate::common::{made, on};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use matty_api::{ApiError, Client, Contents, Fetched, Upload};
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use wiremock::matchers::{header, method, query_param};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

fn upload(contents: Contents) -> Upload {
    Upload {
        channel_id: "c1".into(),
        client_id: "local-1".into(),
        file_name: "photo.png".into(),
        contents,
    }
}

#[tokio::test]
async fn upload_reports_rising_progress_to_the_total() {
    let body: Vec<u8> = (0..5_000_000u32).map(|i| (i % 251) as u8).collect();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("on-disk.png");
    std::fs::write(&path, &body).unwrap();
    for contents in [Contents::Bytes(body.clone()), Contents::Path(path)] {
        uploads_whole(contents, &body).await;
    }
}

async fn uploads_whole(contents: Contents, body: &[u8]) {
    let server = MockServer::start().await;
    let received = Arc::new(Mutex::new(Vec::new()));
    let seen = received.clone();
    on(&server, "POST", "files")
        .once(move |request: &Request| {
            *seen.lock().unwrap() = request.body.clone();
            made(json!({
                "file_infos": [{ "id": "f1", "name": "photo.png", "size": 5_000_000 }]
            }))
        })
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let reports = Arc::new(Mutex::new(Vec::new()));
    let log = reports.clone();
    let uploaded = client
        .upload_file(
            upload(contents),
            Arc::new(move |sent, total| log.lock().unwrap().push((sent, total))),
        )
        .await
        .unwrap();
    assert_eq!(uploaded.file_infos[0].id, "f1");

    let reports = reports.lock().unwrap();
    assert!(reports.len() > 2, "{} reports", reports.len());
    assert!(reports.iter().all(|&(_, total)| total == 5_000_000));
    assert!(reports.windows(2).all(|w| w[0].0 <= w[1].0), "monotonic");
    assert_eq!(reports.first().unwrap().0, 0);
    assert_eq!(reports.last().unwrap().0, 5_000_000);

    // The channel comes before the file, and the file arrives whole.
    let sent = received.lock().unwrap();
    let text = String::from_utf8_lossy(&sent);
    let channel = text.find("name=\"channel_id\"").unwrap();
    let client_ids = text.find("name=\"client_ids\"").unwrap();
    let files = text.find("name=\"files\"; filename=\"photo.png\"").unwrap();
    assert!(channel < files && client_ids < files);
    assert!(sent.windows(body.len()).any(|w| w == body));
}

#[tokio::test]
async fn a_file_that_cannot_be_read_is_not_sent() {
    let server = MockServer::start().await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let folder = tempfile::tempdir().unwrap();
    for path in [folder.path().join("gone.png"), folder.path().to_owned()] {
        let refused = client
            .upload_file(upload(Contents::Path(path)), Arc::new(|_, _| {}))
            .await;
        assert!(
            matches!(refused, Err(ApiError::Unreadable(_))),
            "{refused:?}"
        );
    }
    assert!(server.received_requests().await.unwrap().is_empty());
}

/// As in some network folders, and in `/proc`.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_file_that_says_it_is_empty_arrives_whole() {
    let path = std::path::Path::new("/proc/version");
    assert_eq!(std::fs::metadata(path).unwrap().len(), 0);
    let body = std::fs::read(path).unwrap();
    let server = MockServer::start().await;
    on(&server, "POST", "files")
        .answer(made(json!({ "file_infos": [{ "id": "f1" }] })))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    client
        .upload_file(upload(Contents::Path(path.into())), Arc::new(|_, _| {}))
        .await
        .unwrap();
    let sent = &server.received_requests().await.unwrap()[0].body;
    assert!(sent.windows(body.len()).any(|w| w == body));
}

/// The file is read as it is sent: one cut short meanwhile fails, rather
/// than arriving in part or leaving the server waiting for the rest.
#[tokio::test]
async fn a_file_cut_short_while_it_uploads_fails() {
    let server = MockServer::start().await;
    on(&server, "POST", "files")
        .answer(made(json!({ "file_infos": [{ "id": "f1" }] })))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("log.txt");
    std::fs::write(&path, vec![7u8; 50_000_000]).unwrap();
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    let cut_short = client
        .upload_file(
            upload(Contents::Path(path)),
            Arc::new(move |sent, _| {
                if sent >= 1_000_000 {
                    file.set_len(1_000_000).unwrap();
                }
            }),
        )
        .await;
    assert!(
        matches!(cut_short, Err(ApiError::Network(_))),
        "{cut_short:?}"
    );
}

#[tokio::test]
async fn cancelling_an_upload_closes_the_connection_midway() {
    const SIZE: usize = 50_000_000;
    // A server that reads the request slowly, so the upload is mid-body.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (closed_tx, closed_rx) = tokio::sync::oneshot::channel();
    let cancel = Arc::new(tokio::sync::Notify::new());
    let cancelled_signal = cancel.clone();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buffer = vec![0u8; 1024 * 1024];
        // Read slowly until the client gives up, then drain what the kernel
        // buffered: the connection is closed when the read hits the end.
        let (mut draining, mut received) = (false, 0);
        loop {
            if !draining {
                tokio::select! {
                    () = cancelled_signal.notified() => draining = true,
                    () = tokio::time::sleep(Duration::from_millis(20)) => {}
                }
            }
            match socket
                .read(&mut buffer[..if draining { 1024 * 1024 } else { 16 * 1024 }])
                .await
            {
                Ok(0) | Err(_) => break,
                Ok(read) => received += read,
            }
        }
        let _ = closed_tx.send(received);
        let _ = socket.shutdown().await;
    });

    let client = Client::new(format!("http://{address}"))
        .unwrap()
        .with_token("t");
    let started = Arc::new(tokio::sync::Notify::new());
    let notify = started.clone();
    let task = tokio::spawn(async move {
        client
            .upload_file(
                upload(Contents::Bytes(vec![7u8; SIZE])),
                Arc::new(move |sent, _| {
                    if sent >= 1_000_000 {
                        notify.notify_one();
                    }
                }),
            )
            .await
    });
    started.notified().await;
    task.abort();
    cancel.notify_one();
    // Not how long it takes, which a busy machine decides, but that the rest
    // of the file is never sent.
    let received = tokio::time::timeout(Duration::from_secs(10), closed_rx)
        .await
        .expect("the server saw the connection close")
        .unwrap();
    assert!(received < SIZE / 2, "{received} bytes came");
}

#[tokio::test]
async fn downloads_return_bytes_and_content_type() {
    let server = MockServer::start().await;
    for (route, kind) in [
        ("/api/v4/files/f1", "application/pdf"),
        ("/api/v4/files/f1/thumbnail", "image/jpeg"),
        ("/api/v4/files/f1/preview", "image/jpeg"),
        ("/api/v4/emoji/e1/image", "image/png"),
        ("/api/v4/users/u1/image", "image/png"),
    ] {
        on(&server, "GET", route)
            .once(
                ResponseTemplate::new(200)
                    .insert_header("content-type", kind)
                    .insert_header("etag", "\"v1\"")
                    .set_body_bytes(route.as_bytes().to_vec()),
            )
            .await;
    }
    on(&server, "GET", "image")
        .and(query_param("url", "https://example.com/a b.png"))
        .once(
            ResponseTemplate::new(200)
                .insert_header("content-type", "image/png")
                .set_body_bytes(b"proxied".to_vec()),
        )
        .await;
    on(&server, "GET", "files/f1/link")
        .and(header("authorization", "Bearer t"))
        .answer(json!({ "link": "https://chat.example.com/files/f1/public?h=x" }))
        .await;
    on(&server, "GET", "files/f1/info")
        .and(header("authorization", "Bearer t"))
        .answer(json!({ "id": "f1", "name": "Plan.pdf", "size": 9 }))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");

    let expect = |fetched: Fetched, kind: &str, body: &[u8]| {
        let Fetched::Fresh {
            bytes,
            content_type,
            ..
        } = fetched
        else {
            panic!("not modified")
        };
        assert_eq!(content_type.as_deref(), Some(kind));
        assert_eq!(bytes, body);
    };
    expect(
        client.file("f1", None).await.unwrap(),
        "application/pdf",
        b"/api/v4/files/f1",
    );
    expect(
        client.file_thumbnail("f1", None).await.unwrap(),
        "image/jpeg",
        b"/api/v4/files/f1/thumbnail",
    );
    expect(
        client.file_preview("f1", None).await.unwrap(),
        "image/jpeg",
        b"/api/v4/files/f1/preview",
    );
    expect(
        client.emoji_image("e1", None).await.unwrap(),
        "image/png",
        b"/api/v4/emoji/e1/image",
    );
    expect(
        client.avatar("u1", None).await.unwrap(),
        "image/png",
        b"/api/v4/users/u1/image",
    );
    expect(
        client
            .proxied_image("https://example.com/a b.png")
            .await
            .unwrap(),
        "image/png",
        b"proxied",
    );
    assert!(client.file_link("f1").await.unwrap().ends_with("?h=x"));
    assert_eq!(client.file_info("f1").await.unwrap().name, "Plan.pdf");
}

#[tokio::test]
async fn redirects_stay_on_the_server() {
    let server = MockServer::start().await;
    let elsewhere = MockServer::start().await;
    on(&server, "GET", "files/moved")
        .answer(ResponseTemplate::new(302).insert_header("location", "/api/v4/files/here"))
        .await;
    on(&server, "GET", "files/here")
        .answer(ResponseTemplate::new(200).set_body_bytes(b"same host".to_vec()))
        .await;
    // Another port on the same machine is another server.
    let outside = format!("{}/secret.png", elsewhere.uri());
    on(&server, "GET", "image")
        .answer(ResponseTemplate::new(302).insert_header("location", outside.as_str()))
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&elsewhere)
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");

    let Fetched::Fresh { bytes, .. } = client.file("moved", None).await.unwrap() else {
        panic!("not modified")
    };
    assert_eq!(bytes, b"same host"[..]);
    let error = client
        .proxied_image("https://example.com/x.png")
        .await
        .unwrap_err();
    assert_eq!(error, ApiError::Redirected { location: outside });
}

#[tokio::test]
async fn an_outside_image_goes_without_the_session_token() {
    let outside = MockServer::start().await;
    on(&outside, "GET", "/a.png")
        .answer(
            ResponseTemplate::new(200)
                .insert_header("content-type", "image/png")
                .set_body_bytes(b"png".to_vec()),
        )
        .await;
    on(&outside, "GET", "/page")
        .answer(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/html")
                .set_body_string("<html>"),
        )
        .await;
    // On this computer too, as pictures may come from there then.
    let client = Client::new("http://127.0.0.1:1")
        .unwrap()
        .with_token("secret");

    let Fetched::Fresh {
        bytes,
        content_type,
        ..
    } = client
        .outside_image(&format!("{}/a.png", outside.uri()))
        .await
        .unwrap()
    else {
        panic!("not modified")
    };
    assert_eq!(
        (&bytes[..], content_type.as_deref()),
        (&b"png"[..], Some("image/png"))
    );
    let requests = outside.received_requests().await.unwrap();
    assert!(
        requests
            .iter()
            .all(|r| !r.headers.contains_key("authorization"))
    );

    // An S3 object stored without a type, like Figma's previews (#756),
    // comes back for the app to sniff.
    on(&outside, "GET", "/thumbnail")
        .answer(
            ResponseTemplate::new(200)
                .insert_header("content-type", "binary/octet-stream")
                .set_body_bytes(b"\x89PNG".to_vec()),
        )
        .await;
    let untyped = client
        .outside_image(&format!("{}/thumbnail", outside.uri()))
        .await;
    assert!(
        matches!(&untyped, Ok(Fetched::Fresh { bytes, .. }) if bytes.starts_with(b"\x89PNG")),
        "{untyped:?}"
    );

    // A preview that redirects to another host (Figma's to S3, #756) is
    // followed there.
    let elsewhere = MockServer::start().await;
    on(&elsewhere, "GET", "/file/k/thumbnail")
        .answer(
            ResponseTemplate::new(302)
                .insert_header("location", format!("{}/thumbnail", outside.uri())),
        )
        .await;
    let redirected = client
        .outside_image(&format!("{}/file/k/thumbnail", elsewhere.uri()))
        .await;
    assert!(
        matches!(&redirected, Ok(Fetched::Fresh { bytes, .. }) if bytes.starts_with(b"\x89PNG")),
        "{redirected:?}"
    );

    let page = client
        .outside_image(&format!("{}/page", outside.uri()))
        .await;
    assert!(matches!(page, Err(ApiError::Decode(_))), "{page:?}");
    let script = client.outside_image("javascript:alert(1)").await;
    assert!(matches!(script, Err(ApiError::InvalidUrl(_))), "{script:?}");
}

/// An image a message links on the user's own server may need the session,
/// as a file does; one anywhere else never gets it.
#[tokio::test]
async fn an_image_on_the_server_itself_is_asked_for_with_the_session() {
    let server = MockServer::start().await;
    let png = || {
        ResponseTemplate::new(200)
            .insert_header("content-type", "image/png")
            .set_body_bytes(b"png".to_vec())
    };
    on(&server, "GET", "files/f1?download=0")
        .and(header("authorization", "Bearer secret"))
        .answer(png())
        .await;
    on(&server, "GET", "users/me")
        .answer(json!({"id": "me"}))
        .await;
    on(&server, "GET", "/static/logo.png").answer(png()).await;
    let client = Client::new(server.uri()).unwrap().with_token("secret");
    for proxy in [true, false] {
        let url = format!("{}/api/v4/files/f1?download=0", server.uri());
        let image = client.remote_image(&url, proxy).await;
        assert!(
            matches!(&image, Ok(Fetched::Fresh { bytes, .. }) if &bytes[..] == b"png"),
            "{image:?}"
        );
    }
    // Only an image's own address gets the session, up to the usual size.
    let get = |path: &str| {
        let url = format!("{}/api/v4/{path}", server.uri());
        let client = client.clone();
        async move { client.remote_image(&url, false).await }
    };
    let page = get("users/me").await;
    assert!(matches!(page, Err(ApiError::Decode(_))), "{page:?}");
    on(&server, "GET", "files/big")
        .answer(
            ResponseTemplate::new(200)
                .insert_header("content-type", "image/png")
                .set_body_bytes(vec![0; 21 * 1024 * 1024]),
        )
        .await;
    let big = get("files/big").await;
    assert!(matches!(big, Err(ApiError::Decode(_))), "{big:?}");

    // A path that names another host stays a path on this one.
    let outside = MockServer::start().await;
    on(&outside, "GET", "/a.png").answer(png()).await;
    let odd = format!("{}/api/v4/{}/a.png", server.uri(), outside.uri());
    assert!(client.remote_image(&odd, false).await.is_err());
    let logo = format!("{}/static/logo.png", server.uri());
    client.remote_image(&logo, false).await.unwrap();
    assert!(outside.received_requests().await.unwrap().is_empty());
    let requests = server.received_requests().await.unwrap();
    let logo = requests.last().unwrap();
    assert!(!logo.headers.contains_key("authorization"));
}

#[tokio::test]
async fn a_public_image_is_never_from_this_network() {
    let picture = || {
        ResponseTemplate::new(200)
            .insert_header("content-type", "image/png")
            .set_body_bytes(b"png".to_vec())
    };
    let near = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(picture())
        .expect(0)
        .mount(&near)
        .await;
    let server = MockServer::start().await;
    on(&server, "GET", "/own.png").answer(picture()).await;
    let to = |url: String| ResponseTemplate::new(302).insert_header("location", url);
    on(&server, "GET", "/moved.png")
        .answer(to(format!("{}/a.png", near.uri())))
        .await;
    let client = Client::new(server.uri()).unwrap();

    // The user chose their server, wherever it is.
    let own = client
        .public_image(&format!("{}/own.png", server.uri()))
        .await;
    assert!(matches!(own, Ok(Fetched::Fresh { .. })), "{own:?}");

    let port = near.address().port();
    for url in [
        format!("{}/a.png", near.uri()),
        format!("http://localhost:{port}/a.png"),
        format!("{}/moved.png", server.uri()),
    ] {
        let refused = client.public_image(&url).await;
        assert!(refused.is_err(), "{url}: {refused:?}");
    }
}

#[tokio::test]
async fn a_gzipped_outside_image_is_held_to_the_cap_as_it_inflates() {
    use std::io::Write as _;
    // About 21 KB on the wire, 21 MiB once inflated: over the 20 MiB cap.
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gz.write_all(&vec![0u8; 21 * 1024 * 1024]).unwrap();
    let body = gz.finish().unwrap();
    let outside = MockServer::start().await;
    on(&outside, "GET", "/bomb.png")
        .answer(
            ResponseTemplate::new(200)
                .insert_header("content-type", "image/png")
                .insert_header("content-encoding", "gzip")
                .set_body_bytes(body),
        )
        .await;
    let client = Client::new("http://127.0.0.1:1").unwrap();

    let bomb = client
        .outside_image(&format!("{}/bomb.png", outside.uri()))
        .await;

    assert!(matches!(bomb, Err(ApiError::Decode(_))), "{bomb:?}");
}

/// A message can name any address, and phones and computers reach ones that its
/// writer cannot: routers, printers, what else runs on the same computer.
#[tokio::test]
async fn an_outside_image_is_not_taken_from_a_private_network() {
    let inside = MockServer::start().await;
    on(&inside, "GET", "/a.png")
        .answer(ResponseTemplate::new(200).set_body_bytes(b"png".to_vec()))
        .await;
    let port = inside.address().port();
    let named = format!("http://localhost:{port}/a.png");
    let client = Client::new("https://chat.example.com").unwrap();
    for url in [
        format!("http://127.0.0.1:{port}/a.png"),
        format!("http://2130706433:{port}/a.png"),
        format!("http://[::ffff:127.0.0.1]:{port}/a.png"),
        named.clone(),
    ] {
        let taken = client.outside_image(&url).await;
        assert!(taken.is_err(), "{url}: {taken:?}");
    }

    // Many servers are on one themselves, and theirs are taken. What they
    // redirect to is held to the same.
    let client = Client::new("http://127.0.0.1:1").unwrap();
    let own = format!("{}/a.png", inside.uri());
    assert!(client.outside_image(&own).await.is_ok());
    for (from, to) in [
        ("/name", named),
        ("/address", format!("http://127.0.0.2:{port}/a.png")),
    ] {
        on(&inside, "GET", from)
            .answer(ResponseTemplate::new(302).insert_header("location", to))
            .await;
        let taken = client
            .outside_image(&format!("{}{from}", inside.uri()))
            .await;
        assert!(taken.is_err(), "{from}: {taken:?}");
    }
    let seen = inside.received_requests().await.unwrap();
    let seen: Vec<_> = seen.iter().map(|request| request.url.path()).collect();
    assert_eq!(seen, ["/a.png", "/name", "/address"]);
}

#[tokio::test]
async fn a_download_streams_the_servers_bytes_with_rising_progress() {
    let server = MockServer::start().await;
    let body: Vec<u8> = (0..3_000_000u32).map(|i| (i % 253) as u8).collect();
    on(&server, "GET", "files/f1")
        .and(header("authorization", "Bearer t"))
        .once(ResponseTemplate::new(200).set_body_bytes(body.clone()))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let mut written = Vec::new();
    let mut reports = Vec::new();
    let received = client
        .download_file("f1", |chunk, received, total| {
            written.extend_from_slice(chunk);
            reports.push((received, total));
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(received, 3_000_000);
    assert!(written == body, "the bytes arrive whole and in order");
    assert!(reports.iter().all(|&(_, total)| total == Some(3_000_000)));
    assert!(reports.windows(2).all(|w| w[0].0 < w[1].0), "monotonic");
    assert_eq!(reports.last().unwrap().0, 3_000_000);
}

#[tokio::test]
async fn a_download_stops_when_the_file_cannot_be_written() {
    let server = MockServer::start().await;
    on(&server, "GET", "files/f1")
        .answer(ResponseTemplate::new(200).set_body_bytes(vec![7u8; 1024]))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let error = client
        .download_file("f1", |_, _, _| Err(std::io::Error::other("disk full")))
        .await
        .unwrap_err();
    assert_eq!(error, ApiError::Io("disk full".into()));
}

/// A fetch into memory stops at its cap, whatever the server said: a
/// body longer than it reports, or no length at all.
#[tokio::test]
async fn a_capped_fetch_stops_past_its_cap() {
    let server = MockServer::start().await;
    on(&server, "GET", "/api/v4/files/big")
        .answer(ResponseTemplate::new(200).set_body_bytes(vec![7u8; 4096]))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let capped = client.get_bytes_capped("files/big", &[], None, 1024).await;
    assert!(matches!(capped, Err(ApiError::Decode(_))), "{capped:?}");
    let whole = client.get_bytes_capped("files/big", &[], None, 4096).await;
    assert!(matches!(whole, Ok(Fetched::Fresh { bytes, .. }) if bytes.len() == 4096));
}
