//! The HTTP core against a mock server and a self-signed TLS listener.

use crate::common::{ok, on, refused, request, written};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use matty_api::{ApiError, Client, ProbeError, Sleeper};
use serde_json::{Value, json};
use wiremock::matchers::{header, method};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Records requested waits and returns at once.
#[derive(Clone, Default)]
struct FakeClock(Arc<Mutex<Vec<Duration>>>);

impl Sleeper for FakeClock {
    fn sleep(
        &self,
        duration: Duration,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        self.0.lock().unwrap().push(duration);
        Box::pin(async {})
    }
}

/// Only a refused session calls the hook: a 401 for another reason (a wrong
/// password) does not sign the user out.
#[tokio::test]
async fn a_refused_session_calls_the_expiry_hook() {
    let server = MockServer::start().await;
    let refused = |id: &str| refused(401, id, "no");
    on(&server, "GET", "users/me")
        .answer(refused("api.context.session_expired.app_error"))
        .await;
    on(&server, "PUT", "users/me/password")
        .answer(refused("api.user.check_user_password.invalid.app_error"))
        .await;
    let calls = Arc::new(Mutex::new(0));
    let client = Client::new(server.uri())
        .unwrap()
        .with_token("t")
        .on_session_expired({
            let calls = calls.clone();
            move || *calls.lock().unwrap() += 1
        });
    client
        .put::<Value, Value>("users/me/password", &json!({}))
        .await
        .unwrap_err();
    assert_eq!(*calls.lock().unwrap(), 0);
    client.get::<Value>("users/me").await.unwrap_err();
    assert_eq!(*calls.lock().unwrap(), 1);
}

#[tokio::test]
async fn sends_the_token_and_user_agent() {
    let server = MockServer::start().await;
    on(&server, "GET", "users/me")
        .and(header("authorization", "Bearer tok"))
        .and(header("user-agent", matty_api::USER_AGENT))
        .answer(json!({"id": "u1"}))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("tok");
    let me: Value = client.get("users/me").await.unwrap();
    assert_eq!(me["id"], "u1");
}

#[cfg(not(target_family = "wasm"))]
/// A proxy in front of the server lets nothing through without its secret,
/// which must reach no other host.
#[tokio::test]
async fn the_preauth_secret_goes_with_every_request_to_the_server_only() {
    const NAME: &str = "x-mattermost-preauth-secret";
    let png = || {
        ResponseTemplate::new(200)
            .insert_header("content-type", "image/png")
            .set_body_bytes(b"png".to_vec())
    };
    let (server, outside) = (MockServer::start().await, MockServer::start().await);
    on(&outside, "GET", "/a.png").answer(png()).await;
    on(&server, "GET", "/logo.png").answer(png()).await;
    on(&server, "GET", "/moved.png")
        .answer(
            ResponseTemplate::new(302)
                .insert_header("location", format!("{}/a.png", outside.uri())),
        )
        .await;
    on(&server, "GET", "users/me")
        .and(header(NAME, "open sesame"))
        .answer(json!({"id": "me"}))
        .await;
    on(&server, "POST", "users/me/image")
        .and(header(NAME, "open sesame"))
        .answer(json!({}))
        .await;
    let client = Client::new(server.uri())
        .unwrap()
        .with_preauth_secret(" open sesame\n")
        .with_token("t");
    client.get::<Value>("users/me").await.unwrap();
    client
        .set_profile_image("me", b"png".to_vec(), "a.png".into())
        .await
        .unwrap();
    for path in ["logo.png", "moved.png"] {
        let url = format!("{}/{path}", server.uri());
        client.outside_image(&url).await.unwrap();
    }
    let sent = server.received_requests().await.unwrap();
    assert_eq!(sent.len(), 4);
    assert!(sent.iter().all(|r| r.headers[NAME] == "open sesame"));
    let sent = outside.received_requests().await.unwrap();
    assert_eq!(sent.len(), 1);
    assert!(!sent[0].headers.contains_key(NAME));
}

/// A missing or wrong secret has an error of its own, and an empty one is
/// none.
#[tokio::test]
async fn a_proxy_that_wants_a_secret_is_told_from_a_refusal() {
    let server = MockServer::start().await;
    on(&server, "GET", "system/ping")
        .answer(ResponseTemplate::new(403).insert_header("x-reject-reason", "pre-auth"))
        .await;
    on(&server, "GET", "users/me")
        .answer(refused(403, "api.context.permissions.app_error", "no"))
        .await;
    let client = Client::new(server.uri()).unwrap().with_preauth_secret("");
    let asked = |path: &'static str| {
        let client = client.clone();
        async move { client.get::<Value>(path).await.unwrap_err() }
    };
    assert_eq!(asked("system/ping").await, ApiError::PreauthRequired);
    assert!(asked("users/me").await.is_forbidden());
    let sent = server.received_requests().await.unwrap();
    assert!(!sent[0].headers.contains_key("x-mattermost-preauth-secret"));
}

