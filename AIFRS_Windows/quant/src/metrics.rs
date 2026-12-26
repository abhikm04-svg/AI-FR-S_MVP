//! Risk and return statistics from a price (or NAV) series.
//!
//! Annualisation uses the series' own observation density rather than a fixed 252, because
//! stocks trade about 250 days a year while fund NAVs appear on most calendar days.

use crate::dates::{self, Day};
use crate::series::Series;
use crate::stats;

pub const RISK_FREE_RATE: f64 = 0.06;
pub const MIN_OBSERVATIONS: usize = 30;
const RATIO_CAP: f64 = 10.0;
const EPS: f64 = 1e-12;
const ROLLING_WINDOW_DAYS: Day = 365;
const MIN_ROLLING_WINDOWS: usize = 20;

#[derive(Debug, Clone, PartialEq)]
pub struct RiskStats {
    pub start: Day,
    pub end: Day,
    pub years: f64,
    pub periods_per_year: f64,
    pub total_return: f64,
    pub cagr: f64,
    pub volatility: f64,
    pub downside_deviation: f64,
    pub sharpe: f64,
    pub sortino: f64,
    pub calmar: f64,
    /// Negative fraction.
    pub max_drawdown: f64,
    /// Longest stretch below a previous peak.
    pub max_drawdown_days: Day,
    /// One-period loss exceeded 5% of the time, as a positive fraction.
    pub var_95: f64,
    /// Mean loss in the worst 5% of periods.
    pub cvar_95: f64,
}

fn ratio(numerator: f64, denominator: f64) -> f64 {
    if denominator.abs() >= EPS {
        (numerator / denominator).clamp(-RATIO_CAP, RATIO_CAP)
    } else if numerator.abs() < EPS {
        0.0
    } else {
        RATIO_CAP.copysign(numerator)
    }
}

const UNIT_CHANGE_MIN_FACTOR: f64 = 5.0;
const UNIT_CHANGE_TOLERANCE: f64 = 0.03;

/// Rescales the history before each unit split, consolidation or face-value change, which
/// published prices show as a one-day jump of a near whole-number factor, so that the
/// returns around it are the real ones.
pub fn adjust_unit_changes(close: &Series) -> Series {
    let mut close = close.cleaned();
    let mut scale = 1.0; // applies to every earlier day
    let mut next = close.values.last().copied().unwrap_or_default();
    for i in (0..close.len().saturating_sub(1)).rev() {
        let ratio = next / close.values[i];
        next = close.values[i];
        let factor = ratio.max(1.0 / ratio);
        let units = factor.round_ties_even();
        if factor >= UNIT_CHANGE_MIN_FACTOR && (factor / units - 1.0).abs() <= UNIT_CHANGE_TOLERANCE {
            scale *= if ratio > 1.0 { units } else { 1.0 / units };
        }
        close.values[i] *= scale;
    }
    close
}

/// Years between the first and last day of a non-empty series.
pub fn elapsed_years(days: &[Day]) -> f64 {
    f64::from(days[days.len() - 1] - days[0]) / 365.25
}

/// Fall from the running peak at each row (zero or negative).
fn drawdowns(values: &[f64]) -> impl Iterator<Item = f64> {
    let mut peak = f64::MIN;
    values.iter().map(move |v| {
        peak = peak.max(*v);
        v / peak - 1.0
    })
}

pub fn worst_fall(values: &[f64]) -> f64 {
    drawdowns(values).fold(0.0, f64::min)
}

/// Longest time from the first day under water to the recovery (or to the last day).
fn longest_underwater_days(close: &Series) -> Day {
    let (mut longest, mut start) = (0, None);
    for (day, fall) in close.days.iter().zip(drawdowns(&close.values)) {
        if fall < 0.0 {
            longest = longest.max(day - *start.get_or_insert(*day));
        } else if let Some(began) = start.take() {
            longest = longest.max(day - began);
        }
    }
    longest
}

pub fn risk_stats(close: &Series) -> Option<RiskStats> {
    let close = close.cleaned();
    if close.len() < MIN_OBSERVATIONS {
        return None;
    }
    // Days are distinct, so 30 of them always span some time.
    let years = elapsed_years(&close.days);
    let returns = close.returns();
    let per_year = returns.len() as f64 / years;
    let risk_free = (1.0 + RISK_FREE_RATE).powf(1.0 / per_year) - 1.0;

    let growth = close.values[close.len() - 1] / close.values[0];
    let total_return = growth - 1.0;
    let cagr = if years >= 0.25 { growth.powf(1.0 / years) - 1.0 } else { total_return };
    let volatility = stats::std_dev(&returns) * per_year.sqrt();

    let excess: Vec<f64> = returns.iter().map(|r| r - risk_free).collect();
    let shortfall: Vec<f64> = excess.iter().map(|e| e.min(0.0).powi(2)).collect();
    let downside_deviation = stats::mean(&shortfall).sqrt() * per_year.sqrt();
    let annual_excess = stats::mean(&excess) * per_year;
    let max_drawdown = worst_fall(&close.values);

    let cut = stats::percentile(&returns, 5.0);
    let tail: Vec<f64> = returns.iter().copied().filter(|r| *r <= cut).collect();

    Some(RiskStats {
        start: close.days[0],
        end: close.days[close.len() - 1],
        years,
        periods_per_year: per_year,
        total_return,
        cagr,
        volatility,
        downside_deviation,
        sharpe: ratio(annual_excess, volatility),
        sortino: ratio(annual_excess, downside_deviation),
        calmar: ratio(cagr, max_drawdown.abs()),
        max_drawdown,
        max_drawdown_days: longest_underwater_days(&close),
        var_95: (-cut).max(0.0),
        cvar_95: (-stats::mean(&tail)).max(0.0),
    })
}

