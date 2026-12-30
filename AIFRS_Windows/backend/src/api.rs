//! The routes the app calls. Shapes follow the web app's API.

mod holdings;
mod portfolio;

use crate::analysis::goals::profile;
use crate::cas::store::Store;
use crate::connect::Connector;
use crate::db::{Db, DbError};
use crate::engine::Engine;
use crate::ingest::Ingestion;
use crate::llm::{Llm, Provider};
use crate::model::{Risk, TaxChoice, UserPrefs};
use crate::pipeline::analyst::RISK_SLABS;
use crate::pipeline::{backtester, whatif};
use crate::plans;
use crate::rates;
use crate::series;
use crate::series::today_local;
use crate::server::{AppState, error};
use crate::sessions::{RunState, Session};
use crate::settings::{Settings, SettingsError};
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::Notify;

const INSTRUMENTS: [&str; 3] = [
    crate::market::STOCKS,
    crate::market::FUNDS,
    crate::market::GOLD,
];
const MAX_CONCURRENT_RUNS: usize = 4;
const MAX_RUNS_PER_USER: usize = 2;
const MAX_STREAMS_PER_USER: usize = 5;
const STREAM_MAX: Duration = Duration::from_secs(960);
const STREAM_POLL: Duration = Duration::from_millis(500);
const PRICE_HISTORY_TOP_N: usize = 5;
const PRICE_HISTORY_DAYS: i64 = 365 * 5;

/// Everything the routes work on.
pub struct App {
    pub db: Arc<Db>,
    pub settings: Arc<Settings>,
    pub engine: Arc<Engine>,
    pub connector: Connector,
    pub ingestion: Arc<Ingestion>,
    pub portfolios: Store,
    /// The AI request each user was last shown, waiting for their agreement.
    previews: Mutex<HashMap<String, (String, String)>>,
    /// This program, to read statements in a process of their own.
    reader: OnceLock<PathBuf>,
    /// Sessions being run now.
    /// Each run under way, with what stops it.
    running: Mutex<HashMap<String, Arc<Notify>>>,
    streams: Mutex<HashMap<String, usize>>,
}

impl App {
    pub fn new(engine: Arc<Engine>, connector: Connector, ingestion: Arc<Ingestion>) -> Arc<Self> {
        Arc::new(Self {
            db: engine.db.clone(),
            settings: engine.settings.clone(),
            engine,
            connector,
            ingestion,
            portfolios: Store::default(),
            previews: Mutex::default(),
            reader: OnceLock::new(),
            running: Mutex::default(),
            streams: Mutex::default(),
        })
    }
}

impl App {
    /// Reads statements from now on in a second process of `program`.
    pub fn read_statements_apart(&self, program: PathBuf) {
        let _ = self.reader.set(program);
    }

    fn statement_reader(&self) -> Option<&std::path::Path> {
        self.reader.get().map(PathBuf::as_path)
    }
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/sessions", post(create).get(list))
        .route("/api/sessions/{id}", get(detail))
        .route("/api/sessions/{id}/run", post(run))
        .route("/api/sessions/{id}/cancel", post(cancel))
        .route("/api/sessions/{id}/stream", get(stream))
        .route("/api/sessions/{id}/price-history", get(price_history))
        .route(
            "/api/sessions/{id}/what-if",
            get(what_if_start).post(what_if),
        )
        .route("/api/plans", post(save_plan).get(plan_list))
        .route("/api/plans/{id}", get(plan).delete(delete_plan))
        .route("/api/plans/{id}/entries", post(add_entry))
        .route(
            "/api/plans/{id}/entries/{entry}",
            axum::routing::put(correct_entry).delete(delete_entry),
        )
        .route("/api/plan-reminders", axum::routing::put(plan_reminders))
        .route("/api/holdings", get(holdings::list))
        .route("/api/holdings/file", post(holdings::open))
        .route("/api/holdings/remove", post(holdings::remove))
        .route("/api/portfolio/read", post(portfolio::read))
        .route(
            "/api/portfolio",
            get(portfolio::stored)
                .put(portfolio::correct)
                .post(portfolio::import)
                .delete(portfolio::delete),
        )
        .route("/api/portfolio/report", post(portfolio::analyse))
        .route("/api/portfolio/goal", post(portfolio::goal))
        .route(
            "/api/portfolio/commentary/preview",
            post(portfolio::preview),
        )
        .route("/api/portfolio/commentary", post(portfolio::commentary))
        .route("/api/rates", get(rates_now).put(change_rates))
        .route("/api/settings", get(settings).put(change_settings))
        .route("/api/settings/test", post(test_provider))
        .route("/api/settings/models", get(models))
        .route("/api/connect/openrouter", post(connect).get(connect_status))
        .route("/api/ingestion", get(ingestion).post(ingest_now))
}

