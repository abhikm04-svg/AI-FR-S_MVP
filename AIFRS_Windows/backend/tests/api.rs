//! The whole backend over HTTP, with every outside service faked.

mod common;
#[path = "support/statement.rs"]
mod invented;

use aifrs_backend::report::{DISCLAIMER, DISCLAIMER_NO_AI};
use aifrs_backend::secrets::Vault;
use aifrs_backend::server::{AppState, router};
use common::fakes::{Fake, GOOD_KEY};
use jiff::Timestamp;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const TOKEN: &str = "test-token-test-token-test-token-0123456789";
const USER: &str = "user-one-0001";

/// Reversible but not readable, standing in for Windows' protection.
struct FakeVault;

impl Vault for FakeVault {
    fn protect(&self, plain: &[u8]) -> Option<Vec<u8>> {
        Some(plain.iter().map(|b| b ^ 0x5a).collect())
    }

    fn unprotect(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        Some(sealed.iter().map(|b| b ^ 0x5a).collect())
    }
}

struct World {
    fake: Arc<Fake>,
    stand_in: String,
    base: String,
    folder: PathBuf,
    client: reqwest::Client,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

async fn serve(folder: &std::path::Path, stand_in: &str) -> String {
    let app = aifrs_backend::assemble(folder, Some(stand_in), Box::new(FakeVault)).unwrap();
    listen(app).await
}

async fn listen(app: Arc<aifrs_backend::api::App>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let routes = router(AppState::new(TOKEN, app));
    tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
    base
}

async fn world() -> World {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!(
        "aifrs-api-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let fake = Arc::new(Fake::default());
    let stand_in = fake.serve().await;
    let base = serve(&folder, &stand_in).await;
    World {
        fake,
        stand_in,
        base,
        folder,
        client: reqwest::Client::new(),
    }
}

impl World {
    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.call_as(USER, method, path, body).await
    }

    async fn call_as(
        &self,
        user: &str,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut request = self
            .client
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(TOKEN)
            .header("X-User-Id", user);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.unwrap();
        let status = response.status();
        let text = response.text().await.unwrap();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn get(&self, path: &str) -> Value {
        let (status, body) = self.call(Method::GET, path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        body
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        let (status, answer) = self.call(Method::POST, path, Some(body)).await;
        assert!(status.is_success(), "{path}: {status} {answer}");
        answer
    }

    async fn settle(&self, change: Value) -> Value {
        let (status, body) = self.call(Method::PUT, "/api/settings", Some(change)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }

    /// Downloads the fund prices and waits for it to finish.
    async fn ingest(&self) {
        self.post("/api/ingestion", json!({})).await;
        for _ in 0..500 {
            if self.get("/api/ingestion").await["run"]["status"] == "completed" {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the download did not finish");
    }

    /// Creates a run, waits for its end and returns the detail.
    async fn analyse(&self, request: Value) -> Value {
        let id = self.post("/api/sessions", request).await["id"]
            .as_str()
            .unwrap()
            .to_string();
        self.post(&format!("/api/sessions/{id}/run"), json!({}))
            .await;
        // The stream ends when the run does.
        let events = self.events(&id).await;
        assert!(events.len() > 1 || events[0]["session_status"] != "running");
        self.get(&format!("/api/sessions/{id}")).await
    }

    async fn events(&self, id: &str) -> Vec<Value> {
        let text = tokio::time::timeout(
            Duration::from_secs(60),
            self.client
                .get(format!("{}/api/sessions/{id}/stream", self.base))
                .bearer_auth(TOKEN)
                .header("X-User-Id", USER)
                .send()
                .await
                .unwrap()
                .text(),
        )
        .await
        .expect("the run ends")
        .unwrap();
        text.lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .map(|data| serde_json::from_str(data).unwrap())
            .collect()
    }
}

fn request() -> Value {
    json!({
        "instruments": ["Stocks", "Mutual Funds/ETFs", "Gold/Commodities"],
        "risk": "Moderate",
        "target_return": "12",
        "goal_type": "wealth_creation",
        "horizon_years": 5,
        "capital": 500000,
    })
}

/// A request whose portfolio keeps both flexi- and large-cap funds: at Aggressive the
/// large-company share is small enough for them.
fn both_funds_request() -> Value {
    let mut wanted = request();
    wanted["risk"] = json!("Aggressive");
    wanted
}

fn report(detail: &Value) -> &str {
    detail["final_thesis"].as_str().unwrap()
}

/// Every report ends with the disclaimer for whoever wrote it.
fn assert_disclaimed(detail: &Value) {
    let wrote_by_ai = !detail["report_source"].as_str().unwrap_or("").is_empty();
    let wording = if wrote_by_ai {
        DISCLAIMER
    } else {
        DISCLAIMER_NO_AI
    };
    assert!(
        report(detail).trim_end().ends_with(wording.trim()),
        "{}",
        report(detail)
    );
}

#[tokio::test]
async fn a_run_without_ai_gives_every_number_and_the_plain_report() {
    let w = world().await;
    w.ingest().await;
    let detail = w.analyse(request()).await;
    assert_eq!(detail["status"], "completed", "{detail}");
    assert_disclaimed(&detail);
    assert!(report(&detail).contains("No AI provider is connected"));
    assert_eq!(detail["report_source"], "");
    assert!(!detail["portfolio"].as_array().unwrap().is_empty());
    assert!(detail["backtest"]["portfolio"]["cagr_pct"].is_number());
    assert_eq!(detail["disclaimer"], DISCLAIMER.trim());
    let stock = detail["analyzed_metrics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["instrument_type"] == "Stocks")
        .expect("a stock passed the screen");
    assert_eq!(stock["pe_ratio"], "25.00");

    let id = detail["id"].as_str().unwrap();
    let history = w.get(&format!("/api/sessions/{id}/price-history")).await;
    let first = history.as_object().unwrap().values().next().unwrap();
    assert_eq!(first[0]["value"], 100.0);
    assert_eq!(w.get("/api/sessions").await[0]["id"], id);

    // A new process forgets the cached prices and reads the same history.
    let again = serve(&w.folder, &w.stand_in).await;
    let other = World {
        base: again,
        folder: PathBuf::from("/nonexistent"),
        fake: w.fake.clone(),
        stand_in: w.stand_in.clone(),
        client: w.client.clone(),
    };
    assert_eq!(
        other
            .get(&format!("/api/sessions/{id}/price-history"))
            .await,
        history
    );
    // Without funds, whose prices are stored, a chart needs the price service.
    let mut shares = request();
    shares["instruments"] = json!(["Stocks"]);
    shares["risk"] = json!("Aggressive");
    let detail = w.analyse(shares).await;
    assert_eq!(detail["status"], "completed", "{detail}");
    let id = detail["id"].as_str().unwrap();
    w.fake.fail("/yahoo-query2", 500);
    let fourth = serve(&w.folder, &w.stand_in).await;
    let broken = World {
        base: fourth,
        folder: PathBuf::from("/nonexistent"),
        fake: w.fake.clone(),
        stand_in: w.stand_in.clone(),
        client: w.client.clone(),
    };
    let (status, body) = broken
        .call(
            Method::GET,
            &format!("/api/sessions/{id}/price-history"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
    assert!(
        body["detail"].as_str().unwrap().contains("failed"),
        "{body}"
    );
}

#[tokio::test]
async fn each_provider_writes_the_report_and_code_adds_the_disclaimer() {
    let w = world().await;
    w.ingest().await;
    let custom = format!("{}/llm/custom", w.stand_in);
    for (id, key, model, by) in [
        ("gemini", GOOD_KEY, "", "Gemini gemini-3.5-flash"),
        ("claude", GOOD_KEY, "", "Claude claude-sonnet-5-6"),
        ("openai", GOOD_KEY, "", "OpenAI gpt-6.3-astra"),
        ("openrouter", GOOD_KEY, "", "OpenRouter openrouter/auto"),
        ("custom", "", "local-model", "custom provider local-model"),
    ] {
        if id == "custom" {
            w.settle(json!({"update": {"id": id, "base_url": custom}}))
                .await;
        }
        w.settle(json!({"provider": id, "update": {"id": id, "key": key, "model": model}}))
            .await;
        // The model leaves the disclaimer out and writes its own heading.
        *w.fake.reply.lock().unwrap() =
            "# **Summary**\nA steady mix.\n# **Disclaimer**\nTrust me.".into();
        let detail = w.analyse(request()).await;
        assert_eq!(detail["report_source"], by, "{}", report(&detail));
        assert!(report(&detail).contains("A steady mix."));
        assert!(!report(&detail).contains("Trust me"));
        assert_disclaimed(&detail);
    }
    let prompt = w.fake.prompt.lock().unwrap().clone();
    assert!(prompt.contains("not an investment adviser"));
    assert!(prompt.contains("target_asset_class_mix_pct"));
    // The AI is given rates only with their dates.
    assert!(
        prompt.contains("\"dated\": \"2026-12-23\"") || prompt.contains("\"dated\":\"2026-12-23\"")
    );
}

#[tokio::test]
async fn a_failing_or_advising_model_gives_the_plain_report() {
    let w = world().await;
    w.ingest().await;
    w.settle(json!({"provider": "claude"})).await;
    let detail = w.analyse(request()).await;
    assert!(report(&detail).contains("Claude is chosen but not set up"));
    assert_disclaimed(&detail);

    w.settle(json!({"update": {"id": "claude", "key": "wrong-key"}}))
        .await;
    let detail = w.analyse(request()).await;
    assert!(report(&detail).contains("the Claude API key was rejected"));
    assert_disclaimed(&detail);

    w.settle(json!({"update": {"id": "claude", "key": GOOD_KEY}}))
        .await;
    *w.fake.reply.lock().unwrap() = "We recommend you buy these.".into();
    let detail = w.analyse(request()).await;
    assert!(report(&detail).contains("read as advice"));
    assert!(!report(&detail).contains("We recommend"));
    assert_disclaimed(&detail);

    *w.fake.reply.lock().unwrap() = "  ".into();
    let detail = w.analyse(request()).await;
    assert!(report(&detail).contains("the Claude request was refused"));
    assert_disclaimed(&detail);
}

#[tokio::test]
async fn a_target_below_the_money_put_in_is_not_called_a_chance() {
    let w = world().await;
    let mut modest = request();
    modest["target_amount"] = json!(100_000);
    modest["tax"] = json!({"slab_pct": 30, "exit_load_pct": 1, "trading_cost_pct": 0.1});
    let detail = w.analyse(modest).await;
    let said = report(&detail);
    assert!(
        said.contains("after tax and costs: needs no growth"),
        "{said}"
    );
    assert!(!said.contains(": 100%."), "{said}");
}

#[tokio::test]
async fn a_run_that_cannot_work_fails_with_the_reason_and_the_step() {
    let w = world().await;
    let mut impossible = request();
    // Shares are not held for money needed within a year, so nothing is left.
    impossible["instruments"] = json!(["Stocks"]);
    impossible["horizon_years"] = json!(1);
    let detail = w.analyse(impossible).await;
    assert_eq!(detail["status"], "failed");
    let events = w.events(detail["id"].as_str().unwrap()).await;
    assert_eq!(events[0]["failed_step"], "analyst", "{events:?}");
    assert_eq!(events[0]["error_message"], detail["error_message"]);

    w.fake.fail("/yahoo-query2", 403);
    let detail = w.analyse(request()).await;
    assert_eq!(
        detail["error_message"],
        "Yahoo Finance price download failed: HTTP 403"
    );
    let events = w.events(detail["id"].as_str().unwrap()).await;
    assert_eq!(events[0]["failed_step"], "researcher");
}

#[tokio::test]
async fn requests_are_checked() {
    let w = world().await;
    for (field, value) in [
        ("instruments", json!([])),
        ("instruments", json!(["Stocks", "Stocks"])),
        ("instruments", json!(["Bonds"])),
        ("risk", json!("Reckless")),
        ("risk", json!(["Moderate", "Conservative"])),
        ("target_return", json!("40")),
        ("goal_type", json!("lottery")),
        ("horizon_years", json!(0.1)),
        ("capital", json!(-1)),
        ("target_amount", json!(2e12)),
        ("horizon_years", json!("ten")),
        ("monthly_sip", json!(0)),
        ("monthly_sip", json!(2e9)),
        ("monthly_sip", json!(100.5)),
        ("step_up_pct", json!(-1)),
        ("step_up_pct", json!(60)),
        ("step_up_pct", json!(7.255)),
        ("inflation_pct", json!(-1)),
        ("inflation_pct", json!(21)),
        ("inflation_pct", json!(4.005)),
        // Neither a target amount nor a rate is in the plain request.
        ("target_in_todays_money", json!(true)),
        (
            "tax",
            json!({"slab_pct": 12, "exit_load_pct": 1, "trading_cost_pct": 0.1}),
        ),
        (
            "tax",
            json!({"slab_pct": 30, "surcharge_pct": 5, "exit_load_pct": 1, "trading_cost_pct": 0.1}),
        ),
        (
            "tax",
            json!({"slab_pct": 30, "exit_load_pct": 6, "trading_cost_pct": 0.1}),
        ),
        (
            "tax",
            json!({"slab_pct": 30, "exit_load_pct": 1, "trading_cost_pct": 3}),
        ),
    ] {
        let mut bad = request();
        bad[field] = value;
        let (status, body) = w.call(Method::POST, "/api/sessions", Some(bad)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{field}: {body}");
        assert!(body["detail"].is_string());
    }
    let mut range = request();
    range["risk"] = json!(["Conservative", "Moderate"]);
    range["target_return"] = json!("30+");
    let id = w.post("/api/sessions", range).await["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (status, _) = w.call_as("short", Method::GET, "/api/sessions", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Another installation's run reads as absent.
    for path in ["", "/stream", "/price-history"] {
        let path = format!("/api/sessions/{id}{path}");
        let (status, _) = w.call_as("user-two-0002", Method::GET, &path, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
    }
    let pending = w.get(&format!("/api/sessions/{id}")).await;
    assert_eq!(pending["status"], "pending");
    assert!(pending["final_thesis"].is_null());
    assert_eq!(
        w.client
            .get(format!("{}/api/sessions", w.base))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn runs_and_streams_are_limited() {
    let w = world().await;
    w.ingest().await;
    let mut ids = Vec::new();
    for _ in 0..3 {
        let created = w.post("/api/sessions", request()).await;
        ids.push(created["id"].as_str().unwrap().to_string());
    }
    // A provider that does not answer keeps the runs going.
    let hold = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", hold.local_addr().unwrap());
    w.settle(json!({"provider": "custom",
                    "update": {"id": "custom", "base_url": address, "model": "m"}}))
        .await;
    let mut codes = Vec::new();
    for id in &ids {
        let path = format!("/api/sessions/{id}/run");
        codes.push(w.call(Method::POST, &path, None).await.0.as_u16());
    }
    assert_eq!(codes, [202, 202, 429]);
    let again = format!("/api/sessions/{}/run", ids[0]);
    assert_eq!(
        w.call(Method::POST, &again, None).await.0,
        StatusCode::CONFLICT
    );

    let open = |id: String| {
        w.client
            .get(format!("{}/api/sessions/{id}/stream", w.base))
            .bearer_auth(TOKEN)
            .header("X-User-Id", USER)
            .send()
    };
    let mut streams = Vec::new();
    for _ in 0..5 {
        streams.push(open(ids[0].clone()).await.unwrap());
    }
    assert_eq!(
        open(ids[0].clone()).await.unwrap().status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    drop(streams);

    // The list says what each analysis was asked for.
    let listed = w.get("/api/sessions").await;
    assert_eq!(listed[0]["risk"], "Moderate");
    assert!(listed[0]["horizon_years"].is_number() && listed[0]["mix"].is_object());

    // Stopping a run ends it, says so, and frees its place.
    let cancel = format!("/api/sessions/{}/cancel", ids[1]);
    w.post(&cancel, json!({})).await;
    let events = w.events(&ids[1]).await;
    assert_eq!(events.last().unwrap()["session_status"], "failed");
    let stopped = w.get(&format!("/api/sessions/{}", ids[1])).await;
    assert_eq!(stopped["error_message"], "You stopped this analysis.");
    for _ in 0..200 {
        if w.call(Method::POST, &cancel, None).await.0 == StatusCode::CONFLICT {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        w.call(Method::POST, &cancel, None).await.0,
        StatusCode::CONFLICT
    );
    let third = format!("/api/sessions/{}/run", ids[2]);
    assert_eq!(w.call(Method::POST, &third, None).await.0.as_u16(), 202);

    // A restart marks what was running as interrupted.
    let restarted = serve(&w.folder, &w.stand_in).await;
    let detail: Value = w
        .client
        .get(format!("{restarted}/api/sessions/{}", ids[0]))
        .bearer_auth(TOKEN)
        .header("X-User-Id", USER)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(detail["status"], "failed");
    assert!(
        detail["error_message"]
            .as_str()
            .unwrap()
            .contains("app was closed")
    );
    drop(hold);
}

#[tokio::test]
async fn keys_are_stored_protected_and_never_returned() {
    let w = world().await;
    let settings = w
        .settle(json!({"provider": "openai", "update": {"id": "openai", "key": "sk-very-secret"}}))
        .await;
    assert_eq!(settings["provider"], "openai");
    let openai = settings["providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "openai")
        .unwrap()
        .clone();
    assert_eq!(openai["has_key"], true);
    assert!(!settings.to_string().contains("sk-very-secret"));
    for entry in std::fs::read_dir(&w.folder).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        assert!(!bytes.windows(14).any(|b| b == b"sk-very-secret"));
    }

    // A new address forgets the key, so it is only sent where it was meant.
    let settings = w
        .settle(json!({"update": {"id": "openai", "base_url": "https://example.com/"}}))
        .await;
    assert!(!settings.to_string().contains("\"has_key\":true"));
    for bad in [
        "http://example.com",
        "ftp://x",
        "nonsense",
        "https://u:p@example.com",
    ] {
        let change = json!({"update": {"id": "openai", "base_url": bad}});
        let (status, _) = w.call(Method::PUT, "/api/settings", Some(change)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    }
    let (status, _) = w
        .call(
            Method::PUT,
            "/api/settings",
            Some(json!({"provider": "nobody"})),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let settings = w
        .settle(json!({"provider": "", "update": {"id": "openai", "base_url": ""}}))
        .await;
    assert!(settings["provider"].is_null());
}

#[tokio::test]
async fn a_provider_can_be_tested_and_its_models_listed() {
    let w = world().await;
    for id in ["gemini", "claude", "openai", "openrouter"] {
        let answer = w.post("/api/settings/test", json!({"id": id})).await;
        assert_eq!(answer["ok"], false, "{id}");
        assert!(
            answer["message"]
                .as_str()
                .unwrap()
                .contains("key was rejected")
        );
        let (status, _) = w
            .call(Method::GET, &format!("/api/settings/models?id={id}"), None)
            .await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        w.settle(json!({"update": {"id": id, "key": GOOD_KEY}}))
            .await;
        let answer = w.post("/api/settings/test", json!({"id": id})).await;
        assert_eq!(answer["ok"], true, "{answer}");
        let models = w.get(&format!("/api/settings/models?id={id}")).await;
        assert!(!models["models"].as_array().unwrap().is_empty());
    }
    assert_eq!(
        w.get("/api/settings/models?id=gemini").await["models"],
        json!(["gemini-3.5-flash"])
    );
    w.settle(json!({"update": {"id": "openai", "model": "gone-model"}}))
        .await;
    let answer = w.post("/api/settings/test", json!({"id": "openai"})).await;
    assert!(
        answer["message"]
            .as_str()
            .unwrap()
            .contains("model was not found")
    );
    let (status, _) = w
        .call(
            Method::POST,
            "/api/settings/test",
            Some(json!({"id": "custom"})),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn signing_in_with_openrouter_stores_a_key() {
    let w = world().await;
    assert_eq!(w.get("/api/connect/openrouter").await["state"], "idle");

    // What the browser would do: open the page, then follow the redirect back.
    let callback = |url: &str| {
        let url = reqwest::Url::parse(url).unwrap();
        assert!(url.as_str().starts_with(&w.stand_in));
        let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(query["code_challenge"].len(), 43);
        query["callback_url"].replace("localhost", "127.0.0.1")
    };
    let wait_for = |state: &'static str| {
        let w = &w;
        async move {
            for _ in 0..200 {
                let status = w.get("/api/connect/openrouter").await;
                if status["state"] == state {
                    return status;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("never {state}");
        }
    };
    let url = w.post("/api/connect/openrouter", json!({})).await["url"]
        .as_str()
        .unwrap()
        .to_string();
    let abandoned = callback(&url);
    let url = w.post("/api/connect/openrouter", json!({})).await["url"]
        .as_str()
        .unwrap()
        .to_string();
    wait_for("waiting").await;
    let page = w
        .client
        .get(format!("{}?code=wrong", callback(&url)))
        .send()
        .await
        .unwrap();
    assert!(page.text().await.unwrap().contains("did not work"));
    assert!(wait_for("failed").await["message"].is_string());
    // The earlier attempt's listener is gone.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(w.client.get(&abandoned).send().await.is_err());

    let url = w.post("/api/connect/openrouter", json!({})).await["url"]
        .as_str()
        .unwrap()
        .to_string();
    let page = w
        .client
        .get(format!("{}?code=good-code", callback(&url)))
        .send()
        .await
        .unwrap();
    assert!(page.text().await.unwrap().contains("Connected"));
    wait_for("connected").await;
    let settings = w.get("/api/settings").await;
    assert_eq!(settings["provider"], "openrouter");
    assert_eq!(settings["providers"][0]["has_key"], true);

    let url = w.post("/api/connect/openrouter", json!({})).await["url"]
        .as_str()
        .unwrap()
        .to_string();
    w.client.get(callback(&url)).send().await.unwrap();
    assert!(
        wait_for("failed").await["message"]
            .as_str()
            .unwrap()
            .contains("cancelled")
    );
}

#[tokio::test]
async fn a_second_download_is_refused_while_one_runs() {
    let w = world().await;
    let db = aifrs_backend::db::Db::open(&w.folder.join("aifrs.sqlite")).unwrap();
    db.start_run(Timestamp::now()).unwrap();
    let (status, _) = w.call(Method::POST, "/api/ingestion", None).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn a_cut_off_answer_gives_the_plain_report() {
    let w = world().await;
    w.ingest().await;
    w.fake.cut_off.store(true, Ordering::Relaxed);
    for (id, name) in [
        ("gemini", "Gemini"),
        ("claude", "Claude"),
        ("openai", "OpenAI"),
        ("openrouter", "OpenRouter"),
    ] {
        w.settle(json!({"provider": id, "update": {"id": id, "key": GOOD_KEY}}))
            .await;
        let detail = w.analyse(request()).await;
        assert!(
            report(&detail).contains(&format!("the {name} answer was cut off")),
            "{}",
            report(&detail)
        );
        assert_eq!(detail["report_source"], "");
    }
}

#[tokio::test]
async fn a_model_that_never_answers_does_not_lose_the_analysis() {
    let w = world().await;
    w.ingest().await;
    let app = aifrs_backend::assemble(&w.folder, Some(&w.stand_in), Box::new(FakeVault)).unwrap();
    app.engine.set_run_limit(Duration::from_secs(20));
    let slow = World {
        base: listen(app).await,
        folder: PathBuf::from("/nonexistent"),
        fake: w.fake.clone(),
        stand_in: w.stand_in.clone(),
        client: w.client.clone(),
    };
    slow.settle(json!({"provider": "claude", "update": {"id": "claude", "key": GOOD_KEY}}))
        .await;
    w.fake.hang.store(true, Ordering::Relaxed);
    let detail = slow.analyse(request()).await;
    assert_eq!(detail["status"], "completed", "{detail}");
    assert!(report(&detail).contains("did not answer in time"));
    assert_disclaimed(&detail);
}

#[tokio::test]
async fn the_test_button_asks_once() {
    let w = world().await;
    w.settle(json!({"update": {"id": "claude", "key": GOOD_KEY, "model": "m"}}))
        .await;
    w.fake.fail("/llm/claude/v1/messages", 503);
    let result = w.post("/api/settings/test", json!({"id": "claude"})).await;
    assert_eq!(result["ok"], false);
    assert_eq!(w.fake.hits("/llm/claude/v1/messages"), 1);
}

#[tokio::test]
async fn prices_that_could_not_be_loaded_are_said() {
    let w = world().await;
    w.ingest().await;
    w.fake.fail("/yahoo-query2/v8/finance/chart/TCS", 404);
    let detail = w.analyse(request()).await;
    let warnings = detail["goal_assessment"]["warnings"].to_string();
    assert!(
        warnings.contains("could not be loaded for 1 of"),
        "{warnings}"
    );
}

#[tokio::test]
async fn a_result_that_cannot_be_read_is_shown_as_failed() {
    let w = world().await;
    let detail = w.analyse(request()).await;
    let id = detail["id"].as_str().unwrap();
    rusqlite::Connection::open(w.folder.join("aifrs.sqlite"))
        .unwrap()
        .execute(
            "UPDATE analysis_sessions SET state = '{\"analyzed_metrics\":null}', status = 'completed'",
            [],
        )
        .unwrap();
    let detail = w.get(&format!("/api/sessions/{id}")).await;
    assert_eq!(detail["status"], "failed", "{detail}");
    assert!(
        detail["error_message"]
            .as_str()
            .unwrap()
            .contains("could not be read")
    );
}

#[tokio::test]
async fn monthly_investing_is_simulated_and_reported() {
    let w = world().await;
    w.ingest().await;
    let mut wanted = request();
    wanted["monthly_sip"] = json!(10_000);
    wanted["step_up_pct"] = json!(10);
    wanted["target_amount"] = json!(5_000_000);
    let detail = w.analyse(wanted).await;
    assert_eq!(detail["status"], "completed", "{detail}");

    let goal = &detail["backtest"]["goal_outcome"];
    assert_eq!(goal["monthly_sip_inr"], 10_000.0);
    assert_eq!(goal["step_up_pct"], 10.0);
    let years = goal["horizon_years"].as_f64().unwrap();
    assert_eq!(years.fract(), 0.0);
    let instalments: f64 = (0..years as i32).map(|y| 120_000.0 * 1.1f64.powi(y)).sum();
    let invested = goal["invested_inr"].as_f64().unwrap();
    assert!(
        (invested - 500_000.0 - instalments).abs() < 0.02,
        "{invested}"
    );
    let half = goal["needed_monthly_inr"].as_f64().unwrap();
    let likely = goal["needed_monthly_likely_inr"].as_f64().unwrap();
    assert!(likely >= half, "{likely} {half}");
    let written = report(&detail);
    assert!(written.contains("The simulation invests ₹10,000 a month, rising 10% a year"));
    assert!(written.contains("Monthly amount that reached ₹50,00,000"));
    assert!(written.contains("at the start of each month, stepped up 10% every 12 months"));
    assert!(written.contains("can differ by a point or two"));
    assert!(
        detail["backtest"]["limitations"]
            .to_string()
            .contains("invests the monthly amount at the start of each month")
    );
    let split: f64 = detail["portfolio"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["sip_inr"].as_f64().unwrap())
        .sum();
    assert_eq!(split, 10_000.0);
    assert_disclaimed(&detail);
}

#[test]
fn sessions_saved_before_monthly_investing_still_read() {
    let prefs: aifrs_backend::model::UserPrefs = serde_json::from_value(json!({
        "instruments": ["Stocks"], "risk": "Moderate", "target_return": "12",
        "horizon": "10 years", "goal": "Wealth creation"
    }))
    .unwrap();
    assert_eq!((prefs.monthly_sip, prefs.step_up_pct), (None, None));
    assert_eq!(
        (prefs.inflation_pct, prefs.target_in_todays_money),
        (None, false)
    );
    let position: aifrs_backend::model::PortfolioPosition = serde_json::from_value(json!({
        "ticker": "A", "name": "A", "instrument_type": "Stocks", "asset_class": "equity",
        "weight_pct": 100.0, "goal_score": null, "amount_inr": null
    }))
    .unwrap();
    assert_eq!(position.sip_inr, None);
}

#[tokio::test]
async fn a_step_up_of_nothing_is_never_called_stepped_up() {
    let w = world().await;
    w.ingest().await;
    let mut wanted = request();
    wanted["monthly_sip"] = json!(10_000);
    wanted["step_up_pct"] = json!(0);
    wanted["target_amount"] = json!(5_000_000);
    let detail = w.analyse(wanted).await;
    assert_eq!(detail["status"], "completed", "{detail}");
    assert!(detail["backtest"]["goal_outcome"]["step_up_pct"].is_null());
    let written = report(&detail);
    assert!(!written.contains("stepped up") && !written.contains("rising 0%"));
}

#[tokio::test]
async fn a_target_in_todays_rupees_is_inflated_and_reported() {
    let w = world().await;
    w.ingest().await;
    let mut wanted = request();
    wanted["target_amount"] = json!(1_000_000);
    wanted["inflation_pct"] = json!(4);
    wanted["target_in_todays_money"] = json!(true);
    wanted["monthly_sip"] = json!(5_000);
    let detail = w.analyse(wanted).await;
    assert_eq!(detail["status"], "completed", "{detail}");

    let goal = &detail["backtest"]["goal_outcome"];
    let years = goal["horizon_years"].as_f64().unwrap();
    let then = 1_000_000.0 * 1.04f64.powf(years);
    assert!((goal["target_inr"].as_f64().unwrap() - then).abs() < 0.01);
    assert_eq!(goal["needed_for_inr"], goal["target_inr"]);
    assert!((goal["target_today_inr"].as_f64().unwrap() - 1_000_000.0).abs() < 0.01);
    let typical = goal["p50_inr"].as_f64().unwrap() / 1.04f64.powf(years);
    assert!((goal["p50_today_inr"].as_f64().unwrap() - typical).abs() < 0.01);
    let written = report(&detail);
    assert!(written.contains("At an assumed 4% inflation a year"));
    assert!(written.contains("outcomes in today's rupees, at 4% inflation"));
    assert!(
        detail["backtest"]["limitations"]
            .to_string()
            .contains("assume inflation of 4% in every year")
    );
    assert_disclaimed(&detail);
}

#[tokio::test]
async fn a_rate_with_no_amounts_says_nothing_about_todays_rupees() {
    let w = world().await;
    w.ingest().await;
    let mut wanted = request();
    wanted["capital"] = json!(null);
    wanted["inflation_pct"] = json!(4);
    let detail = w.analyse(wanted).await;
    assert_eq!(detail["status"], "completed", "{detail}");
    assert!(
        !detail["backtest"]["limitations"]
            .to_string()
            .contains("inflation of 4%")
    );
    assert!(!report(&detail).contains("today's rupees"));
}

#[tokio::test]
async fn results_after_tax_and_costs_sit_beside_those_before() {
    let w = world().await;
    w.ingest().await;
    let mut wanted = request();
    wanted["target_amount"] = json!(1_000_000);
    wanted["monthly_sip"] = json!(5_000);
    let before = w.analyse(wanted.clone()).await;
    wanted["tax"] = json!({"slab_pct": 30, "exit_load_pct": 1, "trading_cost_pct": 0.1});
    let detail = w.analyse(wanted).await;
    assert_eq!(detail["status"], "completed", "{detail}");

    let goal = &detail["backtest"]["goal_outcome"];
    let after = &goal["after_tax"];
    for (name, key) in [
        ("poor", "p10_inr"),
        ("typical", "p50_inr"),
        ("good", "p90_inr"),
    ] {
        let case = &after[name];
        let of = |field: &str| case[field].as_f64().unwrap();
        assert!((of("before_inr") - goal[key].as_f64().unwrap()).abs() < 0.02);
        assert!(
            (of("before_inr") - of("costs_inr") - of("tax_inr") - of("after_inr")).abs() < 0.02
        );
        assert!(
            of("costs_inr") > 0.0 && of("tax_inr") >= 0.0 && of("after_inr") < of("before_inr")
        );
    }
    assert!(after["probability_of_target"].as_f64() <= goal["probability_of_target"].as_f64());
    assert!(
        detail["backtest"]["rebalancing"]["assumptions"]
            .to_string()
            .contains("because you did not choose one")
    );
    let rebalancing = &detail["backtest"]["rebalancing"];
    let of = |field: &str| rebalancing[field].as_f64().unwrap();
    assert!(of("before_cagr_pct") >= of("after_costs_cagr_pct"));
    assert!(of("after_costs_cagr_pct") >= of("after_tax_cagr_pct"));
    assert_eq!(
        of("before_cagr_pct"),
        detail["backtest"]["portfolio"]["cagr_pct"]
            .as_f64()
            .unwrap()
    );
    let limits = detail["backtest"]["limitations"].to_string();
    assert!(!limits.contains("are not modelled") && limits.contains("not tax advice"));
    let written = report(&detail);
    assert!(written.contains("Typical outcome after tax and costs"));
    assert!(written.contains("Rules for tax year 2026-27"));
    assert!(written.contains("Yearly rebalancing:"));
    // The sources come last, after what they are sources for.
    let sources = written.find("# **Tax Assumptions and Sources**").unwrap();
    assert!(sources > written.find("# **Risk Factors**").unwrap());
    assert!(written.find("Rules for tax year").unwrap() > sources);
    assert!(written.contains("The amounts are before tax and costs."));
    assert!(!report(&before).contains("The amounts are before tax and costs."));
    assert_disclaimed(&detail);
    // Asking for the view changes nothing that was there without it.
    assert!(before["backtest"]["goal_outcome"]["after_tax"].is_null());
    assert!(
        before["backtest"]["limitations"]
            .to_string()
            .contains("are not modelled")
    );
}

/// The values the sliders start at, with `change` made to them.
fn moved(start: &Value, change: &Value) -> Value {
    let mut values = start["values"].clone();
    for (name, value) in change.as_object().unwrap() {
        values[name] = value.clone();
    }
    values
}

#[tokio::test]
async fn what_if_answers_from_the_finished_analysis() {
    let w = world().await;
    w.ingest().await;
    let mut wanted = request();
    wanted["target_amount"] = json!(1_000_000);
    wanted["monthly_sip"] = json!(5_000);
    wanted["inflation_pct"] = json!(4);
    wanted["tax"] = json!({"slab_pct": 30, "exit_load_pct": 1, "trading_cost_pct": 0.1});
    let detail = w.analyse(wanted).await;
    let id = detail["session_id"]
        .as_str()
        .or(detail["id"].as_str())
        .unwrap();
    let path = format!("/api/sessions/{id}/what-if");
    let start = w.get(&path).await;
    assert_eq!(start["values"]["capital"], json!(500_000.0));
    assert_eq!(start["values"]["horizon_years"], json!(5.0));
    assert_eq!(start["values"]["risk"], "Moderate");
    assert_eq!(start["risk_unavailable"], Value::Null);
    assert_eq!(start["notes"], json!([]));
    assert_eq!(start["user_prefs"]["target_amount"], json!(1_000_000.0));

    // Untouched sliders give the report's numbers, to the last digit.
    let same = w.post(&path, moved(&start, &json!({}))).await;
    assert_eq!(same["goal_outcome"], detail["backtest"]["goal_outcome"]);
    assert_eq!(same["notes"], json!([]));

    // More money never lowers the chance, before tax or after.
    let chances = async |field: &str, amounts: [u32; 4]| {
        let mut seen = (0.0, 0.0);
        for amount in amounts {
            let answer = w.post(&path, moved(&start, &json!({field: amount}))).await;
            let outcome = &answer["goal_outcome"];
            let now = (
                outcome["probability_of_target"].as_f64().unwrap(),
                outcome["after_tax"]["probability_of_target"]
                    .as_f64()
                    .unwrap(),
            );
            assert!(
                now.0 >= seen.0 && now.1 >= seen.1,
                "{field} {amount}: {now:?}"
            );
            seen = now;
        }
        assert!(seen.0 > 0.0);
    };
    chances("capital", [0, 300_000, 600_000, 2_000_000]).await;
    chances("monthly_sip", [0, 2_000, 8_000, 50_000]).await;

    let longer = w
        .post(
            &path,
            moved(&start, &json!({"horizon_years": 8, "step_up_pct": 10})),
        )
        .await;
    assert_eq!(longer["goal_outcome"]["horizon_years"], json!(8.0));
    assert_eq!(longer["goal_outcome"]["step_up_pct"], json!(10.0));
    assert!(longer["notes"].to_string().contains("may choose others"));

    // Beyond what is simulated, the answer says which years it is for.
    let longest = w
        .post(&path, moved(&start, &json!({"horizon_years": 45})))
        .await;
    assert_eq!(longest["goal_outcome"]["horizon_years"], json!(40.0));
    assert!(
        longest["notes"]
            .to_string()
            .contains("these figures are for 40 years")
    );

    // A lower risk level moves equity to the safer holdings; a higher one cannot
    // go past the goal's own mix.
    let safer = w
        .post(&path, moved(&start, &json!({"risk": "Ultra Conservative"})))
        .await;
    assert!(
        safer["notes"]
            .to_string()
            .contains("holds no more equity than its limit")
    );
    let equity = |answer: &Value| answer["mix"]["equity"].as_f64().unwrap();
    // The level's limit: a fifth.
    assert!((equity(&safer) - 20.0).abs() < 1e-6, "{}", safer["mix"]);
    let total: f64 = safer["mix"]
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_f64().unwrap())
        .sum();
    assert!((total - 100.0).abs() < 1e-6);
    let spread = |answer: &Value| {
        let of = |key: &str| answer["goal_outcome"][key].as_f64().unwrap();
        (of("p90_inr") - of("p10_inr")) / of("p50_inr")
    };
    assert!(spread(&safer) < spread(&same));
    let bolder = w
        .post(&path, moved(&start, &json!({"risk": "Very Aggressive"})))
        .await;
    assert_eq!(bolder["goal_outcome"], same["goal_outcome"]);
    assert!(bolder["notes"].to_string().contains("keeps the same mix"));

    // Each slider has limits, and a question needs every value.
    for bad in [
        json!({"capital": -1}),
        json!({"capital": 1e12}),
        json!({"monthly_sip": 10.5}),
        json!({"step_up_pct": 51}),
        json!({"horizon_years": 0}),
        json!({"horizon_years": 51}),
        json!({"risk": "Reckless"}),
        json!({"horizon_years": "ten"}),
    ] {
        let (status, body) = w.call(Method::POST, &path, Some(moved(&start, &bad))).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}: {body}");
    }
    // Asking changed nothing.
    let after = w.get(&format!("/api/sessions/{id}")).await;
    assert_eq!(after["backtest"], detail["backtest"]);
    assert_eq!(after["final_thesis"], detail["final_thesis"]);

    // Another person cannot ask about it, and an unfinished run cannot be asked.
    let (status, _) = w.call_as("user-two-0002", Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let new = w.post("/api/sessions", request()).await;
    let new = new["id"].as_str().unwrap();
    let (status, _) = w
        .call(Method::GET, &format!("/api/sessions/{new}/what-if"), None)
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // An analysis from before the returns were saved: the other sliders still work.
    let db = rusqlite::Connection::open(w.folder.join("aifrs.sqlite")).unwrap();
    db.execute(
        "UPDATE analysis_sessions SET state = json_remove(state, '$.what_if') WHERE id = ?1",
        [id],
    )
    .unwrap();
    let old = w.get(&path).await;
    assert!(
        old["risk_unavailable"]
            .as_str()
            .unwrap()
            .contains("before monthly returns were saved")
    );
    let same = w.post(&path, moved(&old, &json!({}))).await;
    assert_eq!(same["goal_outcome"], detail["backtest"]["goal_outcome"]);
    let more = w
        .post(&path, moved(&old, &json!({"capital": 2_000_000})))
        .await;
    assert!(
        more["goal_outcome"]["probability_of_target"].as_f64()
            >= detail["backtest"]["goal_outcome"]["probability_of_target"].as_f64()
    );
    assert!(more["goal_outcome"]["after_tax"].is_null());
    assert!(more["notes"].to_string().contains("cannot be recomputed"));
}

#[tokio::test]
async fn a_saved_plan_is_checked_against_later_values() {
    let w = world().await;
    w.ingest().await;
    let mut wanted = request();
    wanted["target_amount"] = json!(1_165_000);
    wanted["monthly_sip"] = json!(5_000);
    wanted["tax"] = json!({"slab_pct": 30, "exit_load_pct": 1, "trading_cost_pct": 0.1});
    let detail = w.analyse(wanted).await;
    let session = detail["id"].as_str().unwrap();
    let outcome = &detail["backtest"]["goal_outcome"];
    let chance = outcome["probability_of_target"].as_f64().unwrap();
    let taxed = outcome["after_tax"]["probability_of_target"]
        .as_f64()
        .unwrap();
    // Neither end of the scale, so that both sides of the rule can be reached.
    assert!((0.06..0.94).contains(&chance), "{chance}");
    let today = jiff::Zoned::now().date().to_string();

    let new = json!({"session_id": session, "name": " A home "});
    let id = w.post("/api/plans", new.clone()).await["id"]
        .as_str()
        .unwrap()
        .to_string();
    let path = format!("/api/plans/{id}");
    let plan = w.get(&path).await;
    assert_eq!(plan["name"], "A home");
    assert_eq!(plan["start"], json!(today));
    assert_eq!(plan["start_chance"], json!(chance));
    // The report's figure after tax and costs is carried too, so the two agree.
    assert_eq!(plan["start_chance_after_tax"], json!(taxed));
    assert_eq!(plan["target_inr"], outcome["target_inr"]);
    assert_eq!(plan["standing"], Value::Null);
    assert!(plan["rule"].as_str().unwrap().contains("5 percentage"));
    // The range saved for the last month is the report's own.
    let range = plan["range"].as_array().unwrap();
    assert_eq!(range.len(), 60);
    for (month, report) in [
        ("poor", "p10_inr"),
        ("typical", "p50_inr"),
        ("good", "p90_inr"),
    ] {
        let apart = range[59][month].as_f64().unwrap() - outcome[report].as_f64().unwrap();
        assert!(apart.abs() <= 0.02, "{month}: {apart}");
    }

    // The capital and the first month's amount, on the first day: the chance it
    // began with.
    let entries = format!("{path}/entries");
    let entry =
        |value: f64, invested: f64| json!({"date": today, "value": value, "invested": invested});
    let first = w.post(&entries, entry(505_000.0, 505_000.0)).await;
    assert_eq!(first["standing"]["status"], "on_track");
    assert_eq!(first["standing"]["chance"], json!(chance));
    assert_eq!(first["standing"]["years_left"], json!(5.0));
    // A second entry the same day is the one judged.
    let second = w.post(&entries, entry(5_000_000.0, 500_000.0)).await;
    assert_eq!(second["entries"].as_array().unwrap().len(), 2);
    assert_eq!(second["standing"]["status"], "ahead");
    let later = second["entries"][1]["id"].as_i64().unwrap();
    // Correct it, then delete it.
    let (status, corrected) = w
        .call(
            Method::PUT,
            &format!("{entries}/{later}"),
            Some(entry(0.0, 500_000.0)),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{corrected}");
    assert_eq!(corrected["standing"]["status"], "behind");
    let (status, left) = w
        .call(Method::DELETE, &format!("{entries}/{later}"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(left["standing"]["status"], "on_track");

    for bad in [
        json!({"date": "2000-01-01", "value": 1, "invested": 1}),
        json!({"date": "2999-01-01", "value": 1, "invested": 1}),
        json!({"date": today, "value": -1, "invested": 1}),
        json!({"date": today, "value": 1, "invested": 2e11}),
        json!({"date": today, "value": 1}),
        json!({"date": "soon", "value": 1, "invested": 1}),
    ] {
        let (status, body) = w.call(Method::POST, &entries, Some(bad.clone())).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}: {body}");
    }
    for name in ["  ", &"x".repeat(81)] {
        let body = json!({"session_id": session, "name": name});
        let (status, _) = w.call(Method::POST, "/api/plans", Some(body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}");
    }

    // The plan outlives the app.
    let again = serve(&w.folder, &w.stand_in).await;
    let restarted = World {
        fake: w.fake.clone(),
        stand_in: w.stand_in.clone(),
        base: again,
        // What its drop removes: not the folder both share.
        folder: w.folder.join("none"),
        client: reqwest::Client::new(),
    };
    assert_eq!(restarted.get(&path).await["entries"], left["entries"]);

    // Nothing is due yet; an old plan is, unless reminders are off.
    let listed = w.get("/api/plans").await;
    assert_eq!(listed["reminders"], true);
    assert_eq!(listed["plans"][0]["due"], false);
    assert_eq!(listed["plans"][0]["last_entry"], json!(today));
    let db = rusqlite::Connection::open(w.folder.join("aifrs.sqlite")).unwrap();
    db.execute("DELETE FROM plan_entries", []).unwrap();
    db.execute(
        "UPDATE plans SET data = json_set(data, '$.start_day', json_extract(data, '$.start_day') - 400)",
        [],
    )
    .unwrap();
    assert_eq!(w.get("/api/plans").await["plans"][0]["due"], true);
    let (status, _) = w
        .call(
            Method::PUT,
            "/api/plan-reminders",
            Some(json!({"on": false})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let listed = w.get("/api/plans").await;
    assert_eq!(
        (&listed["reminders"], &listed["plans"][0]["due"]),
        (&json!(false), &json!(false))
    );

    // Another person sees none of it.
    let other = "user-two-0002";
    for (method, path, body) in [
        (Method::GET, path.clone(), None),
        (Method::DELETE, path.clone(), None),
        (Method::POST, entries.clone(), Some(entry(1.0, 1.0))),
        (Method::DELETE, format!("{entries}/1"), None),
        (Method::POST, "/api/plans".into(), Some(new.clone())),
    ] {
        let (status, _) = w.call_as(other, method.clone(), &path, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
    }
    let (_, theirs) = w.call_as(other, Method::GET, "/api/plans", None).await;
    assert_eq!(theirs["plans"], json!([]));

    // The plan runs for the months the report simulated, not the rounded years.
    let mut uneven = request();
    uneven["horizon_years"] = json!(1.0417);
    uneven["target_amount"] = json!(520_000);
    let uneven = w.analyse(uneven).await;
    assert_eq!(
        uneven["backtest"]["goal_outcome"]["horizon_years"],
        json!(1.04)
    );
    let body = json!({"session_id": uneven["id"], "name": "Uneven"});
    let short = w.post("/api/plans", body).await;
    let short = format!("/api/plans/{}", short["id"].as_str().unwrap());
    assert_eq!(w.get(&short).await["range"].as_array().unwrap().len(), 13);
    let (status, _) = w.call(Method::DELETE, &short, None).await;
    assert_eq!(status, StatusCode::OK);

    // An analysis with no target cannot be a plan, nor can one not yet run.
    let mut aimless = request();
    aimless["capital"] = json!(null);
    let aimless = w.analyse(aimless).await;
    let body = json!({"session_id": aimless["id"], "name": "No target"});
    let (status, why) = w.call(Method::POST, "/api/plans", Some(body)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{why}");
    let waiting = w.post("/api/sessions", request()).await;
    let body = json!({"session_id": waiting["id"], "name": "Too soon"});
    let (status, _) = w.call(Method::POST, "/api/plans", Some(body)).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _) = w.call(Method::DELETE, &path, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(w.get("/api/plans").await["plans"], json!([]));
    let (status, _) = w.call(Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Writes an invented statement and returns what the app would send to read it.
fn statement_file(w: &World, name: &str, pages: &[Vec<invented::Row>]) -> Value {
    std::fs::create_dir_all(&w.folder).unwrap();
    let path = w.folder.join(name);
    std::fs::write(&path, invented::pdf(pages, invented::PASSWORD)).unwrap();
    json!({ "path": path, "password": invented::PASSWORD })
}

#[tokio::test]
async fn a_statement_is_checked_kept_analysed_and_deleted() {
    let w = world().await;
    assert_eq!(w.get("/api/portfolio").await["holdings"], json!([]));
    for path in ["/api/portfolio/report", "/api/portfolio/goal"] {
        let body = json!({ "holdings": [], "goal": request() });
        let (status, answer) = w.call(Method::POST, path, Some(body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{answer}");
    }

    let file = statement_file(&w, "cas.pdf", &invented::detailed("31-Dec-2025"));
    let read = w.post("/api/portfolio/read", file.clone()).await;
    assert_eq!(read["source"], "detailed");
    assert_eq!(read["holdings"].as_array().unwrap().len(), 2);
    let houses = w.get("/api/holdings").await["houses"].clone();
    assert!(
        houses
            .as_array()
            .unwrap()
            .iter()
            .all(|h| h["known"].is_boolean() && h["held"].is_boolean())
    );
    // Reading stores nothing.
    assert_eq!(w.get("/api/portfolio").await["holdings"], json!([]));

    let kept = w.post("/api/portfolio", read).await;
    assert_eq!(kept["holdings"].as_array().unwrap().len(), 2);
    assert_eq!(kept["temporary"], false);

    let report = w.post("/api/portfolio/report", json!({})).await;
    assert_eq!(report["holdings"].as_array().unwrap().len(), 2);
    let fund = report["holdings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["isin"] == invented::EQUITY_ISIN)
        .unwrap();
    assert_eq!(fund["value_from_statement"], false);
    assert!(
        fund["record"]["benchmark_yearly_pct"].is_number(),
        "{report}"
    );
    // With no debt funds to compare with, the debt part grows at the bill yields.
    let said = report.to_string();
    assert!(said.contains("Treasury bill accrual"), "{said}");
    assert!(!said.contains("6% debt accrual"), "{said}");
    assert!(
        report["backtest"]["portfolio"]["cagr_pct"].is_number(),
        "{report}"
    );

    let goal = w
        .post(
            "/api/portfolio/goal",
            json!({ "holdings": [invented::EQUITY_ISIN, invented::DEBT_ISIN], "goal": request() }),
        )
        .await;
    assert!(goal["goal_outcome"]["p50_multiple"].is_number(), "{goal}");

    // A correction: what was paid, and a holding added by hand.
    let mut holdings = kept["holdings"].as_array().unwrap().clone();
    holdings[0]["typed_cost"] = json!(12345.0);
    let mut share = holdings[0].clone();
    share["isin"] = json!(invented::SHARE_ISIN);
    share["name"] = json!("Infosys");
    share["units"] = json!(10);
    share["transactions"] = json!([]);
    holdings.push(share);
    let (status, corrected) = w
        .call(
            Method::PUT,
            "/api/portfolio",
            Some(json!({ "holdings": holdings })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{corrected}");
    let report = w.post("/api/portfolio/report", json!({})).await;
    assert_eq!(report["holdings"].as_array().unwrap().len(), 3);

    for (field, bad) in [
        ("isin", json!("nonsense")),
        ("units", json!(-1)),
        ("name", json!("")),
    ] {
        let mut wrong = holdings.clone();
        wrong[0][field] = bad;
        let body = json!({ "holdings": wrong });
        let (status, _) = w.call(Method::PUT, "/api/portfolio", Some(body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{field}");
    }

    // It is kept encrypted, for this user only.
    let database = std::fs::read(w.folder.join("aifrs.sqlite")).unwrap();
    let log = std::fs::read(w.folder.join("aifrs.sqlite-wal")).unwrap_or_default();
    for stored in [database, log] {
        let seen = String::from_utf8_lossy(&stored);
        for secret in invented::PERSONAL.iter().chain(&["Invented Flexi Cap"]) {
            assert!(!seen.contains(secret), "{secret} is readable on disk");
        }
    }
    let (_, other) = w
        .call_as("user-two-0002", Method::GET, "/api/portfolio", None)
        .await;
    assert_eq!(other["holdings"], json!([]));

    let (status, _) = w.call(Method::DELETE, "/api/portfolio", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(w.get("/api/portfolio").await["holdings"], json!([]));
}

#[tokio::test]
async fn a_file_that_cannot_be_read_says_why_and_quotes_nothing() {
    let w = world().await;
    let mut wrong = statement_file(&w, "cas.pdf", &invented::summary());
    wrong["password"] = json!("zz-secret-guess");
    let missing = json!({ "path": w.folder.join("none.pdf"), "password": "" });
    for (body, words) in [
        (wrong, "password does not open"),
        (missing, "could not be opened"),
        (json!({ "password": "zz-secret-guess" }), "Choose a file"),
    ] {
        let (status, answer) = w
            .call(Method::POST, "/api/portfolio/read", Some(body))
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        let answer = answer.to_string();
        assert!(answer.contains(words), "{answer}");
        assert!(!answer.contains("zz-secret"), "{answer}");
    }
}

/// Every part of the invented investor's details worth searching for.
fn personal_details() -> Vec<&'static str> {
    let mut parts: Vec<&str> = invented::PERSONAL.to_vec();
    parts.extend([
        "ZZNAME",
        "ZZSTREET",
        "ZZNOMINEE",
        "ZZBANK",
        "000111222333",
        "12345678",
        "55544433",
        "11122233",
        "99988877",
        "ARN-0000",
    ]);
    parts
}

#[tokio::test]
async fn the_ai_sees_only_allowed_figures_and_only_after_agreement() {
    let w = world().await;
    let nothing = w
        .call(Method::POST, "/api/portfolio/commentary/preview", None)
        .await;
    assert_eq!(nothing.0, StatusCode::UNPROCESSABLE_ENTITY);
    for pages in [invented::detailed("31-Dec-2025"), invented::cdsl()] {
        let file = statement_file(&w, "cas.pdf", &pages);
        let read = w.post("/api/portfolio/read", file).await;
        w.post("/api/portfolio", read).await;
    }
    let preview = "/api/portfolio/commentary/preview";
    let send = "/api/portfolio/commentary";

    // Without a provider nothing can be sent.
    let shown = w.post(preview, json!({})).await;
    let (status, answer) = w
        .call(Method::POST, send, Some(json!({ "id": shown["id"] })))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(answer.to_string().contains("Connect an AI provider"));

    w.settle(json!({"provider": "claude", "update": {"id": "claude", "key": GOOD_KEY}}))
        .await;
    let shown = w.post(preview, json!({})).await;
    let request = shown["request"].as_str().unwrap();
    // Names come from the price lists, never from the statement's text.
    assert!(request.contains("Beta Flexi Cap Fund"), "{request}");
    assert!(request.contains("INFY"), "{request}");
    assert!(!request.contains("Invented"), "{request}");
    // No rupees, units or ISINs.
    for hidden in ["40000", "40,000", "26000", "250.0", "INF000TEST", "value"] {
        assert!(!request.contains(hidden), "{hidden} in {request}");
    }
    for detail in personal_details() {
        assert!(!request.contains(detail), "{detail} in {request}");
    }
    assert!(w.fake.prompt.lock().unwrap().is_empty());

    let (status, _) = w
        .call(Method::POST, send, Some(json!({ "id": "another" })))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(w.fake.prompt.lock().unwrap().is_empty());

    let answer = w.post(send, json!({ "id": shown["id"] })).await;
    assert!(
        answer["commentary"]
            .as_str()
            .unwrap()
            .contains(DISCLAIMER.trim())
    );
    // Exactly what was shown is what was sent, and agreeing counts once.
    assert_eq!(w.fake.prompt.lock().unwrap().as_str(), request);
    let (status, _) = w
        .call(Method::POST, send, Some(json!({ "id": shown["id"] })))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    *w.fake.reply.lock().unwrap() = "You should buy more.".into();
    let shown = w.post(preview, json!({})).await;
    let (status, answer) = w
        .call(Method::POST, send, Some(json!({ "id": shown["id"] })))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(answer.to_string().contains("read as advice"), "{answer}");

    // Nothing personal comes back from any route or reaches the database.
    let mut seen = w.get("/api/portfolio").await.to_string();
    seen += &w.post("/api/portfolio/report", json!({})).await.to_string();
    for file in std::fs::read_dir(&w.folder).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|e| e != "pdf") {
            seen += &String::from_utf8_lossy(&std::fs::read(path).unwrap_or_default());
        }
    }
    for detail in personal_details() {
        assert!(!seen.contains(detail), "{detail} was kept or shown");
    }
}

#[tokio::test]
async fn a_finished_analysis_shows_what_its_funds_hold_in_common() {
    let w = world().await;
    w.ingest().await;
    let detail = w.analyse(both_funds_request()).await;
    let overlap = &detail["overlap"];
    // Tata's file is read; the other fund's house is not asked, so its
    // overlap is unknown and never 0.
    assert_eq!(overlap["funds"].as_array().unwrap().len(), 2);
    assert!(overlap["funds"][0]["unknown_because"].is_string());
    assert_eq!(overlap["funds"][1]["unknown_because"], Value::Null);
    assert_eq!(overlap["pairs"][0]["overlap_pct"], Value::Null);
    assert_eq!(overlap["unknown_pct"], json!(20.0));
    // 20% of the portfolio in a fund with 7% in M&M, and 10% held directly.
    let first = &overlap["largest_stocks"][0];
    assert_eq!(first["portfolio_pct"], json!(11.4));
    assert_eq!(first["through_funds_pct"], json!(1.4));
    assert_eq!(first["held_directly_pct"], json!(10.0));
    assert_eq!(w.fake.hits("/ppfas"), 0, "no fund of this house is held");
}

#[tokio::test]
async fn rates_are_shown_dated_and_newer_ones_can_be_typed() {
    let w = world().await;
    let shown = w.get("/api/rates?years=2").await;
    let rates = shown["rates"].as_array().unwrap();
    assert_eq!(rates.len(), 4);
    assert!(
        rates
            .iter()
            .all(|r| r["as_of"].is_string() && r["source"] != "")
    );
    assert!(rates.iter().all(|r| r["typed"] == false));
    assert_eq!(shown["target_pct"], 4.0);
    assert_eq!(shown["years"], 2.0);

    let today = aifrs_backend::series::today_local().to_string();
    let change = |value: Value| json!({"changes": [{"kind": "inflation", "value_pct": value, "as_of": today}]});
    let (status, now) = w
        .call(Method::PUT, "/api/rates", Some(change(json!(8.0))))
        .await;
    assert_eq!(status, StatusCode::OK, "{now}");
    let inflation = |shown: &Value| shown["rates"][3].clone();
    assert_eq!(inflation(&now)["value_pct"], 8.0);
    assert_eq!(inflation(&now)["source"], "Typed by you");
    // 8% then 6.67%: the square root of 1.08 × 1.0667.
    assert_eq!(w.get("/api/rates?years=2").await["inflation_pct"], 7.33);

    for refused in [change(json!(99.0)), json!({"changes": [{"kind": "gold"}]})] {
        let (status, _) = w.call(Method::PUT, "/api/rates", Some(refused)).await;
        assert!(status.is_client_error());
    }
    let (status, _) = w.call(Method::GET, "/api/rates?years=500", None).await;
    assert!(status.is_client_error());

    let (_, back) = w
        .call(Method::PUT, "/api/rates", Some(change(Value::Null)))
        .await;
    assert_eq!(inflation(&back)["typed"], false);
}

#[tokio::test]
async fn an_analysis_keeps_its_rates_and_shows_returns_after_inflation() {
    let w = world().await;
    w.ingest().await;
    let detail = w.analyse(request()).await;
    let id = detail["id"].as_str().unwrap().to_string();
    assert_eq!(detail["rates"]["rates"].as_array().unwrap().len(), 4);
    let real = &detail["after_inflation"];
    let cagr = detail["backtest"]["portfolio"]["cagr_pct"]
        .as_f64()
        .unwrap();
    assert!(real["inflation_pct"].as_f64().unwrap() > 0.0, "{real}");
    assert!(real["portfolio_pct"].as_f64().unwrap() < cagr, "{real}");
    let found = detail["scenarios"]["list"].as_array().unwrap();
    assert!(
        found.iter().filter(|s| s["about"] == "rates").count() == 4,
        "{found:?}"
    );

    // Rates typed later do not change what was saved.
    let change = json!({"changes": [{"kind": "ten_year", "value_pct": 12.0}]});
    let (status, _) = w.call(Method::PUT, "/api/rates", Some(change)).await;
    assert_eq!(status, StatusCode::OK);
    let again = w.get(&format!("/api/sessions/{id}")).await;
    assert_eq!(again["rates"], detail["rates"]);
}

#[tokio::test]
async fn an_analysis_without_a_connection_uses_the_rates_it_has() {
    let w = world().await;
    w.ingest().await;
    // Every outside service is now out of reach.
    w.fake.fail("/", 503);
    let mut wanted = request();
    wanted["instruments"] = json!(["Mutual Funds/ETFs"]);
    let detail = w.analyse(wanted).await;
    assert_eq!(detail["status"], "completed", "{detail}");
    assert_eq!(detail["rates"]["rates"].as_array().unwrap().len(), 4);
}

/// Today as a fund house writes it.
fn day_text() -> String {
    let day = aifrs_backend::series::today_utc().to_string();
    let day: Vec<&str> = day.split('-').collect();
    format!("{}-{}-{}", day[2], day[1], day[0])
}

#[tokio::test]
async fn a_file_the_person_opens_fills_in_an_unknown_fund() {
    let w = world().await;
    w.ingest().await;
    let detail = w.analyse(both_funds_request()).await;
    let unknown = detail["overlap"]["funds"][0].clone();
    let name = unknown["name"].as_str().unwrap().to_string();
    let id = detail["id"].as_str().unwrap().to_string();

    let list = w.get("/api/holdings").await;
    let houses = list["houses"].as_array().unwrap();
    assert!(houses.len() > 40);
    assert!(
        houses
            .iter()
            .all(|h| h["url"].as_str().unwrap().starts_with("https://"))
    );
    assert_eq!(list["opened"], json!([]));
    assert_eq!(unknown["opened"], json!(false));

    let open = |file: Vec<u8>, id: &str| {
        let path = w.folder.join("chosen.xlsx");
        std::fs::write(&path, file).unwrap();
        json!({"path": path, "session_id": id, "use": true})
    };
    let holdings = [
        ("INFOSYS", "INE009A01021", "0.3"),
        ("TCS", "INE467B01029", "0.2"),
    ];
    let (status, reply) = w
        .call(
            Method::POST,
            "/api/holdings/file",
            Some(open(b"PDF".to_vec(), &id)),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{reply}");
    let ahead = common::fakes::workbook::ppfas(&name, "30-11-2999", &holdings);
    let (status, reply) = w
        .call(Method::POST, "/api/holdings/file", Some(open(ahead, &id)))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(reply.to_string().contains("in the future"), "{reply}");

    let file = common::fakes::workbook::ppfas(&name, &day_text(), &holdings);
    let (status, _) = w
        .call_as(
            "another-person",
            Method::POST,
            "/api/holdings/file",
            Some(open(file.clone(), &id)),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Looked at first: what it holds is said, and nothing changes.
    let mut look = open(file.clone(), &id);
    look["use"] = json!(false);
    let seen = w.post("/api/holdings/file", look).await;
    assert_eq!(seen["used"], json!(false));
    assert_eq!(seen["read"][0]["securities"], json!(2), "{seen}");
    assert_eq!(seen["filled"], json!([name]));
    assert_eq!(seen["overlap"], Value::Null);
    assert_eq!(w.get("/api/holdings").await["opened"], json!([]));
    assert_eq!(
        w.get(&format!("/api/sessions/{id}")).await["overlap"]["funds"][0],
        unknown
    );

    // A file of another scheme says which funds are still not found.
    let mut wrong = open(
        common::fakes::workbook::ppfas("Invented Other Fund", &day_text(), &holdings),
        &id,
    );
    wrong["use"] = json!(false);
    let seen = w.post("/api/holdings/file", wrong).await;
    assert_eq!(seen["filled"], json!([]));
    assert_eq!(seen["missing"], json!([name]));

    // Its scheme, but holding only units of another fund: not filled in.
    let units = [("Invented Liquid Fund", "INF879O01027", "0.9")];
    let only_units = common::fakes::workbook::ppfas(&name, &day_text(), &units);
    let mut look = open(only_units.clone(), &id);
    look["use"] = json!(false);
    let seen = w.post("/api/holdings/file", look).await;
    assert_eq!(seen["filled"], json!([]), "{seen}");
    assert_eq!(seen["unusable"], json!([name]));
    let reply = w.post("/api/holdings/file", open(only_units, &id)).await;
    assert_eq!(reply["filled"], json!([]), "{reply}");
    assert_eq!(reply["unusable"], json!([name]));
    let too_few = &reply["overlap"]["funds"][0]["unknown_because"];
    assert!(
        too_few.as_str().unwrap().contains("too few shares"),
        "{reply}"
    );
    // Removing it takes its message out of the analysis too.
    w.post("/api/holdings/remove", json!({"name": name})).await;
    let after = w.get(&format!("/api/sessions/{id}")).await;
    assert_eq!(after["overlap"]["funds"][0], unknown);

    let reply = w.post("/api/holdings/file", open(file, &id)).await;
    assert_eq!(reply["read"].as_array().unwrap().len(), 1, "{reply}");
    let funds = &reply["overlap"]["funds"];
    assert_eq!(funds[0]["opened"], json!(true));
    assert_eq!(funds[0]["unknown_because"], Value::Null);
    assert_eq!(reply["overlap"]["unknown_pct"], json!(0.0));
    assert!(reply["overlap"]["pairs"][0]["overlap_pct"].is_number());
    // Kept with the analysis, without running it again.
    let after = w.get(&format!("/api/sessions/{id}")).await;
    assert_eq!(after["overlap"], reply["overlap"]);
    let opened = w.get("/api/holdings").await;
    assert_eq!(opened["opened"][0]["name"], json!(name));

    // Removing it makes the fund unknown again in the analysis that used it.
    let (status, reply) = w
        .call(
            Method::POST,
            "/api/holdings/remove",
            Some(json!({"name": "Invented Other Fund"})),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{reply}");
    w.post("/api/holdings/remove", json!({"name": name})).await;
    assert_eq!(w.get("/api/holdings").await["opened"], json!([]));
    let after = w.get(&format!("/api/sessions/{id}")).await;
    assert_eq!(after["overlap"]["funds"][0], unknown);
}

#[tokio::test]
async fn a_portfolio_that_is_all_gold_says_so_even_when_saved_without_the_warning() {
    let w = world().await;
    let mut wanted = request();
    wanted["instruments"] = json!(["Gold/Commodities"]);
    let detail = w.analyse(wanted).await;
    assert_eq!(detail["status"], "completed", "{detail}");
    let warned = |detail: &Value| -> Vec<String> {
        detail["goal_assessment"]["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|w| w.as_str())
            .filter(|w| w.starts_with("Everything in this portfolio is in one asset: gold."))
            .map(String::from)
            .collect()
    };
    let said = warned(&detail);
    assert_eq!(said.len(), 1, "{detail}");
    assert!(said[0].contains("Tick Mutual Funds/ETFs"), "{}", said[0]);
    assert!(report(&detail).contains(&said[0]), "{}", report(&detail));

    // As an analysis saved before the warning existed.
    let stored = rusqlite::Connection::open(w.folder.join("aifrs.sqlite")).unwrap();
    let state: String = stored
        .query_row("SELECT state FROM analysis_sessions", [], |row| row.get(0))
        .unwrap();
    let mut state: Value = serde_json::from_str(&state).unwrap();
    state["goal_assessment"]["warnings"] = json!([]);
    stored
        .execute(
            "UPDATE analysis_sessions SET state = ?1",
            [state.to_string()],
        )
        .unwrap();
    let id = detail["id"].as_str().unwrap();
    let detail = w.get(&format!("/api/sessions/{id}")).await;
    assert_eq!(warned(&detail), said);
}
