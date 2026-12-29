//! Turns the goal-screened shortlist into a portfolio and backtests it. A port of
//! `backend/backtest/portfolio.py`.
//!
//! The goal's asset-class mix is split into positions by goal score (near-duplicates
//! skipped), weighted by inverse volatility and capped so no holding dominates. The
//! backtest holds those weights with a yearly rebalance against the policy benchmark.

use crate::analysis::goals::{CASH, GOLD};
use crate::analysis::selection::Size;
use crate::backtest::benchmark::{self as bm, Benchmarks};
use crate::backtest::construct;
use crate::backtest::metrics::{
    RiskStats, calendar_year_returns, compute_risk_stats, monthly_curve,
};
use crate::model::{
    AssetMetrics, CurvePoint, Mix, PortfolioPosition, PortfolioStats, RelativeStats, YearReturn,
};
use crate::num;
use crate::series::{Series, iso};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

pub type Prices = HashMap<String, Series>;

const MAX_PER_CLASS: usize = 4;
const CORRELATION_LIMIT: f64 = 0.9;
// Single stocks and sector or theme funds are concentrated bets. SEBI limits a mutual
// fund to 10% of its assets in any one issuer, so a portfolio holds at most two of
// these "satellites" and none above a tenth. A class with nothing but satellites has
// no core to shift to, so none of this applies to it.
const MAX_SATELLITE_POSITIONS: usize = 2;
const SATELLITE_CAP: f64 = 0.10;
const MIN_POSITION_CAP: f64 = 0.25;
const MIN_CORRELATION_OBSERVATIONS: usize = 60;
const VOLATILITY_FLOOR_PCT: f64 = 0.5;
const MIX_DRIFT_NOTE_PCT: f64 = 5.0;
/// The order the target mix is filled in.
const CLASS_ORDER: [&str; 3] = ["equity", "debt", "gold"];

#[derive(Clone)]
pub struct PortfolioBuild {
    pub positions: Vec<PortfolioPosition>,
    /// Ticker and fraction, in the order of selection; the fractions sum to 1.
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
    /// For the simulation only; never stored.
    pub curve_series: Series,
}

pub(crate) fn return_correlation(a: &Series, b: &Series) -> Option<f64> {
    let frame = bm::align_prices(&[a, b]);
    if frame.len() < MIN_CORRELATION_OBSERVATIONS {
        return None;
    }
    let first = frame.column(0).returns();
    let second = frame.column(1).returns();
    if num::std_dev(&first) == 0.0 || num::std_dev(&second) == 0.0 {
        return None;
    }
    Some(num::correlation(&first, &second))
}

fn position_count(class_weight_pct: f64) -> usize {
    ((class_weight_pct / 20.0).ceil() as usize).clamp(1, MAX_PER_CLASS)
}

fn volatility(m: &AssetMetrics) -> f64 {
    m.vol_hist_pct
        .unwrap_or(m.volatility_pct)
        .max(VOLATILITY_FLOOR_PCT)
}

/// A holding being weighted.
#[derive(Clone, Debug)]
pub struct Slot {
    pub weight: f64,
    pub limit: f64,
    pub group: usize,
}

/// Clips weights at their limit and hands the excess to the holdings still below
/// theirs, in proportion to their weight, until nothing exceeds its limit. The excess
/// goes first to holdings of the same group (asset class), so clipping does not
/// quietly change the portfolio's mix.
pub fn cap_weights(slots: &mut [Slot]) {
    loop {
        let mut excess: Vec<(usize, f64)> = Vec::new();
        for slot in slots.iter_mut() {
            if slot.weight > slot.limit + 1e-12 {
                let over = slot.weight - slot.limit;
                match excess.iter_mut().find(|e| e.0 == slot.group) {
                    Some(entry) => entry.1 += over,
                    None => excess.push((slot.group, over)),
                }
                slot.weight = slot.limit;
            }
        }
        if excess.is_empty() {
            return;
        }
        let spread = |slots: &mut [Slot], amount: f64, group: Option<usize>| {
            let free: Vec<usize> = (0..slots.len())
                .filter(|&i| {
                    slots[i].weight < slots[i].limit - 1e-12
                        && group.is_none_or(|g| slots[i].group == g)
                })
                .collect();
            let total = num::py_sum(free.iter().map(|&i| slots[i].weight));
            for &i in &free {
                slots[i].weight += amount * slots[i].weight / total;
            }
            !free.is_empty()
        };
        let mut leftover = 0.0;
        for (group, amount) in excess {
            if !spread(slots, amount, Some(group)) {
                leftover += amount;
            }
        }
        if leftover != 0.0 && !spread(slots, leftover, None) {
            return;
        }
    }
}