/// Why a request was turned down.
struct Refusal(StatusCode, String);

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        error(self.0, self.1)
    }
}

impl From<DbError> for Refusal {
    fn from(e: DbError) -> Self {
        eprintln!("api: {e}");
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Something went wrong".into(),
        )
    }
}

impl From<SettingsError> for Refusal {
    fn from(e: SettingsError) -> Self {
        match e {
            SettingsError::BadBaseUrl => invalid(e.to_string()),
            SettingsError::Database(message) => DbError(message).into(),
        }
    }
}

fn no_plan() -> Refusal {
    Refusal(StatusCode::NOT_FOUND, "Plan not found".into())
}

fn invalid(message: impl Into<String>) -> Refusal {
    Refusal(StatusCode::UNPROCESSABLE_ENTITY, message.into())
}

fn not_found() -> Refusal {
    Refusal(StatusCode::NOT_FOUND, "Session not found".into())
}

type Reply = Result<Response, Refusal>;

/// The id each installation makes for itself; history is kept per id.
fn user(headers: &HeaderMap) -> Result<String, Refusal> {
    let given = headers.get("x-user-id").and_then(|v| v.to_str().ok());
    match given {
        Some(id)
            if (8..=64).contains(&id.len())
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') =>
        {
            Ok(id.to_string())
        }
        _ => Err(Refusal(
            StatusCode::BAD_REQUEST,
            "A valid X-User-Id is required".into(),
        )),
    }
}

#[derive(Deserialize)]
struct NewSession {
    instruments: Vec<String>,
    risk: Risk,
    target_return: String,
    goal_type: String,
    horizon_years: f64,
    #[serde(default)]
    capital: Option<f64>,
    #[serde(default)]
    target_amount: Option<f64>,
    #[serde(default)]
    monthly_sip: Option<f64>,
    #[serde(default)]
    step_up_pct: Option<f64>,
    #[serde(default)]
    inflation_pct: Option<f64>,
    #[serde(default)]
    target_in_todays_money: bool,
    #[serde(default)]
    tax: Option<TaxChoice>,
}

