//! One asset's metrics from its price history.

use crate::Prices;
use crate::metrics::{self, RISK_FREE_RATE};
use crate::models::{AssetClass, AssetMetrics, AssetRef, FUNDS, Fundamentals, History, VersusBenchmark};
use crate::pyfmt::round;
use crate::scoring::{classify_asset, is_thematic_fund};
use crate::series::{Series, returns};
use crate::stats;

const TRAILING_DAYS: i32 = 365;
const MIN_EQUITY_VOLATILITY_PCT: f64 = 5.0;

pub fn asset_class(asset: &AssetRef) -> AssetClass {
    classify_asset(&asset.ticker, &asset.name, &asset.instrument_type, asset.category.as_deref())
}

fn average_of_last(values: &[f64], n: usize) -> Option<f64> {
    values.len().checked_sub(n).map(|from| stats::mean(&values[from..]))
}

/// The live screen runs this on the full history, the out-of-sample test on the history up
/// to a past date.
pub fn compute_asset_metrics(asset: &AssetRef, close: &Series) -> Option<AssetMetrics> {
    let last_day = *close.days.last()?;
    let recent = close.between(last_day - TRAILING_DAYS, last_day).values;
    if recent.len() < 2 || recent[0] == 0.0 {
        return None;
    }
    let price = recent[recent.len() - 1];
    let total_return = (price - recent[0]) / recent[0];
    let volatility = stats::std_dev(&returns(&recent)) * 252_f64.sqrt();
    let sharpe = if volatility == 0.0 { 0.0 } else { (total_return - RISK_FREE_RATE) / volatility };
    let bullish = average_of_last(&recent, 50) > average_of_last(&recent, 200) && recent.len() >= 200;

    let history = metrics::score_inputs(close).map_or_else(History::default, |full| {
        let at = |metric: usize, digits| full.row[metric].map(|v| round(v, digits));
        History {
            history_years: Some(round(full.history_years, 2)),
            cagr_pct: at(0, 2),
            sharpe_hist: at(1, 2),
            sortino_ratio: at(2, 2),
            calmar_ratio: at(3, 2),
            max_drawdown_pct: at(4, 2),
            vol_hist_pct: at(5, 2),
            var_95_pct: Some(round(full.var_95_pct, 2)),
            rolling_1y_positive_pct: at(6, 1),
            worst_rolling_1y_pct: at(7, 2),
        }
    });

    let volatility_pct = round(volatility * 100.0, 2);
    let is_fund = asset.instrument_type == FUNDS;
    let mut class = asset_class(asset);
    // A fund that barely moves is not equity, whatever its abbreviated name suggests.
    if is_fund
        && class == AssetClass::Equity
        && volatility_pct.max(history.vol_hist_pct.unwrap_or(0.0)) < MIN_EQUITY_VOLATILITY_PCT
    {
        class = AssetClass::Debt;
    }
    Some(AssetMetrics {
        ticker: asset.ticker.clone(),
        name: asset.name.clone(),
        last_price_inr: round(price, 2),
        return_1y_pct: round(total_return * 100.0, 2),
        volatility_pct,
        sharpe_ratio: round(sharpe, 2),
        trend: if bullish { "Bullish" } else { "Bearish" }.into(),
        instrument_type: asset.instrument_type.clone(),
        fundamentals: Fundamentals::default(),
        asset_class: class,
        thematic: is_fund && is_thematic_fund(&asset.ticker, asset.category.as_deref()),
        history,
        goal_score: None,
        versus: VersusBenchmark::default(),
    })
}

pub fn compute_universe_metrics(universe: &[AssetRef], prices: &Prices) -> Vec<AssetMetrics> {
    universe.iter().filter_map(|asset| compute_asset_metrics(asset, prices.get(&asset.ticker)?)).collect()
}
