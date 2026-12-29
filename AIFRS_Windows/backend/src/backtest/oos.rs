//! Out-of-sample test of the whole selection rule. A port of `backend/backtest/oos.py`.
//!
//! The rule is run as it would have been at each past date: it sees only prices up to
//! that day, screens, scores and builds a portfolio, which is held for the next year.
//! Chaining the years gives a record no hindsight went into, apart from the universe
//! being today's survivors. No parameters are tuned, so nothing can overfit it.

use crate::analysis::selection::Size;
use crate::backtest::benchmark::{self as bm, Benchmarks};
use crate::backtest::metrics::{clean_prices, compute_risk_stats};
use crate::backtest::portfolio::{self as pf, Prices};
use crate::model::{AssetMetrics, Mix, OutOfSampleResult};
use crate::num;
use crate::series::{Series, add_months, iso};
use jiff::civil::Date;

const MAX_STEPS: i32 = 6;
const MIN_PERIODS: usize = 2;

/// What one asset's metrics were at a past date, from the prices up to then.
pub type MetricsAt<'a> = dyn Fn(&str, &Series) -> Option<AssetMetrics> + 'a;
/// What the live rule would have chosen: the shortlist (best first) and the target
/// mix; `None` when nothing passed.
pub type Chooser<'a> = dyn Fn(&[AssetMetrics]) -> Option<Choice> + 'a;

pub struct Choice {
    pub shortlist: Vec<AssetMetrics>,
    pub mix: Mix,
    /// Gold is held to this share of the portfolio and the rest of it left not
    /// invested.
    pub gold_share_pct: Option<f64>,
}

type Period = (Series, Option<Series>, Vec<(String, f64)>);

fn one_period(
    assets: &[(&str, Series)],
    formation: Date,
    metrics_at: &MetricsAt,
    choose: &Chooser,
    benchmarks: &Benchmarks,
    split: Option<Size>,
) -> Option<Period> {
    let mut known = Prices::new();
    let mut metrics = Vec::new();
    for (ticker, close) in assets {
        let window = close.between(None, Some(formation));
        if window.len() < 2 {
            continue;
        }
        if let Some(measured) = metrics_at(ticker, &window) {
            known.insert((*ticker).to_string(), window);
            metrics.push(measured);
        }
    }
    let Choice {
        shortlist,
        mut mix,
        gold_share_pct,
    } = choose(&metrics)?;
    let mut build = pf::build_portfolio(&shortlist, &known, &mix, None, split)?;
    if let Some(share) = gold_share_pct {
        pf::uninvest(&mut build, &mut mix, share, None);
    }

    let exit = add_months(formation, 12);
    let held: Vec<Series> = build
        .weights
        .iter()
        .filter(|(ticker, _)| ticker != pf::CASH_TICKER)
        .map(|(ticker, _)| {
            let (_, close) = assets
                .iter()
                .find(|(t, _)| t == ticker)
                .expect("chosen from these assets");
            close.between(Some(formation), Some(exit))
        })
        .collect();
    let mut held = held;
    if build.weights.len() > held.len() {
        held.push(pf::cash_series(held.iter()));
    }
    let frame = bm::align_prices(&held.iter().collect::<Vec<_>>());
    if frame.len() < bm::MIN_ALIGNED_OBSERVATIONS {
        return None;
    }
    let weights: Vec<f64> = build.weights.iter().map(|w| w.1).collect();
    Some((
        bm::rebalanced_curve(&frame, &weights),
        bm::policy_benchmark(&mix, benchmarks, &frame.dates),
        build.weights,
    ))
}

/// Joins period curves (each starting at its own 100) into one.
fn chain<'a>(parts: impl Iterator<Item = &'a Series>) -> Series {
    let mut value = 100.0;
    let mut out = Series::default();
    for (i, part) in parts.enumerate() {
        let skip = usize::from(i > 0);
        for (date, v) in part.dates.iter().zip(&part.values).skip(skip) {
            out.dates.push(*date);
            out.values.push(v / part.values[0] * value);
        }
        value = *out.values.last().expect("periods are not empty");
    }
    out
}

/// `tickers` are tested in the order given.
pub fn walk_forward_portfolio(
    prices: &Prices,
    tickers: &[&str],
    metrics_at: &MetricsAt,
    choose: &Chooser,
    benchmarks: &Benchmarks,
    split: Option<Size>,
) -> Option<OutOfSampleResult> {
    let assets: Vec<(&str, Series)> = tickers
        .iter()
        .filter_map(|t| Some((*t, clean_prices(prices.get(*t)?))))
        .filter(|(_, series)| series.len() > 1)
        .collect();
    let end = assets.iter().filter_map(|(_, s)| s.last_date()).max()?;

    let mut periods: Vec<Period> = Vec::new();
    for step in (1..=MAX_STEPS).rev() {
        let formation = add_months(end, -12 * step);
        match one_period(&assets, formation, metrics_at, choose, benchmarks, split) {
            Some(period) => periods.push(period),
            // A gap would break the chain: keep only the run that reaches today.
            None => periods.clear(),
        }
    }
    if periods.len() < MIN_PERIODS {
        return None;
    }

    let stats = compute_risk_stats(&chain(periods.iter().map(|p| &p.0)), &benchmarks.safe)?;
    // A benchmark is reported only when every year has one, so both cover the same years.
    let benched: Vec<(&Series, &Series)> = periods
        .iter()
        .filter_map(|(p, b, _)| Some((p, b.as_ref()?)))
        .collect();
    let complete = benched.len() == periods.len();
    let bench_stats = complete
        .then(|| compute_risk_stats(&chain(benched.iter().map(|p| p.1)), &benchmarks.safe))
        .flatten();
    let growth = |s: &Series| s.values[s.len() - 1] / s.values[0];
    let beating = if complete {
        benched
            .iter()
            .filter(|(p, b)| growth(p) > growth(b))
            .count()
    } else {
        0
    };
    Some(OutOfSampleResult {
        periods: periods.len(),
        start: iso(stats.start),
        end: iso(stats.end),
        years: num::round(stats.years, 2),
        portfolio: pf::portfolio_stats(&stats),
        benchmark: bench_stats.as_ref().map(pf::portfolio_stats),
        periods_beating_benchmark: beating,
        yearly_pct: periods
            .iter()
            .map(|(p, _, _)| num::round((growth(p) - 1.0) * 100.0, 2))
            .collect(),
        yearly_holdings: periods.into_iter().map(|p| p.2).collect(),
    })
}
