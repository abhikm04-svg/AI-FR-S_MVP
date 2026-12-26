//! Benchmark-relative statistics and the policy benchmark: the goal's own equity, debt and
//! gold mix applied to index proxies, so a debt-heavy portfolio is not compared with
//! equities alone.

use crate::Prices;
use crate::dates::{self, Day};
use crate::metrics::{RISK_FREE_RATE, elapsed_years};
use crate::models::{AssetClass, Mix};
use crate::series::{Aligned, Series, align, reindex, returns};
use crate::stats;

/// The Nifty 50 price index: the fallback, as it leaves dividends out.
pub const EQUITY_BENCHMARK: &str = "^NSEI";
/// UTI Nifty 50 Index Fund, Direct Growth: its NAV stands in for the total-return index.
pub const EQUITY_TR_PROXY: &str = "120716";
pub const GOLD_BENCHMARK: &str = "GOLDBEES.NS";

pub const MIN_ALIGNED_OBSERVATIONS: usize = 60;
const REBALANCE_MONTHS: i32 = 12;
const MIN_TR_PROXY_YEARS: f64 = 5.0;
const MIN_DEBT_PEERS: usize = 10;
const MIN_CAPTURE_PERIODS: usize = 10;

/// The index legs of the policy benchmark.
#[derive(Debug, Clone)]
pub struct Benchmarks {
    pub equity: Option<Series>,
    pub gold: Option<Series>,
    pub debt: Option<Series>,
    /// The ticker the equity leg came from: never measured against itself.
    pub equity_key: &'static str,
    pub equity_name: &'static str,
    pub debt_name: &'static str,
}

/// Value of the median fund: each day's median return across the funds priced that day, so
/// no fund needs to exist throughout.
pub fn peer_median_curve(peers: &[&Series]) -> Option<Series> {
    if peers.len() < MIN_DEBT_PEERS {
        return None;
    }
    let mut changes: Vec<(Day, f64)> = Vec::new();
    for peer in peers {
        let peer = peer.cleaned();
        changes.extend(peer.days.iter().skip(1).copied().zip(peer.returns()));
    }
    changes.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));

    let mut curve = Series::default();
    let mut value = 100.0;
    for day in changes.chunk_by(|a, b| a.0 == b.0) {
        if day.len() >= MIN_DEBT_PEERS {
            let middle = day.len() / 2;
            value *= 1.0 + if day.len() % 2 == 1 { day[middle].1 } else { (day[middle - 1].1 + day[middle].1) / 2.0 };
            curve.days.push(day[0].0);
            curve.values.push(value);
        }
    }
    (curve.len() >= MIN_ALIGNED_OBSERVATIONS).then_some(curve)
}