fn is_satellite(m: &AssetMetrics) -> bool {
    m.thematic || m.instrument_type == "Stocks"
}

fn satellite_overflow_note(holding: &AssetMetrics) -> String {
    format!(
        "Skipped {}: the portfolio already holds {MAX_SATELLITE_POSITIONS} single stocks or sector and theme funds, the most that stays diversified.",
        holding.name
    )
}

fn pick_for_class<'a>(
    candidates: &[&'a AssetMetrics],
    prices: &Prices,
    count: usize,
    minimum: usize,
) -> (Vec<&'a AssetMetrics>, Vec<String>) {
    let mut picked: Vec<&AssetMetrics> = Vec::new();
    let mut skipped: VecDeque<(&AssetMetrics, &AssetMetrics)> = VecDeque::new();
    let mut notes = Vec::new();
    let has_core = candidates.iter().any(|c| !is_satellite(c));
    let satellites_full = |picked: &[&AssetMetrics]| {
        has_core && picked.iter().filter(|p| is_satellite(p)).count() >= MAX_SATELLITE_POSITIONS
    };

    for &candidate in candidates {
        if picked.len() >= count {
            break;
        }
        if is_satellite(candidate) && satellites_full(&picked) {
            notes.push(satellite_overflow_note(candidate));
            continue;
        }
        let close = &prices[&candidate.ticker];
        let duplicate_of = picked.iter().copied().find(|chosen| {
            return_correlation(close, &prices[&chosen.ticker])
                .is_some_and(|c| c > CORRELATION_LIMIT)
        });
        match duplicate_of {
            Some(chosen) => skipped.push_back((candidate, chosen)),
            None => picked.push(candidate),
        }
    }

    // A bucket needs enough holdings to stay under the position cap, so take the best
    // of the skipped near-duplicates rather than overweight what is left.
    while picked.len() < minimum {
        let Some((added, _)) = skipped.pop_front() else {
            break;
        };
        if is_satellite(added) && satellites_full(&picked) {
            notes.push(satellite_overflow_note(added));
            continue;
        }
        picked.push(added);
        notes.push(format!(
            "Kept {} despite high correlation: too few distinct options in this bucket.",
            added.name
        ));
    }
    for (candidate, duplicate_of) in skipped {
        notes.push(format!(
            "Skipped {}: moves almost identically to {}.",
            candidate.name, duplicate_of.name
        ));
    }
    (picked, notes)
}

