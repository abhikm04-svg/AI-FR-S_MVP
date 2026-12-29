//! The web app's selection rules against this app's, out of sample, on the same live
//! prices: `cargo run --release --example compare_rules`. Downloads the price history
//! first, which takes several minutes. The five cases were fixed before the first run.

use aifrs_backend::analysis::goals::resolve_goal;
use aifrs_backend::analysis::scoring::{classify_asset, is_investable_fund};
use aifrs_backend::analysis::selection;
use aifrs_backend::backtest::benchmark as bm;
use aifrs_backend::backtest::portfolio::Prices;
use aifrs_backend::db::Db;
use aifrs_backend::ingest::Ingestion;
use aifrs_backend::market::{Market, STOCKS};
use aifrs_backend::model::{AssetRef, UserPrefs};
use aifrs_backend::pipeline::backtester::{debt_peer_curve, out_of_sample};
use aifrs_backend::sources::Endpoints;
use aifrs_backend::sources::mfapi::REQUESTS_PER_MINUTE;
use std::sync::Arc;

const CASES: [(&str, f64, &str); 5] = [
    ("retirement", 25.0, "Moderate"),
    ("retirement", 25.0, "Aggressive"),
    ("wealth_creation", 10.0, "Moderate"),
    ("wealth_creation", 1.0, "Moderate"),
    ("home_purchase", 5.0, "Conservative"),
];

fn prefs(goal: &str, years: f64, risk: &str, web_rules: bool) -> UserPrefs {
    let mut prefs: UserPrefs = serde_json::from_value(serde_json::json!({
        "instruments": ["Stocks", "Mutual Funds/ETFs", "Gold/Commodities"],
        "risk": risk, "target_return": "12", "goal": goal, "goal_type": goal,
        "horizon": years.to_string(), "horizon_years": years,
    }))
    .expect("a valid request");
    prefs.web_rules = web_rules;
    prefs
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::temp_dir().join("aifrs-compare.db");
    let db = Arc::new(Db::open(&folder)?);
    let endpoints = Endpoints::live();
    let today = aifrs_backend::series::today_utc();
    Ingestion::new(db.clone(), endpoints.clone(), REQUESTS_PER_MINUTE)
        .run(jiff::Timestamp::now())
        .await
        .map_err(|e| format!("{e:?}"))?;
    let market = Market::new(db, endpoints);
    let all = prefs("retirement", 25.0, "Aggressive", false);
    let found = market.universe(&all.instruments, today).await?;
    for warning in &found.warnings {
        println!("note: {warning}");
    }
    let tickers: Vec<String> = found.assets.iter().map(|a| a.ticker.clone()).collect();
    let prices: Prices = market.prices(&tickers, today).await?.into_iter().collect();
    let downloaded = market.benchmarks(today).await;
    println!("{} candidates, {} with prices", tickers.len(), prices.len());

    // How each index fund and traded fund is classified, to be read through.
    println!("\n## How index funds and ETFs count");
    for a in &found.assets {
        let category = a.category.as_deref();
        let indexed = a.ticker.ends_with(".NS")
            || category.is_some_and(|c| c.to_lowercase().contains("index"));
        if a.instrument_type == STOCKS
            || !indexed
            || classify_asset(&a.ticker, &a.name, &a.instrument_type, category) != "equity"
        {
            continue;
        }
        let size = selection::size_of(&a.ticker, &a.name, false, category);
        println!("class {size:?} {} | {}", a.ticker, a.name);
    }

    for (goal, years, risk) in CASES {
        println!("\n## {goal}, {years} years, {risk}");
        for (label, web_rules) in [("web app's rules", true), ("this app's rules", false)] {
            let prefs = prefs(goal, years, risk, web_rules);
            let horizon = resolve_goal(&prefs).horizon_years;
            let universe: Vec<AssetRef> = found
                .assets
                .iter()
                .filter(|a| {
                    a.instrument_type == STOCKS
                        || is_investable_fund(&a.name, a.category.as_deref(), horizon)
                })
                .cloned()
                .collect();
            let benchmarks =
                bm::select_benchmarks(&downloaded, debt_peer_curve(&universe, &prices));
            match out_of_sample(&universe, &prices, &prefs, &benchmarks, false) {
                Ok(result) => {
                    println!(
                        "{label}: yearly {:?} {}",
                        result.yearly_pct,
                        serde_json::to_string(&result)?
                    );
                    // The two Moderate long cases are read side by side, year by year.
                    if !web_rules && risk == "Moderate" && years >= 10.0 {
                        for (year, held) in result.yearly_holdings.iter().enumerate() {
                            for (ticker, weight) in held {
                                let asset = universe
                                    .iter()
                                    .find(|a| &a.ticker == ticker)
                                    .expect("held from these");
                                let size = selection::size_of(
                                    ticker,
                                    &asset.name,
                                    asset.instrument_type == STOCKS,
                                    asset.category.as_deref(),
                                );
                                println!(
                                    "held year {} {:5.1}% {size:?} {} | {}",
                                    year + 1,
                                    weight * 100.0,
                                    ticker,
                                    asset.name
                                );
                            }
                        }
                    }
                }
                Err(why) => println!("{label}: {why}"),
            }
        }
    }
    Ok(())
}
