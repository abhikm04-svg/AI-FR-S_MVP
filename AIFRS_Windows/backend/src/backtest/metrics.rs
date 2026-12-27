//! Risk and return statistics from a price (or NAV) series. A port of
//! `backend/backtest/metrics.py`.
//!
//! Annualisation uses the series' own observations per elapsed year rather than a
//! fixed 252: stocks trade about 250 days a year, NAVs are published on most days.

use crate::num;
use crate::series::{Series, add_days, days_between, iso};
use jiff::civil::Date;
use std::collections::BTreeMap;

pub const RISK_FREE_RATE: f64 = 0.06;

/// The safe yearly return as it stood in each year, used to judge risk taken.
#[derive(Clone, Debug)]
pub struct SafeRate {
    /// `(year, rate as a fraction)`, oldest first.
    by_year: Vec<(i16, f64)>,
}

impl SafeRate {
    /// `by_year` holds `(year, rate)`; with none, `RISK_FREE_RATE` holds always.
    pub fn new(mut by_year: Vec<(i16, f64)>) -> Self {
        by_year.sort_by_key(|(year, _)| *year);
        Self { by_year }
    }

    /// The rate of the latest year known at `date`, else of the first year known.
    pub fn at(&self, date: Date) -> f64 {
        let known = self.by_year.iter().rev().find(|(y, _)| *y <= date.year());
        known
            .or(self.by_year.first())
            .map_or(RISK_FREE_RATE, |(_, rate)| *rate)
    }
}

