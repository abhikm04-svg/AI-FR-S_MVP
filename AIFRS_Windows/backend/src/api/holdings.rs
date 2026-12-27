//! The fund houses' pages, and the holdings files the person opens.

use super::{Reply, body, find, invalid, user};
use crate::holdings::{houses, opened};
use crate::series::today_local;
use crate::server::AppState;
use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;

/// Every house's page, and the schemes from files opened so far.
pub async fn list(State(state): State<AppState>, headers: HeaderMap) -> Reply {
    user(&headers)?;
    let houses: Vec<_> = houses::HOUSES
        .iter()
        .map(|h| json!({"name": h.name, "url": h.url, "note": h.note}))
        .collect();
    let opened: Vec<_> = state
        .app
        .engine
        .holdings
        .opened()
        .iter()
        .map(|s| json!({"name": s.name, "as_of": s.as_of}))
        .collect();
    Ok(Json(json!({"houses": houses, "opened": opened})).into_response())
}

#[derive(Deserialize)]
pub struct Open {
    path: PathBuf,
    /// The analysis whose overlap is worked out again with the file.
    #[serde(default)]
    session_id: Option<String>,
}

/// Reads a holdings file and keeps its schemes.
pub async fn open(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<Open>, JsonRejection>,
) -> Reply {
    let user = user(&headers)?;
    let request: Open = body(payload)?;
    let session = match &request.session_id {
        Some(id) => Some(find(&state, id, &user)?),
        None => None,
    };
    let read = match state.app.statement_reader() {
        Some(reader) => opened::read_apart(reader, request.path).await,
        None => tokio::task::spawn_blocking(move || opened::read_here(&request.path))
            .await
            .unwrap_or_else(|_| Err("The file could not be read.".into())),
    };
    let contents = read.map_err(invalid)?;
    let today = today_local();
    let mut refused = contents.refused;
    let (schemes, ahead): (Vec<_>, Vec<_>) = contents
        .schemes
        .into_iter()
        .partition(|s| s.as_of.is_some_and(|d| d <= today));
    refused.extend(
        ahead
            .iter()
            .map(|s| format!("{} is dated in the future", s.name)),
    );
    if schemes.is_empty() {
        return Err(invalid(format!(
            "Nothing in the file can be used: {}.",
            refused.join("; ")
        )));
    }
    let read: Vec<_> = schemes
        .iter()
        .map(|s| json!({"name": s.name, "as_of": s.as_of}))
        .collect();
    let holdings = &state.app.engine.holdings;
    let kept_newer = holdings.keep_opened(schemes)?;
    let mut overlap = None;
    if let Some(mut session) = session
        && let Some(mut run) = session.state.take()
        && run.overlap.is_some()
    {
        run.overlap = holdings.overlap(&run.portfolio, today).await;
        state.app.db.save_state(&session.id, &run)?;
        overlap = run.overlap;
    }
    Ok(Json(json!({
        "read": read,
        "refused": refused,
        "kept_newer": kept_newer,
        "overlap": overlap,
    }))
    .into_response())
}
