//! Reduces each candidate's price history to metrics.

use crate::analysis::goals::{DEBT, EQUITY};
use crate::analysis::scoring::{classify_asset, is_thematic_fund};
use crate::backtest::metrics::{SafeRate, score_inputs};
use crate::backtest::portfolio::Prices;
use crate::model::{AssetMetrics, AssetRef};
use crate::num;
use crate::series::Series;
use crate::series::add_days;

pub const MF_INSTRUMENT: &str = "Mutual Funds/ETFs";
const MIN_EQUITY_VOLATILITY_PCT: f64 = 5.0;
const TRAILING_DAYS: i64 = 365;

fn mean_of_last(values: &[f64], window: usize) -> f64 {
    if values.len() < window {
        return f64::NAN;
    }
    let last = &values[values.len() - window..];
    // As pandas does, a window of one repeated value averages to exactly that value.
    if last.iter().all(|v| *v == last[0]) {
        last[0]
    } else {
        num::mean(last)
    }
}

/// The trailing-year screen plus the full-history risk profile.
pub fn technical_metrics(
    asset: &AssetRef,
    close: &Series,
    asset_class: &str,
    safe: &SafeRate,
) -> Option<AssetMetrics> {
    let last = close.last_date()?;
    let recent = close.between(Some(add_days(last, -TRAILING_DAYS)), None);
    if recent.len() < 2 {
        return None;
    }
    let current_price = recent.values[recent.len() - 1];
    let start_price = recent.values[0];
    if start_price == 0.0 {
        return None;
    }
    let volatility = num::std_dev(&recent.returns()) * 252f64.sqrt();
    let total_return = (current_price - start_price) / start_price;
    let sharpe = if volatility != 0.0 {
        (total_return - safe.at(last)) / volatility
    } else {
        0.0
    };
    let bullish = mean_of_last(&recent.values, 50) > mean_of_last(&recent.values, 200);

    let full = score_inputs(close, safe).unwrap_or_default();
    let measured = |key: &str, digits: usize| {
        full.get(key)
            .copied()
            .filter(|v| v.is_finite())
            .map(|v| num::round(v, digits))
    };
    Some(AssetMetrics {
        ticker: asset.ticker.clone(),
        name: asset.name.clone(),
        last_price_inr: num::round(current_price, 2),
        return_1y_pct: num::round(total_return * 100.0, 2),
        volatility_pct: num::round(volatility * 100.0, 2),
        sharpe_ratio: num::round(sharpe, 2),
        trend: if bullish { "Bullish" } else { "Bearish" }.into(),
        instrument_type: asset.instrument_type.clone(),
        market_cap_cr: "N/A".into(),
        pe_ratio: "N/A".into(),
        pb_ratio: "N/A".into(),
        debt_to_equity: "N/A".into(),
        roe: "N/A".into(),
        eps_ttm: "N/A".into(),
        dividend_yield: "N/A".into(),
        expense_ratio: "N/A".into(),
        asset_class: asset_class.into(),
        thematic: false,
        category: asset.category.clone(),
        history_years: measured("history_years", 2),
        cagr_pct: measured("cagr_pct", 2),
        sharpe_hist: measured("sharpe_hist", 2),
        sortino_ratio: measured("sortino_ratio", 2),
        calmar_ratio: measured("calmar_ratio", 2),
        max_drawdown_pct: measured("max_drawdown_pct", 2),
        vol_hist_pct: measured("vol_hist_pct", 2),
        var_95_pct: measured("var_95_pct", 2),
        rolling_1y_positive_pct: measured("rolling_1y_positive_pct", 1),
        worst_rolling_1y_pct: measured("worst_rolling_1y_pct", 2),
        goal_score: None,
        benchmark: None,
        alpha_pct: None,
        beta: None,
        tracking_error_pct: None,
        information_ratio: None,
        up_capture: None,
        down_capture: None,
    })
}

pub fn asset_class_of(asset: &AssetRef) -> &'static str {
    classify_asset(
        &asset.ticker,
        &asset.name,
        &asset.instrument_type,
        asset.category.as_deref(),
    )
}

/// One asset's metrics from the prices in `close`: the live screen runs it on the full
/// history, the out-of-sample test on the history up to a past date.
pub fn asset_metrics(asset: &AssetRef, close: &Series, safe: &SafeRate) -> Option<AssetMetrics> {
    let asset_class = asset_class_of(asset);
    let mut metrics = technical_metrics(asset, close, asset_class, safe)?;
    if asset.instrument_type == MF_INSTRUMENT {
        metrics.thematic = is_thematic_fund(&asset.ticker, asset.category.as_deref());
        // A fund that barely moves is not equity, whatever its abbreviated name suggests.
        let volatility = metrics
            .volatility_pct
            .max(metrics.vol_hist_pct.unwrap_or(0.0));
        if asset_class == EQUITY && volatility < MIN_EQUITY_VOLATILITY_PCT {
            metrics.asset_class = DEBT.into();
        }
    }
    Some(metrics)
}

/// CPU-bound over thousands of series.
pub fn universe_metrics(
    universe: &[AssetRef],
    prices: &Prices,
    safe: &SafeRate,
) -> Vec<AssetMetrics> {
    universe
        .iter()
        .filter_map(|asset| asset_metrics(asset, prices.get(&asset.ticker)?, safe))
        .collect()
}
