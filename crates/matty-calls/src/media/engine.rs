//! The media engine: [`Peer`], [`Sound`] and the sockets between them, as
//! the call's [`Media`].

use std::{
    cell::Cell,
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket as StdUdpSocket},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use futures_util::{FutureExt as _, future::LocalBoxFuture};
use matty_api::models::CallsIceServer;
use str0m::{
    Candidate, RtcError,
    net::{Protocol, Receive, TcpType},
};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpStream, UdpSocket},
    sync::{
        mpsc::{UnboundedReceiver, UnboundedSender, channel, unbounded_channel},
        oneshot,
    },
    task::{AbortHandle, JoinSet},
};

use super::{
    Audio, FailsLoudly, Media, MediaError, MediaEvent, MediaFactory,
    peer::{Peer, Step},
    sound::{Heard, Packet, Sound},
    voices::Voices,
};
use crate::{call::Microphone, signal, speech::Loudness};

/// An unmuted microphone this many looks in a row without a single sound,
/// not even noise, is one the system keeps from the app.
const SILENT_LOOKS: u32 = 2;

/// How long UDP may take before TCP is tried too: some networks let no UDP
/// out, and it is much the better of the two for sound.
const TCP_AFTER: Duration = Duration::from_secs(2);

/// The most of the server's TCP addresses tried.
const MAX_TCP: usize = 8;

/// How many packets wait for a slow TCP connection, about a second of sound.
/// Later ones are lost, which listeners notice less than a growing delay.
const MAX_WAITING: usize = 50;

/// The largest packet read from the network.
const MAX_DATAGRAM: usize = 2_000;

fn failed(error: impl std::fmt::Display) -> MediaError {
    MediaError(error.to_string())
}

/// How long nothing may come from the server, which is asked for a sign of
/// life every four seconds.
const QUIET: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 6 });

/// Makes a connection, with its threads, each time it is asked.
pub(super) struct Engine;

impl MediaFactory for Engine {
    fn open(
        &self,
        // The server's own address is all that is needed to reach it; no
        // STUN server is asked, and TURN is not spoken.
        _ice_servers: &[CallsIceServer],
        audio: &Audio,
    ) -> Result<(Box<dyn Media>, UnboundedReceiver<MediaEvent>), MediaError> {
        let (events, received) = unbounded_channel();
        let voices = Arc::new(Mutex::new(Voices::default()));
        let heard = Arc::new(Heard::default());
        let (packets, spoken) = unbounded_channel();
        let sound = Sound::start(
            audio,
            voices.clone(),
            heard.clone(),
            packets,
            events.clone(),
        )?;
        let muted = Arc::new(AtomicBool::new(true));
        let (orders, ordered) = unbounded_channel();
        let (arrived, arriving) = unbounded_channel();
        let driver = Driver {
            peer: Peer::new(voices, Instant::now()),
            paths: Paths {
                udp: HashMap::new(),
                tcp: HashMap::new(),
                arrived,
                tasks: JoinSet::new(),
            },
            events: events.clone(),
            muted: muted.clone(),
            tcp: Vec::new(),
            tcp_at: None,
            connected: false,
            heard_at: Instant::now(),
            quiet: false,
        };
        let running = tokio::spawn(driver.run(ordered, spoken, arriving)).abort_handle();
        let media = Native {
            running,
            orders,
            sound,
            heard,
            events,
            muted,
            listening: Cell::new(false),
            microphone: Cell::new(Microphone::Ready),
            silent: Cell::new(0),
            proved: Cell::new(false),
        };
        Ok((Box::new(media), received))
    }
}

/// A connection, from the call's side.
struct Native {
    running: AbortHandle,
    orders: UnboundedSender<Order>,
    sound: Sound,
    heard: Arc<Heard>,
    events: UnboundedSender<MediaEvent>,
    muted: Arc<AtomicBool>,
    listening: Cell<bool>,
    microphone: Cell<Microphone>,
    /// Looks in a row at a silent microphone.
    silent: Cell<u32>,
    /// The microphone gave sound since it was chosen, so its silence is the
    /// user's or their headset's.
    proved: Cell<bool>,
}

/// What the call asks of the connection.
enum Order {
    Offer(oneshot::Sender<Result<String, RtcError>>),
    Accept(String, oneshot::Sender<Result<(), RtcError>>),
    Answer(String, oneshot::Sender<Result<String, RtcError>>),
    Candidate(Candidate),
    Ping,
}

