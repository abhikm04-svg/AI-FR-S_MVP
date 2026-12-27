//! What a change in interest rates or inflation would do to the chance of a
//! goal. The same portfolio and random futures, with one thing moved.

use crate::analysis::goals::DEBT;
use crate::backtest::simulation::{self, GoalInputs};
use crate::model::{PortfolioPosition, Scenario, Scenarios};
use crate::rates;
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
    pub ten_year_pct: f64,
}

impl Base<'_> {
    /// Percent the debt holdings' prices fall per point of rates, as a share of
    /// the whole portfolio.
    fn debt_move(&self) -> f64 {
        let total: f64 = self.positions.iter().map(|p| p.weight_pct).sum();
        let moved = |p: &PortfolioPosition| p.weight_pct / total * assumed_duration(&p.name);
        let debt = self.positions.iter().filter(|p| p.asset_class == DEBT);
        debt.map(moved).sum()
    }

    /// The most the mix is assumed to earn with the bond yield at `ten_year_pct`.
    fn ceiling(&self, ten_year_pct: f64) -> f64 {
        let total: f64 = self.positions.iter().map(|p| p.weight_pct).sum();
        let years = self.inputs.horizon_years;
        let each = |p: &PortfolioPosition| {
            p.weight_pct / total * rates::expected_pct(&p.asset_class, Some(ten_year_pct), years)
        };
        self.positions.iter().map(each).sum()
    }

    fn run(&self, about: &str, change: f64, inputs: GoalInputs) -> Option<Scenario> {
        let outcome = simulation::goal_outcome(self.curve, &inputs)?;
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
        let mut list = Vec::new();
        for change in CHANGES {
            // A rise in rates lowers bond prices at once and then pays more.
            let kept = 1.0 - debt_move * change / 100.0;
            list.extend(self.run(
                "rates",
                change,
                GoalInputs {
                    capital: self.inputs.capital.map(|c| c * kept),
                    return_ceiling_pct: Some(self.ceiling(self.ten_year_pct + change)),
                    ..self.plain()
                },
            ));
        }
        if let Some(inflation) = self.inputs.inflation_pct {
            for change in CHANGES {
                list.extend(self.run(
                    "inflation",
                    change,
                    GoalInputs {
                        inflation_pct: Some((inflation + change).max(0.0)),
                        ..self.plain()
                    },
                ));
            }
        }
        let mut notes = vec![
            "These change one thing and keep everything else: the same holdings and the same simulated market. They are not forecasts.".to_string(),
        ];
        if debt_move > 0.0 {
            notes.push(format!(
                "When rates rise, debt funds' prices fall at once and they earn more afterwards. Here each point moves the whole portfolio's value by about {debt_move:.1}%, from a price sensitivity assumed for each debt fund by its type, not measured. The higher earnings count only where the past returns were above the assumed limit."
            ));
        } else {
            notes.push(
                "This portfolio holds no debt, so a change in rates alone does not move it here."
                    .to_string(),
            );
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
            ten_year_pct: 7.0,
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
