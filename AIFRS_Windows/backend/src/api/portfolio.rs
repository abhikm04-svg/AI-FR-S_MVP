//! The routes for the portfolio imported from a statement.

use super::{NewSession, Refusal, Reply, body, invalid, locked, preferences, user};
use crate::backtest::benchmark as bm;
use crate::cas::portfolio::{self, Portfolio};
use crate::cas::read::{Holding, Statement};
use crate::cas::{commentary as ai, lookup, open, report, store};
use crate::pipeline::backtester::debt_peer_curve;
use crate::rates;
use crate::series::today_local;
use crate::server::AppState;
use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use jiff::civil::Date;
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Deserialize)]
pub struct File {
    path: PathBuf,
    #[serde(default)]
    password: String,
}

/// Reads a statement and shows what it holds. Nothing is stored yet.
pub async fn read(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<File>, JsonRejection>,
) -> Reply {
    user(&headers)?;
    // The rejection's text could quote the request, password and all.
    let Json(file) = payload.map_err(|_| invalid("Choose a file to import."))?;
    let read = match state.app.statement_reader() {
        Some(reader) => open::read_apart(reader, file.path, file.password).await,
        None => tokio::task::spawn_blocking(move || open::read_here(&file.path, &file.password))
            .await
            .unwrap_or_else(|_| Err("The file could not be read.".into())),
    };
    let mut statement = read.map_err(invalid)?;
    name(&state, &mut statement).await;
    Ok(Json(statement).into_response())
}

/// Gives each holding the name AMFI or NSE lists it under.
async fn name(state: &AppState, statement: &mut Statement) {
    let isins: Vec<String> = statement.holdings.iter().map(|h| h.isin.clone()).collect();
    let (found, _) = lookup::listed(&state.app.ingestion.endpoints, &isins).await;
    for h in &mut statement.holdings {
        if let Some(name) = found.get(&h.isin).and_then(|p| p.public_name.clone()) {
            h.name = name;
        }
    }
}

fn shown(portfolio: &Portfolio, temporary: bool) -> Reply {
    Ok(Json(json!({
        "as_of": portfolio.as_of,
        "holdings": portfolio.holdings,
        "temporary": temporary,
    }))
    .into_response())
}

fn load(state: &AppState, user: &str) -> Result<(Portfolio, bool), Refusal> {
    let app = &state.app;
    Ok(app.portfolios.load(&app.db, &app.settings, user)?)
}

fn keep(state: &AppState, user: &str, mut portfolio: Portfolio) -> Reply {
    // What the statement printed is only for the review.
    for h in &mut portfolio.holdings {
        h.read_as = None;
    }
    let app = &state.app;
    let portfolio = &portfolio;
    let temporary = app
        .portfolios
        .save(&app.db, &app.settings, user, portfolio)?;
    shown(portfolio, temporary)
}

fn checked(holdings: &[Holding]) -> Result<(), Refusal> {
    store::problem(holdings).map_or(Ok(()), |p| Err(invalid(p)))
}

pub async fn stored(State(state): State<AppState>, headers: HeaderMap) -> Reply {
    let (portfolio, temporary) = load(&state, &user(&headers)?)?;
    shown(&portfolio, temporary)
}

/// Adds a statement the investor has looked over to what is held.
pub async fn import(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<Statement>, JsonRejection>,
) -> Reply {
    let user = user(&headers)?;
    let statement = body(payload)?;
    checked(&statement.holdings)?;
    let (before, _) = load(&state, &user)?;
    let after = portfolio::merge(before, statement);
    checked(&after.holdings)?;
    keep(&state, &user, after)
}

#[derive(Deserialize)]
pub struct Corrected {
    holdings: Vec<Holding>,
}

/// Replaces the holdings with the investor's corrections.
pub async fn correct(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<Corrected>, JsonRejection>,
) -> Reply {
    let user = user(&headers)?;
    let corrected = body(payload)?;
    checked(&corrected.holdings)?;
    let (mut portfolio, _) = load(&state, &user)?;
    portfolio.holdings = corrected.holdings;
    keep(&state, &user, portfolio)
}

