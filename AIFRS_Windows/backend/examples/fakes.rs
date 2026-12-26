//! Serves the test suite's stand-in for every outside service, for the app's
//! own tests. Prints its address and runs until stdin closes.

#[allow(dead_code)]
#[path = "../tests/common/fakes.rs"]
mod fakes;

use std::io::Write;
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let fake = Arc::new(fakes::Fake::default());
    let base = fake.serve().await;
    println!("AIFRS_FAKES {base}");
    let _ = std::io::stdout().flush();
    let (closed_tx, closed) = tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
        let _ = closed_tx.send(());
    });
    let _ = closed.await;
}
