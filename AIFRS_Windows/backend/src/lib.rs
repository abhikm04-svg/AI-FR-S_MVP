//! The local backend of AIFRS for Windows.

pub mod analysis;
pub mod api;
pub mod backtest;
pub mod connect;
pub mod db;
pub mod engine;
pub mod ingest;
pub mod llm;
pub mod market;
pub mod model;
pub mod num;
pub mod pipeline;
pub mod probe;
pub mod report;
pub mod secrets;
pub mod series;
pub mod server;
pub mod sessions;
pub mod settings;
pub mod sources;

use std::path::Path;
use std::sync::Arc;

/// Puts the parts together over the database in `folder`. `stand_in` replaces
/// every outside service (tests).
pub fn assemble(
    folder: &Path,
    stand_in: Option<&str>,
    vault: Box<dyn secrets::Vault>,
) -> Result<Arc<api::App>, String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("cannot create the data folder: {e}"))?;
    let db = Arc::new(db::Db::open(&folder.join("aifrs.sqlite")).map_err(|e| e.to_string())?);
    let endpoints = stand_in.map_or_else(sources::Endpoints::live, sources::Endpoints::all_at);
    let llm = stand_in.map(|base| format!("{base}/llm"));
    let settings = Arc::new(settings::Settings::new(db.clone(), vault, llm.clone()));
    let market = market::Market::new(db.clone(), endpoints.clone());
    let engine = Arc::new(engine::Engine::new(db.clone(), market, settings.clone()));
    let connector = connect::Connector::new(settings, llm.as_deref());
    let rate = sources::mfapi::REQUESTS_PER_MINUTE;
    let rate = if stand_in.is_some() { 60_000 } else { rate };
    let ingestion = Arc::new(ingest::Ingestion::new(db, endpoints, rate));
    Ok(api::App::new(engine, connector, ingestion))
}
