//! Turns the shortlist into a portfolio and backtests it.
//!
//! The goal's asset mix is split into positions by goal score (near-duplicates skipped),
//! weighted by inverse volatility and capped so that no holding dominates. The backtest
//! holds those weights with an annual rebalance against a policy benchmark of the same mix.

use crate::Prices;
use crate::benchmark::{self as bm, Benchmarks, MIN_ALIGNED_OBSERVATIONS};
use crate::dates::{self, Day};
use crate::metrics::{self, RiskStats};
use crate::models::{
    AssetClass, AssetMetrics, CurvePoint, Mix, PortfolioPosition, PortfolioStats, RelativeStats, STOCKS,
    VersusBenchmark, YearReturn,
};
use crate::pyfmt::{capitalize, round};
use crate::series::{Series, align, returns};
use crate::stats;
use std::collections::HashMap;

const MAX_PER_CLASS: usize = 4;
const CORRELATION_LIMIT: f64 = 0.9;
/// Single stocks and sector or theme funds are concentrated bets: at most two, none above a
/// tenth (SEBI's own per-issuer limit for equity funds), unless the class has nothing else.
const MAX_SATELLITE_POSITIONS: usize = 2;
const SATELLITE_CAP: f64 = 0.10;
const MIN_POSITION_CAP: f64 = 0.25;
const VOLATILITY_FLOOR_PCT: f64 = 0.5;
const MIX_DRIFT_NOTE_PCT: f64 = 5.0;
const EPS: f64 = 1e-12;

pub struct PortfolioBuild {
    /// Largest first.
    pub positions: Vec<PortfolioPosition>,
    /// Unrounded fractions by ticker, adding up to 1.
    pub weights: Vec<(String, f64)>,
    pub notes: Vec<String>,
}

pub struct PortfolioBacktest {
    pub start: String,
    pub end: String,
    pub years: f64,
    pub benchmark_label: String,
    pub portfolio: PortfolioStats,
    pub benchmark: Option<PortfolioStats>,
    pub relative: Option<RelativeStats>,
    pub calendar_years: Vec<YearReturn>,
    pub curve: Vec<CurvePoint>,
    /// Daily values, for the simulation only.
    pub curve_series: Series,
}

fn return_correlation(a: &Series, b: &Series) -> Option<f64> {
    let frame = align(&[a, b]);
    if frame.days.len() < MIN_ALIGNED_OBSERVATIONS {
        return None;
    }
    let (a, b) = (returns(&frame.columns[0]), returns(&frame.columns[1]));
    (stats::variance(&a) > 0.0 && stats::variance(&b) > 0.0).then(|| stats::correlation(&a, &b))
}

/// Clips weights at their limits and hands the excess to holdings still below theirs, in
/// proportion to their weight: first within the same class, so that clipping does not
/// quietly change the asset mix, then anywhere.
fn cap_weights(weights: &mut [f64], limits: &[f64], classes: &[AssetClass]) {
    loop {
        let mut excess: Vec<(AssetClass, f64)> = Vec::new();
        for i in 0..weights.len() {
            if weights[i] > limits[i] + EPS {
                let over = weights[i] - limits[i];
                weights[i] = limits[i];
                match excess.iter_mut().find(|(class, _)| *class == classes[i]) {
                    Some((_, sum)) => *sum += over,
                    None => excess.push((classes[i], over)),
                }
            }
        }
        if excess.is_empty() {
            return;
        }
        let mut leftover = 0.0;
        for (class, sum) in excess {
            if !spread(weights, limits, sum, |i| classes[i] == class) {
                leftover += sum;
            }
        }
        if leftover > 0.0 && !spread(weights, limits, leftover, |_| true) {
            return;
        }
    }
}

/// Adds `amount` to the matching holdings that have room; false when none has.
fn spread(weights: &mut [f64], limits: &[f64], amount: f64, matches: impl Fn(usize) -> bool) -> bool {
    let free: Vec<usize> = (0..weights.len()).filter(|i| weights[*i] < limits[*i] - EPS && matches(*i)).collect();
    let total: f64 = free.iter().map(|i| weights[*i]).sum();
    for i in &free {
        weights[*i] += amount * weights[*i] / total;
    }
    !free.is_empty()
}

fn is_satellite(m: &AssetMetrics) -> bool {
    m.thematic || m.instrument_type == STOCKS
}

