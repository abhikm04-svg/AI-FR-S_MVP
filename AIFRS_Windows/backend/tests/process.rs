//! The binary as the app runs it.

mod common;
#[path = "support/statement.rs"]
mod invented;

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

/// Nothing listens here: most of these tests reach no outside service.
const NOWHERE: &str = "http://127.0.0.1:9";

fn command(folder: &std::path::Path, sources: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_aifrs-backend"));
    command
        .env("AIFRS_TOKEN", TOKEN)
        .env("AIFRS_DATA_DIR", folder)
        .env("AIFRS_SOURCES", sources);
    command
}

impl Backend {
    fn start() -> Self {
        Self::spawn(command(&data_folder(), NOWHERE))
    }

    fn spawn(mut command: Command) -> Self {
        let mut child = command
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

#[tokio::test]
async fn a_second_backend_on_the_same_data_leaves_the_first_alone() {
    let folder = data_folder();
    let first = Backend::spawn(command(&folder, NOWHERE));
    let data = rusqlite::Connection::open(folder.join("aifrs.sqlite")).unwrap();
    data.execute(
        "INSERT INTO analysis_sessions (id, user_id, goal, user_prefs, status, created_at)
         VALUES ('s', 'u', 'g', '{}', 'running', '1')",
        [],
    )
    .unwrap();

    let second = command(&folder, NOWHERE)
        .stdin(Stdio::piped())
        .output()
        .unwrap();
    assert!(!second.status.success());
    let said = String::from_utf8_lossy(&second.stderr);
    assert!(said.contains("already running"), "{said}");
    let status: String = data
        .query_row("SELECT status FROM analysis_sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(status, "running");
    drop(first);
}

#[tokio::test]
async fn a_service_on_this_pc_is_not_reached_through_a_proxy() {
    let fake = std::sync::Arc::new(common::fakes::Fake::default());
    let stand_in = fake.serve().await;
    // A proxy that only notes what it was asked for.
    let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", proxy.local_addr().unwrap());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let noted = seen.clone();
    std::thread::spawn(move || {
        for connection in proxy.incoming().flatten() {
            let mut line = String::new();
            let _ = BufReader::new(connection).read_line(&mut line);
            noted.lock().unwrap().push(line);
        }
    });
    let mut command = command(&data_folder(), &stand_in);
    command
        .env("HTTP_PROXY", &address)
        .env("http_proxy", &address)
        // Nothing exempts this PC, as where proxy settings do not.
        .env_remove("NO_PROXY")
        .env_remove("no_proxy");
    let backend = Backend::spawn(command);

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let settings = serde_json::json!({"update": {"id": "custom", "model": "local",
        "base_url": format!("{stand_in}/llm/custom")}});
    let put = client
        .put(format!("{}/api/settings", backend.base))
        .bearer_auth(TOKEN)
        .json(&settings);
    assert_eq!(put.send().await.unwrap().status(), 200);
    let result: serde_json::Value = client
        .post(format!("{}/api/settings/test", backend.base))
        .bearer_auth(TOKEN)
        .json(&serde_json::json!({"id": "custom"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(result["ok"], true, "{result}");
    let asked = seen.lock().unwrap().join("");
    assert!(!asked.contains("/llm/"), "{asked}");
}

/// The running app reads a statement in a second process of its own, and
/// nothing about the investor reaches its output.
#[tokio::test]
async fn a_statement_is_read_apart_and_nothing_is_logged() {
    let folder = data_folder();
    std::fs::create_dir_all(&folder).unwrap();
    let statement = folder.join("cas.pdf");
    let pages = invented::detailed("31-Dec-2025");
    std::fs::write(&statement, invented::pdf(&pages, invented::PASSWORD)).unwrap();
    let mut command = command(&folder, NOWHERE);
    command.stderr(Stdio::piped());
    let mut backend = Backend::spawn(command);
    let client = reqwest::Client::new();
    let read = |password: &str| {
        client
            .post(format!("{}/api/portfolio/read", backend.base))
            .bearer_auth(TOKEN)
            .header("X-User-Id", "user-one-0001")
            .json(&serde_json::json!({ "path": statement, "password": password }))
            .send()
    };
    let good = read(invented::PASSWORD).await.unwrap();
    assert!(good.status().is_success());
    let good: serde_json::Value = good.json().await.unwrap();
    assert_eq!(good["holdings"].as_array().unwrap().len(), 2);
    let bad = read("zz-secret-guess").await.unwrap();
    let bad = bad.text().await.unwrap();
    assert!(bad.contains("password does not open"), "{bad}");

    drop(backend.child.stdin.take());
    assert!(backend.exit_status().success());
    let mut log = String::new();
    std::io::Read::read_to_string(&mut backend.child.stderr.take().unwrap(), &mut log).unwrap();
    for secret in invented::PERSONAL.iter().chain(&["zz-secret", "ZZNAME"]) {
        assert!(!log.contains(secret), "{secret} was logged: {log}");
    }
    drop(backend);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn the_reading_process_answers_even_nonsense() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_aifrs-backend"))
        .arg("read-statement")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), b"nonsense").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("could not be opened"));
}

#[test]
fn a_holdings_file_is_read_in_a_process_of_its_own() {
    let folder = data_folder();
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("chosen.xlsx");
    let file = common::fakes::workbook::ppfas(
        "Alpha Flexi Cap Fund",
        "30-11-2026",
        &[("Alpha", "INE000A01011", "0.5")],
    );
    std::fs::write(&path, file).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_aifrs-backend"))
        .arg("read-holdings")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = serde_json::to_vec(&path).unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), &request).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(answer["Ok"]["schemes"][0]["name"], "Alpha Flexi Cap Fund");
}
