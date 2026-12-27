//! The local backend of AIFRS for Windows.

pub mod analysis;
pub mod api;
pub mod backtest;
pub mod cas;
pub mod connect;
pub mod db;
pub mod engine;
pub mod holdings;
pub mod ingest;
pub mod limits;
pub mod llm;
pub mod market;
pub mod model;
pub mod num;
pub mod pipeline;
pub mod plans;
pub mod probe;
pub mod rates;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_real_price_service_is_asked_within_its_limit() {
        let folder = std::env::temp_dir().join(format!("aifrs-rate-{}", std::process::id()));
        let app = assemble(&folder, None, Box::new(secrets::SystemVault)).unwrap();
        let interval = app.ingestion.mfapi.interval();
        // Windows cannot remove a database that is still open.
        drop(app);
        std::fs::remove_dir_all(folder).unwrap();
        // The service refuses more than 300 a minute.
        assert!(interval >= Duration::from_secs(60) / 300);
        assert_eq!(
            interval,
            Duration::from_secs(60) / sources::mfapi::REQUESTS_PER_MINUTE
        );
    }
}