impl Native {
    async fn ask<T>(
        &self,
        order: impl FnOnce(oneshot::Sender<Result<T, RtcError>>) -> Order,
    ) -> Result<T, MediaError> {
        let gone = |_| MediaError("the connection is gone".into());
        let (answer, answered) = oneshot::channel();
        let sent = self.orders.send(order(answer));
        sent.map_err(|_| MediaError("the connection is gone".into()))?;
        answered.await.map_err(gone)?.map_err(failed)
    }

    fn talk(&self) {
        self.silent.set(0);
        self.heard.sound.store(false, Ordering::Relaxed);
        self.sound
            .talk(self.muted.load(Ordering::Relaxed), self.listening.get());
    }

    /// Looks whether the microphone gave anything since the last look.
    fn look(&self) {
        let sound = self.heard.sound.swap(false, Ordering::Relaxed);
        if self.muted.load(Ordering::Relaxed) {
            self.silent.set(0);
            return;
        }
        let state = if sound || self.proved.get() {
            self.proved.set(true);
            self.silent.set(0);
            Microphone::Ready
        } else {
            self.silent.set(self.silent.get() + 1);
            if self.silent.get() < SILENT_LOOKS {
                return;
            }
            Microphone::Blocked
        };
        if self.microphone.replace(state) != state {
            let _ = self.events.send(MediaEvent::Microphone(state));
        }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.running.abort();
    }
}

impl Media for Native {
    fn offer(&self) -> LocalBoxFuture<'_, Result<String, MediaError>> {
        self.ask(Order::Offer).boxed_local()
    }

    fn accept(&self, answer: String) -> LocalBoxFuture<'_, Result<(), MediaError>> {
        self.ask(|done| Order::Accept(answer, done)).boxed_local()
    }

    fn answer(&self, offer: String) -> LocalBoxFuture<'_, Result<String, MediaError>> {
        self.ask(|done| Order::Answer(offer, done)).boxed_local()
    }

    fn add_candidate(
        &self,
        candidate: signal::Candidate,
    ) -> LocalBoxFuture<'_, Result<(), MediaError>> {
        async move {
            let candidate = Candidate::from_sdp_string(&candidate.candidate).map_err(failed)?;
            let _ = self.orders.send(Order::Candidate(candidate));
            Ok(())
        }
        .boxed_local()
    }

    fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
        self.talk();
    }

    fn set_listening(&self, listening: bool) {
        self.listening.set(listening);
        self.talk();
    }

    fn set_audio(&self, audio: &Audio) {
        self.silent.set(0);
        self.proved.set(false);
        self.sound.set_audio(audio);
    }

    fn tend(&self) -> LocalBoxFuture<'_, ()> {
        async {
            let _ = self.orders.send(Order::Ping);
            self.look();
        }
        .boxed_local()
    }

    fn loudness(&self) -> LocalBoxFuture<'_, Option<Loudness>> {
        async {
            let loudness = self.heard.loudness.lock();
            Some(*loudness.unwrap_or_else(PoisonError::into_inner))
        }
        .boxed_local()
    }
}

/// What came from the network.
enum Arrived {
    Packet {
        proto: Protocol,
        bytes: Vec<u8>,
        source: SocketAddr,
        destination: SocketAddr,
    },
    /// A TCP connection to `remote` is open, and takes what is sent to it.
    Open {
        local: SocketAddr,
        remote: Candidate,
        sends: tokio::sync::mpsc::Sender<Vec<u8>>,
    },
}

/// The sockets a call uses.
struct Paths {
    /// One for each of this computer's addresses the server can be reached
    /// from.
    udp: HashMap<SocketAddr, Arc<UdpSocket>>,
    /// By this computer's address and the server's.
    tcp: HashMap<(SocketAddr, SocketAddr), tokio::sync::mpsc::Sender<Vec<u8>>>,
    arrived: UnboundedSender<Arrived>,
    /// Reads them; ends with the call.
    tasks: JoinSet<()>,
}

