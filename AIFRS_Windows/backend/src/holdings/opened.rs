//! A holdings file the person downloaded and chose. It comes from outside, so it
//! is read, as statements are, in a second process of its own with a time limit
//! and, on Windows, a memory limit.

use super::sheet::{self, Scheme};
use super::{MAX_DOWNLOAD, plain_name};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// The argument that makes the program read one holdings file and stop.
pub const COMMAND: &str = "read-holdings";
const TIME_LIMIT: Duration = Duration::from_secs(90);

const NO_FILE: &str = "The file could not be opened.";
const STOPPED: &str =
    "Reading this file took too long or needed too much memory, so it was stopped.";
const TOO_LARGE: &str = "The file is too large to be a portfolio disclosure.";
const OLD_EXCEL: &str =
    "This is an old .xls file. Open it in Excel, save it as .xlsx and choose that file.";
const NOT_EXCEL: &str = "This is not an Excel workbook. Choose the .xlsx file of the monthly portfolio; if you downloaded a .zip, unpack it first.";

/// What a file holds: the schemes that can be used, and why others cannot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Contents {
    pub schemes: Vec<Scheme>,
    pub refused: Vec<String>,
}

/// Judges a file's bytes. Nothing is guessed: a scheme without a date, or whose
/// total does not say how its shares are written, is refused.
pub fn judge(bytes: &[u8]) -> Result<Contents, String> {
    if bytes.len() > MAX_DOWNLOAD {
        return Err(TOO_LARGE.into());
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err(OLD_EXCEL.into());
    }
    if !bytes.starts_with(b"PK") {
        return Err(NOT_EXCEL.into());
    }
    let mut refused = Vec::new();
    let mut schemes: Vec<Scheme> = Vec::new();
    for found in sheet::schemes_as_found(bytes)? {
        match found {
            Ok(scheme) if scheme.securities.is_empty() => {}
            Ok(scheme) if scheme.as_of.is_none() => refused.push(format!(
                "{} does not say which date its holdings are for",
                scheme.name
            )),
            Ok(scheme) => schemes.push(scheme),
            Err(why) => refused.push(why),
        }
    }
    // Two tables for one fund: neither can be told to be the right one.
    let twice: Vec<String> = schemes
        .iter()
        .enumerate()
        .filter(|(at, s)| {
            schemes[..*at]
                .iter()
                .any(|earlier| plain_name(&earlier.name) == plain_name(&s.name))
        })
        .map(|(_, s)| plain_name(&s.name))
        .collect();
    for name in &twice {
        if let Some(listed) = schemes.iter().find(|s| plain_name(&s.name) == *name) {
            refused.push(format!("{} is listed twice in the file", listed.name));
        }
        schemes.retain(|s| plain_name(&s.name) != *name);
    }
    if schemes.is_empty() {
        let why = if refused.is_empty() {
            "No scheme's holdings could be found in the file. Its layout may not be one this app reads."
                .to_string()
        } else {
            format!("Nothing in the file can be used: {}.", refused.join("; "))
        };
        return Err(why);
    }
    Ok(Contents { schemes, refused })
}

/// Reads and understands the file in this process.
pub fn read_here(path: &Path) -> Result<Contents, String> {
    let file = std::fs::File::open(path).map_err(|_| NO_FILE.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_DOWNLOAD as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| NO_FILE.to_string())?;
    judge(&bytes)
}

/// The second process: the file's path on standard input, the answer on output.
pub fn answer(input: &[u8]) -> Vec<u8> {
    let outcome = serde_json::from_slice::<PathBuf>(input)
        .map_err(|_| NO_FILE.to_string())
        .and_then(|path| read_here(&path));
    serde_json::to_vec(&outcome).unwrap_or_default()
}

/// Reads the file with `reader`, this program, as a second process.
pub async fn read_apart(reader: &Path, path: PathBuf) -> Result<Contents, String> {
    let request = serde_json::to_vec(&path).map_err(|_| NO_FILE)?;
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
    serde_json::from_slice::<Result<Contents, String>>(&output.stdout)
        .map_err(|_| STOPPED.to_string())?
}
