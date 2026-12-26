//! Benchmark-relative statistics and the policy benchmark. A port of
//! `backend/backtest/benchmark.py`.
//!
//! Portfolios are measured against the goal's own equity/debt/gold mix applied to
//! proxies and rebalanced yearly: the Nifty 50 total return (an index fund's NAV,
//! else the price index), GOLDBEES, and the median debt fund (else a flat accrual).

use crate::backtest::metrics::{clean_prices, elapsed_years};
use crate::model::Mix;
use crate::num;
use crate::series::{Frame, Series, add_months, days_between, outer_join};
use jiff::civil::Date;
use std::collections::BTreeMap;

pub const EQUITY_BENCHMARK: &str = "^NSEI";
/// UTI Nifty 50 Index Fund, Direct Plan, Growth.
pub const EQUITY_TR_PROXY: &str = "120716";
pub const GOLD_BENCHMARK: &str = "GOLDBEES.NS";

pub const MIN_ALIGNED_OBSERVATIONS: usize = 60;
const REBALANCE_MONTHS: i32 = 12;
const MIN_TR_PROXY_YEARS: f64 = 5.0;
const MIN_DEBT_PEERS: usize = 10;
const MAX_GAP: usize = 5;

/// The legs of the policy benchmark. A missing leg is re-spread over the others
/// (debt falls back to a flat accrual instead).
#[derive(Clone, Debug)]
pub struct Benchmarks {
    pub equity: Option<Series>,
    pub gold: Option<Series>,
    pub debt: Option<Series>,
    /// Where the equity leg came from, so it is never measured against itself.
    pub equity_key: &'static str,
    pub equity_name: &'static str,
    pub debt_name: &'static str,
}

const ACCRUAL_NAME: &str = "6% debt accrual";

/// The value (base 100) of the median fund: each day's median return across the funds
/// that have a price that day, so no fund needs to exist throughout.
pub fn peer_median_curve(peers: &[&Series]) -> Option<Series> {
    if peers.len() < MIN_DEBT_PEERS {
        return None;
    }
    let returns: Vec<Series> = peers
        .iter()
        .map(|p| {
            let p = clean_prices(p);
            Series {
                dates: p.dates.iter().skip(1).copied().collect(),
                values: p.returns(),
            }
        })
        .collect();
    let (mut dates, columns) = outer_join(&returns.iter().collect::<Vec<_>>());
    let mut value = 1.0;
    let mut curve = Series::default();
    for (row, date) in dates.drain(..).enumerate() {
        let present: Vec<f64> = columns.iter().filter_map(|c| c[row]).collect();
        if present.len() < MIN_DEBT_PEERS {
            continue;
        }
        value *= 1.0 + num::median(&present);
        curve.dates.push(date);
        curve.values.push(100.0 * value);
    }
    (curve.len() >= MIN_ALIGNED_OBSERVATIONS).then_some(curve)
}