impl Paths {
    /// Opens a UDP socket on the address the system would reach `remote`
    /// from, unless there is one. `None` when there is or it cannot be
    /// reached.
    fn toward(&mut self, remote: SocketAddr) -> Option<SocketAddr> {
        let any: IpAddr = match remote {
            SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
            SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
        };
        // Connecting a UDP socket sends nothing, it only picks the route.
        let probe = StdUdpSocket::bind((any, 0)).ok()?;
        probe.connect(remote).ok()?;
        let ip = probe.local_addr().ok()?.ip();
        if self.udp.keys().any(|local| local.ip() == ip) {
            return None;
        }
        let socket = StdUdpSocket::bind((ip, 0)).ok()?;
        socket.set_nonblocking(true).ok()?;
        let socket = Arc::new(UdpSocket::from_std(socket).ok()?);
        let local = socket.local_addr().ok()?;
        self.udp.insert(local, socket.clone());
        let arrived = self.arrived.clone();
        self.tasks.spawn(async move {
            let mut buffer = vec![0; MAX_DATAGRAM];
            loop {
                match socket.recv_from(&mut buffer).await {
                    Ok((length, source)) => {
                        let packet = Arrived::Packet {
                            proto: Protocol::Udp,
                            bytes: buffer[..length].to_vec(),
                            source,
                            destination: local,
                        };
                        if arrived.send(packet).is_err() {
                            return;
                        }
                    }
                    // Windows reports an unreachable port here; the next
                    // packet may still come.
                    Err(error) => {
                        tracing::debug!(%error, "call socket");
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                }
            }
        });
        Some(local)
    }

    /// Opens a TCP connection to `remote`, where each packet comes after its
    /// length in two bytes (RFC 4571).
    fn dial(&mut self, remote: Candidate) {
        let arrived = self.arrived.clone();
        self.tasks.spawn(async move {
            let address = remote.addr();
            let connected = async {
                let stream = TcpStream::connect(address).await?;
                stream.set_nodelay(true)?;
                Ok::<_, std::io::Error>((stream.local_addr()?, stream))
            };
            let (local, stream) = match connected.await {
                Ok(connected) => connected,
                Err(error) => {
                    tracing::debug!(%error, "no TCP connection for a call");
                    return;
                }
            };
            let (sends, mut sending) = channel::<Vec<u8>>(MAX_WAITING);
            let open = Arrived::Open {
                local,
                remote,
                sends,
            };
            let _ = arrived.send(open);
            let (mut read, mut write) = stream.into_split();
            let writing = async {
                while let Some(packet) = sending.recv().await {
                    let Ok(length) = u16::try_from(packet.len()) else {
                        continue;
                    };
                    let mut framed = Vec::with_capacity(packet.len() + 2);
                    framed.extend(length.to_be_bytes());
                    framed.extend(packet);
                    write.write_all(&framed).await?;
                }
                Ok::<_, std::io::Error>(())
            };
            let reading = async {
                loop {
                    let mut bytes = vec![0; usize::from(read.read_u16().await?)];
                    read.read_exact(&mut bytes).await?;
                    let packet = Arrived::Packet {
                        proto: Protocol::Tcp,
                        bytes,
                        source: address,
                        destination: local,
                    };
                    if arrived.send(packet).is_err() {
                        return Ok(());
                    }
                }
            };
            let ended: std::io::Result<()> = tokio::select! {
                ended = writing => ended,
                ended = reading => ended,
            };
            tracing::debug!(?ended, "a call's TCP connection ended");
        });
    }

    fn send(&self, packet: &str0m::net::Transmit) {
        if packet.proto == Protocol::Tcp {
            let path = (packet.source, packet.destination);
            if let Some(sends) = self.tcp.get(&path) {
                let _ = sends.try_send(packet.contents.to_vec());
            }
        } else if let Some(socket) = self.udp.get(&packet.source) {
            let _ = socket.try_send_to(&packet.contents, packet.destination);
        }
    }
}

/// Runs a connection.
struct Driver {
    peer: Peer,
    paths: Paths,
    events: UnboundedSender<MediaEvent>,
    muted: Arc<AtomicBool>,
    /// Where the server takes TCP, until it is tried.
    tcp: Vec<Candidate>,
    /// When to try it.
    tcp_at: Option<Instant>,
    connected: bool,
    /// When something last came from the network.
    heard_at: Instant,
    /// Nothing has for longer than it should.
    quiet: bool,
}

impl Driver {
    async fn run(
        mut self,
        mut orders: UnboundedReceiver<Order>,
        mut spoken: UnboundedReceiver<Packet>,
        mut arriving: UnboundedReceiver<Arrived>,
    ) {
        let _fails = FailsLoudly(self.events.clone());
        loop {
            let wake = match self.settle() {
                Ok(wake) => wake,
                Err(error) => {
                    tracing::warn!(%error, "the call's connection failed");
                    let _ = self.events.send(MediaEvent::Failed);
                    return;
                }
            };
            let wake = self.tcp_at.map_or(wake, |at| at.min(wake));
            let result = tokio::select! {
                order = orders.recv() => match order {
                    Some(order) => {
                        self.take(order);
                        Ok(())
                    }
                    None => return,
                },
                Some(packet) = spoken.recv() => {
                    // One that was on its way when the user muted.
                    if !self.muted.load(Ordering::Relaxed) {
                        self.peer.speak(packet, Instant::now());
                    }
                    Ok(())
                }
                Some(arrived) = arriving.recv() => self.arrived(arrived),
                () = tokio::time::sleep_until(wake.into()) => {
                    self.try_tcp();
                    Ok(())
                }
            };
            if let Err(error) = result.and_then(|()| self.peer.wake(Instant::now())) {
                // One bad packet, which anyone can send, ends nothing.
                tracing::debug!(%error, "call connection");
            }
        }
    }