fn capitalize(word: &str) -> String {
    let mut letters = word.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

/// `eligible` is already goal-scored and sorted best first.
pub fn build_portfolio(
    eligible: &[AssetMetrics],
    prices: &Prices,
    target_mix: &Mix,
    capital: Option<f64>,
    split: Option<Size>,
) -> Option<PortfolioBuild> {
    if let Some(split) = split {
        return build_split(eligible, prices, target_mix, capital, split);
    }
    let mut notes = Vec::new();
    let mut picks: Vec<(f64, Vec<&AssetMetrics>)> = Vec::new();
    for class in CLASS_ORDER {
        let weight = target_mix.get(class).copied().unwrap_or(0.0);
        let candidates: Vec<&AssetMetrics> = eligible
            .iter()
            .filter(|m| m.asset_class == class && prices.contains_key(&m.ticker))
            .collect();
        if weight <= 0.0 || candidates.is_empty() {
            continue;
        }
        let minimum = candidates
            .len()
            .min((weight / (MIN_POSITION_CAP * 100.0)).ceil() as usize);
        let (chosen, class_notes) =
            pick_for_class(&candidates, prices, position_count(weight), minimum);
        notes.extend(class_notes);
        picks.push((weight, chosen));
    }
    if picks.is_empty() {
        return None;
    }

    let covered_total = num::py_sum(picks.iter().map(|p| p.0));
    let mut members: Vec<&AssetMetrics> = Vec::new();
    let mut slots = Vec::new();
    for (group, (weight, chosen)) in picks.iter().enumerate() {
        let class_share = weight / covered_total;
        let inverse_total = num::py_sum(chosen.iter().map(|m| 1.0 / volatility(m)));
        for &m in chosen {
            members.push(m);
            slots.push(Slot {
                weight: class_share * (1.0 / volatility(m)) / inverse_total,
                limit: 0.0,
                group,
            });
        }
    }

    let mut cap = MIN_POSITION_CAP.max(1.0 / slots.len() as f64);
    let mut limited = vec![false; slots.len()];
    for (group, (weight, chosen)) in picks.iter().enumerate() {
        let satellites = chosen.iter().filter(|m| is_satellite(m)).count();
        let others = chosen.len() - satellites;
        if satellites > 0 && others > 0 {
            for (i, m) in members.iter().enumerate() {
                if slots[i].group == group && is_satellite(m) {
                    limited[i] = true;
                }
            }
            // What the satellites give up must fit under the cap of the class's others.
            let share = weight / covered_total;
            cap = cap.max((share - SATELLITE_CAP * satellites as f64) / others as f64);
        }
    }
    for (slot, satellite) in slots.iter_mut().zip(limited) {
        slot.limit = if satellite { SATELLITE_CAP } else { cap };
    }
    cap_weights(&mut slots);

    Some(finish(
        &members,
        &slots.iter().map(|s| s.weight).collect::<Vec<_>>(),
        target_mix,
        capital,
        notes,
    ))
}

/// This app's rules: see [`construct`].
fn build_split(
    eligible: &[AssetMetrics],
    prices: &Prices,
    target_mix: &Mix,
    capital: Option<f64>,
    split: Size,
) -> Option<PortfolioBuild> {
    let (held, notes) = construct::fill(eligible, prices, target_mix, split);
    let total: f64 = held.iter().map(|p| p.weight).sum();
    if total <= 0.0 {
        return None;
    }
    let members: Vec<&AssetMetrics> = held.iter().map(|p| p.asset).collect();
    let values: Vec<f64> = held.iter().map(|p| p.weight / total).collect();
    Some(finish(&members, &values, target_mix, capital, notes))
}

/// The positions, and what to say where the mix did not come out as asked.
fn finish(
    members: &[&AssetMetrics],
    values: &[f64],
    target_mix: &Mix,
    capital: Option<f64>,
    mut notes: Vec<String>,
) -> PortfolioBuild {
    let weights: Vec<(String, f64)> = members
        .iter()
        .zip(values)
        .map(|(m, w)| (m.ticker.clone(), *w))
        .collect();
    let positions: Vec<PortfolioPosition> = num::order_descending(values)
        .into_iter()
        .map(|i| {
            let (m, weight) = (members[i], values[i]);
            PortfolioPosition {
                ticker: m.ticker.clone(),
                name: m.name.clone(),
                instrument_type: m.instrument_type.clone(),
                asset_class: m.asset_class.clone(),
                weight_pct: num::round(weight * 100.0, 2),
                goal_score: m.goal_score,
                amount_inr: capital
                    .filter(|c| *c != 0.0)
                    .map(|c| num::round(c * weight, 2)),
                sip_inr: None,
            }
        })
        .collect();

    let mut realised: BTreeMap<&str, f64> = BTreeMap::new();
    for p in &positions {
        *realised.entry(p.asset_class.as_str()).or_default() += p.weight_pct;
    }
    for class in CLASS_ORDER {
        let Some(&wanted) = target_mix.get(class) else {
            continue;
        };
        let got = realised.get(class).copied().unwrap_or(0.0);
        if (got - wanted).abs() > MIX_DRIFT_NOTE_PCT {
            notes.push(format!(
                "{} ended at {got:.0}% against a {wanted:.0}% target (too few eligible holdings in some buckets to respect the single-position cap).",
                capitalize(class)
            ));
        }
    }
    PortfolioBuild {
        positions,
        weights,
        notes,
    }
}

/// What stands for money not invested among the holdings.
pub const CASH_TICKER: &str = "CASH";

/// A price that never moves, on every date any of `others` has.
pub fn cash_series<'a>(others: impl Iterator<Item = &'a Series>) -> Series {
    let dates: BTreeSet<_> = others.flat_map(|s| s.dates.iter().copied()).collect();
    Series::from_points(dates.into_iter().map(|date| (date, 1.0)).collect())
}

