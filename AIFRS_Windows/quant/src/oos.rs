//! Out-of-sample test of the whole selection rule. At each past date the rule sees only the
//! prices up to that day, screens, scores and builds a portfolio, which is then held for a
//! year. Chaining the years gives a track record no hindsight went into, apart from the
//! universe itself being today's survivors.

use crate::Prices;
use crate::benchmark::{self as bm, Benchmarks, MIN_ALIGNED_OBSERVATIONS};
use crate::dates::{self, Day};
use crate::metrics;
use crate::models::{AssetMetrics, Mix, OutOfSampleResult};
use crate::portfolio::{build_portfolio, portfolio_stats};
use crate::pyfmt::round;
use crate::series::{Series, align};

const MAX_STEPS: i32 = 6;
const MIN_PERIODS: usize = 2;

/// Joins period curves into one continuous curve starting at 100.
fn chain<'a>(parts: impl Iterator<Item = &'a Series>) -> Series {
    let mut out = Series::default();
    for part in parts {
        let start = out.values.last().copied().unwrap_or(100.0);
        let from = usize::from(!out.is_empty());
        out.days.extend(&part.days[from..]);
        out.values.extend(part.values[from..].iter().map(|v| v / part.values[0] * start));
    }
    out
}

fn growth(curve: &Series) -> f64 {
    curve.values[curve.len() - 1] / curve.values[0]
}

/// `metrics_at` measures one asset from its prices up to a past date; `choose` is the live
/// rule: the shortlist, best first, and the asset mix it targeted, or none if nothing passed.
pub fn walk_forward_portfolio(
    prices: &Prices,
    metrics_at: impl Fn(&str, &Series) -> Option<AssetMetrics>,
    choose: impl Fn(&[AssetMetrics]) -> Option<(Vec<AssetMetrics>, Mix)>,
    benchmarks: &Benchmarks,
) -> Option<OutOfSampleResult> {
    let cleaned: Prices = prices.iter().map(|(t, s)| (t.clone(), s.cleaned())).filter(|(_, s)| s.len() > 1).collect();
    let end = *cleaned.values().filter_map(|s| s.days.last()).max()?;

    let one_period = |formation: Day| -> Option<(Series, Option<Series>)> {
        let mut known = Prices::new();
        let mut measured = Vec::new();
        for (ticker, close) in &cleaned {
            let window = close.up_to(formation);
            if window.len() < 2 {
                continue;
            }
            if let Some(m) = metrics_at(ticker, &window) {
                known.insert(ticker.clone(), window);
                measured.push(m);
            }
        }
        let (shortlist, mix) = choose(&measured)?;
        let build = build_portfolio(&shortlist, &known, &mix, None)?;
        let exit = dates::add_years(formation, 1);
        let held: Vec<Series> = build.weights.iter().map(|(t, _)| cleaned[t].between(formation, exit)).collect();
        let frame = align(&held.iter().collect::<Vec<_>>());
        if frame.days.len() < MIN_ALIGNED_OBSERVATIONS {
            return None;
        }
        let weights: Vec<f64> = build.weights.iter().map(|(_, w)| *w).collect();
        Some((bm::rebalanced_curve(&frame, &weights), bm::policy_benchmark(&mix, benchmarks, &frame.days)))
    };

    let mut periods = Vec::new();
    for step in (1..=MAX_STEPS).rev() {
        match one_period(dates::add_years(end, -step)) {
            Some(period) => periods.push(period),
            None => periods.clear(), // a gap would break the chain: keep only the run that reaches today
        }
    }
    if periods.len() < MIN_PERIODS {
        return None;
    }

    let stats = metrics::risk_stats(&chain(periods.iter().map(|(p, _)| p)))?;
    // A benchmark is only reported when every year has one, so both chains cover the same years.
    let bench: Option<Vec<&Series>> = periods.iter().map(|(_, b)| b.as_ref()).collect();
    let bench_stats = bench.as_ref().and_then(|parts| metrics::risk_stats(&chain(parts.iter().copied())));
    let beating =
        bench.map_or(0, |parts| periods.iter().zip(parts).filter(|((p, _), b)| growth(p) > growth(b)).count());
    Some(OutOfSampleResult {
        periods: periods.len(),
        start: dates::iso(stats.start),
        end: dates::iso(stats.end),
        years: round(stats.years, 2),
        portfolio: portfolio_stats(&stats),
        benchmark: bench_stats.map(|s| portfolio_stats(&s)),
        periods_beating_benchmark: beating,
    })
}