    /// Sends what the connection wants sent, and returns when to ask again.
    fn settle(&mut self) -> Result<Instant, RtcError> {
        loop {
            let event = match self.peer.step()? {
                Step::Send(packet) => {
                    self.paths.send(&packet);
                    continue;
                }
                Step::Wait(at) => return Ok(at),
                Step::Connected => {
                    self.connected = true;
                    self.tcp_at = None;
                    MediaEvent::Connected
                }
                Step::Interrupted => MediaEvent::Interrupted,
                Step::Closed => MediaEvent::Failed,
            };
            let _ = self.events.send(event);
        }
    }

    fn take(&mut self, order: Order) {
        match order {
            Order::Offer(done) => {
                let _ = done.send(self.peer.offer());
                self.gather();
            }
            Order::Accept(sdp, done) => {
                let _ = done.send(self.peer.accept(&sdp));
            }
            Order::Answer(sdp, done) => {
                let _ = done.send(self.peer.answer(&sdp));
                self.gather();
            }
            Order::Candidate(remote) => match remote.proto() {
                Protocol::Udp => {
                    self.local(remote.addr());
                    self.peer.add_remote(remote);
                }
                Protocol::Tcp if remote.tcptype() == Some(TcpType::Passive) => {
                    if self.tcp.len() < MAX_TCP {
                        self.tcp.push(remote);
                    }
                    if !self.connected {
                        self.tcp_at.get_or_insert(Instant::now() + TCP_AFTER);
                    }
                }
                _ => {}
            },
            Order::Ping => {
                self.listen();
                self.peer.ping();
                // The computer may be on another network by now.
                self.gather();
            }
        }
    }

    /// Says when nothing comes from the server any more, which answers each
    /// ping. ICE notices too, but takes half a minute.
    fn listen(&mut self) {
        if self.connected && !self.quiet && self.heard_at.elapsed() > QUIET {
            tracing::info!("nothing comes from the call's server");
            self.quiet = true;
            let _ = self.events.send(MediaEvent::Interrupted);
        }
    }

    /// Tells the server this computer's addresses toward the internet,
    /// asked of the system with addresses for documentation.
    fn gather(&mut self) {
        self.local((Ipv4Addr::new(192, 0, 2, 1), 9).into());
        self.local((Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1), 9).into());
    }

    /// Opens a socket toward `remote` and tells the server of it, unless
    /// there is one.
    fn local(&mut self, remote: SocketAddr) {
        if let Some(local) = self.paths.toward(remote)
            && let Ok(local) = Candidate::host(local, Protocol::Udp)
            && self.peer.add_local(local.clone())
        {
            let _ = self.events.send(MediaEvent::Candidate(signal::Candidate {
                candidate: local.to_sdp_string(),
                mid: "0".into(),
                index: 0,
            }));
        }
    }

    fn try_tcp(&mut self) {
        if self.tcp_at.is_none_or(|at| at > Instant::now()) {
            return;
        }
        self.tcp_at = None;
        for remote in self.tcp.drain(..) {
            self.paths.dial(remote);
        }
    }

