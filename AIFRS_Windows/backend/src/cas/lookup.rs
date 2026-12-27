//! Finds each holding's price history from its ISIN. Only the scheme code or
//! exchange symbol of a holding is asked about; nothing else leaves the PC.

use super::report::Priced;
use crate::db::Db;
use crate::market::Market;
use crate::series::{Series, add_days};
use crate::sources::Endpoints;
use crate::sources::mfapi::MfApi;
use crate::sources::{amfi, nse};
use jiff::civil::Date;
use std::collections::BTreeMap;

const HISTORY_DAYS: i64 = 10 * 365;

pub struct Sources<'a> {
    pub db: &'a Db,
    pub market: &'a Market,
    pub mfapi: &'a MfApi,
    pub endpoints: &'a Endpoints,
}

/// The scheme code or exchange symbol of each ISIN, and the name AMFI or NSE
/// lists it under.
pub async fn listed(
    endpoints: &Endpoints,
    isins: &[String],
) -> (BTreeMap<String, Priced>, Vec<String>) {
    let mut notes = Vec::new();
    let mut found: BTreeMap<String, Priced> = BTreeMap::new();
    let (funds, shares): (Vec<&String>, Vec<&String>) =
        isins.iter().partition(|i| amfi::is_isin(i));
    let client = crate::sources::client();
    if !funds.is_empty() {
        match amfi::codes_by_isin(&client, endpoints).await {
            Ok(codes) => {
                for isin in funds {
                    if let Some((code, name)) = codes.get(isin) {
                        let priced = found.entry(isin.clone()).or_default();
                        priced.ticker = Some(code.clone());
                        priced.public_name = Some(name.clone());
                    }
                }
            }
            Err(e) => notes.push(format!("Fund prices could not be looked up: {e}")),
        }
    }
    if !shares.is_empty() {
        let nse = nse::Nse::new(endpoints.clone());
        match nse.symbols_by_isin().await {
            Ok(symbols) => {
                for isin in shares {
                    if let Some(symbol) = symbols.get(isin) {
                        let priced = found.entry(isin.clone()).or_default();
                        priced.ticker = Some(format!("{symbol}.NS"));
                        priced.public_name = Some(symbol.clone());
                    }
                }
            }
            Err(e) => notes.push(format!("Share prices could not be looked up: {e}")),
        }
    }

    (found, notes)
}

/// `{ISIN: where its prices are and what they were}`, and what could not be had.
pub async fn prices(
    sources: &Sources<'_>,
    isins: &[String],
    today: Date,
) -> (BTreeMap<String, Priced>, Vec<String>) {
    let (mut found, mut notes) = listed(sources.endpoints, isins).await;

    let tickers: Vec<String> = found.values().filter_map(|p| p.ticker.clone()).collect();
    let mut histories = match sources.market.prices(&tickers, today).await {
        Ok(h) => h,
        Err(e) => {
            notes.push(format!("Prices could not be downloaded: {e}"));
            BTreeMap::new()
        }
    };
    let categories = sources.db.categories().unwrap_or_default();
    let since = add_days(today, -HISTORY_DAYS);
    let mut failed = 0;
    for priced in found.values_mut() {
        let Some(code) = priced.ticker.clone() else {
            continue;
        };
        priced.category = categories.get(&code).cloned();
        priced.series = histories.remove(&code);
        // A scheme the daily download has not stored is asked for by itself.
        if priced.series.is_none() && code.bytes().all(|b| b.is_ascii_digit()) {
            match sources.mfapi.history(&code).await {
                Ok(history) => {
                    priced.category = priced.category.take().or(history.category);
                    let points = history.navs.iter().rev().filter(|(d, _)| *d >= since);
                    let series = Series::from_points(points.copied().collect());
                    priced.series = Some(crate::backtest::metrics::adjust_unit_changes(&series));
                }
                Err(_) => failed += 1,
            }
        }
    }
    if failed > 0 {
        notes.push(format!(
            "Price history for {failed} fund(s) could not be downloaded; their statement values are shown."
        ));
    }
    (found, notes)
}