/// The fixed rate of the original app.
impl Default for SafeRate {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

const MIN_OBSERVATIONS: usize = 30;
const RATIO_CAP: f64 = 10.0;
const EPS: f64 = 1e-12;

#[derive(Clone, Debug)]
pub struct RiskStats {
    pub start: Date,
    pub end: Date,
    pub years: f64,
    pub periods_per_year: f64,
    pub total_return: f64,
    pub cagr: f64,
    pub volatility: f64,
    pub downside_deviation: f64,
    pub sharpe: f64,
    pub sortino: f64,
    pub calmar: f64,
    /// A negative fraction, such as -0.23.
    pub max_drawdown: f64,
    /// The longest stretch below a previous peak.
    pub max_drawdown_days: i64,
    /// The one-period loss fraction exceeded 5% of the time, as a positive number.
    pub var_95: f64,
    /// The mean loss in the worst 5% of periods.
    pub cvar_95: f64,
}

fn ratio(numerator: f64, denominator: f64) -> f64 {
    if denominator.abs() < EPS {
        if numerator.abs() < EPS {
            return 0.0;
        }
        return if numerator > 0.0 {
            RATIO_CAP
        } else {
            -RATIO_CAP
        };
    }
    (numerator / denominator).clamp(-RATIO_CAP, RATIO_CAP)
}

/// Positive values only. (A `Series` is already sorted with unique dates.)
pub fn clean_prices(close: &Series) -> Series {
    let (dates, values) = close
        .dates
        .iter()
        .zip(&close.values)
        .filter(|(_, v)| **v > 0.0)
        .map(|(d, v)| (*d, *v))
        .unzip();
    Series { dates, values }
}

// AMFI publishes NAVs as they are, so a split, consolidation or face-value change
// shows as a one-day jump with no change in what an investor holds. A real move that
// size in a day does not happen, and one this close to a whole ratio is a unit change.
const UNIT_CHANGE_MIN_FACTOR: f64 = 5.0;
const UNIT_CHANGE_TOLERANCE: f64 = 0.03;

/// Rescales the history before each unit split or consolidation so the jump goes and
/// the returns around it are the real ones.
pub fn adjust_unit_changes(close: &Series) -> Series {
    let mut out = clean_prices(close);
    if out.len() < 2 {
        return out;
    }
    let steps: Vec<f64> = out
        .values
        .windows(2)
        .map(|w| {
            let ratio = w[1] / w[0];
            let factor = ratio.max(1.0 / ratio);
            let units = factor.round_ties_even();
            let changed = factor >= UNIT_CHANGE_MIN_FACTOR
                && (factor / units - 1.0).abs() <= UNIT_CHANGE_TOLERANCE;
            match changed {
                false => 1.0,
                true if ratio > 1.0 => units,
                true => 1.0 / units,
            }
        })
        .collect();
    if steps.iter().all(|s| *s == 1.0) {
        return out;
    }
    let mut scale = 1.0;
    for i in (0..steps.len()).rev() {
        scale *= steps[i];
        out.values[i] *= scale;
    }
    out
}

pub fn elapsed_years(series: &Series) -> f64 {
    match (series.first_date(), series.last_date()) {
        (Some(first), Some(last)) => days_between(first, last) as f64 / 365.25,
        _ => 0.0,
    }
}

pub fn drawdowns(values: &[f64]) -> Vec<f64> {
    let mut peak = f64::MIN;
    values
        .iter()
        .map(|v| {
            peak = peak.max(*v);
            v / peak - 1.0
        })
        .collect()
}

/// From the first day under water to the day of recovery (or to the last day under
/// water, if it never recovered).
fn longest_underwater_days(dates: &[Date], drawdown: &[f64]) -> i64 {
    let mut longest = 0;
    let mut start = None;
    for (i, fall) in drawdown.iter().enumerate() {
        match (start, *fall < 0.0) {
            (None, true) => start = Some(i),
            (Some(s), false) => {
                longest = longest.max(days_between(dates[s], dates[i]));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        longest = longest.max(days_between(dates[s], dates[dates.len() - 1]));
    }
    longest
}

pub fn compute_risk_stats(close: &Series, safe: &SafeRate) -> Option<RiskStats> {
    let close = clean_prices(close);
    if close.len() < MIN_OBSERVATIONS {
        return None;
    }
    let years = elapsed_years(&close);
    if years <= 0.0 {
        return None;
    }
    let returns = close.returns();
    let ppy = returns.len() as f64 / years;
    // Each return is measured against the safe one of its own year.
    let rf: Vec<f64> = close.dates[1..]
        .iter()
        .map(|d| (1.0 + safe.at(*d)).powf(1.0 / ppy) - 1.0)
        .collect();

    let growth = close.values[close.len() - 1] / close.values[0];
    let total_return = growth - 1.0;
    let cagr = if years >= 0.25 {
        growth.powf(1.0 / years) - 1.0
    } else {
        total_return
    };
    let volatility = num::std_dev(&returns) * ppy.sqrt();

    let excess: Vec<f64> = returns.iter().zip(&rf).map(|(r, f)| r - f).collect();
    let squares: Vec<f64> = excess.iter().map(|e| e.min(0.0).powi(2)).collect();
    let downside_deviation = num::mean(&squares).sqrt() * ppy.sqrt();
    let annual_excess = num::mean(&excess) * ppy;

    let drawdown = drawdowns(&close.values);
    let max_drawdown = drawdown.iter().copied().fold(f64::INFINITY, f64::min);

    let tail_cut = num::percentile(&returns, 5.0);
    let var_95 = (-tail_cut).max(0.0);
    let tail: Vec<f64> = returns.iter().copied().filter(|r| *r <= tail_cut).collect();
    let cvar_95 = if tail.is_empty() {
        var_95
    } else {
        (-num::mean(&tail)).max(0.0)
    };

    Some(RiskStats {
        start: close.dates[0],
        end: close.dates[close.len() - 1],
        years,
        periods_per_year: ppy,
        total_return,
        cagr,
        volatility,
        downside_deviation,
        sharpe: ratio(annual_excess, volatility),
        sortino: ratio(annual_excess, downside_deviation),
        calmar: ratio(cagr, max_drawdown.abs()),
        max_drawdown,
        max_drawdown_days: longest_underwater_days(&close.dates, &drawdown),
        var_95,
        cvar_95,
    })
}

/// The return over every trailing one-year window that fits inside the series; each
/// looks back to the last price on or before the window's start.
pub fn rolling_returns(close: &Series) -> Vec<f64> {
    let close = clean_prices(close);
    if close.len() < 2 {
        return Vec::new();
    }
    let window = 365; // round(1.0 * 365.25)
    let cutoff = add_days(close.dates[0], window);
    close
        .dates
        .iter()
        .zip(&close.values)
        .filter(|(date, _)| **date >= cutoff)
        .filter_map(|(date, value)| Some(value / close.asof(add_days(*date, -window))? - 1.0))
        .collect()
}

#[derive(Clone, Copy, Debug)]
pub struct RollingStats {
    pub worst: f64,
    /// Percent of windows with a positive return.
    pub positive_pct: f64,
}

pub fn rolling_stats(close: &Series) -> Option<RollingStats> {
    let rolled = rolling_returns(close);
    if rolled.len() < 20 {
        return None;
    }
    let positive = rolled.iter().filter(|r| **r > 0.0).count();
    Some(RollingStats {
        worst: rolled.iter().copied().fold(f64::INFINITY, f64::min),
        positive_pct: positive as f64 / rolled.len() as f64 * 100.0,
    })
}

/// The return of each calendar year; the first and last years are partial.
pub fn calendar_year_returns(close: &Series) -> BTreeMap<i32, f64> {
    let close = clean_prices(close);
    if close.len() < 2 {
        return BTreeMap::new();
    }
    let mut year_ends = BTreeMap::new();
    for (date, value) in close.dates.iter().zip(&close.values) {
        year_ends.insert(i32::from(date.year()), *value);
    }
    let mut previous = close.values[0];
    year_ends
        .into_iter()
        .map(|(year, value)| {
            let change = value / previous - 1.0;
            previous = value;
            (year, change)
        })
        .collect()
}

/// The percent-denominated metrics of one asset, from whatever history is passed in:
/// the full lookback for the live screen, a trailing slice for walk-forward checks.
/// Rolling metrics are absent when the history is too short for them.
pub fn score_inputs(close: &Series, safe: &SafeRate) -> Option<BTreeMap<&'static str, f64>> {
    let stats = compute_risk_stats(close, safe)?;
    let mut row = BTreeMap::from([
        ("history_years", num::round(stats.years, 2)),
        ("cagr_pct", stats.cagr * 100.0),
        ("sharpe_hist", stats.sharpe),
        ("sortino_ratio", stats.sortino),
        ("calmar_ratio", stats.calmar),
        ("max_drawdown_pct", stats.max_drawdown * 100.0),
        ("vol_hist_pct", stats.volatility * 100.0),
        ("var_95_pct", stats.var_95 * 100.0),
    ]);
    if let Some(rolled) = rolling_stats(close) {
        row.insert("rolling_1y_positive_pct", rolled.positive_pct);
        row.insert("worst_rolling_1y_pct", rolled.worst * 100.0);
    }
    Some(row)
}

/// The last observation of each month rebased to 100, for charting.
pub fn monthly_curve(series: &Series) -> Vec<(String, f64)> {
    let Some(&first) = series.values.first() else {
        return Vec::new();
    };
    let month_ends = series.month_ends();
    let mut points = vec![(iso(series.dates[0]), 100.0)];
    points.extend(
        month_ends
            .dates
            .iter()
            .zip(&month_ends.values)
            .map(|(d, v)| (iso(*d), v / first * 100.0)),
    );
    points
}