/// Prefers the total-return proxy for equity when it covers enough years.
pub fn select_benchmarks(
    downloaded: &BTreeMap<String, Series>,
    debt: Option<Series>,
) -> Benchmarks {
    let proxy = downloaded
        .get(EQUITY_TR_PROXY)
        .filter(|p| p.len() > 1 && elapsed_years(p) >= MIN_TR_PROXY_YEARS);
    let (equity, equity_key, equity_name) = match proxy {
        Some(p) => (Some(p.clone()), EQUITY_TR_PROXY, "Nifty 50 (total return)"),
        None => (
            downloaded.get(EQUITY_BENCHMARK).cloned(),
            EQUITY_BENCHMARK,
            "Nifty 50 (price index)",
        ),
    };
    let debt_name = if debt.is_some() {
        "Median debt fund"
    } else {
        ACCRUAL_NAME
    };
    Benchmarks {
        equity,
        gold: downloaded.get(GOLD_BENCHMARK).cloned(),
        debt,
        equity_key,
        equity_name,
        debt_name,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BenchmarkStats {
    /// Annualised Jensen's alpha, as a fraction.
    pub alpha: f64,
    pub beta: f64,
    pub tracking_error: f64,
    pub information_ratio: f64,
    pub up_capture: Option<f64>,
    pub down_capture: Option<f64>,
    /// None when the holding never moves.
    pub correlation: Option<f64>,
}

fn forward_fill(column: &mut [Option<f64>]) {
    let mut last = None;
    let mut gap = 0;
    for value in column {
        match value {
            Some(v) => {
                last = Some(*v);
                gap = 0;
            }
            None => {
                gap += 1;
                if gap <= MAX_GAP {
                    *value = last;
                }
            }
        }
    }
}

/// Aligns price series on shared dates, filling short holiday gaps (stock and NAV
/// calendars differ) before dropping the rest.
pub fn align_prices(series: &[&Series]) -> Frame {
    let cleaned: Vec<Series> = series.iter().map(|s| clean_prices(s)).collect();
    let (dates, mut columns) = outer_join(&cleaned.iter().collect::<Vec<_>>());
    columns.iter_mut().for_each(|c| forward_fill(c));
    Frame::complete_rows(&dates, &columns)
}

fn changes(values: &[f64]) -> Vec<f64> {
    values.windows(2).map(|w| w[1] / w[0] - 1.0).collect()
}

pub fn benchmark_relative(
    asset: &Series,
    bench: &Series,
    risk_free: f64,
) -> Option<BenchmarkStats> {
    let frame = align_prices(&[asset, bench]);
    if frame.len() < MIN_ALIGNED_OBSERVATIONS {
        return None;
    }
    let years = days_between(frame.dates[0], frame.dates[frame.len() - 1]) as f64 / 365.25;
    if years <= 0.0 {
        return None;
    }
    let asset = changes(&frame.columns[0]);
    let bench = changes(&frame.columns[1]);
    let ppy = asset.len() as f64 / years;
    let rf_period = (1.0 + risk_free).powf(1.0 / ppy) - 1.0;

    let bench_excess: Vec<f64> = bench.iter().map(|r| r - rf_period).collect();
    let asset_excess: Vec<f64> = asset.iter().map(|r| r - rf_period).collect();
    let var_b = num::variance(&bench_excess);
    if var_b < 1e-14 {
        return None;
    }
    let beta = num::covariance(&asset_excess, &bench_excess) / var_b;
    let alpha = (num::mean(&asset_excess) - beta * num::mean(&bench_excess)) * ppy;

    let active: Vec<f64> = asset.iter().zip(&bench).map(|(a, b)| a - b).collect();
    let tracking_error = num::std_dev(&active) * ppy.sqrt();
    let information_ratio = if tracking_error > 1e-9 {
        (num::mean(&active) * ppy / tracking_error).clamp(-10.0, 10.0)
    } else {
        0.0
    };

    let capture = |wanted: fn(f64) -> bool| {
        let picked: Vec<usize> = (0..bench.len()).filter(|&i| wanted(bench[i])).collect();
        (picked.len() >= 10).then(|| {
            let mean_of =
                |v: &[f64]| picked.iter().map(|&i| v[i]).sum::<f64>() / picked.len() as f64;
            mean_of(&asset) / mean_of(&bench)
        })
    };

    Some(BenchmarkStats {
        alpha,
        beta,
        tracking_error,
        information_ratio,
        up_capture: capture(|r| r > 0.0),
        down_capture: capture(|r| r < 0.0),
        correlation: Some(num::correlation(&asset, &bench)).filter(|c| c.is_finite()),
    })
}

/// The value (base 100) of holding `weights` and resetting to them every year.
/// `frame` has no gaps; `weights` are in the order of its columns and sum to more
/// than zero.
pub fn rebalanced_curve(frame: &Frame, weights: &[f64]) -> Series {
    let total: f64 = weights.iter().sum();
    let w: Vec<f64> = weights.iter().map(|x| x / total).collect();
    let rows = frame.len();
    let mut value = vec![100.0; rows];

    let mut boundaries = vec![0];
    for k in 1.. {
        let next = add_months(frame.dates[0], REBALANCE_MONTHS * k);
        let cut = frame.dates.partition_point(|d| *d < next);
        if cut + 1 >= rows {
            break;
        }
        boundaries.push(cut);
    }
    boundaries.push(rows - 1);

    for pair in boundaries.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let mut growth = vec![1.0; w.len()];
        for row in a + 1..=b {
            let mut combined = 0.0;
            for (i, column) in frame.columns.iter().enumerate() {
                growth[i] *= 1.0 + (column[row] / column[row - 1] - 1.0);
                combined += growth[i] * w[i];
            }
            value[row] = value[a] * combined;
        }
    }
    Series {
        dates: frame.dates.clone(),
        values: value,
    }
}

fn accrual(window: &[Date], rate: f64) -> Vec<Option<f64>> {
    window
        .iter()
        .map(|d| Some(100.0 * (1.0 + rate).powf(days_between(window[0], *d) as f64 / 365.0)))
        .collect()
}

/// `series` on the dates of `window`: the last known value, carried over at most
/// `MAX_GAP` of the window's dates.
fn reindex_forward(series: &Series, window: &[Date]) -> Vec<Option<f64>> {
    let mut source = None;
    let mut filled = 0;
    window
        .iter()
        .map(|date| {
            let found = series.dates.partition_point(|d| d <= date).checked_sub(1)?;
            if series.dates[found] == *date {
                source = Some(found);
                filled = 0;
                return Some(series.values[found]);
            }
            if source != Some(found) {
                source = Some(found);
                filled = 0;
            }
            filled += 1;
            (filled <= MAX_GAP).then(|| series.values[found])
        })
        .collect()
}

/// The mix-weighted benchmark on the dates of `window`. A leg that could not be
/// downloaded is dropped and its weight re-spread, so a missing gold series never
/// silently zeroes the benchmark.
pub fn policy_benchmark(
    mix: &Mix,
    benchmarks: &Benchmarks,
    window: &[Date],
    risk_free: f64,
) -> Option<Series> {
    if window.len() < MIN_ALIGNED_OBSERVATIONS {
        return None;
    }
    let share = |class: &str| mix.get(class).copied().filter(|w| *w > 0.0);
    let mut columns = Vec::new();
    let mut weights = Vec::new();
    for (class, leg) in [
        ("equity", &benchmarks.equity),
        ("gold", &benchmarks.gold),
        ("debt", &benchmarks.debt),
    ] {
        if let (Some(weight), Some(series)) = (share(class), leg) {
            columns.push(reindex_forward(&clean_prices(series), window));
            weights.push(weight);
        }
    }
    if let (Some(weight), None) = (share("debt"), &benchmarks.debt) {
        columns.push(accrual(window, risk_free));
        weights.push(weight);
    }
    if weights.is_empty() {
        return None;
    }
    let frame = Frame::complete_rows(window, &columns);
    if frame.len() < MIN_ALIGNED_OBSERVATIONS {
        return None;
    }
    Some(rebalanced_curve(&frame, &weights))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::from_day_number;

    #[test]
    fn a_holding_that_never_moves_has_no_correlation() {
        let series = |value: fn(i64) -> f64| {
            Series::from_points(
                (0..300)
                    .map(|i| (from_day_number(19_000 + i), value(i)))
                    .collect(),
            )
        };
        let flat = series(|_| 100.0);
        let moving = series(|i| 100.0 + (i % 7) as f64);
        let stats = benchmark_relative(&flat, &moving, 0.06).unwrap();
        // Stored as NaN it would read back as nothing, and the run with it.
        assert_eq!(stats.correlation, None);
        assert_eq!(stats.beta, 0.0);
    }
}