/// The same checks as the web app, and the goal's words derived here so they
/// cannot contradict the goal type that drives the screen.
fn preferences(new: NewSession) -> Result<UserPrefs, String> {
    let mut seen = HashSet::new();
    if new.instruments.is_empty() || new.instruments.len() > INSTRUMENTS.len() {
        return Err("Select at least one investment type.".into());
    }
    for instrument in &new.instruments {
        if !INSTRUMENTS.contains(&instrument.as_str()) {
            return Err(format!("unknown instrument: {instrument}"));
        }
        if !seen.insert(instrument) {
            return Err("instruments must not repeat".into());
        }
    }
    let level = |name: &String| {
        RISK_SLABS
            .iter()
            .position(|s| s.0 == name)
            .ok_or_else(|| format!("unknown risk level: {name}"))
    };
    match &new.risk {
        Risk::One(name) => {
            level(name)?;
        }
        Risk::Range(low, high) => {
            if level(low)? > level(high)? {
                return Err("risk range must run from the lower level to the higher one".into());
            }
        }
    }
    let known_return =
        new.target_return == "30+" || (6..=30).any(|n| n.to_string() == new.target_return);
    if !known_return {
        return Err("target_return must be a whole percentage from 6 to 30, or '30+'".into());
    }
    let goal = profile(&new.goal_type).ok_or("unknown goal type")?;
    let within = |v: f64, low: f64, high: f64| v.is_finite() && v >= low && v <= high;
    if !within(new.horizon_years, 0.5, 50.0) {
        return Err("Enter a horizon between 0.5 and 50 years.".into());
    }
    for (amount, max) in [
        (new.capital, 1e11),
        (new.target_amount, 1e12),
        (new.monthly_sip, 1e9),
    ] {
        if amount.is_some_and(|a| !(a > 0.0 && a <= max)) {
            return Err("Enter an amount greater than zero, or leave it blank.".into());
        }
    }
    if new.inflation_pct.is_some_and(|p| {
        !(0.0..=20.0).contains(&p) || (p * 100.0 - (p * 100.0).round()).abs() > 1e-6
    }) {
        return Err(
            "Enter an inflation rate between 0 and 20 per cent, with at most two decimals.".into(),
        );
    }
    if let Some(tax) = new.tax {
        let whole = |v: f64, allowed: &[f64]| allowed.contains(&v);
        if !whole(tax.slab_pct, &[0.0, 5.0, 10.0, 15.0, 20.0, 25.0, 30.0]) {
            return Err("Choose an income tax slab of 0, 5, 10, 15, 20, 25 or 30 per cent.".into());
        }
        if !whole(tax.surcharge_pct, &[0.0, 10.0, 15.0, 25.0]) {
            return Err("Choose a surcharge of 0, 10, 15 or 25 per cent.".into());
        }
        if !(0.0..=5.0).contains(&tax.exit_load_pct) {
            return Err("Enter an exit load between 0 and 5 per cent.".into());
        }
        if !(0.0..=2.0).contains(&tax.trading_cost_pct) {
            return Err("Enter trading costs between 0 and 2 per cent.".into());
        }
    }
    if new.target_in_todays_money && (new.target_amount.is_none() || new.inflation_pct.is_none()) {
        return Err("Give a target amount and an inflation rate to use today's rupees.".into());
    }
    if new.monthly_sip.is_some_and(|s| s.fract() != 0.0) {
        return Err("Enter the monthly investment in whole rupees.".into());
    }
    if new
        .step_up_pct
        .is_some_and(|p| (p * 100.0 - (p * 100.0).round()).abs() > 1e-6)
    {
        return Err("Enter the yearly step-up with at most two decimals.".into());
    }
    if new.step_up_pct.is_some_and(|p| !within(p, 0.0, 50.0)) {
        return Err("Enter a yearly step-up between 0 and 50 per cent.".into());
    }
    Ok(UserPrefs {
        instruments: new.instruments,
        risk: new.risk,
        target_return: new.target_return,
        goal: goal.label.to_string(),
        horizon: format!("{} years", crate::analysis::scoring::g(new.horizon_years)),
        capital: new.capital,
        goal_type: Some(new.goal_type),
        horizon_years: Some(new.horizon_years),
        target_amount: new.target_amount,
        monthly_sip: new.monthly_sip,
        // A step-up of nothing is no step-up, so nothing says it is stepped up.
        step_up_pct: new.step_up_pct.filter(|p| *p > 0.0),
        inflation_pct: new.inflation_pct,
        target_in_todays_money: new.target_in_todays_money,
        tax: new.tax,
        web_rules: false,
    })
}

fn body<T>(payload: Result<Json<T>, JsonRejection>) -> Result<T, Refusal> {
    payload
        .map(|Json(value)| value)
        .map_err(|e| invalid(e.body_text()))
}

async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<NewSession>, JsonRejection>,
) -> Reply {
    let user = user(&headers)?;
    let prefs = preferences(body(payload)?).map_err(invalid)?;
    let id = uuid::Uuid::new_v4().to_string();
    state.app.db.create_session(&id, &user, &prefs)?;
    Ok(Json(json!({ "id": id, "thread_id": id, "status": "pending" })).into_response())
}

fn find(state: &AppState, id: &str, user: &str) -> Result<Session, Refusal> {
    state.app.db.session(id, user)?.ok_or_else(not_found)
}

