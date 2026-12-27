//! Walk-forward check of the screening rule itself. A port of
//! `backend/backtest/walkforward.py`.
//!
//! At each yearly step the rule sees only the year of prices before that date, ranks
//! the assets within their class, and the top group is followed for the next year,
//! alongside a plain "highest Sharpe" rule for comparison. The universe is today's
//! assets, so results are flattered by survivorship.

use crate::backtest::metrics::{SafeRate, clean_prices, drawdowns, score_inputs};
use crate::backtest::portfolio::Prices;
use crate::model::{RuleResult, ScreenValidation};
use crate::num;
use crate::series::{Series, add_days, add_months};
use jiff::civil::Date;
use std::collections::BTreeMap;

/// A score for each row (NaN or `None` for none), given its group.
pub type ScoreFn<'a> = dyn Fn(&[BTreeMap<&str, f64>], &[&str]) -> Vec<Option<f64>> + 'a;

const MAX_PERIODS: i32 = 8;
const TOP_FRACTION: f64 = 0.25;
const MIN_GROUP_SIZE: usize = 6;
const SLACK_DAYS: i64 = 10;

fn sharpe_score(rows: &[BTreeMap<&str, f64>], groups: &[&str]) -> Vec<Option<f64>> {
    let weights = BTreeMap::from([("sharpe_hist".to_string(), 1.0)]);
    crate::analysis::scoring::score_rows(rows, groups, &weights)
}

fn spearman(a: &[f64], b: &[f64]) -> Option<f64> {
    if a.len() < 3 {
        return None;
    }
    let (ra, rb) = (num::average_ranks(a), num::average_ranks(b));
    if num::std_dev(&ra) == 0.0 || num::std_dev(&rb) == 0.0 {
        return None;
    }
    Some(num::correlation(&ra, &rb))
}

struct Candidate<'a> {
    group: &'a str,
    inputs: BTreeMap<&'static str, f64>,
    /// The return over the following year.
    forward: f64,
    /// The worst fall within it.
    fall: f64,
}

/// Each asset's metrics from the year before `formation`, and what happened after.
fn snapshot<'a>(
    assets: &[(&Series, &'a str)],
    formation: Date,
    safe: &SafeRate,
) -> Vec<Candidate<'a>> {
    let lookback = add_months(formation, -12);
    let exit = add_months(formation, 12);
    assets
        .iter()
        .filter_map(|(close, group)| {
            if close.first_date()? > add_days(lookback, SLACK_DAYS)
                || close.last_date()? < add_days(exit, -SLACK_DAYS)
            {
                return None;
            }
            let inputs = score_inputs(&close.between(Some(lookback), Some(formation)), safe)?;
            let held = close.between(Some(formation), Some(exit));
            Some(Candidate {
                group,
                inputs,
                forward: close.asof(exit)? / close.asof(formation)? - 1.0,
                fall: drawdowns(&held.values).into_iter().fold(0.0, f64::min),
            })
        })
        .collect()
}

#[derive(Default)]
struct Tally {
    excess: Vec<f64>,
    hits: usize,
    rank_correlation: Vec<f64>,
    shallower: Vec<f64>,
}

impl Tally {
    /// `scored` holds (score, forward return, worst fall).
    fn add(&mut self, scored: &[(f64, f64, f64)], top_size: usize) {
        let column = |i: usize| -> Vec<f64> { scored.iter().map(|s| [s.0, s.1, s.2][i]).collect() };
        let (scores, forward, falls) = (column(0), column(1), column(2));
        let order = num::order_descending(&scores);
        let top = &order[..top_size.min(order.len())];
        let top_mean = |v: &[f64]| top.iter().map(|&i| v[i]).sum::<f64>() / top.len() as f64;
        let excess = top_mean(&forward) - num::mean(&forward);
        self.excess.push(excess);
        self.hits += usize::from(excess > 0.0);
        self.shallower.push(top_mean(&falls) - num::mean(&falls));
        if let Some(correlation) = spearman(&scores, &forward) {
            self.rank_correlation.push(correlation);
        }
    }

    fn result(&self, label: &str) -> RuleResult {
        RuleResult {
            label: label.into(),
            mean_excess_return_pct: num::round(num::mean(&self.excess) * 100.0, 2),
            hit_rate_pct: num::round(100.0 * self.hits as f64 / self.excess.len() as f64, 1),
            rank_correlation: if self.rank_correlation.is_empty() {
                0.0
            } else {
                num::round(num::mean(&self.rank_correlation), 3)
            },
            drawdown_edge_pct: Some(num::round(num::mean(&self.shallower) * 100.0, 2)),
        }
    }
}

fn median_count(counts: &[usize]) -> usize {
    let values: Vec<f64> = counts.iter().map(|&c| c as f64).collect();
    num::median(&values) as usize
}

/// `groups` gives the asset class of each ticker to test; others are left out.
pub fn walk_forward(
    prices: &Prices,
    groups: &[(String, String)],
    goal_score: &ScoreFn,
    safe: &SafeRate,
) -> Option<ScreenValidation> {
    let cleaned: Vec<(Series, &str)> = groups
        .iter()
        .filter_map(|(ticker, group)| Some((clean_prices(prices.get(ticker)?), group.as_str())))
        .filter(|(series, _)| series.len() > 1)
        .collect();
    let assets: Vec<(&Series, &str)> = cleaned.iter().map(|(s, g)| (s, *g)).collect();
    let end = assets.iter().filter_map(|(s, _)| s.last_date()).max()?;

    let (mut goal, mut sharpe) = (Tally::default(), Tally::default());
    let mut scored_per_period = Vec::new();
    let mut top_sizes = Vec::new();

    for step in 1..=MAX_PERIODS {
        let candidates = snapshot(&assets, add_months(end, -12 * step), safe);
        if candidates.is_empty() {
            continue;
        }
        let rows: Vec<BTreeMap<&str, f64>> = candidates
            .iter()
            .map(|c| c.inputs.iter().map(|(k, v)| (*k, *v)).collect())
            .collect();
        let labels: Vec<&str> = candidates.iter().map(|c| c.group).collect();
        let goal_scores = goal_score(&rows, &labels);
        let sharpe_scores = sharpe_score(&rows, &labels);

        let mut members: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, label) in labels.iter().enumerate() {
            members.entry(label).or_default().push(i);
        }
        let mut used = 0;
        for indices in members.values() {
            if indices.len() < MIN_GROUP_SIZE {
                continue;
            }
            let top_size = ((indices.len() as f64 * TOP_FRACTION).ceil() as usize).max(1);
            let scored = |scores: &[Option<f64>]| -> Vec<(f64, f64, f64)> {
                indices
                    .iter()
                    .filter_map(|&i| {
                        let score = scores[i].filter(|s| !s.is_nan())?;
                        Some((score, candidates[i].forward, candidates[i].fall))
                    })
                    .collect()
            };
            let (g, s) = (scored(&goal_scores), scored(&sharpe_scores));
            if g.len() < MIN_GROUP_SIZE || s.len() < MIN_GROUP_SIZE {
                continue;
            }
            goal.add(&g, top_size);
            sharpe.add(&s, top_size);
            top_sizes.push(top_size);
            used += indices.len();
        }
        if used > 0 {
            scored_per_period.push(used);
        }
    }

    if goal.excess.is_empty() {
        return None;
    }
    Some(ScreenValidation {
        periods: scored_per_period.len(),
        assets_per_period: median_count(&scored_per_period),
        goal_rule: goal.result("Goal-aware score"),
        sharpe_rule: sharpe.result("Highest 1-year Sharpe"),
        top_group_size: median_count(&top_sizes),
    })
}
