//! Opens the WebSocket's TCP connection to whichever of the host's addresses
//! answers.

use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::time::Duration;

use futures_util::stream::{FuturesUnordered, StreamExt as _};
use tokio::net::{TcpStream, lookup_host};

/// How long an address has to answer before the next one is tried beside it.
/// The HTTP client gives IPv6 the same head start over IPv4.
const NEXT_ADDRESS: Duration = Duration::from_millis(300);

/// Connects to `url`'s host.
pub(super) async fn dial(url: &url::Url) -> std::io::Result<TcpStream> {
    let invalid = || Error::from(ErrorKind::InvalidInput);
    // A URL has an IPv6 address in brackets; the resolver takes it without.
    let host = url.host_str().ok_or_else(invalid)?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port = url.port_or_known_default().ok_or_else(invalid)?;
    first_to_answer(lookup_host((host, port)).await?, TcpStream::connect).await
}

/// Connects to the first of `addresses` that answers. They start in order,
/// each when the one before it failed or took [`NEXT_ADDRESS`], and those
/// still waiting are dropped once one is through. An address that never
/// answers would otherwise keep the others from ever being tried.
async fn first_to_answer<C, F, T>(
    mut addresses: impl Iterator<Item = SocketAddr>,
    connect: C,
) -> std::io::Result<T>
where
    C: Fn(SocketAddr) -> F,
    F: Future<Output = std::io::Result<T>>,
{
    let mut dials = FuturesUnordered::new();
    let mut failed = Error::new(ErrorKind::NotFound, "the server's name has no address");
    loop {
        match addresses.next() {
            Some(address) => dials.push(connect(address)),
            None if dials.is_empty() => return Err(failed),
            None => {}
        }
        match tokio::time::timeout(NEXT_ADDRESS, dials.next()).await {
            Ok(Some(Ok(stream))) => return Ok(stream),
            Ok(Some(Err(error))) => failed = error,
            Ok(None) | Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::future::pending;

    use tokio::time::{Instant, sleep, timeout};

    use super::*;

    /// What a made-up address does, by its port.
    const DEAD: u16 = 1;
    const REFUSES: u16 = 2;
    const SLOW: u16 = 3;
    const ANSWERS: u16 = 4;

    /// Counts the dials not yet finished or dropped.
    struct Open<'a>(&'a Cell<usize>);

    impl Drop for Open<'_> {
        fn drop(&mut self) {
            self.0.set(self.0.get() - 1);
        }
    }

    struct Dialed {
        /// The address connected to, `None` when 15 seconds were not enough.
        result: Option<std::io::Result<SocketAddr>>,
        took: Duration,
        tried: Vec<SocketAddr>,
        left_open: usize,
    }

    /// Dials `addresses` on a clock that runs ahead whenever all is waiting.
    async fn dial_all(addresses: &[&str]) -> Dialed {
        let addresses: Vec<SocketAddr> = addresses.iter().map(|a| a.parse().unwrap()).collect();
        let (tried, open) = (RefCell::new(Vec::new()), Cell::new(0));
        let connect = |address: SocketAddr| {
            tried.borrow_mut().push(address);
            open.set(open.get() + 1);
            let guard = Open(&open);
            async move {
                let _guard = guard;
                match address.port() {
                    DEAD => pending().await,
                    REFUSES => Err(Error::from(ErrorKind::ConnectionRefused)),
                    SLOW => {
                        sleep(Duration::from_millis(800)).await;
                        Ok(address)
                    }
                    _ => {
                        sleep(Duration::from_millis(50)).await;
                        Ok(address)
                    }
                }
            }
        };
        let start = Instant::now();
        let dial = first_to_answer(addresses.into_iter(), connect);
        let result = timeout(Duration::from_secs(15), dial).await.ok();
        let took = start.elapsed();
        Dialed {
            result,
            took,
            tried: tried.take(),
            left_open: open.get(),
        }
    }

    fn at(port: u16, last: u8) -> String {
        format!("192.0.2.{last}:{port}")
    }

    #[tokio::test(start_paused = true)]
    async fn an_address_that_never_answers_does_not_hold_up_the_next() {
        for first in [at(DEAD, 1), format!("[2001:db8::1]:{DEAD}")] {
            let second = at(ANSWERS, 2);
            let dialed = dial_all(&[&first, &second]).await;
            assert_eq!(dialed.result.unwrap().unwrap(), second.parse().unwrap());
            assert!(dialed.took < Duration::from_millis(400), "{first}");
            assert_eq!(dialed.left_open, 0, "the dead one is given up");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_address_that_refuses_hands_over_at_once() {
        let dialed = dial_all(&[&at(REFUSES, 1), &at(ANSWERS, 2)]).await;
        assert_eq!(
            dialed.result.unwrap().unwrap(),
            at(ANSWERS, 2).parse().unwrap()
        );
        assert!(dialed.took < Duration::from_millis(100));
    }

    #[tokio::test(start_paused = true)]
    async fn only_the_first_is_tried_when_it_answers() {
        let dialed = dial_all(&[&at(ANSWERS, 1), &at(ANSWERS, 2)]).await;
        assert_eq!(dialed.tried, [at(ANSWERS, 1).parse().unwrap()]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_address_still_counts_while_later_ones_are_tried() {
        let dialed = dial_all(&[&at(SLOW, 1), &at(DEAD, 2), &at(REFUSES, 3)]).await;
        assert_eq!(
            dialed.result.unwrap().unwrap(),
            at(SLOW, 1).parse().unwrap()
        );
        assert_eq!(dialed.took, Duration::from_millis(800));
        assert_eq!(dialed.left_open, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn no_address_answering_ends_as_it_did() {
        let refused = dial_all(&[&at(REFUSES, 1), &at(REFUSES, 2)]).await;
        let error = refused.result.unwrap().unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ConnectionRefused);
        assert_eq!(refused.took, Duration::ZERO);

        let dead = dial_all(&[&at(DEAD, 1), &at(DEAD, 2)]).await;
        assert!(dead.result.is_none(), "the caller's time limit ends it");
        assert_eq!((dead.tried.len(), dead.left_open), (2, 0));

        assert!(dial_all(&[]).await.result.unwrap().is_err());
    }
}
