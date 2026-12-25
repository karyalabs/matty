//! What happens to requests when the network changes under them: the server
//! no longer answers on the connections opened before, and nothing closes
//! them.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use matty_api::Client;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Notify,
};

/// Far below the client's 30 second timeout, which a request on a dead
/// connection waits out.
const SOON: Duration = Duration::from_secs(5);

/// A server that can go silent on the connections it has.
#[derive(Default)]
struct Server {
    opened: AtomicUsize,
    /// Connections up to this one, counted from 1, get no answers.
    dead: AtomicUsize,
    /// The requests that arrived, as `connection METHOD path`.
    asked: Mutex<Vec<String>>,
    /// Lets the second half of a file go.
    rest: Notify,
    /// While set, any request may lose its connection.
    unlucky: Mutex<Option<Random>>,
}

/// The same numbers for the same seed (xorshift).
struct Random(u64);

impl Random {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % end
    }
}

impl Server {
    async fn start() -> (Arc<Self>, Client) {
        let server = Arc::new(Self::default());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = Client::new(format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let accepting = server.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let id = accepting.opened.fetch_add(1, Ordering::SeqCst) + 1;
                tokio::spawn(accepting.clone().serve(id, stream));
            }
        });
        (server, client)
    }

    async fn serve(self: Arc<Self>, id: usize, mut stream: TcpStream) {
        let mut read = Vec::new();
        loop {
            let head = loop {
                if let Some(end) = read.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head: Vec<u8> = read.drain(..end + 4).collect();
                    break String::from_utf8(head).unwrap();
                }
                if stream.read_buf(&mut read).await.unwrap_or(0) == 0 {
                    return;
                }
            };
            let line = head.lines().next().unwrap();
            let line = line.trim_end_matches(" HTTP/1.1").replace("/api/v4/", "");
            self.asked.lock().unwrap().push(format!("{id} {line}"));
            let length = head.to_lowercase().split_once("content-length: ").map(|h| {
                let digits = h.1.split("\r\n").next().unwrap();
                digits.parse::<usize>().unwrap()
            });
            while read.len() < length.unwrap_or(0) {
                if stream.read_buf(&mut read).await.unwrap_or(0) == 0 {
                    return;
                }
            }
            read.drain(..length.unwrap_or(0));
            if self.dead.load(Ordering::SeqCst) >= id {
                continue;
            }
            let luck = self.unlucky.lock().unwrap().as_mut().map(|r| r.below(8));
            match luck {
                // Closed before the answer, or never answered.
                Some(0) => return,
                Some(1) => std::future::pending().await,
                Some(2) => tokio::time::sleep(Duration::from_millis(3)).await,
                _ => {}
            }
            let start = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{";
            stream.write_all(start).await.unwrap();
            if line.contains("files/") {
                self.rest.notified().await;
            }
            stream.write_all(b"}").await.unwrap();
            if luck == Some(3) {
                // Closed just as the next request may be on its way.
                return;
            }
        }
    }

    /// No connection is answered on.
    fn lose_the_network(&self) {
        self.dead.store(usize::MAX, Ordering::SeqCst);
    }

    /// New connections are; those from before stay dead.
    fn regain_the_network(&self) {
        let opened = self.opened.load(Ordering::SeqCst);
        self.dead.store(opened, Ordering::SeqCst);
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    async fn until_asked(&self, count: usize) {
        tokio::time::timeout(SOON, async {
            while self.asked().len() < count {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("the server only got {:?}", self.asked()));
    }
}

#[tokio::test]
async fn a_get_moves_to_a_new_connection_and_a_post_is_not_sent_twice() {
    let (server, client) = Server::start().await;
    client.get::<Value>("users/me").await.unwrap();
    server.lose_the_network();

    let waiting = tokio::spawn({
        let client = client.clone();
        async move { client.get::<Value>("channels/c1").await }
    });
    server.until_asked(2).await;
    let posting = tokio::spawn({
        let client = client.clone();
        async move { client.post::<_, Value>("posts", &json!({})).await }
    });
    // The first connection is busy, so this one is the second.
    server.until_asked(3).await;
    server.regain_the_network();

    // Clones share the connections, so any of them can say so.
    client.with_token("t").fresh_connections();
    let answer = tokio::time::timeout(SOON, waiting).await;
    assert_eq!(answer.unwrap().unwrap().unwrap(), json!({}));
    let answer = tokio::time::timeout(SOON, client.post::<_, Value>("posts/ids", &json!([]))).await;
    assert_eq!(answer.unwrap().unwrap(), json!({}));
    assert!(!posting.is_finished());
    assert_eq!(
        server.asked(),
        [
            "1 GET users/me",
            "1 GET channels/c1",
            "2 POST posts",
            "3 GET channels/c1",
            "3 POST posts/ids",
        ]
    );
}

/// On HTTP/2 the connection the first one opens then carries them all.
#[tokio::test]
async fn waiting_gets_do_not_all_open_a_connection_at_once() {
    let (server, client) = Server::start().await;
    server.lose_the_network();
    let waiting: Vec<_> = (0..6)
        .map(|_| {
            let client = client.clone();
            tokio::spawn(async move { client.get::<Value>("users/me").await })
        })
        .collect();
    server.until_asked(6).await;

    // The network flaps: each change moves the six and opens one connection.
    for change in 1..=3 {
        client.fresh_connections();
        server.until_asked(6 + change).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(server.asked().len(), 6 + change);
    }

    server.regain_the_network();
    client.fresh_connections();
    for answer in waiting {
        let answer = tokio::time::timeout(SOON, answer).await;
        assert_eq!(answer.unwrap().unwrap().unwrap(), json!({}));
    }
}

#[tokio::test]
async fn a_download_on_its_way_finishes_where_it_started() {
    let (server, client) = Server::start().await;
    let saving = tokio::spawn({
        let client = client.clone();
        async move {
            let mut saved = Vec::new();
            let keep = |bytes: &[u8], _, _| {
                saved.extend_from_slice(bytes);
                Ok(())
            };
            client.download_file("f1", keep).await.unwrap();
            saved
        }
    });
    server.until_asked(1).await;
    client.fresh_connections();
    client.get::<Value>("users/me").await.unwrap();
    server.rest.notify_one();
    let saved = tokio::time::timeout(SOON, saving).await.unwrap().unwrap();
    assert_eq!(saved, b"{}");
    assert_eq!(server.asked(), ["1 GET files/f1", "2 GET users/me"]);
}

/// Whatever happens to the connections, and however often Matty leaves them
/// behind, no change is sent twice, and no read is left waiting.
#[tokio::test]
async fn a_change_is_sent_once_whatever_the_connections_do() {
    for seed in 1..=2 {
        let (server, client) = Server::start().await;
        let mut random = Random(seed * 0x9E37_79B9);
        *server.unlucky.lock().unwrap() = Some(Random(seed * 0x6A09_E667));
        let (mut reads, mut writes) = (Vec::new(), Vec::new());
        for n in 0..60 {
            let asking = client.clone();
            match n % 5 {
                0 | 1 => writes.push(tokio::spawn(async move {
                    let _ = asking
                        .post::<_, Value>(&format!("post{n}"), &json!({}))
                        .await;
                })),
                2 => writes.push(tokio::spawn(async move {
                    let _ = asking.put::<_, Value>(&format!("put{n}"), &json!({})).await;
                })),
                _ => reads.push(tokio::spawn(async move {
                    let _ = asking.get::<Value>(&format!("get{n}")).await;
                })),
            }
            if random.below(6) == 0 {
                client.fresh_connections();
            }
            tokio::time::sleep(Duration::from_millis(random.below(4))).await;
        }
        *server.unlucky.lock().unwrap() = None;
        client.fresh_connections();
        for read in reads {
            let read = tokio::time::timeout(SOON, read).await;
            read.expect("a read is still waiting").unwrap();
        }
        writes.iter().for_each(tokio::task::JoinHandle::abort);
        let mut changes = server.asked();
        changes.retain(|request| !request.contains(" GET "));
        let mut sent: Vec<_> = changes
            .iter()
            .filter_map(|request| request.split_once(' ').map(|(_, change)| change))
            .collect();
        sent.sort_unstable();
        let all = sent.len();
        sent.dedup();
        assert_eq!(sent.len(), all, "seed {seed}: {changes:?}");
        assert!(all > 20, "seed {seed}: only {all} got through");
    }
}
