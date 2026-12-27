//! Opening a statement file. The running app does this in a second process of
//! its own, so that a hostile or damaged file can at worst end that process:
//! it has a time limit, and on Windows a memory limit.

use super::pdf::{self, ReadError};
use super::read::{self, Statement};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// The argument that makes the program read one statement and stop.
pub const COMMAND: &str = "read-statement";
const TIME_LIMIT: Duration = Duration::from_secs(90);

const NO_FILE: &str = "The file could not be opened.";
const STOPPED: &str =
    "Reading this file took too long or needed too much memory, so it was stopped.";

#[derive(Serialize, Deserialize)]
struct Request {
    path: PathBuf,
    password: String,
}

/// Reads and understands the file in this process.
pub fn read_here(path: &Path, password: &str) -> Result<Statement, String> {
    let file = std::fs::File::open(path).map_err(|_| NO_FILE.to_string())?;
    let mut bytes = Vec::new();
    file.take(pdf::MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| NO_FILE.to_string())?;
    let lines = pdf::lines(&bytes, password).map_err(|e: ReadError| e.message().to_string())?;
    read::statement(&lines).map_err(str::to_string)
}

/// The second process: a request on standard input, the answer on output.
/// The password is never an argument, where other programs could see it.
pub fn answer(input: &[u8]) -> Vec<u8> {
    let outcome = serde_json::from_slice::<Request>(input)
        .map_err(|_| NO_FILE.to_string())
        .and_then(|r| read_here(&r.path, &r.password));
    serde_json::to_vec(&outcome).unwrap_or_default()
}

/// Reads the file with `reader`, this program, as a second process.
pub async fn read_apart(
    reader: &Path,
    path: PathBuf,
    password: String,
) -> Result<Statement, String> {
    let request = serde_json::to_vec(&Request { path, password }).map_err(|_| NO_FILE)?;
    let mut command = tokio::process::Command::new(reader);
    command
        .arg(COMMAND)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    // CREATE_NO_WINDOW: the second process must not flash a console.
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let mut child = command.spawn().map_err(|_| NO_FILE)?;
    let talk = async move {
        let mut input = child.stdin.take().ok_or(NO_FILE)?;
        input.write_all(&request).await.map_err(|_| STOPPED)?;
        drop(input);
        child.wait_with_output().await.map_err(|_| STOPPED)
    };
    let output = tokio::time::timeout(TIME_LIMIT, talk)
        .await
        .map_err(|_| STOPPED)??;
    serde_json::from_slice::<Result<Statement, String>>(&output.stdout)
        .map_err(|_| STOPPED.to_string())?
}