async fn run(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Reply {
    let user = user(&headers)?;
    let session = find(&state, &id, &user)?;
    let started = || {
        Refusal(
            StatusCode::CONFLICT,
            "This analysis has already been started".into(),
        )
    };
    if session.status != "pending" {
        return Err(started());
    }
    let prefs: UserPrefs = serde_json::from_str(&session.prefs)
        .map_err(|_| invalid("The stored request is unreadable"))?;
    let app = state.app.clone();
    let stop = Arc::new(Notify::new());
    {
        // Held while checking and claiming, so a burst cannot pass the limits.
        let mut running = locked(&app.running);
        if running.len() >= MAX_CONCURRENT_RUNS {
            let mut busy = error(
                StatusCode::SERVICE_UNAVAILABLE,
                "The server is busy with other analyses. Please try again in a few minutes.",
            );
            busy.headers_mut()
                .insert(header::RETRY_AFTER, header::HeaderValue::from_static("60"));
            return Ok(busy);
        }
        if app.db.count_running(&user)? >= MAX_RUNS_PER_USER {
            return Err(Refusal(
                StatusCode::TOO_MANY_REQUESTS,
                "You already have analyses running. Wait for one to finish.".into(),
            ));
        }
        if !app.db.claim_run(&id)? {
            return Err(started());
        }
        running.insert(id.clone(), stop.clone());
    }
    tokio::spawn(async move {
        app.engine.clone().run(id.clone(), prefs, stop).await;
        locked(&app.running).remove(&id);
    });
    Ok((StatusCode::ACCEPTED, Json(json!({ "status": "started" }))).into_response())
}

/// Stops a run under way. It is recorded as stopped a moment later, which the
/// progress stream reports.
async fn cancel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Reply {
    find(&state, &id, &user(&headers)?)?;
    let Some(stop) = locked(&state.app.running).get(&id).cloned() else {
        return Err(Refusal(
            StatusCode::CONFLICT,
            "This analysis is not running".into(),
        ));
    };
    stop.notify_one();
    Ok((StatusCode::ACCEPTED, Json(json!({ "status": "stopping" }))).into_response())
}

fn summary(session: &Session) -> Value {
    let prefs = serde_json::from_str::<UserPrefs>(&session.prefs).ok();
    let mut mix = std::collections::BTreeMap::<&str, f64>::new();
    for held in session.state.iter().flat_map(|run| &run.portfolio) {
        *mix.entry(&held.asset_class).or_default() += held.weight_pct;
    }
    json!({
        "horizon_years": prefs.as_ref().and_then(|p| p.horizon_years),
        "risk": prefs.as_ref().map(|p| match &p.risk {
            Risk::One(level) => level.clone(),
            Risk::Range(low, high) => format!("{low} to {high}"),
        }),
        "target_inr": prefs.as_ref().and_then(|p| p.target_amount),
        "target_return": prefs.as_ref().map(|p| &p.target_return),
        "mix": mix,
        "id": session.id,
        "thread_id": session.id,
        "goal": session.goal,
        "status": session.status,
        "created_at": session.created_at,
    })
}

async fn list(State(state): State<AppState>, headers: HeaderMap) -> Reply {
    let sessions = state.app.db.sessions(&user(&headers)?)?;
    Ok(Json(sessions.iter().map(summary).collect::<Vec<_>>()).into_response())
}

async fn detail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Reply {
    let session = find(&state, &id, &user(&headers)?)?;
    let mut result = summary(&session);
    result["error_message"] = json!(session.error_message);
    result["user_prefs"] = serde_json::from_str(&session.prefs).unwrap_or(Value::Null);
    result["disclaimer"] = json!(crate::report::DISCLAIMER.trim());
    result["short_notice"] = json!(crate::report::SHORT_NOTICE.trim());
    if let (true, Some(run)) = (session.status != "pending", session.state) {
        result["analyzed_metrics"] = json!(run.analyzed_metrics);
        result["final_thesis"] = json!(run.final_thesis);
        // Analyses saved before this warning existed show it too.
        let mut assessment = run.goal_assessment.clone();
        if let (Some(assessment), Ok(prefs)) = (
            assessment.as_mut(),
            serde_json::from_str::<UserPrefs>(&session.prefs),
        ) {
            backtester::warn_gold_only(
                assessment,
                &run.portfolio,
                &run.analyzed_metrics,
                &prefs.instruments,
            );
        }
        result["goal_assessment"] = json!(assessment);
        result["portfolio"] = json!(run.portfolio);
        result["backtest"] = json!(run.backtest);
        result["overlap"] = json!(run.overlap);
        result["scenarios"] = json!(run.scenarios);
        result["rates"] = json!(run.rates);
        result["after_inflation"] = json!(run.after_inflation);
        result["report_source"] = json!(run.report_source);
    }
    Ok(Json(result).into_response())
}

/// The parts of a finished analysis, or the refusal to answer from it.
fn finished(session: &Session) -> Result<(UserPrefs, RunState), Refusal> {
    let prefs = serde_json::from_str::<UserPrefs>(&session.prefs).ok();
    let run = session.state.clone().filter(|run| {
        session.status == "completed" && run.backtest.is_some() && run.goal_assessment.is_some()
    });
    prefs.zip(run).ok_or_else(|| {
        Refusal(
            StatusCode::CONFLICT,
            "Only a completed analysis can be used for this.".into(),
        )
    })
}

fn analysis<'a>(
    id: &'a str,
    prefs: &'a UserPrefs,
    run: &'a RunState,
) -> Option<whatif::Analysis<'a>> {
    Some(whatif::Analysis {
        prefs,
        assessment: run.goal_assessment.as_ref()?,
        positions: &run.portfolio,
        backtest: run.backtest.as_ref()?,
        saved: run.what_if.as_ref(),
        id,
    })
}