/// Prefers the total-return proxy for equity when it covers enough years.
pub fn select_benchmarks(downloaded: &Prices, debt: Option<Series>) -> Benchmarks {
    let proxy = downloaded.get(EQUITY_TR_PROXY).filter(|s| s.len() > 1 && elapsed_years(&s.days) >= MIN_TR_PROXY_YEARS);
    let (equity, equity_key, equity_name) = match proxy {
        Some(proxy) => (Some(proxy), EQUITY_TR_PROXY, "Nifty 50 (total return)"),
        None => (downloaded.get(EQUITY_BENCHMARK), EQUITY_BENCHMARK, "Nifty 50 (price index)"),
    };
    Benchmarks {
        equity: equity.cloned(),
        gold: downloaded.get(GOLD_BENCHMARK).cloned(),
        debt_name: if debt.is_some() { "Median debt fund" } else { "6% debt accrual" },
        debt,
        equity_key,
        equity_name,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BenchmarkStats {
    /// Annualised Jensen's alpha.
    pub alpha: f64,
    pub beta: f64,
    pub tracking_error: f64,
    pub information_ratio: f64,
    /// Share of the benchmark's move captured in its rising and falling periods.
    pub up_capture: Option<f64>,
    pub down_capture: Option<f64>,
    pub correlation: f64,
    pub observations: usize,
}

pub fn benchmark_relative(asset: &Series, bench: &Series) -> Option<BenchmarkStats> {
    let frame = align(&[asset, bench]);
    if frame.days.len() < MIN_ALIGNED_OBSERVATIONS {
        return None;
    }
    let (asset, bench) = (returns(&frame.columns[0]), returns(&frame.columns[1]));
    let per_year = asset.len() as f64 / elapsed_years(&frame.days);
    let risk_free = (1.0 + RISK_FREE_RATE).powf(1.0 / per_year) - 1.0;

    let variance = stats::variance(&bench);
    if variance < 1e-14 {
        return None;
    }
    let beta = stats::covariance(&asset, &bench) / variance;
    let alpha = ((stats::mean(&asset) - risk_free) - beta * (stats::mean(&bench) - risk_free)) * per_year;

    let active: Vec<f64> = asset.iter().zip(&bench).map(|(a, b)| a - b).collect();
    let tracking_error = stats::std_dev(&active) * per_year.sqrt();
    let information_ratio =
        if tracking_error > 1e-9 { (stats::mean(&active) * per_year / tracking_error).clamp(-10.0, 10.0) } else { 0.0 };
    let capture = |in_period: fn(f64) -> bool| {
        let (a, b): (Vec<f64>, Vec<f64>) = asset.iter().zip(&bench).filter(|(_, b)| in_period(**b)).unzip();
        (a.len() >= MIN_CAPTURE_PERIODS).then(|| stats::mean(&a) / stats::mean(&b))
    };
    Some(BenchmarkStats {
        alpha,
        beta,
        tracking_error,
        information_ratio,
        up_capture: capture(|b| b > 0.0),
        down_capture: capture(|b| b < 0.0),
        correlation: stats::correlation(&asset, &bench),
        observations: asset.len(),
    })
}

/// Value (base 100) of holding `weights` (one per column, any positive scale) and resetting
/// to them every year.
pub fn rebalanced_curve(prices: &Aligned, weights: &[f64]) -> Series {
    let total: f64 = weights.iter().sum();
    assert!(total > 0.0, "weights must have a positive sum");
    let days = &prices.days;
    let last = days.len() - 1;
    let mut values = Vec::with_capacity(days.len());
    let (mut from, mut start_value, mut period) = (0, 100.0, 1);
    values.push(start_value);
    while from < last {
        let cut = days.partition_point(|d| *d < dates::add_months(days[0], REBALANCE_MONTHS * period));
        let to = cut.min(last);
        for row in from + 1..=to {
            let growth: f64 =
                prices.columns.iter().zip(weights).map(|(column, w)| column[row] / column[from] * (w / total)).sum();
            values.push(start_value * growth);
        }
        start_value = values[to];
        from = to;
        period += 1;
    }
    Series::new(days.clone(), values)
}

/// The mix-weighted benchmark on the days in `window`. A leg with no data is dropped and its
/// weight spread over the rest; debt falls back to a flat accrual instead.
pub fn policy_benchmark(mix: &Mix, benchmarks: &Benchmarks, window: &[Day]) -> Option<Series> {
    let mut columns: Vec<Vec<Option<f64>>> = Vec::new();
    let mut weights = Vec::new();
    for (class, weight) in mix {
        let leg = match class {
            AssetClass::Equity => &benchmarks.equity,
            AssetClass::Gold => &benchmarks.gold,
            AssetClass::Debt => &benchmarks.debt,
        };
        let column = match leg {
            Some(series) => reindex(series, window),
            None if *class == AssetClass::Debt => window
                .iter()
                .map(|d| Some(100.0 * (1.0 + RISK_FREE_RATE).powf(f64::from(d - window[0]) / 365.0)))
                .collect(),
            None => continue,
        };
        if *weight > 0.0 {
            columns.push(column);
            weights.push(*weight);
        }
    }
    if weights.is_empty() {
        return None;
    }
    let rows: Vec<usize> = (0..window.len()).filter(|i| columns.iter().all(|c| c[*i].is_some())).collect();
    if rows.len() < MIN_ALIGNED_OBSERVATIONS {
        return None;
    }
    let frame = Aligned {
        days: rows.iter().map(|i| window[*i]).collect(),
        columns: columns.iter().map(|c| rows.iter().filter_map(|i| c[*i]).collect()).collect(),
    };
    Some(rebalanced_curve(&frame, &weights))
}
