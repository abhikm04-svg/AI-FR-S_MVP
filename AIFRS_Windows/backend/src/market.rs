//! What the researcher and backtester ask for: the candidate universe, price
//! histories, benchmarks and company facts.

use crate::analysis::goals::DEBT;
use crate::analysis::scoring::classify_asset;
use crate::analysis::{goals, scoring};
use crate::backtest::benchmark::{EQUITY_BENCHMARK, EQUITY_TR_PROXY, GOLD_BENCHMARK};
use crate::backtest::metrics::adjust_unit_changes;
use crate::db::Db;
use crate::model::AssetRef;
use crate::series::Series;
use crate::series::add_days;
use crate::sources::nse::Nse;
use crate::sources::yahoo::Yahoo;
use crate::sources::{Endpoints, SourceError};
use jiff::civil::Date;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use tokio::task::JoinSet;

const YAHOO_CONCURRENCY: usize = 8;
const HISTORY_DAYS: i64 = 3650;

pub const STOCKS: &str = "Stocks";
pub const FUNDS: &str = "Mutual Funds/ETFs";
pub const GOLD: &str = "Gold/Commodities";

pub struct Market {
    db: Arc<Db>,
    pub endpoints: Endpoints,
    nse: Nse,
    yahoo: Arc<Yahoo>,
}

/// The candidates and what could not be loaded, in words for the person.
#[derive(Debug, Default)]
pub struct Universe {
    pub assets: Vec<AssetRef>,
    pub warnings: Vec<String>,
}

fn asset(ticker: String, name: String, instrument_type: &str) -> AssetRef {
    AssetRef {
        ticker,
        name,
        instrument_type: instrument_type.into(),
        category: None,
    }
}

/// Gold and silver funds come with the other funds, but are held only when gold is chosen.
fn is_gold(asset: &AssetRef) -> bool {
    scoring::classify_asset(
        &asset.ticker,
        &asset.name,
        &asset.instrument_type,
        asset.category.as_deref(),
    ) == goals::GOLD
}

impl Market {
    pub fn new(db: Arc<Db>, endpoints: Endpoints) -> Self {
        Self {
            db,
            endpoints: endpoints.clone(),
            nse: Nse::new(endpoints.clone()),
            yahoo: Arc::new(Yahoo::new(endpoints)),
        }
    }

    pub async fn universe(
        &self,
        instruments: &[String],
        today: Date,
    ) -> Result<Universe, SourceError> {
        let wants = |name: &str| instruments.iter().any(|i| i == name);
        let mut out = Universe::default();
        let mut assets = BTreeMap::new();
        let equities = self.nse.equities().await;

        if wants(STOCKS) {
            let names = equities.clone()?;
            match self.nse.nifty500().await {
                Ok(symbols) => {
                    for (symbol, size) in symbols {
                        let name = names.get(&symbol).unwrap_or(&symbol).clone();
                        let ticker = format!("{symbol}.NS");
                        let mut share = asset(ticker.clone(), name, STOCKS);
                        share.category = Some(size.into());
                        assets.insert(ticker, share);
                    }
                }
                // Guessing would put unscreened penny stocks into a portfolio.
                Err(_) => out.warnings.push(
                    "The NIFTY 500 stock list could not be loaded, so no individual stocks were \
                     considered."
                        .into(),
                ),
            }
        }

        let mut etfs = BTreeSet::new();
        if wants(FUNDS) || wants(GOLD) {
            let found = match &equities {
                Ok(names) => self.nse.etfs(names, today).await,
                Err(error) => Err(error.clone()),
            };
            match found {
                Ok(found) => etfs = found,
                Err(_) => out.warnings.push(
                    "The list of exchange-traded funds could not be loaded, so none were \
                     considered."
                        .into(),
                ),
            }
        }
        let etf = |symbol: &str, kind: &str| {
            asset(format!("{symbol}.NS"), format!("{symbol} (ETF)"), kind)
        };

        if wants(FUNDS) {
            for symbol in &etfs {
                let fund = etf(symbol, FUNDS);
                if !wants(GOLD) && is_gold(&fund) {
                    continue;
                }
                assets.insert(fund.ticker.clone(), fund);
            }
            let database = |e: crate::db::DbError| SourceError(e.to_string());
            let categories = self.db.categories().map_err(database)?;
            for (code, name) in self.db.active_schemes().map_err(database)? {
                let mut fund = asset(code.clone(), name, FUNDS);
                fund.category = categories.get(&code).cloned();
                if !wants(GOLD) && is_gold(&fund) {
                    continue;
                }
                assets.insert(code, fund);
            }
        }
        if wants(GOLD) {
            for symbol in etfs
                .iter()
                .filter(|s| s.contains("GOLD") || s.contains("SILVER"))
            {
                let fund = etf(symbol, GOLD);
                assets.insert(fund.ticker.clone(), fund);
            }
        }
        out.assets = assets.into_values().collect();
        Ok(out)
    }

