//! Fails if a what-if answer is too slow. Run by the gate in an optimised build,
//! the only kind whose speed means anything.

use aifrs_backend::backtest::simulation::{AfterInputs, GoalInputs, Holding, goal_outcome_from};
use aifrs_backend::backtest::tax::{self, Kind};
use aifrs_backend::model::TaxChoice;
use std::time::{Duration, Instant};

/// Story 4.1: the answer appears within half a second.
const LIMIT: Duration = Duration::from_millis(500);

fn main() {
    let history: Vec<f64> = (0..120)
        .map(|i| if i % 3 == 0 { -0.02 } else { 0.02 })
        .collect();
    let holdings = (0..8)
        .map(|i| Holding {
            held_at: None,
            kind: Kind::EquityFund,
            weight: 1.0,
            growth: 1.0 + f64::from(i) * 0.001,
        })
        .collect();
    let inputs = GoalInputs {
        horizon_years: 25.0,
        seed_text: "speed",
        capital: Some(1e6),
        target_amount: Some(5e7),
        target_return_pct: Some(12.0),
        return_ceiling_pct: Some(10.0),
        monthly_sip: Some(1e4),
        step_up_pct: Some(5.0),
        inflation_pct: Some(4.0),
        target_in_todays_money: false,
        after_tax: Some(AfterInputs {
            choice: TaxChoice {
                slab_pct: 30.0,
                slab_chosen: false,
                surcharge_pct: 0.0,
                exit_load_pct: 1.0,
                trading_cost_pct: 0.1,
            },
            rules: &tax::RULES,
            holdings,
        }),
    };
    let asked = Instant::now();
    let answered = goal_outcome_from(&history, &inputs).is_some_and(|o| o.after_tax.is_some());
    let took = asked.elapsed();
    println!("A 25-year what-if with eight holdings took {took:?} (limit {LIMIT:?}).");
    assert!(answered && took < LIMIT, "the what-if answer is too slow");
}
