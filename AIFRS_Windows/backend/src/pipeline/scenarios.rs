//! What a change in interest rates or inflation would do to the chance of a
//! goal. The same portfolio and random futures, with one thing moved.

use crate::analysis::goals::DEBT;
use crate::backtest::simulation::{self, GoalInputs, Move, monthly_returns};
use crate::model::{PortfolioPosition, Scenario, Scenarios};
use crate::series::Series;

const CHANGES: [f64; 4] = [-2.0, -1.0, 1.0, 2.0];

/// Years a debt fund's price is taken to move for each point of rates, by what
/// its name says it holds. Assumptions: the app has no history of yields to
/// measure each fund's own.
fn assumed_duration(name: &str) -> f64 {
    let name = name.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if says(&["liquid", "overnight"]) {
        0.1
    } else if says(&["floating", "floater", "arbitrage"]) {
        // Interest that resets, or hedged shares: hardly moved by rates.
        0.25
    } else if says(&["ultra short", "low duration", "money market"]) {
        0.5
    } else if says(&["short"]) {
        2.0
    } else if says(&["gilt", "long duration", "long term", "dynamic"]) {
        7.0
    } else if says(&["medium"]) {
        4.0
    } else {
        3.0
    }
}

/// What the report's simulation was run with.
pub struct Base<'a> {
    pub curve: &'a Series,
    pub positions: &'a [PortfolioPosition],
    pub inputs: GoalInputs<'a>,
}