#[tokio::test]
async fn decodes_gzip_responses() {
    // gzip.compress(b'{"id":"gz1","ok":true}', mtime=0)
    const BODY: &[u8] = &[
        31, 139, 8, 0, 0, 0, 0, 0, 2, 3, 171, 86, 202, 76, 81, 178, 82, 74, 175, 50, 84, 210, 81,
        202, 207, 86, 178, 42, 41, 42, 77, 173, 5, 0, 53, 226, 227, 116, 22, 0, 0, 0,
    ];
    let server = MockServer::start().await;
    on(&server, "GET", "users/me")
        .answer(
            ResponseTemplate::new(200)
                .insert_header("content-encoding", "gzip")
                .set_body_raw(BODY.to_vec(), "application/json"),
        )
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("tok");
    let me: Value = client.get("users/me").await.unwrap();
    assert_eq!(me["id"], "gz1");
    assert_eq!(me["ok"], true);
}

#[tokio::test]
async fn retries_once_after_a_429() {
    let server = MockServer::start().await;
    request("GET", "system/ping")
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("X-RateLimit-Remaining", "0")
                .insert_header("X-RateLimit-Reset", "2"),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    on(&server, "GET", "system/ping")
        .answer(json!({"status": "OK"}))
        .await;
    let clock = FakeClock::default();
    let client = Client::new(server.uri())
        .unwrap()
        .with_sleeper(clock.clone());
    let ping: Value = client.get("system/ping").await.unwrap();
    assert_eq!(ping["status"], "OK");
    assert_eq!(*clock.0.lock().unwrap(), vec![Duration::from_secs(2)]);
}

#[tokio::test]
async fn gives_up_after_three_429s() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429))
        .expect(3)
        .mount(&server)
        .await;
    let clock = FakeClock::default();
    let client = Client::new(server.uri())
        .unwrap()
        .with_sleeper(clock.clone());
    let error = client.get::<Value>("system/ping").await.unwrap_err();
    assert_eq!(error, ApiError::RateLimited);
    assert_eq!(
        *clock.0.lock().unwrap(),
        vec![Duration::from_secs(1), Duration::from_secs(2)]
    );
}

/// A server on `localhost` with a certificate no one vouches for.
pub(super) async fn self_signed_server() -> u16 {
    use tokio_rustls::rustls::{self, pki_types::PrivateKeyDer};

    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.cert.der().clone()],
            PrivateKeyDer::Pkcs8(cert.signing_key.serialize_der().into()),
        )
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let _ = acceptor.accept(stream).await;
        }
    });
    port
}

#[tokio::test]
async fn a_self_signed_certificate_is_a_tls_error() {
    let port = self_signed_server().await;
    let client = Client::new(format!("https://localhost:{port}")).unwrap();
    let error = client.get::<Value>("system/ping").await.unwrap_err();
    let ApiError::Tls(message) = &error else {
        panic!("expected a TLS error, got {error:?}");
    };
    assert!(message.contains("certificate"), "{message}");
}

/// Mounts a server whose ping answers `ping` and whose config and license
/// are the team fixtures.
async fn probed(ping: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    on(&server, "GET", "system/ping").answer(ping).await;
    on(&server, "GET", "config/client?format=old")
        .answer(ok(written::<Value>("config_client_team")))
        .await;
    on(&server, "GET", "license/client?format=old")
        .answer(ok(written::<Value>("license_client_unlicensed")))
        .await;
    server
}

async fn probe_error(server: &MockServer) -> ProbeError {
    let client = Client::new(server.uri()).unwrap();
    client.probe().await.unwrap_err()
}

#[tokio::test]
async fn a_probe_pings_then_reads_the_config() {
    let healthy = ok(json!({"status": "OK"}));
    let server = probed(healthy).await;
    let caps = Client::new(server.uri()).unwrap().probe().await.unwrap();
    assert_eq!(caps.version, matty_api::Version::new(10, 5, 0));

    // A web page where the ping should be is not Mattermost.
    let page =
        ResponseTemplate::new(200).set_body_raw("<!doctype html><title>Hi</title>", "text/html");
    let server = probed(page).await;
    let error = probe_error(&server).await;
    assert!(
        matches!(error, ProbeError::Ping(ApiError::Decode(_))),
        "{error:?}"
    );

    let missing = ResponseTemplate::new(404);
    let server = probed(missing).await;
    let error = probe_error(&server).await;
    assert!(
        matches!(
            error,
            ProbeError::Ping(ApiError::Server { status: 404, .. })
        ),
        "{error:?}"
    );

    let unhealthy = ok(json!({"status": "UNHEALTHY"}));
    let server = probed(unhealthy).await;
    let error = probe_error(&server).await;
    assert!(
        matches!(error, ProbeError::Unhealthy(ref s) if s == "UNHEALTHY"),
        "{error:?}"
    );
}

