//! Goal-outcome Monte Carlo: a stationary bootstrap of the portfolio's own monthly returns,
//! so volatility clustering and fat tails carry into the simulated futures. The tested
//! window can be a short bull run, so its average return is capped at a long-run assumption.

use crate::metrics;
use crate::models::GoalOutcome;
use crate::pyfmt::{g, round, thousands};
use crate::rng::Rng;
use crate::series::{Series, returns};
use crate::stats;
use sha2::{Digest, Sha256};

const PATHS: usize = 5000;
const RESTART_PROBABILITY: f64 = 1.0 / 6.0; // blocks of six months on average
const MIN_MONTHLY_RETURNS: usize = 24;
const MAX_HORIZON_YEARS: f64 = 40.0;

#[derive(Debug, Clone, PartialEq)]
pub struct SimulationResult {
    pub months: usize,
    pub p10_multiple: f64,
    pub p50_multiple: f64,
    pub p90_multiple: f64,
    pub probability_of_loss: f64,
    pub probability_of_target: Option<f64>,
}

/// The same text always gives the same simulation.
pub fn seed_from(text: &str) -> u32 {
    let hash = Sha256::digest(text.as_bytes());
    u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]])
}

pub fn monthly_returns(curve: &Series) -> Vec<f64> {
    returns(&metrics::month_ends(curve).map(|i| curve.values[i]).collect::<Vec<_>>())
}

fn mean_log(returns: &[f64]) -> f64 {
    stats::mean(&returns.iter().map(|r| r.ln_1p()).collect::<Vec<_>>())
}

/// What monthly returns compound to over a year, in percent.
pub fn annual_return_pct(returns: &[f64]) -> f64 {
    (12.0 * mean_log(returns)).exp_m1() * 100.0
}

/// Shifts monthly returns down, never up, so they compound to no more than `ceiling_pct` a
/// year. The swings from month to month are kept.
pub fn cap_annual_return(returns: &[f64], ceiling_pct: f64) -> Vec<f64> {
    let excess = mean_log(returns) - (ceiling_pct / 100.0).ln_1p() / 12.0;
    if excess > 0.0 { returns.iter().map(|r| (r.ln_1p() - excess).exp_m1()).collect() } else { returns.to_vec() }
}

pub fn simulate(returns: &[f64], years: f64, target_multiple: Option<f64>, seed: u32) -> Option<SimulationResult> {
    if returns.len() < MIN_MONTHLY_RETURNS || years <= 0.0 {
        return None;
    }
    let months = ((years.min(MAX_HORIZON_YEARS) * 12.0).round_ties_even() as usize).max(1);
    let n = returns.len() as u32;
    let mut rng = Rng::new(seed);
    let mut at: Vec<u32> = (0..PATHS).map(|_| rng.below(n)).collect();
    let mut wealth = vec![1.0; PATHS];
    let mut restart = vec![false; PATHS];
    for _ in 0..months {
        for (w, i) in wealth.iter_mut().zip(&at) {
            *w *= 1.0 + returns[*i as usize];
        }
        restart.fill_with(|| rng.random() < RESTART_PROBABILITY);
        for (i, restart) in at.iter_mut().zip(&restart) {
            let fresh = rng.below(n); // drawn either way, as the Python app does
            *i = if *restart { fresh } else { (*i + 1) % n };
        }
    }
    let share = |count: usize| count as f64 / PATHS as f64;
    Some(SimulationResult {
        months,
        p10_multiple: stats::percentile(&wealth, 10.0),
        p50_multiple: stats::percentile(&wealth, 50.0),
        p90_multiple: stats::percentile(&wealth, 90.0),
        probability_of_loss: share(wealth.iter().filter(|w| **w < 1.0).count()),
        probability_of_target: target_multiple.map(|t| share(wealth.iter().filter(|w| **w >= t).count())),
    })
}

pub struct GoalTarget {
    pub horizon_years: f64,
    pub capital: Option<f64>,
    pub amount: Option<f64>,
    pub return_pct: Option<f64>,
}

/// Simulates the investor's horizon. The target is the rupee amount they named (which needs
/// `capital`), or else their stated annual return compounded over the horizon.
/// `return_ceiling_pct` is the most the portfolio is assumed to earn a year.
pub fn goal_outcome(
    curve: &Series,
    target: &GoalTarget,
    seed_text: &str,
    return_ceiling_pct: f64,
) -> Option<GoalOutcome> {
    let horizon = target.horizon_years.min(MAX_HORIZON_YEARS);
    let capital = target.capital.filter(|c| *c > 0.0);
    let amount = target.amount.filter(|a| *a != 0.0);
    let (multiple, description) = match (amount, capital, target.return_pct.filter(|r| *r > 0.0)) {
        (Some(amount), Some(capital), _) => {
            (Some(amount / capital), format!("Reach ₹{} from ₹{}", thousands(amount), thousands(capital)))
        }
        (_, _, Some(pct)) => {
            (Some((1.0 + pct / 100.0).powf(horizon)), format!("Earn {}% a year for {} years", g(pct), g(horizon)))
        }
        _ => (None, "No target to test: showing the range of outcomes only".into()),
    };

    let history = monthly_returns(curve);
    let assumed = cap_annual_return(&history, return_ceiling_pct);
    let result = simulate(&assumed, target.horizon_years, multiple, seed_from(seed_text))?;
    let rupees = |multiple: f64| capital.map(|c| round(c * multiple, 2));
    Some(GoalOutcome {
        horizon_years: round(horizon, 2),
        target_description: description,
        probability_of_target: result.probability_of_target.map(|p| round(p, 3)),
        probability_of_loss: round(result.probability_of_loss, 3),
        p10_multiple: round(result.p10_multiple, 3),
        p50_multiple: round(result.p50_multiple, 3),
        p90_multiple: round(result.p90_multiple, 3),
        start_value_inr: rupees(1.0),
        p10_inr: rupees(result.p10_multiple),
        p50_inr: rupees(result.p50_multiple),
        p90_inr: rupees(result.p90_multiple),
        target_inr: capital.and_then(|c| amount.or(multiple.map(|m| c * m))).map(|t| round(t, 2)),
        paths: PATHS,
        history_return_pct: Some(round(annual_return_pct(&history), 2)),
        assumed_return_pct: Some(round(annual_return_pct(&assumed), 2)),
    })
}
