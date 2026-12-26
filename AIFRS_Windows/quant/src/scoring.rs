//! What kind of asset something is, whether it belongs in a goal portfolio, and its score
//! among its peers.

use crate::metrics::{HIGHER_IS_BETTER, MetricRow, SCORE_METRICS};
use crate::models::{AssetClass, COMMODITIES, FUNDS, STOCKS};
use crate::stats;
use regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).expect("valid regex"));
    };
}

pattern!(GOLD_NAME, r"(?i)\b(gold|silver)\b");
pattern!(
    DEBT_NAME,
    r"(?i)\b(liquid|overnight|gilt|debt|bond|money market|treasury|floater|floating|duration|credit risk|banking (&|and) psu|corporate bond|ultra short|low duration|arbitrage|conservative hybrid|fixed maturity|target maturity|sdl|g-?sec|ibx|t-?bill)\b"
);
// Closed-ended and interval schemes cannot be bought or sold on demand.
pattern!(NOT_OPEN_ENDED, r"(?i)\b(interval|fixed maturity plan|fixed term|fmp|capital protection|series|\d+ days)\b");
pattern!(SOLUTION_NAME, r"(?i)\b(retirement|children)");
pattern!(TAX_SAVER_NAME, r"(?i)\b(elss|tax ?saver)\b");
pattern!(
    BLENDED_NAME,
    r"(?i)multi[\s-]*asset|dynamic asset allocation|balanced advantage|hybrid|equity savings|life cycle"
);
pattern!(GSEC_NAME, r"(?i)g-?sec");
pattern!(EQUITY_INDEX_NAME, r"(?i)cap|momentum");
// Exchange-traded sector and theme funds are known only by abbreviated NSE symbols; a
// broad-index symbol ("QUALITY30") must not match.
pattern!(
    THEMATIC_SYMBOL,
    r"BANK|BNK|PSU|CPSE|PVT|BFSI|FINIETF|INSUR|CAPM|CAPITAL|HEALTH|HOSPI|PHARMA|FMCG|CONS|ENERGY|OIL|POWER|METAL|INFRA|AUTO|EVINDIA|EVIETF|GROWWEV|REALTY|RLTY|REIT|DEFENCE|DEFNC|SBIDEFETF|CHEM|CEMNT|RAIL|TECH|INTERNET|GROWWNET|MNC|MANUF|MAKEINDIA|TOUR|SERVICE|IPO|^IT$|^IT(BEES|ETF|ADD|AXIS|BETA|IETF)$|SBIIT|NIFIT"
);
// An ETF's abbreviated symbol is the only name it has here.
const ETF_GOLD: &[&str] = &["GOLD", "SILV", "SLVR"];
const ETF_DEBT: &[&str] = &["LIQ", "GILT", "BOND", "BBETF", "CASHIETF", "OVERNIGHT", "GSEC", "GSC", "SDL", "TBILL"];

const ELSS_LOCK_IN_YEARS: f64 = 3.0;

fn contains_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| text.contains(w))
}

/// The NSE symbol of an exchange-traded instrument.
fn exchange_symbol(ticker: &str) -> Option<String> {
    ticker.contains(".NS").then(|| ticker.to_uppercase().replace(".NS", ""))
}

pub fn classify_asset(ticker: &str, name: &str, instrument_type: &str, category: Option<&str>) -> AssetClass {
    match instrument_type {
        STOCKS => return AssetClass::Equity,
        COMMODITIES => return AssetClass::Gold,
        _ => {}
    }
    let category = category.unwrap_or_default().to_lowercase();
    if contains_any(&category, &["gold", "silver", "commodit"]) {
        return AssetClass::Gold;
    }
    if category == "income" || contains_any(&category, &["debt", "arbitrage", "conservative hybrid"]) {
        return AssetClass::Debt;
    }
    let (gold, debt) = match exchange_symbol(ticker) {
        Some(symbol) => (contains_any(&symbol, ETF_GOLD), contains_any(&symbol, ETF_DEBT)),
        // Mining funds hold shares, not metal.
        None => (GOLD_NAME.is_match(name) && !name.to_lowercase().contains("mining"), DEBT_NAME.is_match(name)),
    };
    if gold {
        AssetClass::Gold
    } else if debt {
        AssetClass::Debt
    } else {
        AssetClass::Equity
    }
}