fn satellite_overflow_note(m: &AssetMetrics) -> String {
    format!(
        "Skipped {}: the portfolio already holds {MAX_SATELLITE_POSITIONS} single stocks or sector and theme funds, \
         the most that stays diversified.",
        m.name
    )
}

fn pick_for_class<'a>(
    candidates: &[&'a AssetMetrics],
    prices: &Prices,
    count: usize,
    minimum: usize,
    notes: &mut Vec<String>,
) -> Vec<&'a AssetMetrics> {
    let mut picked: Vec<&AssetMetrics> = Vec::new();
    let mut skipped: Vec<(&AssetMetrics, &AssetMetrics)> = Vec::new();
    let has_core = candidates.iter().any(|c| !is_satellite(c));
    let is_full = |picked: &[&AssetMetrics], next: &AssetMetrics| {
        has_core && is_satellite(next) && picked.iter().filter(|p| is_satellite(p)).count() >= MAX_SATELLITE_POSITIONS
    };

    for candidate in candidates {
        if picked.len() >= count {
            break;
        }
        if is_full(&picked, candidate) {
            notes.push(satellite_overflow_note(candidate));
            continue;
        }
        let close = &prices[&candidate.ticker];
        let twin = picked
            .iter()
            .find(|p| return_correlation(close, &prices[&p.ticker]).is_some_and(|c| c > CORRELATION_LIMIT));
        match twin {
            Some(twin) => skipped.push((candidate, twin)),
            None => picked.push(candidate),
        }
    }

    // A bucket needs enough holdings to stay under the position cap, so take the best of the
    // skipped near-duplicates rather than overweight what is left.
    let mut skipped = skipped.into_iter();
    while picked.len() < minimum {
        let Some((added, _)) = skipped.next() else { break };
        if is_full(&picked, added) {
            notes.push(satellite_overflow_note(added));
            continue;
        }
        picked.push(added);
        notes.push(format!("Kept {} despite high correlation: too few distinct options in this bucket.", added.name));
    }
    notes.extend(skipped.map(|(m, twin)| format!("Skipped {}: moves almost identically to {}.", m.name, twin.name)));
    picked
}

/// `eligible` must be goal-scored and sorted best first.
pub fn build_portfolio(
    eligible: &[AssetMetrics],
    prices: &Prices,
    target_mix: &Mix,
    capital: Option<f64>,
) -> Option<PortfolioBuild> {
    let mut notes = Vec::new();
    let mut picks: Vec<(f64, Vec<&AssetMetrics>)> = Vec::new();
    for (class, weight) in target_mix {
        let candidates: Vec<&AssetMetrics> =
            eligible.iter().filter(|m| m.asset_class == *class && prices.contains_key(&m.ticker)).collect();
        if *weight <= 0.0 || candidates.is_empty() {
            continue;
        }
        let count = ((weight / 20.0).ceil() as usize).clamp(1, MAX_PER_CLASS);
        let minimum = candidates.len().min((weight / (MIN_POSITION_CAP * 100.0)).ceil() as usize);
        picks.push((*weight, pick_for_class(&candidates, prices, count, minimum, &mut notes)));
    }
    if picks.is_empty() {
        return None;
    }

    let covered: f64 = picks.iter().map(|(weight, _)| weight).sum();
    let members: Vec<&AssetMetrics> = picks.iter().flat_map(|(_, chosen)| chosen.iter().copied()).collect();
    let mut cap = MIN_POSITION_CAP.max(1.0 / members.len() as f64);
    let mut weights = Vec::new();
    let mut capped = Vec::new();
    for (weight, chosen) in &picks {
        let share = weight / covered;
        let inverse: Vec<f64> = chosen
            .iter()
            .map(|m| 1.0 / m.history.vol_hist_pct.unwrap_or(m.volatility_pct).max(VOLATILITY_FLOOR_PCT))
            .collect();
        let total: f64 = inverse.iter().sum();
        weights.extend(inverse.iter().map(|v| share * v / total));

        let satellites = chosen.iter().filter(|m| is_satellite(m)).count();
        let others = chosen.len() - satellites;
        let limited = satellites > 0 && others > 0;
        if limited {
            // What the satellites give up must fit under the cap of the class's other holdings.
            cap = cap.max((share - SATELLITE_CAP * satellites as f64) / others as f64);
        }
        capped.extend(chosen.iter().map(|m| limited && is_satellite(m)));
    }
    let limits: Vec<f64> = capped.iter().map(|satellite| if *satellite { SATELLITE_CAP } else { cap }).collect();
    let classes: Vec<AssetClass> = members.iter().map(|m| m.asset_class).collect();
    cap_weights(&mut weights, &limits, &classes);

    let mut positions: Vec<PortfolioPosition> = members
        .iter()
        .zip(&weights)
        .map(|(m, weight)| PortfolioPosition {
            ticker: m.ticker.clone(),
            name: m.name.clone(),
            instrument_type: m.instrument_type.clone(),
            asset_class: m.asset_class,
            weight_pct: round(weight * 100.0, 2),
            goal_score: m.goal_score,
            amount_inr: capital.filter(|c| *c != 0.0).map(|c| round(c * weight, 2)),
        })
        .collect();
    // Equal weights stay in order of asset class and score.
    positions.sort_by(|a, b| b.weight_pct.total_cmp(&a.weight_pct));

    for (class, wanted) in target_mix {
        let got: f64 = positions.iter().filter(|p| p.asset_class == *class).map(|p| p.weight_pct).sum();
        if (got - wanted).abs() > MIX_DRIFT_NOTE_PCT {
            notes.push(format!(
                "{} ended at {got:.0}% against a {wanted:.0}% target (too few eligible holdings in some buckets to \
                 respect the single-position cap).",
                capitalize(class.name())
            ));
        }
    }
    let weights = members.iter().map(|m| m.ticker.clone()).zip(weights).collect();
    Some(PortfolioBuild { positions, weights, notes })
}