    fn arrived(&mut self, arrived: Arrived) -> Result<(), RtcError> {
        match arrived {
            Arrived::Packet {
                proto,
                bytes,
                source,
                destination,
            } => {
                let Ok(contents) = bytes.as_slice().try_into() else {
                    return Ok(());
                };
                let packet = Receive {
                    proto,
                    source,
                    destination,
                    contents,
                };
                // Only the server's own packets say that it is there.
                if self.peer.receive(Instant::now(), packet)? {
                    self.heard_at = Instant::now();
                    if std::mem::take(&mut self.quiet) {
                        let _ = self.events.send(MediaEvent::Connected);
                    }
                }
                Ok(())
            }
            Arrived::Open {
                local,
                remote,
                sends,
            } => {
                tracing::info!("trying TCP for the call");
                self.paths.tcp.insert((local, remote.addr()), sends);
                let local = Candidate::builder()
                    .tcp()
                    .host(local)
                    .tcptype(TcpType::Active)
                    .build();
                if local.is_ok_and(|local| self.peer.add_local(local)) {
                    self.peer.add_remote(remote);
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    type Opened = (Box<dyn Media>, UnboundedReceiver<MediaEvent>);

    /// Passes on what a connection says to the other, until it is quiet.
    async fn relay(from: &mut Opened, to: &Opened) {
        while let Ok(Some(event)) =
            tokio::time::timeout(Duration::from_millis(200), from.1.recv()).await
        {
            if let MediaEvent::Candidate(candidate) = event {
                to.0.add_candidate(candidate).await.unwrap();
            }
        }
    }

    /// What `peer` heard in a second.
    async fn heard(peer: &Opened) -> Loudness {
        let before = peer.0.loudness().await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        let after = peer.0.loudness().await.unwrap();
        Loudness {
            microphone: after.microphone - before.microphone,
            seconds: after.seconds - before.seconds,
            others: after.others - before.others,
        }
    }

    #[tokio::test]
    async fn a_muted_voice_is_measured_here_and_never_sent() {
        let mut ada = Engine.open(&[], &Audio::Synthetic).unwrap();
        let mut ben = Engine.open(&[], &Audio::Synthetic).unwrap();
        ada.0.set_muted(false);
        ada.0.set_listening(true);
        ben.0.set_muted(true);
        let offer = ada.0.offer().await.unwrap();
        let answer = ben.0.answer(offer).await.unwrap();
        ada.0.accept(answer).await.unwrap();
        relay(&mut ada, &ben).await;
        relay(&mut ben, &ada).await;
        tokio::time::sleep(Duration::from_secs(1)).await;

        let sound = heard(&ben).await;
        assert!(sound.others > 1e-3, "Ada's tone arrives: {sound:?}");
        ada.0.set_muted(true);
        // What was on its way arrives first.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let (here, there) = (heard(&ada).await, heard(&ben).await);
        assert!(here.microphone > 1e-3 && here.seconds > 0.5, "{here:?}");
        assert!(there.others < 1e-9, "nothing of Ada's is sent: {there:?}");

        // Ben's network goes away without a word.
        let events = |peer: &mut Opened| {
            std::iter::from_fn(|| peer.1.try_recv().ok())
                .filter(|event| *event == MediaEvent::Interrupted)
                .count()
        };
        ada.0.tend().await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(events(&mut ada), 0);
        drop(ben);
        tokio::time::sleep(Duration::from_millis(1_200)).await;
        ada.0.tend().await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(events(&mut ada), 1, "said long before ICE does");
    }

    /// Anyone can send to a call's port. Their packets are no sign of life
    /// from the server.
    #[tokio::test]
    async fn a_strangers_packets_do_not_stand_for_the_server() {
        let mut ada = Engine.open(&[], &Audio::Synthetic).unwrap();
        let mut ben = Engine.open(&[], &Audio::Synthetic).unwrap();
        let offer = ada.0.offer().await.unwrap();
        let answer = ben.0.answer(offer).await.unwrap();
        ada.0.accept(answer).await.unwrap();
        // Ada's ports, as she tells them.
        let mut ports = Vec::new();
        while let Ok(Some(event)) =
            tokio::time::timeout(Duration::from_millis(200), ada.1.recv()).await
        {
            if let MediaEvent::Candidate(candidate) = event {
                let told = Candidate::from_sdp_string(&candidate.candidate).unwrap();
                ports.push(told.addr());
                ben.0.add_candidate(candidate).await.unwrap();
            }
        }
        assert!(!ports.is_empty());
        relay(&mut ben, &ada).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        ada.0.tend().await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        let interrupted = |peer: &mut Opened| {
            std::iter::from_fn(|| peer.1.try_recv().ok())
                .filter(|event| *event == MediaEvent::Interrupted)
                .count()
        };
        assert_eq!(interrupted(&mut ada), 0, "connected");

        drop(ben);
        let stranger = StdUdpSocket::bind("0.0.0.0:0").unwrap();
        // What looks like RTP, then DTLS, then nothing known.
        let junk: [&[u8]; 3] = [
            &[0x80, 111, 0, 1, 0, 0, 0, 0, 0, 0, 0, 9, 1, 2, 3, 4],
            &[22, 254, 253, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0],
            &[0xff; 40],
        ];
        for _ in 0..12 {
            for port in &ports {
                for packet in junk {
                    let _ = stranger.send_to(packet, port);
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        ada.0.tend().await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(
            interrupted(&mut ada),
            1,
            "the server is gone, whoever else sends"
        );
    }
}