impl Base<'_> {
    /// Each debt holding's share of the whole portfolio, weighted by `by`.
    fn over_debt(&self, by: impl Fn(&PortfolioPosition) -> f64) -> f64 {
        let total: f64 = self.positions.iter().map(|p| p.weight_pct).sum();
        let debt = self.positions.iter().filter(|p| p.asset_class == DEBT);
        debt.map(|p| p.weight_pct / total * by(p)).sum()
    }

    /// Percent the portfolio's value falls, through its debt funds' prices, for
    /// each point rates rise.
    fn debt_move(&self) -> f64 {
        self.over_debt(|p| assumed_duration(&p.name))
    }

    fn run(&self, about: &str, change: f64, inputs: GoalInputs, moved: Move) -> Option<Scenario> {
        let returns = monthly_returns(self.curve);
        let outcome = simulation::goal_outcome_moved(&returns, &inputs, moved)?;
        Some(Scenario {
            about: about.into(),
            change_points: change,
            probability_of_target: outcome.probability_of_target,
            p50_inr: outcome.p50_inr,
            p50_today_inr: outcome.p50_today_inr,
        })
    }

    /// The inputs without the outcomes after tax, which scenarios do not give.
    fn plain(&self) -> GoalInputs<'_> {
        GoalInputs {
            after_tax: None,
            ..self.inputs
        }
    }

    /// CPU-bound.
    pub fn scenarios(&self) -> Scenarios {
        let debt_move = self.debt_move();
        let debt_share = self.over_debt(|_| 1.0);
        let mut list = Vec::new();
        for change in CHANGES {
            // A rise in rates lowers bond prices at once and then pays more.
            let moved = Move {
                price_pct: -debt_move * change,
                extra_yearly_pct: debt_share * change,
            };
            list.extend(self.run("rates", change, self.plain(), moved));
        }
        if let Some(inflation) = self.inputs.inflation_pct {
            for change in CHANGES {
                let inputs = GoalInputs {
                    inflation_pct: Some((inflation + change).max(0.0)),
                    ..self.plain()
                };
                list.extend(self.run("inflation", change, inputs, Move::default()));
            }
        }
        let mut notes = vec![
            "These change one thing and keep everything else: the same holdings, goal and simulated market. They are not forecasts.".to_string(),
        ];
        if debt_share > 0.0 {
            notes.push(format!(
                "When rates rise, debt funds' prices fall at once and they earn more in the years after. Here each point moves the whole portfolio's value by about {debt_move:.1}% once, from a price sensitivity assumed for each debt fund by its type, not measured, and changes what the portfolio earns by about {debt_share:.1} points a year."
            ));
        } else {
            notes.push(
                "This portfolio holds no debt, so a change in rates alone does not move it here."
                    .to_string(),
            );
        }
        if self.inputs.inflation_pct.is_some() && !self.inputs.target_in_todays_money {
            notes.push(
                "Your target is in rupees of the day it is due, so inflation does not change the chance of reaching it, only what that money would buy."
                    .to_string(),
            );
        }
        if self.inputs.after_tax.is_some() {
            notes.push("These chances and values are before tax and costs.".to_string());
        }
        Scenarios { list, notes }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn position(name: &str, asset_class: &str, weight_pct: f64) -> PortfolioPosition {
        PortfolioPosition {
            ticker: name.into(),
            name: name.into(),
            instrument_type: "Mutual Funds".into(),
            asset_class: asset_class.into(),
            weight_pct,
            goal_score: None,
            amount_inr: None,
            sip_inr: None,
        }
    }

    fn base<'a>(curve: &'a Series, positions: &'a [PortfolioPosition]) -> Base<'a> {
        Base {
            curve,
            positions,
            inputs: GoalInputs {
                horizon_years: 3.0,
                seed_text: "seed",
                capital: Some(100_000.0),
                target_amount: Some(115_000.0),
                target_return_pct: None,
                return_ceiling_pct: Some(7.0),
                monthly_sip: None,
                step_up_pct: None,
                inflation_pct: Some(5.0),
                target_in_todays_money: true,
                after_tax: None,
            },
        }
    }

    fn curve() -> Series {
        let points = (0..1500).map(|i| {
            let wobble = if i % 40 < 20 { 0.0 } else { 1.5 };
            let day = crate::series::from_day_number(18_000 + i);
            (day, 100.0 * 1.0003f64.powi(i as i32) + wobble)
        });
        Series::from_points(points.collect())
    }

    #[test]
    fn higher_inflation_lowers_the_chance_and_higher_rates_cost_debt_at_once() {
        let curve = curve();
        let positions = [
            position("A Gilt Fund", DEBT, 50.0),
            position("Index", "equity", 50.0),
        ];
        let base = base(&curve, &positions);
        // Half the money in a fund taken to move 7% a point.
        assert_eq!(base.debt_move(), 3.5);
        let found = base.scenarios();
        assert_eq!(found.list.len(), 8);
        let chances: Vec<f64> = found
            .list
            .iter()
            .filter(|s| s.about == "inflation")
            .map(|s| s.probability_of_target.unwrap())
            .collect();
        assert!(chances.windows(2).all(|w| w[0] >= w[1]), "{chances:?}");
        assert!(chances[0] > chances[3], "{chances:?}");
        assert!(found.notes[1].contains("3.5%"), "{:?}", found.notes);
    }

    #[test]
    fn a_return_target_keeps_its_chance_whatever_inflation_is() {
        use crate::backtest::simulation::goal_outcome;
        let curve = curve();
        let positions = [position("Index", "equity", 100.0)];
        let mut base = base(&curve, &positions);
        base.inputs.target_amount = None;
        base.inputs.target_return_pct = Some(7.0);
        base.inputs.target_in_todays_money = false;
        let own = goal_outcome(base.curve, &base.plain())
            .unwrap()
            .probability_of_target
            .unwrap();
        assert!(own > 0.0, "a chance of nothing would prove nothing");
        for chance in chances(&base.scenarios(), "inflation") {
            assert_eq!(chance, own);
        }
    }

    fn chances(found: &Scenarios, about: &str) -> Vec<f64> {
        let of = found.list.iter().filter(|s| s.about == about);
        of.map(|s| s.probability_of_target.unwrap()).collect()
    }

    /// A fund that earns the same every month, so each future is the same.
    fn steady(monthly: f64) -> Series {
        let points = (0..1500).map(|i| {
            let day = crate::series::from_day_number(18_000 + i);
            (day, 100.0 * (1.0 + monthly).powf(i as f64 * 12.0 / 365.25))
        });
        Series::from_points(points.collect())
    }

    #[test]
    fn a_change_in_rates_moves_the_price_once_and_the_earnings_after() {
        let curve = steady(0.005);
        let positions = [position("A Gilt Fund", DEBT, 100.0)];
        let mut base = base(&curve, &positions);
        base.inputs.return_ceiling_pct = None;
        base.inputs.target_in_todays_money = false;
        let now = simulation::goal_outcome(&curve, &base.inputs).unwrap();
        let typical = now.p50_inr.unwrap();
        let found = base.scenarios();
        // 2 points higher: 14% off at once, then 2 points a year more for 3 years.
        let higher = found.list[3].p50_inr.unwrap();
        let expected = typical * 0.86 * 1.02f64.powi(3);
        assert!(
            (higher / expected - 1.0).abs() < 1e-3,
            "{higher} {expected}"
        );
        let lower = found.list[0].p50_inr.unwrap();
        let expected = typical * 1.14 * 0.98f64.powi(3);
        assert!((lower / expected - 1.0).abs() < 1e-3, "{lower} {expected}");
    }

    #[test]
    fn one_goal_stated_two_ways_gets_the_same_chances() {
        let curve = curve();
        let positions = [position("A Gilt Fund", DEBT, 100.0)];
        for (capital, sip) in [
            (Some(100_000.0), None),
            (Some(100_000.0), Some(1_000.0)),
            (None, None),
        ] {
            let mut asked = base(&curve, &positions);
            asked.inputs.capital = capital;
            asked.inputs.monthly_sip = sip;
            asked.inputs.target_in_todays_money = false;
            asked.inputs.target_amount = None;
            asked.inputs.target_return_pct = Some(6.0);
            let found = chances(&asked.scenarios(), "rates");
            // Without any money the price fall still counts.
            assert!(found[0] != found[3], "{found:?}");
            if let Some(money) = capital {
                let outcome = simulation::goal_outcome(&curve, &asked.inputs).unwrap();
                let mut typed = base(&curve, &positions);
                typed.inputs.capital = Some(money);
                typed.inputs.monthly_sip = sip;
                typed.inputs.target_in_todays_money = false;
                typed.inputs.target_amount = outcome.target_inr;
                let same = chances(&typed.scenarios(), "rates");
                for (a, b) in found.iter().zip(&same) {
                    assert!((a - b).abs() < 0.002, "{found:?} {same:?}");
                }
            }
        }
    }

    #[test]
    fn without_debt_or_an_inflation_figure_it_says_so() {
        let curve = curve();
        let positions = [position("Index", "equity", 100.0)];
        let mut base = base(&curve, &positions);
        base.inputs.inflation_pct = None;
        base.inputs.target_in_todays_money = false;
        let found = base.scenarios();
        assert_eq!(found.list.len(), 4);
        assert!(found.notes[1].contains("holds no debt"));
    }

    #[test]
    fn duration_is_assumed_from_the_kind_of_fund() {
        for (name, years) in [
            ("X Liquid Fund", 0.1),
            ("X Floating Rate Fund", 0.25),
            ("X Floater Fund", 0.25),
            ("X Arbitrage Fund", 0.25),
            ("X Low Duration Fund", 0.5),
            ("X Short Term Debt", 2.0),
            ("X Gilt Fund", 7.0),
            ("X Medium Duration", 4.0),
            ("X Corporate Bond Fund", 3.0),
        ] {
            assert_eq!(assumed_duration(name), years, "{name}");
        }
    }
}
