//! Opening connections off the runtime's own thread.
//!
//! The system's certificate verifier may ask the certificate's issuer whether
//! it was revoked, and holds its thread until the answer comes. Windows waits
//! five seconds for one that a firewall swallows. The sync engine has a single
//! thread, so everything it does, saved messages included, waited too.

use std::future::Future;
use std::task::{Context, Poll};

use futures_util::future::BoxFuture;
use tokio::{runtime::Handle, sync::oneshot, task::spawn_blocking};
use tower_layer::Layer;
use tower_service::Service;

/// Runs `connect` on a thread of its own, with this runtime's network and
/// timers. Dropping the returned future stops it. `None` when the runtime is
/// shutting down.
pub(crate) async fn aside<T: Send + 'static>(
    connect: impl Future<Output = T> + Send + 'static,
) -> Option<T> {
    let (mut done, connected) = oneshot::channel();
    let runtime = Handle::current();
    spawn_blocking(move || {
        runtime.block_on(async move {
            tokio::select! {
                result = connect => {
                    // Nobody waits for it any more.
                    let _ = done.send(result);
                }
                () = done.closed() => {}
            }
        });
    });
    connected.await.ok()
}

/// Makes a [`reqwest::Client`] open its connections [`aside`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Aside;

impl<S> Layer<S> for Aside {
    type Service = ConnectAside<S>;

    fn layer(&self, connect: S) -> Self::Service {
        ConnectAside(connect)
    }
}

/// See [`Aside`].
#[derive(Clone, Debug)]
pub(crate) struct ConnectAside<S>(S);

type BoxError = Box<dyn std::error::Error + Send + Sync>;

impl<S, R> Service<R> for ConnectAside<S>
where
    S: Service<R, Error = BoxError>,
    S::Future: Send + 'static,
    S::Response: Send + 'static,
{
    type Response = S::Response;
    type Error = BoxError;
    type Future = BoxFuture<'static, Result<S::Response, BoxError>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), BoxError>> {
        self.0.poll_ready(cx)
    }

    fn call(&mut self, to: R) -> Self::Future {
        let connect = aside(self.0.call(to));
        Box::pin(async move {
            connect
                .await
                .unwrap_or_else(|| Err("the app is closing".into()))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    #[tokio::test]
    async fn a_connection_that_holds_its_thread_holds_up_nothing_else() {
        let held = Duration::from_millis(400);
        let start = Instant::now();
        let connect = tokio::spawn(aside(async move {
            // The network and the timers are this runtime's.
            tokio::time::sleep(Duration::from_millis(1)).await;
            std::thread::sleep(held);
            7
        }));
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(start.elapsed() < held, "{:?}", start.elapsed());
        assert_eq!(connect.await.unwrap(), Some(7));
        assert!(start.elapsed() >= held);
    }

    #[tokio::test]
    async fn a_connection_nobody_waits_for_is_dropped() {
        let (open, closed) = oneshot::channel::<()>();
        let connect = aside(async move {
            let _open = open;
            std::future::pending::<()>().await;
        });
        let given_up = tokio::time::timeout(Duration::from_millis(50), connect).await;
        assert!(given_up.is_err());
        let closed = tokio::time::timeout(Duration::from_secs(5), closed).await;
        assert!(closed.expect("it still runs").is_err());
    }
}