async fn what_if_start(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Reply {
    let session = find(&state, &id, &user(&headers)?)?;
    let (prefs, run) = finished(&session)?;
    let start = analysis(&session.id, &prefs, &run).map(|a| a.start());
    let mut result = json!(start);
    result["user_prefs"] = json!(prefs);
    Ok(Json(result).into_response())
}

async fn what_if(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    values: Result<Json<whatif::Values>, JsonRejection>,
) -> Reply {
    let Json(values) = values.map_err(|_| {
        Refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Send every value of the question.".into(),
        )
    })?;
    let session = find(&state, &id, &user(&headers)?)?;
    let (prefs, run) = finished(&session)?;
    let answer = tokio::task::spawn_blocking(move || {
        analysis(&session.id, &prefs, &run).map(|a| a.answer(&values))
    })
    .await
    .ok()
    .flatten()
    .unwrap_or_else(|| Err("The question could not be answered.".into()))
    .map_err(|e| Refusal(StatusCode::UNPROCESSABLE_ENTITY, e))?;
    Ok(Json(json!(answer)).into_response())
}

#[derive(serde::Deserialize)]
struct NewPlan {
    session_id: String,
    name: String,
}

#[derive(serde::Deserialize)]
struct Reminders {
    on: bool,
}

async fn save_plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    new: Result<Json<NewPlan>, JsonRejection>,
) -> Reply {
    let new = body(new)?;
    let user = user(&headers)?;
    let session = find(&state, &new.session_id, &user)?;
    let (prefs, run) = finished(&session)?;
    let made = session.created_at.parse::<jiff::Timestamp>().map_or_else(
        |_| today_local(),
        |at| at.to_zoned(jiff::tz::TimeZone::system()).date(),
    );
    let db = state.app.db.clone();
    let saved = tokio::task::spawn_blocking(move || {
        analysis(&session.id, &prefs, &run)
            .map_or(Err(None), |a| plans::save(&db, &user, &new.name, &a, made))
    })
    .await
    .unwrap_or(Err(None));
    match saved {
        Ok(id) => Ok(Json(json!({ "id": id })).into_response()),
        Err(Some(why)) => Err(invalid(why)),
        Err(None) => Err(DbError("the plan was not saved".into()).into()),
    }
}

async fn plan_list(State(state): State<AppState>, headers: HeaderMap) -> Reply {
    let plans = state.app.db.plans(&user(&headers)?, today_local())?;
    Ok(Json(json!({ "plans": plans, "reminders": state.app.db.reminders()? })).into_response())
}

/// The plan as it now stands.
async fn shown(state: &AppState, id: String, user: String) -> Reply {
    let db = state.app.db.clone();
    let plan = tokio::task::spawn_blocking(move || db.plan(&id, &user, today_local()))
        .await
        .map_err(|e| DbError(e.to_string()))??
        .ok_or_else(no_plan)?;
    Ok(Json(json!(plan)).into_response())
}

