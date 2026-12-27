//! The fund houses' pages, and the holdings files the person opens.

use super::{Reply, body, find, invalid, user};
use crate::holdings::{Holdings, houses, opened, overlap};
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
    let user = user(&headers)?;
    let app = &state.app;
    // The houses of the person's own funds come first. A portfolio that cannot
    // be read only leaves the list in its usual order.
    let own: Vec<&str> = app
        .portfolios
        .load(&app.db, &app.settings, &user)
        .map(|(held, _)| held.holdings)
        .unwrap_or_default()
        .iter()
        .filter_map(|h| houses::of(&h.name))
        .map(|house| house.name)
        .collect();
    let mut listed: Vec<_> = houses::HOUSES
        .iter()
        .map(|h| (own.contains(&h.name), h.page_known(), h))
        .collect();
    listed.sort_by_key(|(held, known, _)| (!held, !known));
    let houses: Vec<_> = listed
        .into_iter()
        .map(|(held, known, h)| {
            json!({"name": h.name, "url": h.url, "note": h.note, "held": held, "known": known})
        })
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
    /// The person has seen what the file holds and wants it used.
    #[serde(default, rename = "use")]
    confirmed: bool,
}

/// Reads a holdings file and says what it holds; keeps it only when asked to.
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
        .map(|s| json!({"name": s.name, "as_of": s.as_of, "securities": s.securities.len()}))
        .collect();
    let holdings = &state.app.engine.holdings;
    // Which of the analysis's unknown funds this file does and does not have,
    // and which it has in a form that cannot be compared.
    let (named, missing): (Vec<_>, Vec<_>) = session
        .as_ref()
        .and_then(|s| s.state.as_ref()?.overlap.as_ref())
        .into_iter()
        .flat_map(|o| &o.funds)
        .filter(|f| f.unknown_because.is_some() && !f.no_file)
        .map(|f| f.name.clone())
        .partition(|name| Holdings::names(&schemes, name));
    let (mut filled, mut unusable): (Vec<_>, Vec<_>) = named.into_iter().partition(|name| {
        schemes
            .iter()
            .any(|s| Holdings::same(&s.name, name) && overlap::comparable(s))
    });
    let mut kept_newer = holdings.older_than_held(&schemes);
    let mut shown = None;
    if request.confirmed {
        kept_newer = holdings.keep_opened(schemes)?;
        if let Some(mut session) = session
            && let Some(mut run) = session.state.take()
            && run.overlap.is_some()
        {
            run.overlap = holdings.overlap(&run.portfolio, today).await;
            state.app.db.save_state(&session.id, &run)?;
            shown = run.overlap;
            // What the analysis now shows decides what counts as filled in.
            let unknown = |name: &String| {
                shown
                    .iter()
                    .flat_map(|o| &o.funds)
                    .any(|f| f.name == *name && f.unknown_because.is_some())
            };
            let all: Vec<_> = filled.drain(..).chain(unusable.drain(..)).collect();
            (unusable, filled) = all.into_iter().partition(unknown);
        }
    }
    Ok(Json(json!({
        "read": read,
        "refused": refused,
        "kept_newer": kept_newer,
        "filled": filled,
        "missing": missing,
        "unusable": unusable,
        "used": request.confirmed,
        "overlap": shown,
    }))
    .into_response())
}

#[derive(Deserialize)]
pub struct Remove {
    name: String,
}

/// Forgets an opened scheme, and takes it out of the analyses that used it.
pub async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<Remove>, JsonRejection>,
) -> Reply {
    let user = user(&headers)?;
    let request: Remove = body(payload)?;
    let holdings = &state.app.engine.holdings;
    if !holdings.remove_opened(&request.name)? {
        return Err(invalid(
            "No opened file is held for that scheme.".to_string(),
        ));
    }
    let today = today_local();
    for mut session in state.app.db.sessions(&user)? {
        if let Some(mut run) = session.state.take()
            && run.overlap.as_ref().is_some_and(|o| {
                o.funds
                    .iter()
                    .any(|f| f.opened || Holdings::same(&f.name, &request.name))
            })
        {
            run.overlap = holdings.overlap(&run.portfolio, today).await;
            state.app.db.save_state(&session.id, &run)?;
        }
    }
    Ok(Json(json!({})).into_response())
}