/// A sector or theme fund (by AMFI category) or ETF (by symbol).
pub fn is_thematic_fund(ticker: &str, category: Option<&str>) -> bool {
    match exchange_symbol(ticker) {
        Some(symbol) => THEMATIC_SYMBOL.is_match(&symbol),
        None => contains_any(&category.unwrap_or_default().to_lowercase(), &["sectoral", "thematic"]),
    }
}

/// Whether a fund or ETF belongs in a goal portfolio at all: buyable today, not locked up
/// beyond the goal, and holding one asset class.
pub fn is_investable_fund(name: &str, category: Option<&str>, horizon_years: f64) -> bool {
    let category = category.unwrap_or_default().to_lowercase();
    if category == "income" || category.contains("fixed term") || NOT_OPEN_ENDED.is_match(name) {
        return false;
    }
    let own_mix = ["solution", "life cycle", "children"].iter().any(|p| category.starts_with(p));
    if own_mix || SOLUTION_NAME.is_match(name) {
        return false;
    }
    if horizon_years < ELSS_LOCK_IN_YEARS && (category.contains("elss") || TAX_SAVER_NAME.is_match(name)) {
        return false;
    }
    let text = format!("{category} {}", name.to_lowercase());
    if contains_any(&text, &["arbitrage", "conservative hybrid"]) {
        return true; // debt-like, classed as debt
    }
    if category.contains("hybrid") || BLENDED_NAME.is_match(name) {
        return false;
    }
    !(GSEC_NAME.is_match(name) && EQUITY_INDEX_NAME.is_match(name))
}

/// Whether any of the chosen instrument types can hold this class.
pub fn is_selectable(class: AssetClass, instruments: &[String]) -> bool {
    instruments.iter().any(|instrument| match instrument.as_str() {
        STOCKS => class == AssetClass::Equity,
        FUNDS => true,
        COMMODITIES => class == AssetClass::Gold,
        _ => false,
    })
}

/// Percentile rank (0 to 1] of one metric within each row's asset class.
pub fn class_ranks(rows: &[MetricRow], classes: &[AssetClass], metric: usize) -> Vec<Option<f64>> {
    let mut out = vec![None; rows.len()];
    for class in [AssetClass::Equity, AssetClass::Debt, AssetClass::Gold] {
        let members: Vec<usize> = (0..rows.len()).filter(|i| classes[*i] == class).collect();
        let values: Vec<Option<f64>> = members.iter().map(|i| rows[*i][metric]).collect();
        for (i, rank) in members.iter().zip(stats::percentile_ranks(&values, HIGHER_IS_BETTER[metric])) {
            out[*i] = rank;
        }
    }
    out
}

/// 0-100 weighted average of percentile ranks within the asset class. A metric missing for a
/// row is skipped and that row's other weights are scaled up.
pub fn scores(rows: &[MetricRow], classes: &[AssetClass], weights: &BTreeMap<String, f64>) -> Vec<Option<f64>> {
    let mut sums = vec![(0.0, 0.0); rows.len()];
    for (key, weight) in weights {
        let Some(metric) = SCORE_METRICS.iter().position(|m| m == key) else { continue };
        for (sum, rank) in sums.iter_mut().zip(class_ranks(rows, classes, metric)) {
            if let Some(rank) = rank {
                sum.0 += rank * weight;
                sum.1 += weight;
            }
        }
    }
    sums.into_iter().map(|(num, den)| (den > 0.0).then(|| 100.0 * num / den)).collect()
}
