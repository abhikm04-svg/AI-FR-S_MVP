//! Temporary: how often money is left not invested, on live prices.

use aifrs_backend::db::Db;
use aifrs_backend::ingest::Ingestion;
use aifrs_backend::market::Market;
use aifrs_backend::model::UserPrefs;
use aifrs_backend::pipeline::{analyst, backtester, researcher};
use aifrs_backend::rates;
use aifrs_backend::sources::Endpoints;
use aifrs_backend::sources::mfapi::REQUESTS_PER_MINUTE;
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let db = Arc::new(Db::open(&std::env::temp_dir().join("aifrs-gold.db"))?);
    let endpoints = Endpoints::live();
    let today = aifrs_backend::series::today_utc();
    Ingestion::new(db.clone(), endpoints.clone(), REQUESTS_PER_MINUTE)
        .run(jiff::Timestamp::now())
        .await
        .map_err(|e| format!("{e:?}"))?;
    let used = rates::current(&db, today);
    let market = Market::new(db, endpoints);
    let found = market
        .universe(&["Stocks".into(), "Gold/Commodities".into()], today)
        .await?;
    let tickers: Vec<String> = found.assets.iter().map(|a| a.ticker.clone()).collect();
    let prices = market.prices(&tickers, today).await?.into_iter().collect();
    let downloaded = market.benchmarks(today).await;
    let metrics = researcher::universe_metrics(&found.assets, &prices, &Default::default());

    for risk in [
        "Ultra Conservative",
        "Conservative",
        "Moderate",
        "Aggressive",
        "Very Aggressive",
        "Speculative / High Alpha",
    ] {
        for years in [3.0, 5.0, 15.0] {
            for target in ["4", "8", "12"] {
                let prefs: UserPrefs = serde_json::from_value(serde_json::json!({
                    "instruments": ["Stocks", "Gold/Commodities"], "risk": risk,
                    "target_return": target, "goal": "wealth", "goal_type": "wealth_creation",
                    "horizon": "", "horizon_years": years, "capital": 100_000.0,
                }))?;
                let screen = analyst::screen(&metrics, &prefs, &[]);
                let shortlist = analyst::shortlist(&screen.eligible, true);
                if shortlist.is_empty() {
                    println!("CASE | {risk} | {years} | {target}% | nothing passed the screen");
                    continue;
                }
                let result = backtester::analyse(&backtester::Inputs {
                    rates: Some(&used),
                    shortlist: &shortlist,
                    assessment: &screen.assessment,
                    prefs: &prefs,
                    seed: "gold",
                    prices: &prices,
                    downloaded: &downloaded,
                    universe: &found.assets,
                });
                print!("CASE | {risk} | {years} | {target}% | ");
                match result {
                    Ok(o) => {
                        let said = o.assessment.warnings.iter().find(|w| {
                            w.starts_with(backtester::GOLD_OVER_WARNING)
                                || w.starts_with("Nothing but equity")
                        });
                        println!(
                            "{:?} | {}",
                            o.assessment.target_mix,
                            said.map_or("case does not arise", String::as_str)
                        );
                    }
                    Err(e) => println!("{}", e.0),
                }
            }
        }
    }
    Ok(())
}