/// Holds gold to `gold_share_pct` of the portfolio and leaves what it held above
/// that not invested; the other holdings stay as they are. False where gold
/// held no more than that.
pub fn uninvest(
    build: &mut PortfolioBuild,
    mix: &mut Mix,
    gold_share_pct: f64,
    capital: Option<f64>,
) -> bool {
    let gold: BTreeSet<&str> = build
        .positions
        .iter()
        .filter(|p| p.asset_class == GOLD)
        .map(|p| p.ticker.as_str())
        .collect();
    let held: f64 = build
        .weights
        .iter()
        .filter(|w| gold.contains(w.0.as_str()))
        .map(|w| w.1)
        .sum();
    let cash = held - gold_share_pct / 100.0;
    if cash <= 1e-6 {
        return false;
    }
    let kept = (held - cash) / held;
    let gold: Vec<String> = gold.into_iter().map(String::from).collect();
    for (ticker, weight) in &mut build.weights {
        if gold.contains(ticker) {
            *weight *= kept;
        }
    }
    build.weights.retain(|w| w.1 > 0.0);
    for position in &mut build.positions {
        if position.asset_class == GOLD
            && let Some((_, weight)) = build.weights.iter().find(|w| w.0 == position.ticker)
        {
            position.weight_pct = num::round(weight * 100.0, 2);
            position.amount_inr = position
                .amount_inr
                .and(capital)
                .map(|c| num::round(c * weight, 2));
        }
    }
    build
        .positions
        .retain(|p| build.weights.iter().any(|w| w.0 == p.ticker));
    build.weights.push((CASH_TICKER.into(), cash));
    build.positions.push(PortfolioPosition {
        ticker: CASH_TICKER.into(),
        name: "Cash, earning nothing".into(),
        instrument_type: "Cash".into(),
        asset_class: CASH.into(),
        weight_pct: num::round(cash * 100.0, 2),
        goal_score: None,
        amount_inr: capital
            .filter(|c| *c != 0.0)
            .map(|c| num::round(c * cash, 2)),
        sip_inr: None,
    });
    // Gold is now at its share, so nothing is left to say about its drift.
    build.notes.retain(|n| !n.starts_with("Gold ended at"));
    if let Some(target) = mix.get(GOLD).copied() {
        let excess = target - gold_share_pct;
        if excess > 0.0 {
            mix.insert(GOLD.into(), gold_share_pct);
            mix.insert(CASH.into(), excess);
            mix.retain(|_, share| *share > 0.0);
        }
    }
    true
}

pub fn portfolio_stats(s: &RiskStats) -> PortfolioStats {
    PortfolioStats {
        total_return_pct: num::round(s.total_return * 100.0, 2),
        cagr_pct: num::round(s.cagr * 100.0, 2),
        volatility_pct: num::round(s.volatility * 100.0, 2),
        sharpe_ratio: num::round(s.sharpe, 2),
        sortino_ratio: num::round(s.sortino, 2),
        calmar_ratio: num::round(s.calmar, 2),
        max_drawdown_pct: num::round(s.max_drawdown * 100.0, 2),
        max_drawdown_days: s.max_drawdown_days,
        var_95_pct: num::round(s.var_95 * 100.0, 2),
        cvar_95_pct: num::round(s.cvar_95 * 100.0, 2),
    }
}

