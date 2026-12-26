//! Goal-outcome Monte Carlo: a stationary bootstrap of the portfolio's own monthly
//! returns, so volatility clustering and fat tails carry into the simulated futures.
//! A port of `backend/backtest/simulation.py`.

use crate::backtest::random::Pcg64;
use crate::model::GoalOutcome;
use crate::num;
use crate::series::Series;
use sha2::{Digest, Sha256};

pub const DEFAULT_PATHS: usize = 5000;
const MEAN_BLOCK_MONTHS: f64 = 6.0;
const MIN_MONTHLY_RETURNS: usize = 24;
const MAX_HORIZON_YEARS: f64 = 40.0;

pub fn seed_from(text: &str) -> u32 {
    let digest = Sha256::digest(text.as_bytes());
    u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]])
}

pub fn monthly_returns(curve: &Series) -> Vec<f64> {
    curve.month_ends().returns()
}

/// What monthly returns compound to over a year, in percent.
pub fn annual_return_pct(returns: &[f64]) -> f64 {
    let logs: Vec<f64> = returns.iter().map(|r| r.ln_1p()).collect();
    (12.0 * num::mean(&logs)).exp_m1() * 100.0
}

/// Shifts monthly returns down, never up, so they compound to no more than
/// `ceiling_pct` a year. The swings from month to month are kept.
pub fn cap_annual_return(returns: &[f64], ceiling_pct: f64) -> Vec<f64> {
    let logs: Vec<f64> = returns.iter().map(|r| r.ln_1p()).collect();
    let excess = num::mean(&logs) - (ceiling_pct / 100.0).ln_1p() / 12.0;
    if excess > 0.0 {
        logs.iter().map(|l| (l - excess).exp_m1()).collect()
    } else {
        returns.to_vec()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SimulationResult {
    pub paths: usize,
    pub p10_multiple: f64,
    pub p50_multiple: f64,
    pub p90_multiple: f64,
    pub probability_of_loss: f64,
    pub probability_of_target: Option<f64>,
}

pub fn simulate(
    returns: &[f64],
    years: f64,
    target_multiple: Option<f64>,
    paths: usize,
    seed: u32,
) -> Option<SimulationResult> {
    let n = returns.len();
    if n < MIN_MONTHLY_RETURNS || years <= 0.0 {
        return None;
    }
    let months = ((years.min(MAX_HORIZON_YEARS) * 12.0).round_ties_even() as usize).max(1);
    let mut rng = Pcg64::new(seed);
    let restart_probability = 1.0 / MEAN_BLOCK_MONTHS;
    let n32 = u32::try_from(n).expect("monthly returns are few");

    let mut index: Vec<usize> = (0..paths)
        .map(|_| rng.integer_below(n32) as usize)
        .collect();
    let mut terminal = vec![1.0f64; paths];
    let mut restarts = vec![false; paths];
    for _ in 0..months {
        for (value, &i) in terminal.iter_mut().zip(&index) {
            *value *= 1.0 + returns[i];
        }
        // NumPy draws every restart flag first, then a fresh start for every path.
        for flag in &mut restarts {
            *flag = rng.random() < restart_probability;
        }
        for (i, &restart) in index.iter_mut().zip(&restarts) {
            let fresh = rng.integer_below(n32) as usize;
            *i = if restart { fresh } else { (*i + 1) % n };
        }
    }

    let share = |test: &dyn Fn(f64) -> bool| {
        terminal.iter().filter(|v| test(**v)).count() as f64 / paths as f64
    };
    let probability_of_loss = share(&|v| v < 1.0);
    let probability_of_target = target_multiple.map(|t| share(&|v| v >= t));
    terminal.sort_by(f64::total_cmp);
    Some(SimulationResult {
        paths,
        p10_multiple: num::percentile_of_sorted(&terminal, 10.0),
        p50_multiple: num::percentile_of_sorted(&terminal, 50.0),
        p90_multiple: num::percentile_of_sorted(&terminal, 90.0),
        probability_of_loss,
        probability_of_target,
    })
}

/// `₹1,234,567`, with the thousands grouping of Python's `{:,.0f}`.
pub fn rupees(amount: f64) -> String {
    let digits = format!("{amount:.0}");
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("₹{grouped}")
}

pub struct GoalInputs<'a> {
    pub horizon_years: f64,
    pub seed_text: &'a str,
    pub capital: Option<f64>,
    pub target_amount: Option<f64>,
    pub target_return_pct: Option<f64>,
    /// The most the portfolio is assumed to earn a year.
    pub return_ceiling_pct: Option<f64>,
}

/// Simulates the horizon. The target is the rupee amount named (which needs capital to
/// become a multiple), else the stated yearly return compounded over the horizon.
pub fn goal_outcome(curve: &Series, inputs: &GoalInputs) -> Option<GoalOutcome> {
    let capital = inputs.capital.filter(|c| *c > 0.0);
    let target_amount = inputs.target_amount.filter(|t| *t != 0.0);
    let horizon = inputs.horizon_years.min(MAX_HORIZON_YEARS);
    let mut target_multiple = None;
    let mut description = "No target to test: showing the range of outcomes only".to_string();
    if let (Some(target), Some(capital)) = (target_amount, capital) {
        target_multiple = Some(target / capital);
        description = format!("Reach {} from {}", rupees(target), rupees(capital));
    } else if let Some(pct) = inputs.target_return_pct.filter(|p| *p > 0.0) {
        target_multiple = Some((1.0 + pct / 100.0).powf(horizon));
        description = format!(
            "Earn {}% a year for {} years",
            crate::analysis::scoring::g(pct),
            crate::analysis::scoring::g(horizon)
        );
    }

    let history = monthly_returns(curve);
    let returns = match inputs.return_ceiling_pct {
        Some(ceiling) if !history.is_empty() => cap_annual_return(&history, ceiling),
        _ => history.clone(),
    };
    let result = simulate(
        &returns,
        inputs.horizon_years,
        target_multiple,
        DEFAULT_PATHS,
        seed_from(inputs.seed_text),
    )?;

    let inr = |multiple: f64| capital.map(|c| num::round(c * multiple, 2));
    let target_inr = capital.and_then(|c| match target_amount {
        Some(t) => Some(num::round(t, 2)),
        None => target_multiple.map(|m| num::round(c * m, 2)),
    });
    Some(GoalOutcome {
        history_return_pct: Some(num::round(annual_return_pct(&history), 2)),
        assumed_return_pct: Some(num::round(annual_return_pct(&returns), 2)),
        horizon_years: num::round(horizon, 2),
        target_description: description,
        probability_of_target: result.probability_of_target.map(|p| num::round(p, 3)),
        probability_of_loss: num::round(result.probability_of_loss, 3),
        p10_multiple: num::round(result.p10_multiple, 3),
        p50_multiple: num::round(result.p50_multiple, 3),
        p90_multiple: num::round(result.p90_multiple, 3),
        paths: result.paths,
        start_value_inr: capital.map(|c| num::round(c, 2)),
        p10_inr: inr(result.p10_multiple),
        p50_inr: inr(result.p50_multiple),
        p90_inr: inr(result.p90_multiple),
        target_inr,
    })
}
