//! Started by AIFRS.exe: serves on a free loopback port and exits when the app
//! asks or when the app's end of stdin closes.

use aifrs_backend::assemble;
use aifrs_backend::probe::probe;
use aifrs_backend::secrets::SystemVault;
use aifrs_backend::server::{AppState, router};
use aifrs_backend::sources::{Endpoints, stand_in};
use aifrs_backend::{cas, holdings, limits};
use std::fs::{File, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use tokio::net::TcpListener;

/// Shorter tokens are refused, so a mistake cannot leave the server guessable.
const MIN_TOKEN_LENGTH: usize = 32;
const STOP_GRACE: Duration = Duration::from_millis(200);
const CLAIM_ATTEMPTS: u32 = 50;
const CLAIM_WAIT: Duration = Duration::from_millis(100);

#[tokio::main]
async fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some(cas::open::COMMAND) {
        return read_statement();
    }
    if std::env::args().nth(1).as_deref() == Some(holdings::opened::COMMAND) {
        return read_holdings();
    }
    if std::env::args().nth(1).as_deref() == Some("probe") {
        let today = aifrs_backend::series::today_utc();
        let endpoints = stand_in().map_or_else(Endpoints::live, |b| Endpoints::all_at(&b));
        let (report, all_ok) = probe(endpoints, today).await;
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

/// The second process that reads one holdings file: see `holdings::opened`.
fn read_holdings() -> ExitCode {
    answer_apart(holdings::opened::answer)
}

/// The second process that reads one statement: see `cas::open`.
fn read_statement() -> ExitCode {
    answer_apart(cas::open::answer)
}

/// Reads a request with a limit on memory and writes the answer to it.
fn answer_apart(answer: fn(&[u8]) -> Vec<u8>) -> ExitCode {
    limits::cap_memory();
    let mut input = Vec::new();
    // A request is a path and a password.
    if std::io::stdin()
        .take(100_000)
        .read_to_end(&mut input)
        .is_err()
    {
        return ExitCode::FAILURE;
    }
    match std::io::stdout().write_all(&answer(&input)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// `AIFRS_DATA_DIR`, else the per-user application data folder.
fn data_folder() -> Result<PathBuf, String> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    if let Some(folder) = set("AIFRS_DATA_DIR") {
        return Ok(folder.into());
    }
    if let Some(local) = set("LOCALAPPDATA") {
        return Ok(PathBuf::from(local).join("AIFRS"));
    }
    set("HOME")
        .map(|home| PathBuf::from(home).join(".aifrs"))
        .ok_or_else(|| "no folder for the database".into())
}

/// Takes the data folder for this process. A second backend on it would mark the
/// first one's running work as interrupted and double the download rate. A
/// backend that is still closing gets a moment to let go.
fn claim(folder: &Path) -> Result<File, String> {
    let cannot = |e: std::io::Error| format!("cannot use the data folder: {e}");
    std::fs::create_dir_all(folder).map_err(cannot)?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join("aifrs.lock"))
        .map_err(cannot)?;
    for _ in 0..CLAIM_ATTEMPTS {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) => std::thread::sleep(CLAIM_WAIT),
            Err(TryLockError::Error(e)) => return Err(cannot(e)),
        }
    }
    Err("AIFRS is already running with this data folder".into())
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

    let folder = data_folder()?;
    // Held until the process ends.
    let _claimed = claim(&folder)?;
    let app = assemble(&folder, stand_in().as_deref(), Box::new(SystemVault))?;
    let this = std::env::current_exe().map_err(|e| format!("cannot find the program: {e}"))?;
    app.read_statements_apart(this);
    let ingestion = app.ingestion.clone();
    tokio::spawn(async move { ingestion.keep_current().await });
    let state = AppState::new(token, app);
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