/// The address bar of someone signed out holds `/login`, where the web app
/// answers the ping with its page.
#[tokio::test]
async fn a_page_of_the_web_app_leads_to_its_server() {
    let server = probed(ok(json!({"status": "OK"}))).await;
    wiremock::Mock::given(wiremock::matchers::path_regex("^/(login|dev/drafts)/"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("<!doctype html>", "text/html"))
        .mount(&server)
        .await;
    for page in ["", "/login", "/dev/drafts"] {
        let found = Client::find_server(&format!("{}{page}", server.uri()), None).await;
        assert_eq!(
            found.map(|found| found.url).unwrap(),
            server.uri(),
            "{page}"
        );
    }
    // Nothing above it is Mattermost either: the first answer counts.
    let other = MockServer::start().await;
    let error = Client::find_server(&format!("{}/login", other.uri()), None).await;
    assert!(matches!(
        error.err(),
        Some(ProbeError::Ping(ApiError::Server { status: 404, .. }))
    ));
}

#[tokio::test]
async fn a_server_without_https_is_used_only_on_this_computer() {
    let server = probed(ok(json!({"status": "OK"}))).await;
    let port = server.address().port();
    let found = Client::find_server(&format!("https://localhost:{port}"), None).await;
    assert_eq!(
        found.map(|found| found.url).unwrap(),
        format!("http://localhost:{port}")
    );

    // A name for the network's side of this computer, if it has one.
    let Some(ip) = network_address() else { return };
    let server = {
        let listener = std::net::TcpListener::bind((ip, 0)).unwrap();
        MockServer::builder().listener(listener).start().await
    };
    on(&server, "GET", "system/ping")
        .answer(json!({"status": "OK"}))
        .await;
    on(&server, "GET", "config/client")
        .answer(ok(written::<Value>("config_client_team")))
        .await;
    on(&server, "GET", "license/client")
        .answer(ok(written::<Value>("license_client_unlicensed")))
        .await;
    let typed = server.uri().replace("http://", "https://");
    let error = Client::find_server(&typed, Some("open sesame")).await;
    let Some(ProbeError::Plain(url)) = error.err() else {
        panic!("a server on plain http has to be reported");
    };
    assert_eq!(url, server.uri());
    // The secret waits until the person has chosen http.
    for request in server.received_requests().await.unwrap() {
        assert!(!format!("{:?}", request.headers).contains("open sesame"));
    }
}

/// The address other computers reach this one at. Nothing is sent.
fn network_address() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

/// A certificate no one vouches for may be someone in between: http would
/// hand them the password.
#[tokio::test]
async fn a_wrong_certificate_never_leads_to_http() {
    // One port that answers both: TLS with the bad certificate, and plain
    // http with a real server.
    let tls = self_signed_server().await;
    let plain = probed(ok(json!({"status": "OK"}))).await.address().port();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut from, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut first = [0];
                let _ = from.peek(&mut first).await;
                let to = if first[0] == 0x16 { tls } else { plain };
                let mut to = tokio::net::TcpStream::connect(("127.0.0.1", to))
                    .await
                    .unwrap();
                let _ = tokio::io::copy_bidirectional(&mut from, &mut to).await;
            });
        }
    });
    let error = Client::find_server(&format!("https://localhost:{port}"), None).await;
    assert!(matches!(
        error.err(),
        Some(ProbeError::Ping(ApiError::Tls(_)))
    ));
}

#[tokio::test]
async fn a_probe_reports_a_config_that_fails_after_a_good_ping() {
    let server = MockServer::start().await;
    on(&server, "GET", "system/ping")
        .answer(json!({"status": "OK"}))
        .await;
    on(&server, "GET", "config/client")
        .answer(json!(["not", "a", "map"]))
        .await;
    on(&server, "GET", "license/client").answer(json!({})).await;
    let error = probe_error(&server).await;
    assert!(matches!(error, ProbeError::Config(_)), "{error:?}");
}

#[tokio::test]
async fn a_probe_never_follows_a_redirect_to_another_host() {
    let server = MockServer::start().await;
    on(&server, "GET", "system/ping")
        .answer(
            ResponseTemplate::new(301)
                .insert_header("location", "https://chat.example.com/api/v4/system/ping"),
        )
        .await;
    let error = probe_error(&server).await;
    match error {
        ProbeError::Ping(ApiError::Redirected { location }) => {
            assert_eq!(location, "https://chat.example.com/api/v4/system/ping");
        }
        other => panic!("{other:?}"),
    }
}
