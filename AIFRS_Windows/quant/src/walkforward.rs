//! Walk-forward check of the screening rule itself. At each annual step the rule sees only
//! the year before, ranks assets within their class, and its top group is followed for the
//! next year: did it beat its class average, and did its worst fall stay shallower? A plain
//! "highest Sharpe" rule runs alongside for comparison.
//!
//! The universe is today's assets, so results are flattered by survivorship.

use crate::Prices;
use crate::dates::{self, Day};
use crate::metrics::{self, MetricRow};
use crate::models::{AssetClass, RuleResult, ScreenValidation};
use crate::pyfmt::round;
use crate::scoring;
use crate::series::Series;
use crate::stats;
use indexmap::IndexMap;

const MAX_PERIODS: i32 = 8;
const TOP_FRACTION: f64 = 0.25;
const MIN_GROUP_SIZE: usize = 6;
const SLACK_DAYS: Day = 10;

/// Rank correlation, when both sides vary and there are enough points.
fn spearman(a: &[f64], b: &[f64]) -> Option<f64> {
    let (a, b) = (stats::ranks(a), stats::ranks(b));
    (a.len() >= 3 && stats::variance(&a) > 0.0 && stats::variance(&b) > 0.0).then(|| stats::correlation(&a, &b))
}

/// One asset at a past date: its metrics then, and what the next year brought.
struct Observation {
    class: AssetClass,
    row: MetricRow,
    forward: f64,
    fall: f64,
}

fn observe(close: &Series, class: AssetClass, formation: Day) -> Option<Observation> {
    let start = dates::add_years(formation, -1);
    let exit = dates::add_years(formation, 1);
    if close.days[0] > start + SLACK_DAYS || close.days[close.len() - 1] < exit - SLACK_DAYS {
        return None;
    }
    let row = metrics::score_inputs(&close.between(start, formation))?.row;
    Some(Observation {
        class,
        row,
        forward: close.as_of(exit)? / close.as_of(formation)? - 1.0,
        fall: metrics::worst_fall(&close.between(formation, exit).values),
    })
}

#[derive(Default)]
struct Tally {
    excess: Vec<f64>,
    shallower: Vec<f64>,
    rank_correlation: Vec<f64>,
}

impl Tally {
    /// `scored` holds each asset's score and observation, in universe order.
    fn add(&mut self, scored: &[(f64, &Observation)], top_size: usize) {
        let mut order: Vec<&(f64, &Observation)> = scored.iter().collect();
        order.sort_by(|a, b| b.0.total_cmp(&a.0));
        let edge = |of: fn(&Observation) -> f64| {
            let top: Vec<f64> = order[..top_size.min(order.len())].iter().map(|(_, o)| of(o)).collect();
            let all: Vec<f64> = scored.iter().map(|(_, o)| of(o)).collect();
            stats::mean(&top) - stats::mean(&all)
        };
        self.excess.push(edge(|o| o.forward));
        self.shallower.push(edge(|o| o.fall));
        let (scores, forward): (Vec<f64>, Vec<f64>) = scored.iter().map(|(s, o)| (*s, o.forward)).unzip();
        self.rank_correlation.extend(spearman(&scores, &forward));
    }

    fn result(&self, label: &str) -> RuleResult {
        let hits = self.excess.iter().filter(|e| **e > 0.0).count();
        RuleResult {
            label: label.into(),
            mean_excess_return_pct: round(stats::mean(&self.excess) * 100.0, 2),
            hit_rate_pct: round(100.0 * hits as f64 / self.excess.len() as f64, 1),
            rank_correlation: if self.rank_correlation.is_empty() {
                0.0
            } else {
                round(stats::mean(&self.rank_correlation), 3)
            },
            drawdown_edge_pct: Some(round(stats::mean(&self.shallower) * 100.0, 2)),
        }
    }
}

fn whole_median(sizes: &[usize]) -> usize {
    stats::median(&sizes.iter().map(|s| *s as f64).collect::<Vec<_>>()) as usize
}

/// `goal_score` gives each row its score, or none where the rule would have rejected it.
pub fn walk_forward(
    prices: &Prices,
    classes: &IndexMap<String, AssetClass>,
    goal_score: impl Fn(&[MetricRow], &[AssetClass]) -> Vec<Option<f64>>,
) -> Option<ScreenValidation> {
    let cleaned: Vec<(AssetClass, Series)> = prices
        .iter()
        .filter_map(|(ticker, series)| Some((*classes.get(ticker)?, series.cleaned())))
        .filter(|(_, series)| series.len() > 1)
        .collect();
    let end = cleaned.iter().filter_map(|(_, s)| s.days.last()).max()?;

    let (mut goal, mut sharpe) = (Tally::default(), Tally::default());
    let (mut per_period, mut top_sizes) = (Vec::new(), Vec::new());
    for step in 1..=MAX_PERIODS {
        let formation = dates::add_years(*end, -step);
        let seen: Vec<Observation> =
            cleaned.iter().filter_map(|(class, series)| observe(series, *class, formation)).collect();
        let rows: Vec<MetricRow> = seen.iter().map(|o| o.row).collect();
        let row_classes: Vec<AssetClass> = seen.iter().map(|o| o.class).collect();
        let goal_scores = goal_score(&rows, &row_classes);
        let sharpe_scores = scoring::class_ranks(&rows, &row_classes, metrics::SHARPE);

        let mut used = 0;
        for class in [AssetClass::Equity, AssetClass::Debt, AssetClass::Gold] {
            let size = row_classes.iter().filter(|c| **c == class).count();
            let scored = |scores: &[Option<f64>]| -> Vec<(f64, &Observation)> {
                seen.iter()
                    .zip(scores)
                    .filter(|(o, _)| o.class == class)
                    .filter_map(|(o, s)| Some(((*s)?, o)))
                    .collect()
            };
            let (by_goal, by_sharpe) = (scored(&goal_scores), scored(&sharpe_scores));
            if by_goal.len() < MIN_GROUP_SIZE || by_sharpe.len() < MIN_GROUP_SIZE {
                continue;
            }
            let top_size = (size as f64 * TOP_FRACTION).ceil() as usize;
            goal.add(&by_goal, top_size);
            sharpe.add(&by_sharpe, top_size);
            top_sizes.push(top_size);
            used += size;
        }
        if used > 0 {
            per_period.push(used);
        }
    }
    if per_period.is_empty() {
        return None;
    }
    Some(ScreenValidation {
        periods: per_period.len(),
        assets_per_period: whole_median(&per_period),
        goal_rule: goal.result("Goal-aware score"),
        sharpe_rule: sharpe.result("Highest 1-year Sharpe"),
        top_group_size: whole_median(&top_sizes),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_correlation_needs_variation_on_both_sides() {
        assert_eq!(spearman(&[1.0, 2.0, 3.0], &[2.0, 4.0, 9.0]), Some(1.0));
        assert_eq!(spearman(&[1.0, 1.0, 1.0], &[2.0, 4.0, 9.0]), None);
        assert_eq!(spearman(&[1.0, 2.0], &[2.0, 4.0]), None);
    }

    #[test]
    fn a_rule_without_any_rank_correlation_reports_zero() {
        let same = Observation { class: AssetClass::Debt, row: [None; 8], forward: 0.1, fall: 0.0 };
        let mut tally = Tally::default();
        tally.add(&[(1.0, &same), (2.0, &same), (3.0, &same)], 1);
        let result = tally.result("flat");
        assert_eq!((result.rank_correlation, result.hit_rate_pct), (0.0, 0.0));
    }
}