pub fn portfolio_stats(s: &RiskStats) -> PortfolioStats {
    PortfolioStats {
        total_return_pct: round(s.total_return * 100.0, 2),
        cagr_pct: round(s.cagr * 100.0, 2),
        volatility_pct: round(s.volatility * 100.0, 2),
        sharpe_ratio: round(s.sharpe, 2),
        sortino_ratio: round(s.sortino, 2),
        calmar_ratio: round(s.calmar, 2),
        max_drawdown_pct: round(s.max_drawdown * 100.0, 2),
        max_drawdown_days: s.max_drawdown_days,
        var_95_pct: round(s.var_95 * 100.0, 2),
        cvar_95_pct: round(s.cvar_95 * 100.0, 2),
    }
}

fn relative_stats(s: &bm::BenchmarkStats) -> RelativeStats {
    RelativeStats {
        alpha_pct: round(s.alpha * 100.0, 2),
        beta: round(s.beta, 2),
        tracking_error_pct: round(s.tracking_error * 100.0, 2),
        information_ratio: round(s.information_ratio, 2),
        up_capture: s.up_capture.map(|c| round(c, 2)),
        down_capture: s.down_capture.map(|c| round(c, 2)),
        correlation: round(s.correlation, 2),
    }
}

/// Measures each holding against the index for its asset class. An index fund is not
/// measured against itself.
pub fn attach_benchmark_stats(shortlist: &mut [AssetMetrics], prices: &Prices, benchmarks: &Benchmarks) {
    for m in shortlist {
        let (index, label, own_ticker) = match m.asset_class {
            AssetClass::Equity => (&benchmarks.equity, benchmarks.equity_name, benchmarks.equity_key),
            AssetClass::Gold => (&benchmarks.gold, "Gold ETF (GOLDBEES)", bm::GOLD_BENCHMARK),
            AssetClass::Debt => (&benchmarks.debt, benchmarks.debt_name, ""),
        };
        let (Some(index), Some(close)) = (index, prices.get(&m.ticker)) else { continue };
        if m.ticker == own_ticker {
            continue;
        }
        if let Some(stats) = bm::benchmark_relative(close, index) {
            let r = relative_stats(&stats);
            m.versus = VersusBenchmark {
                benchmark: Some(label.into()),
                alpha_pct: Some(r.alpha_pct),
                beta: Some(r.beta),
                tracking_error_pct: Some(r.tracking_error_pct),
                information_ratio: Some(r.information_ratio),
                up_capture: r.up_capture,
                down_capture: r.down_capture,
            };
        }
    }
}