fn relative_stats(s: &bm::BenchmarkStats) -> RelativeStats {
    RelativeStats {
        alpha_pct: num::round(s.alpha * 100.0, 2),
        beta: num::round(s.beta, 2),
        tracking_error_pct: num::round(s.tracking_error * 100.0, 2),
        information_ratio: num::round(s.information_ratio, 2),
        up_capture: s.up_capture.map(|v| num::round(v, 2)),
        down_capture: s.down_capture.map(|v| num::round(v, 2)),
        correlation: s.correlation.map(|v| num::round(v, 2)),
    }
}

/// Alpha, beta and capture of each holding against the index leg for its asset class.
/// An index fund is not measured against itself.
pub fn attach_benchmark_stats(
    shortlist: &[AssetMetrics],
    prices: &Prices,
    benchmarks: &Benchmarks,
) -> Vec<AssetMetrics> {
    shortlist
        .iter()
        .map(|m| {
            let mut out = m.clone();
            let (series, label, index_ticker) = match m.asset_class.as_str() {
                "equity" => (
                    &benchmarks.equity,
                    benchmarks.equity_name,
                    benchmarks.equity_key,
                ),
                "gold" => (&benchmarks.gold, "Gold ETF (GOLDBEES)", bm::GOLD_BENCHMARK),
                "debt" => (&benchmarks.debt, benchmarks.debt_name, ""),
                _ => return out,
            };
            let stats = match (series, prices.get(&m.ticker)) {
                (Some(series), Some(close)) if m.ticker != index_ticker => {
                    bm::benchmark_relative(close, series, &benchmarks.safe)
                }
                _ => None,
            };
            if let Some(stats) = stats {
                let r = relative_stats(&stats);
                out.benchmark = Some(label.to_string());
                out.alpha_pct = Some(r.alpha_pct);
                out.beta = Some(r.beta);
                out.tracking_error_pct = Some(r.tracking_error_pct);
                out.information_ratio = Some(r.information_ratio);
                out.up_capture = r.up_capture;
                out.down_capture = r.down_capture;
            }
            out
        })
        .collect()
}

pub fn benchmark_label(mix: &Mix, benchmarks: &Benchmarks) -> String {
    let share = |class: &str| mix.get(class).copied().filter(|w| *w > 0.0);
    let mut legs: Vec<(&str, f64)> = Vec::new();
    if let (Some(w), Some(_)) = (share("equity"), &benchmarks.equity) {
        legs.push((benchmarks.equity_name, w));
    }
    if let (Some(w), Some(_)) = (share("gold"), &benchmarks.gold) {
        legs.push(("Gold ETF", w));
    }
    if let Some(w) = share("debt") {
        legs.push((benchmarks.debt_name, w));
    }
    if let Some(w) = share(CASH) {
        legs.push(("cash earning nothing", w));
    }
    let total = num::py_sum(legs.iter().map(|l| l.1));
    if total <= 0.0 {
        return "Policy benchmark".into();
    }
    let parts: Vec<String> = legs
        .iter()
        .map(|(name, w)| format!("{:.0}% {name}", 100.0 * w / total))
        .collect();
    format!("Policy mix: {}", parts.join(" / "))
}