pub async fn delete(State(state): State<AppState>, headers: HeaderMap) -> Reply {
    let user = user(&headers)?;
    state.app.portfolios.delete(&state.app.db, &user)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

struct Known {
    prices: BTreeMap<String, report::Priced>,
    benchmarks: bm::Benchmarks,
    notes: Vec<String>,
    today: Date,
    ten_year_pct: f64,
}

/// Prices for the holdings and the benchmarks to hold them against.
async fn known(state: &AppState, portfolio: &Portfolio) -> Result<Known, Refusal> {
    let app = &state.app;
    let today = today_local();
    let sources = lookup::Sources {
        db: &app.db,
        market: &app.engine.market,
        mfapi: &app.ingestion.mfapi,
        endpoints: &app.ingestion.endpoints,
    };
    let isins: Vec<String> = portfolio.holdings.iter().map(|h| h.isin.clone()).collect();
    let (prices, notes) = lookup::prices(&sources, &isins, today).await;
    let downloaded = app.engine.market.benchmarks(today).await;
    // The debt funds already stored make the debt benchmark.
    let universe = app.engine.market.debt_funds()?;
    let codes: Vec<String> = universe.iter().map(|a| a.ticker.clone()).collect();
    let debt = app
        .db
        .nav_series(&codes, crate::series::add_days(today, -10 * 365))?;
    let debt = debt.into_iter().collect();
    let mut benchmarks = bm::select_benchmarks(&downloaded, debt_peer_curve(&universe, &debt));
    benchmarks.use_dated_safe_rate(rates::safe_rate());
    let now = rates::current(&app.db, today);
    Ok(Known {
        prices,
        benchmarks,
        ten_year_pct: now.value(rates::Kind::TenYear),
        notes,
        today,
    })
}

fn inputs<'a>(portfolio: &'a Portfolio, known: &'a Known) -> report::Inputs<'a> {
    report::Inputs {
        portfolio,
        prices: &known.prices,
        benchmarks: &known.benchmarks,
        today: known.today,
        ten_year_pct: Some(known.ten_year_pct),
    }
}

fn nothing_held() -> Refusal {
    invalid("Import a statement first.")
}

pub async fn analyse(State(state): State<AppState>, headers: HeaderMap) -> Reply {
    let (portfolio, _) = load(&state, &user(&headers)?)?;
    if portfolio.holdings.is_empty() {
        return Err(nothing_held());
    }
    let known = known(&state, &portfolio).await?;
    let mut made = report::report(&inputs(&portfolio, &known));
    made.notes.extend(known.notes.clone());
    Ok(Json(made).into_response())
}

#[derive(Deserialize)]
pub struct GoalRequest {
    holdings: Vec<String>,
    goal: NewSession,
}

pub async fn goal(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<GoalRequest>, JsonRejection>,
) -> Reply {
    let (portfolio, _) = load(&state, &user(&headers)?)?;
    let asked = body(payload)?;
    let prefs = preferences(asked.goal).map_err(invalid)?;
    if portfolio.holdings.is_empty() {
        return Err(nothing_held());
    }
    let known = known(&state, &portfolio).await?;
    let mut made =
        report::goal(&inputs(&portfolio, &known), &asked.holdings, &prefs).map_err(invalid)?;
    made.notes.extend(known.notes.clone());
    Ok(Json(made).into_response())
}

/// Shows the exact text an AI provider would be sent. Nothing is sent.
pub async fn preview(State(state): State<AppState>, headers: HeaderMap) -> Reply {
    let user = user(&headers)?;
    let (portfolio, _) = load(&state, &user)?;
    if portfolio.holdings.is_empty() {
        return Err(nothing_held());
    }
    let known = known(&state, &portfolio).await?;
    let request = ai::request(&report::report(&inputs(&portfolio, &known)));
    let id = uuid::Uuid::new_v4().to_string();
    locked(&state.app.previews).insert(user, (id.clone(), request.clone()));
    Ok(Json(json!({ "id": id, "request": request })).into_response())
}

#[derive(Deserialize)]
pub struct Agreed {
    id: String,
}

/// Sends the text the investor was shown and agreed to, once.
pub async fn commentary(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<Agreed>, JsonRejection>,
) -> Reply {
    let user = user(&headers)?;
    let agreed = body(payload)?;
    let request = {
        let mut previews = locked(&state.app.previews);
        match previews.get(&user) {
            Some((id, _)) if *id == agreed.id => previews.remove(&user).map(|p| p.1),
            _ => None,
        }
    };
    let request = request.ok_or_else(|| invalid("Look at what will be sent, then agree."))?;
    let (commentary, model) = state.app.engine.comment(&request).await.map_err(invalid)?;
    Ok(Json(json!({ "commentary": commentary, "model": model })).into_response())
}
