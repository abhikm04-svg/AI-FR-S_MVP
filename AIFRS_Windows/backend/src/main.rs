//! Started by AIFRS.exe: serves on a free loopback port and exits when the app
//! asks or when the app's end of stdin closes.

use aifrs_backend::probe::probe;
use aifrs_backend::server::{AppState, router};
use aifrs_backend::sources::Endpoints;
use std::io::Write;
use std::process::ExitCode;
use std::time::Duration;
use tokio::net::TcpListener;

/// Shorter tokens are refused, so a mistake cannot leave the server guessable.
const MIN_TOKEN_LENGTH: usize = 32;
const STOP_GRACE: Duration = Duration::from_millis(200);

#[tokio::main]
async fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("probe") {
        let today = chrono::Utc::now().date_naive();
        let (report, all_ok) = probe(Endpoints::from_environment(), today).await;
        print!("{report}");
        return if all_ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("aifrs-backend: {message}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    let token = std::env::var("AIFRS_TOKEN").unwrap_or_default();
    if token.len() < MIN_TOKEN_LENGTH {
        return Err(format!(
            "AIFRS_TOKEN must be set to at least {MIN_TOKEN_LENGTH} characters"
        ));
    }

    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| format!("cannot listen on loopback: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("no local address: {e}"))?
        .port();

    let state = AppState::new(token);
    let stop = state.stop.clone();

    // The app holds our stdin open; end of file means it is gone. A plain thread,
    // not tokio's stdin, which would keep the runtime from shutting down.
    let (orphaned_tx, orphaned) = tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
        let _ = orphaned_tx.send(());
    });
    let until_stopped = async move {
        tokio::select! {
            // Long enough for the answer to `/shutdown` to be sent.
            () = stop.notified() => tokio::time::sleep(STOP_GRACE).await,
            _ = orphaned => {}
        }
    };

    let mut stdout = std::io::stdout();
    writeln!(stdout, "AIFRS_READY port={port}")
        .and_then(|()| stdout.flush())
        .map_err(|e| format!("cannot report the port: {e}"))?;

    let server = axum::serve(listener, router(state)).into_future();
    tokio::select! {
        result = server => result.map_err(|e| format!("server failed: {e}")),
        // Not a graceful shutdown: an open progress stream must not keep the process alive.
        () = until_stopped => Ok(()),
    }
}