async fn plan(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Reply {
    shown(&state, id, user(&headers)?).await
}

async fn delete_plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Reply {
    if !state.app.db.delete_plan(&id, &user(&headers)?)? {
        return Err(no_plan());
    }
    Ok(Json(json!({})).into_response())
}

async fn put_entry(
    state: AppState,
    headers: HeaderMap,
    id: String,
    entry: Option<i64>,
    values: Result<Json<plans::Values>, JsonRejection>,
) -> Reply {
    let values = body(values)?;
    let user = user(&headers)?;
    state
        .app
        .db
        .put_entry(&id, &user, entry, &values, today_local())?
        .ok_or_else(no_plan)?
        .map_err(invalid)?;
    shown(&state, id, user).await
}

async fn add_entry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    values: Result<Json<plans::Values>, JsonRejection>,
) -> Reply {
    put_entry(state, headers, id, None, values).await
}

async fn correct_entry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, entry)): Path<(String, i64)>,
    values: Result<Json<plans::Values>, JsonRejection>,
) -> Reply {
    put_entry(state, headers, id, Some(entry), values).await
}

async fn delete_entry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, entry)): Path<(String, i64)>,
) -> Reply {
    let user = user(&headers)?;
    if !state.app.db.delete_entry(&id, &user, entry)? {
        return Err(no_plan());
    }
    shown(&state, id, user).await
}

async fn plan_reminders(
    State(state): State<AppState>,
    headers: HeaderMap,
    wanted: Result<Json<Reminders>, JsonRejection>,
) -> Reply {
    user(&headers)?;
    state.app.db.set_reminders(body(wanted)?.on)?;
    Ok(Json(json!({})).into_response())
}

/// Which step a failed run stopped in. Each step leaves the status naming the
/// one that comes next, so a failure leaves it naming the one that was running.
fn failed_step(session: &Session) -> Option<&'static str> {
    let run = session.state.as_ref()?;
    Some(match run.node_status.as_str() {
        "researching" => "researcher",
        "analyzing" => "analyst",
        "backtesting" => "backtester",
        "reporting" => "reporter",
        "error" if run.analyzed_metrics.is_empty() => "analyst",
        "error" => "backtester",
        _ => return None,
    })
}

fn progress(session: &Session) -> Value {
    let node = session
        .state
        .as_ref()
        .filter(|_| session.status == "running")
        .map(|s| s.node_status.clone());
    let mut payload = json!({ "session_status": session.status, "node_status": node });
    if session.status == "failed" {
        payload["failed_step"] = json!(failed_step(session));
        payload["error_message"] = json!(session.error_message);
    }
    payload
}

/// Frees a progress stream's slot when the stream ends or is dropped.
struct StreamSlot(Arc<App>, String);

impl Drop for StreamSlot {
    fn drop(&mut self) {
        let mut streams = locked(&self.0.streams);
        if let Some(count) = streams.get_mut(&self.1) {
            *count -= 1;
            if *count == 0 {
                streams.remove(&self.1);
            }
        }
    }
}

struct Watch {
    slot: StreamSlot,
    id: String,
    last: Option<Value>,
    done: bool,
    deadline: tokio::time::Instant,
}

