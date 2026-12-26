//! The binary as the app runs it.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const TOKEN: &str = "test-token-test-token-test-token-0123456789";

struct Backend {
    child: Child,
    base: String,
}

/// A data folder of its own, so no test touches the real one.
fn data_folder() -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("aifrs-test-{}-{n}", std::process::id()))
}

impl Backend {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_aifrs-backend"))
            .env("AIFRS_TOKEN", TOKEN)
            .env("AIFRS_DATA_DIR", data_folder())
            // Nothing listens here: these tests reach no outside service.
            .env("AIFRS_SOURCES", "http://127.0.0.1:9")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the backend starts");
        let mut line = String::new();
        BufReader::new(child.stdout.take().expect("stdout is piped"))
            .read_line(&mut line)
            .expect("the backend reports its port");
        let port: u16 = line
            .trim()
            .strip_prefix("AIFRS_READY port=")
            .expect("a ready line")
            .parse()
            .expect("a port number");
        Self {
            child,
            base: format!("http://127.0.0.1:{port}"),
        }
    }

    fn exit_status(&mut self) -> ExitStatus {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().expect("the child can be polled") {
                return status;
            }
            assert!(Instant::now() < deadline, "the backend did not exit");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        // Ask first: a killed process writes no coverage data.
        drop(self.child.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(10);
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[tokio::test]
async fn health_needs_the_token() {
    let backend = Backend::start();
    let client = reqwest::Client::new();
    let url = format!("{}/health", backend.base);

    assert_eq!(client.get(&url).send().await.unwrap().status(), 401);
    let wrong = client.get(&url).bearer_auth("x".repeat(TOKEN.len()));
    assert_eq!(wrong.send().await.unwrap().status(), 401);

    let response = client.get(&url).bearer_auth(TOKEN).send().await.unwrap();
    assert_eq!(response.status(), 200);
    let body: serde_json::Value = response.json().await.unwrap();
    assert_eq!(body["status"], "ok");

    let missing = client
        .get(format!("{}/nope", backend.base))
        .bearer_auth(TOKEN);
    assert_eq!(missing.send().await.unwrap().status(), 404);
}

#[tokio::test]
async fn shutdown_stops_the_process() {
    let mut backend = Backend::start();
    let response = reqwest::Client::new()
        .post(format!("{}/shutdown", backend.base))
        .bearer_auth(TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 202);
    assert!(backend.exit_status().success());
}

#[test]
fn closing_stdin_stops_the_process() {
    let mut backend = Backend::start();
    drop(backend.child.stdin.take());
    assert!(backend.exit_status().success());
}

#[test]
fn a_missing_or_short_token_is_refused() {
    for token in ["", "short"] {
        let output = Command::new(env!("CARGO_BIN_EXE_aifrs-backend"))
            .env("AIFRS_TOKEN", token)
            .stdin(Stdio::null())
            .output()
            .expect("the backend runs");
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("AIFRS_TOKEN"));
    }
}
