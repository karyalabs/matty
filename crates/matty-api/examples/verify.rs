//! Temporary: how long the runtime stands still while a certificate is checked.
use std::time::{Duration, Instant};
use std::{cell::Cell, rc::Rc};
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let base = std::env::args().nth(1).unwrap();
    let gap = Rc::new(Cell::new(Duration::ZERO));
    let local = tokio::task::LocalSet::new();
    let g = gap.clone();
    local.spawn_local(async move {
        let mut last = Instant::now();
        loop {
            tokio::time::sleep(Duration::from_millis(5)).await;
            g.set(g.get().max(last.elapsed()));
            last = Instant::now();
        }
    });
    local
        .run_until(async {
            for i in 0..4 {
                tokio::time::sleep(Duration::from_millis(50)).await;
                gap.set(Duration::ZERO);
                let t = Instant::now();
                let client = matty_api::Client::new(&base).unwrap();
                let made = t.elapsed();
                let (a, b, c) = tokio::join!(client.ping(), client.ping(), client.ping());
                let all = t.elapsed();
                let t = Instant::now();
                let d = client.ping().await;
                println!("  client {i}: made in {made:.1?}, 3 requests at once {all:.1?}, longest standstill {:.1?}, one more request {:.1?} ok={} {}", gap.get(), t.elapsed(), a.is_ok() && b.is_ok() && c.is_ok() && d.is_ok(), a.err().map(|e| e.to_string()).unwrap_or_default());
            }
        })
        .await;
}