async fn stream(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Reply {
    let user = user(&headers)?;
    find(&state, &id, &user)?;
    {
        let mut streams = locked(&state.app.streams);
        let open = streams.entry(user.clone()).or_default();
        if *open >= MAX_STREAMS_PER_USER {
            return Err(Refusal(
                StatusCode::TOO_MANY_REQUESTS,
                "Too many progress streams are open".into(),
            ));
        }
        *open += 1;
    }
    let watch = Watch {
        slot: StreamSlot(state.app.clone(), user),
        id,
        last: None,
        done: false,
        deadline: tokio::time::Instant::now() + STREAM_MAX,
    };
    let events = futures_util::stream::unfold(watch, |mut watch| async move {
        while !watch.done && tokio::time::Instant::now() < watch.deadline {
            let session = watch.slot.0.db.session(&watch.id, &watch.slot.1);
            let Ok(Some(session)) = session else {
                return None;
            };
            let payload = progress(&session);
            watch.done = matches!(session.status.as_str(), "completed" | "failed");
            if watch.last.as_ref() != Some(&payload) {
                watch.last = Some(payload.clone());
                let event = Event::default().event("status").data(payload.to_string());
                return Some((Ok::<_, std::convert::Infallible>(event), watch));
            }
            tokio::time::sleep(STREAM_POLL).await;
        }
        None
    });
    Ok(Sse::new(events)
        .keep_alive(KeepAlive::default())
        .into_response())
}

async fn price_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Reply {
    let session = find(&state, &id, &user(&headers)?)?;
    let run = session.state.unwrap_or_default();
    // The biggest holdings; without a portfolio, the top of the shortlist.
    let mut positions = run.portfolio;
    positions.retain(|p| p.asset_class != crate::analysis::goals::CASH);
    positions.sort_by(|a, b| b.weight_pct.total_cmp(&a.weight_pct));
    let mut tickers: Vec<String> = positions.into_iter().map(|p| p.ticker).collect();
    if tickers.is_empty() {
        tickers = run.analyzed_metrics.into_iter().map(|m| m.ticker).collect();
    }
    tickers.truncate(PRICE_HISTORY_TOP_N);

    let today = crate::series::today_local();
    let since = crate::series::add_days(today, -PRICE_HISTORY_DAYS);
    let cached = state.app.engine.cached_prices(&session.id);
    let mut series: BTreeMap<String, crate::series::Series> = tickers
        .iter()
        .filter_map(|t| Some((t.clone(), cached.as_ref()?.get(t)?.clone())))
        .collect();
    let missing: Vec<String> = tickers
        .iter()
        .filter(|t| !series.contains_key(*t))
        .cloned()
        .collect();
    if !missing.is_empty() {
        let found = state
            .app
            .engine
            .market
            .prices(&missing, today)
            .await
            .map_err(|e| Refusal(StatusCode::BAD_GATEWAY, e.0))?;
        series.extend(found);
    }

    let result: BTreeMap<String, Vec<Value>> = series
        .into_iter()
        .filter_map(|(ticker, close)| {
            let weekly = close.between(Some(since), None).weekly();
            let start = *weekly.values.first().filter(|v| **v != 0.0)?;
            let points = weekly
                .dates
                .iter()
                .zip(&weekly.values)
                .map(|(date, value)| {
                    json!({
                        "date": date.strftime("%Y-%m-%d").to_string(),
                        "value": crate::num::round(value / start * 100.0, 2),
                    })
                })
                .collect();
            Some((ticker, points))
        })
        .collect();
    Ok(Json(result).into_response())
}

fn provider(id: &str) -> Result<Provider, Refusal> {
    Provider::from_id(id).ok_or_else(|| invalid("unknown provider"))
}

fn describe_settings(settings: &Settings) -> Reply {
    let providers = Provider::ALL
        .into_iter()
        .map(|p| settings.describe(p))
        .collect::<Result<Vec<_>, _>>()?;
    let chosen = settings.provider()?.map(Provider::id);
    Ok(Json(json!({ "provider": chosen, "providers": providers })).into_response())
}

#[derive(Deserialize)]
struct Over {
    /// The years a goal is for, to suggest figures for them.
    years: Option<f64>,
}

fn describe_rates(state: &AppState, years: f64) -> Reply {
    let held = rates::current(&state.app.db, series::today_local());
    Ok(Json(json!({
        "rates": held.rates,
        "target_pct": rates::TARGET_PCT,
        "target_until": rates::TARGET_UNTIL,
        "years": years,
        "inflation_pct": held.inflation_pct(years),
        "debt_return_pct": held.debt_return_pct(years),
    }))
    .into_response())
}

/// The years suggestions are for when none are given.
const USUAL_YEARS: f64 = 10.0;

async fn rates_now(State(state): State<AppState>, Query(over): Query<Over>) -> Reply {
    let years = over.years.unwrap_or(USUAL_YEARS);
    if !(0.0..=100.0).contains(&years) {
        return Err(invalid("Give between 0 and 100 years.".to_string()));
    }
    let market = &state.app.engine.market;
    rates::refresh(&state.app.db, &market.endpoints, series::today_local()).await;
    describe_rates(&state, years)
}

#[derive(Deserialize)]
struct RateChange {
    kind: rates::Kind,
    /// Left out to go back to the figure shipped with the app.
    value_pct: Option<f64>,
    as_of: Option<jiff::civil::Date>,
}

#[derive(Deserialize)]
struct RateChanges {
    changes: Vec<RateChange>,
}

async fn change_rates(
    State(state): State<AppState>,
    payload: Result<Json<RateChanges>, JsonRejection>,
) -> Reply {
    let today = series::today_local();
    let mut changes = Vec::new();
    for change in body(payload)?.changes {
        let typed = change.value_pct.map(|value_pct| rates::Typed {
            value_pct,
            as_of: change.as_of.unwrap_or(today),
        });
        if let Some(typed) = &typed {
            rates::check(change.kind, typed, today).map_err(invalid)?;
        }
        changes.push((change.kind, typed));
    }
    rates::keep(&state.app.db, &changes)?;
    describe_rates(&state, USUAL_YEARS)
}

async fn settings(State(state): State<AppState>) -> Reply {
    describe_settings(&state.app.settings)
}

#[derive(Deserialize)]
struct Update {
    id: String,
    model: Option<String>,
    base_url: Option<String>,
    /// Empty removes the stored key.
    key: Option<String>,
}

#[derive(Deserialize)]
struct Change {
    /// The provider to use for reports; empty for none.
    provider: Option<String>,
    update: Option<Update>,
}

async fn change_settings(
    State(state): State<AppState>,
    payload: Result<Json<Change>, JsonRejection>,
) -> Reply {
    let change = body(payload)?;
    let settings = &state.app.settings;
    if let Some(update) = change.update {
        let which = provider(&update.id)?;
        // The address first: changing it forgets the key.
        if let Some(address) = &update.base_url {
            settings.set_base_url(which, address)?;
        }
        if let Some(model) = &update.model {
            settings.set_model(which, model)?;
        }
        if let Some(key) = &update.key {
            settings.set_key(which, key)?;
        }
    }
    if let Some(chosen) = change.provider {
        let which = match chosen.as_str() {
            "" => None,
            id => Some(provider(id)?),
        };
        settings.choose(which)?;
    }
    describe_settings(settings)
}

#[derive(Deserialize)]
struct Which {
    id: String,
}

fn client(state: &AppState, id: &str) -> Result<Llm, Refusal> {
    Ok(state.app.settings.llm(provider(id)?)?)
}

async fn test_provider(
    State(state): State<AppState>,
    payload: Result<Json<Which>, JsonRejection>,
) -> Reply {
    let llm = client(&state, &body(payload)?.id)?;
    let mut model = state.app.settings.model(llm.provider)?;
    if model.is_empty() {
        model = llm.automatic_model().await.unwrap_or_default();
    }
    if model.is_empty() {
        return Err(invalid("Enter a model name first."));
    }
    let (ok, message) = match llm.check(&model).await {
        Ok(()) => (
            true,
            format!("{} answered using {model}.", llm.provider.name()),
        ),
        Err(e) => {
            let reason = e.reason(llm.provider);
            (false, format!("It did not work: {reason}."))
        }
    };
    Ok(Json(json!({ "ok": ok, "message": message })).into_response())
}

async fn models(State(state): State<AppState>, Query(which): Query<Which>) -> Reply {
    let llm = client(&state, &which.id)?;
    let models = llm
        .models()
        .await
        .map_err(|e| Refusal(StatusCode::BAD_GATEWAY, e.reason(llm.provider)))?;
    Ok(Json(json!({ "models": models })).into_response())
}

async fn connect(State(state): State<AppState>) -> Reply {
    let url = state
        .app
        .connector
        .start()
        .await
        .map_err(|e| Refusal(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(json!({ "url": url })).into_response())
}

async fn connect_status(State(state): State<AppState>) -> Reply {
    Ok(Json(state.app.connector.status()).into_response())
}

async fn ingestion(State(state): State<AppState>) -> Reply {
    let db = &state.app.db;
    Ok(Json(json!({
        "schemes": db.active_schemes()?.len(),
        "run": db.latest_run()?,
    }))
    .into_response())
}

async fn ingest_now(State(state): State<AppState>) -> Reply {
    let ingestion = state.app.ingestion.clone();
    if state
        .app
        .db
        .latest_run()?
        .is_some_and(|r| r.status == "running")
    {
        return Err(Refusal(
            StatusCode::CONFLICT,
            "Fund prices are already being downloaded".into(),
        ));
    }
    tokio::spawn(async move {
        if let Err(e) = ingestion.run(Timestamp::now()).await {
            eprintln!("ingestion: {e}");
        }
    });
    Ok((StatusCode::ACCEPTED, Json(json!({ "status": "started" }))).into_response())
}