pub fn backtest_portfolio(
    build: &PortfolioBuild,
    prices: &Prices,
    target_mix: &Mix,
    benchmarks: &Benchmarks,
) -> Option<PortfolioBacktest> {
    let held: Vec<&Series> = build.weights.iter().map(|(t, _)| &prices[t]).collect();
    let weights: Vec<f64> = build.weights.iter().map(|w| w.1).collect();
    let frame = bm::align_prices(&held);
    if frame.len() < bm::MIN_ALIGNED_OBSERVATIONS {
        return None;
    }
    let curve = bm::rebalanced_curve(&frame, &weights);
    let stats = compute_risk_stats(&curve, &benchmarks.safe)?;

    let bench = bm::policy_benchmark(target_mix, benchmarks, &frame.dates);
    let bench_stats = bench
        .as_ref()
        .and_then(|b| compute_risk_stats(b, &benchmarks.safe));
    let relative = bench
        .as_ref()
        .and_then(|b| bm::benchmark_relative(&curve, b, &benchmarks.safe));

    let bench_years = bench
        .as_ref()
        .map(calendar_year_returns)
        .unwrap_or_default();
    let calendar_years = calendar_year_returns(&curve)
        .into_iter()
        .map(|(year, change)| YearReturn {
            year,
            portfolio_pct: num::round(change * 100.0, 2),
            benchmark_pct: bench_years.get(&year).map(|c| num::round(c * 100.0, 2)),
        })
        .collect();

    let bench_points: HashMap<String, f64> = bench
        .as_ref()
        .map(|b| monthly_curve(b).into_iter().collect())
        .unwrap_or_default();
    let points = monthly_curve(&curve)
        .into_iter()
        .map(|(date, value)| CurvePoint {
            portfolio: num::round(value, 2),
            benchmark: bench_points.get(&date).map(|v| num::round(*v, 2)),
            date,
        })
        .collect();

    Some(PortfolioBacktest {
        start: iso(stats.start),
        end: iso(stats.end),
        years: num::round(stats.years, 2),
        benchmark_label: benchmark_label(target_mix, benchmarks),
        portfolio: portfolio_stats(&stats),
        benchmark: bench_stats.as_ref().map(portfolio_stats),
        relative: relative.as_ref().map(relative_stats),
        calendar_years,
        curve: points,
        curve_series: curve,
    })
}
/// Splits a whole-rupee monthly amount by weight so the parts add up to it
/// exactly: each gets its share rounded down, and the rupees left over go to the
/// largest remainders.
pub fn split_monthly(positions: &mut [PortfolioPosition], monthly: f64) {
    let total: f64 = positions.iter().map(|p| p.weight_pct).sum();
    if total.is_nan() || total <= 0.0 {
        return;
    }
    let shares: Vec<f64> = positions
        .iter()
        .map(|p| monthly * p.weight_pct / total)
        .collect();
    let mut parts: Vec<f64> = shares.iter().map(|s| s.floor()).collect();
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|&a, &b| (shares[b] - parts[b]).total_cmp(&(shares[a] - parts[a])));
    let left = monthly - parts.iter().sum::<f64>();
    for (&i, _) in order.iter().zip(0..left.round() as u64) {
        parts[i] += 1.0;
    }
    for (position, part) in positions.iter_mut().zip(parts) {
        position.sip_inr = Some(part);
    }
}

#[cfg(test)]
mod split_tests {
    use super::*;

    fn holding(weight_pct: f64) -> PortfolioPosition {
        PortfolioPosition {
            ticker: "T".into(),
            name: "N".into(),
            instrument_type: "Stocks".into(),
            asset_class: "equity".into(),
            weight_pct,
            goal_score: None,
            amount_inr: None,
            sip_inr: None,
        }
    }

    #[test]
    fn the_monthly_split_adds_up_to_the_rupee() {
        for (weights, monthly) in [
            (vec![33.33, 33.33, 33.33], 10_000.0),
            (vec![50.0, 30.0, 20.0], 1.0),
            (vec![10.0, 9.99, 40.01, 40.0], 12_347.0),
        ] {
            let mut positions: Vec<_> = weights.iter().copied().map(holding).collect();
            split_monthly(&mut positions, monthly);
            let parts: Vec<f64> = positions.iter().map(|p| p.sip_inr.unwrap()).collect();
            assert_eq!(parts.iter().sum::<f64>(), monthly, "{parts:?}");
            assert!(parts.iter().all(|p| p.fract() == 0.0 && *p >= 0.0));
        }
        let mut none = [holding(0.0)];
        split_monthly(&mut none, 100.0);
        assert_eq!(none[0].sip_inr, None);
    }
}