pub fn benchmark_label(mix: &Mix, benchmarks: &Benchmarks) -> String {
    let weight = |class| mix.get(&class).copied().unwrap_or(0.0);
    let legs: Vec<(f64, &str)> = [
        (weight(AssetClass::Equity), benchmarks.equity_name, benchmarks.equity.is_some()),
        (weight(AssetClass::Gold), "Gold ETF", benchmarks.gold.is_some()),
        (weight(AssetClass::Debt), benchmarks.debt_name, true),
    ]
    .into_iter()
    .filter(|(weight, _, present)| *weight > 0.0 && *present)
    .map(|(weight, name, _)| (weight, name))
    .collect();
    if legs.is_empty() {
        return "Policy benchmark".into();
    }
    let total: f64 = legs.iter().map(|(w, _)| w).sum();
    let parts: Vec<String> = legs.iter().map(|(w, name)| format!("{:.0}% {name}", 100.0 * w / total)).collect();
    format!("Policy mix: {}", parts.join(" / "))
}

pub fn backtest_portfolio(
    build: &PortfolioBuild,
    prices: &Prices,
    target_mix: &Mix,
    benchmarks: &Benchmarks,
) -> Option<PortfolioBacktest> {
    let series: Vec<&Series> = build.weights.iter().map(|(ticker, _)| &prices[ticker]).collect();
    let frame = align(&series);
    if frame.days.len() < MIN_ALIGNED_OBSERVATIONS {
        return None;
    }
    let weights: Vec<f64> = build.weights.iter().map(|(_, w)| *w).collect();
    let curve = bm::rebalanced_curve(&frame, &weights);
    let stats = metrics::risk_stats(&curve)?;

    let bench = bm::policy_benchmark(target_mix, benchmarks, &curve.days);
    let bench_years: HashMap<i32, f64> = bench.iter().flat_map(metrics::calendar_year_returns).collect();
    let bench_points: HashMap<Day, f64> = bench.iter().flat_map(metrics::monthly_curve).collect();

    Some(PortfolioBacktest {
        start: dates::iso(stats.start),
        end: dates::iso(stats.end),
        years: round(stats.years, 2),
        benchmark_label: benchmark_label(target_mix, benchmarks),
        portfolio: portfolio_stats(&stats),
        benchmark: bench.as_ref().and_then(metrics::risk_stats).map(|s| portfolio_stats(&s)),
        relative: bench.as_ref().and_then(|b| bm::benchmark_relative(&curve, b)).map(|s| relative_stats(&s)),
        calendar_years: metrics::calendar_year_returns(&curve)
            .into_iter()
            .map(|(year, change)| YearReturn {
                year,
                portfolio_pct: round(change * 100.0, 2),
                benchmark_pct: bench_years.get(&year).map(|r| round(r * 100.0, 2)),
            })
            .collect(),
        curve: metrics::monthly_curve(&curve)
            .into_iter()
            .map(|(day, value)| CurvePoint {
                date: dates::iso(day),
                portfolio: round(value, 2),
                benchmark: bench_points.get(&day).map(|v| round(*v, 2)),
            })
            .collect(),
        curve_series: curve,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use AssetClass::{Debt, Equity};

    fn close_to(a: &[f64], b: &[f64]) {
        assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9), "{a:?} is not {b:?}");
    }

    #[test]
    fn excess_goes_to_holdings_with_room() {
        let mut w = [0.6, 0.3, 0.1];
        cap_weights(&mut w, &[0.4; 3], &[Equity; 3]);
        close_to(&w, &[0.4, 0.4, 0.2]);
    }

    #[test]
    fn excess_stays_in_its_class_when_it_can() {
        let mut w = [0.5, 0.1, 0.4];
        cap_weights(&mut w, &[0.3, 0.9, 0.9], &[Equity, Equity, Debt]);
        close_to(&w, &[0.3, 0.3, 0.4]);
        let mut w = [0.6, 0.4];
        cap_weights(&mut w, &[0.5, 0.9], &[Equity, Debt]);
        close_to(&w, &[0.5, 0.5]);
    }

    #[test]
    fn limits_nobody_can_meet_do_not_loop() {
        let mut w = [0.6, 0.4];
        cap_weights(&mut w, &[0.3; 2], &[Equity; 2]);
        close_to(&w, &[0.3, 0.3]);
    }
}