    /// The mutual funds stored on this PC that hold debt.
    pub fn debt_funds(&self) -> Result<Vec<AssetRef>, crate::db::DbError> {
        let categories = self.db.categories()?;
        Ok(self
            .db
            .active_schemes()?
            .into_iter()
            .map(|(code, name)| {
                let mut fund = asset(code.clone(), name, FUNDS);
                fund.category = categories.get(&code).cloned();
                fund
            })
            .filter(|a| {
                let category = a.category.as_deref();
                classify_asset(&a.ticker, &a.name, &a.instrument_type, category) == DEBT
            })
            .collect())
    }

    /// Ten years of prices: Yahoo for exchange symbols (ending ".NS" or
    /// starting "^"), the local database for scheme codes. Symbols without
    /// prices are absent. Fails only if every Yahoo request did.
    pub async fn prices(
        &self,
        tickers: &[String],
        today: Date,
    ) -> Result<BTreeMap<String, Series>, SourceError> {
        let (schemes, symbols): (Vec<String>, Vec<String>) = tickers
            .iter()
            .cloned()
            .partition(|t| t.bytes().all(|b| b.is_ascii_digit()));
        let since = add_days(today, -HISTORY_DAYS);
        let mut all = self
            .db
            .nav_series(&schemes, since)
            .map_err(|e| SourceError(e.to_string()))?;

        let mut waiting = symbols.iter();
        let mut running = JoinSet::new();
        let (mut answered, mut last_error) = (0, None);
        loop {
            while running.len() < YAHOO_CONCURRENCY {
                let Some(symbol) = waiting.next().cloned() else {
                    break;
                };
                let yahoo = self.yahoo.clone();
                running.spawn(async move {
                    let history = yahoo.history(&symbol, today).await;
                    (symbol, history)
                });
            }
            let Some(done) = running.join_next().await else {
                break;
            };
            let (symbol, history) =
                done.map_err(|e| SourceError(format!("price download stopped: {e}")))?;
            match history {
                Ok(series) => {
                    answered += 1;
                    if !series.is_empty() {
                        all.insert(symbol, series);
                    }
                }
                Err(error) => last_error = Some(error),
            }
        }
        if let Some(error) = last_error
            && answered == 0
        {
            return Err(error);
        }
        // AMFI and Yahoo both carry unit splits as one-day jumps.
        for series in all.values_mut() {
            *series = adjust_unit_changes(series);
        }
        Ok(all)
    }

    /// The benchmark series that could be fetched; the policy benchmark
    /// spreads the weight of a missing one over the others.
    pub async fn benchmarks(&self, today: Date) -> BTreeMap<String, Series> {
        let index = [EQUITY_BENCHMARK, GOLD_BENCHMARK].map(String::from);
        let mut all = self.prices(&index, today).await.unwrap_or_default();
        let proxy = [EQUITY_TR_PROXY.to_string()];
        all.extend(self.prices(&proxy, today).await.unwrap_or_default());
        all
    }

    /// Supporting context only: a failure gives no facts, not a failed run.
    pub async fn fundamentals(&self, ticker: &str) -> BTreeMap<&'static str, String> {
        self.fundamentals_task(ticker.to_string()).await
    }

    /// The same as a future of its own, to run several at once.
    pub fn fundamentals_task(
        &self,
        ticker: String,
    ) -> impl Future<Output = BTreeMap<&'static str, String>> + Send + use<> {
        let yahoo = self.yahoo.clone();
        async move {
            // Yahoo has nothing for AMFI scheme codes.
            if ticker.bytes().all(|b| b.is_ascii_digit()) {
                return BTreeMap::new();
            }
            yahoo.fundamentals(&ticker).await.unwrap_or_default()
        }
    }
}