/// Return over every trailing year that fits inside the series.
pub fn rolling_year_returns(close: &Series) -> Vec<f64> {
    let close = close.cleaned();
    let Some(first) = close.days.first() else { return Vec::new() };
    let begin = close.days.partition_point(|d| *d < first + ROLLING_WINDOW_DAYS);
    let mut past = 0;
    (begin..close.len())
        .map(|i| {
            while close.days[past + 1] <= close.days[i] - ROLLING_WINDOW_DAYS {
                past += 1;
            }
            close.values[i] / close.values[past] - 1.0
        })
        .collect()
}

/// Return per calendar year, oldest first; the first and last years are partial.
pub fn calendar_year_returns(close: &Series) -> Vec<(i32, f64)> {
    let close = close.cleaned();
    let mut out = Vec::new();
    let Some(mut previous) = close.values.first().copied() else { return out };
    for (i, value) in close.values.iter().enumerate() {
        let year = dates::year(close.days[i]);
        if close.days.get(i + 1).is_none_or(|next| dates::year(*next) != year) {
            out.push((year, value / previous - 1.0));
            previous = *value;
        }
    }
    if close.len() < 2 { Vec::new() } else { out }
}

/// The metrics the goal score ranks on, in the order of a `MetricRow`.
pub const SCORE_METRICS: [&str; 8] = [
    "cagr_pct",
    "sharpe_hist",
    "sortino_ratio",
    "calmar_ratio",
    "max_drawdown_pct",
    "vol_hist_pct",
    "rolling_1y_positive_pct",
    "worst_rolling_1y_pct",
];
/// Whether a higher value of each is better. Drawdowns are negative, so for them it is.
pub const HIGHER_IS_BETTER: [bool; 8] = [true, true, true, true, true, false, true, true];
pub const SHARPE: usize = 1;
pub const MAX_DRAWDOWN: usize = 4;
pub const VOLATILITY: usize = 5;

/// One asset's `SCORE_METRICS`.
pub type MetricRow = [Option<f64>; 8];

pub struct ScoreInputs {
    pub history_years: f64,
    pub var_95_pct: f64,
    pub row: MetricRow,
}

/// Percent-denominated metrics from whatever history is passed in.
pub fn score_inputs(close: &Series) -> Option<ScoreInputs> {
    let s = risk_stats(close)?;
    let rolled = rolling_year_returns(close);
    let enough = rolled.len() >= MIN_ROLLING_WINDOWS;
    let positive = rolled.iter().filter(|r| **r > 0.0).count() as f64 / rolled.len() as f64;
    let worst = rolled.iter().copied().fold(f64::INFINITY, f64::min);
    Some(ScoreInputs {
        history_years: s.years,
        var_95_pct: s.var_95 * 100.0,
        row: [
            Some(s.cagr * 100.0),
            Some(s.sharpe),
            Some(s.sortino),
            Some(s.calmar),
            Some(s.max_drawdown * 100.0),
            Some(s.volatility * 100.0),
            enough.then_some(positive * 100.0),
            enough.then_some(worst * 100.0),
        ],
    })
}

/// The last value of each month rebased to 100, after a first point at the start.
pub fn monthly_curve(series: &Series) -> Vec<(Day, f64)> {
    let Some(first) = series.values.first() else { return Vec::new() };
    let mut points = vec![(series.days[0], 100.0)];
    points.extend(month_ends(series).map(|i| (series.days[i], series.values[i] / first * 100.0)));
    points
}

/// Rows holding the last observation of each month.
pub fn month_ends(series: &Series) -> impl Iterator<Item = usize> {
    let days = &series.days;
    (0..days.len())
        .filter(move |i| days.get(i + 1).is_none_or(|next| dates::month_key(*next) != dates::month_key(days[*i])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratios_are_capped_and_defined_for_a_zero_denominator() {
        assert_eq!(ratio(1.0, 0.0), 10.0);
        assert_eq!(ratio(-1.0, 0.0), -10.0);
        assert_eq!(ratio(0.0, 0.0), 0.0);
        assert_eq!(ratio(50.0, 1.0), 10.0);
    }

    #[test]
    fn empty_and_single_point_series_have_no_history() {
        let empty = Series::default();
        assert!(risk_stats(&empty).is_none());
        assert!(rolling_year_returns(&empty).is_empty());
        assert!(calendar_year_returns(&empty).is_empty());
        assert!(calendar_year_returns(&Series::new(vec![1], vec![1.0])).is_empty());
        assert!(monthly_curve(&empty).is_empty());
        assert!(adjust_unit_changes(&empty).is_empty());
    }
}
