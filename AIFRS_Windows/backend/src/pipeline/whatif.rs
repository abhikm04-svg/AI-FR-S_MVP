//! "What if?" answered from a finished analysis: the same holdings, saved monthly
//! returns and random paths, with other amounts, years or risk level. Nothing is
//! downloaded and nothing about the analysis is changed.

use crate::analysis::goals::{self, CASH, DEBT, EQUITY, GOLD};
use crate::analysis::scoring::g;
use crate::analysis::selection;
use crate::backtest::simulation::{
    self, AfterInputs, GoalInputs, Holding, MAX_HORIZON_YEARS, monthly_returns,
};
use crate::backtest::tax::{self, Kind};
use crate::model::{
    BacktestSummary, GoalAssessment, GoalOutcome, Mix, PortfolioPosition, Risk, UserPrefs,
};
use crate::pipeline::analyst::RISK_SLABS;
use crate::rates;
use crate::series::Series;
use serde::{Deserialize, Serialize};

const MONTHS_BETWEEN_REBALANCES: usize = 12;
const CAPITAL_MAX: f64 = 1e11;
const SIP_MAX: f64 = 1e9;

/// What an analysis saves so that later questions need no download.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Saved {
    /// Draws the same random paths as the report.
    pub seed: String,
    /// The portfolio's monthly returns, as the report simulated them.
    pub returns: Vec<f64>,
    pub return_ceiling_pct: f64,
    /// The bond yield debt's assumed return was worked from; absent in analyses
    /// made before rates were kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ten_year_pct: Option<f64>,
    pub holdings: Vec<SavedHolding>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedHolding {
    pub ticker: String,
    pub asset_class: String,
    pub instrument_type: String,
    pub weight: f64,
    /// Its average monthly growth, as the report's replay used it.
    pub growth: f64,
    pub returns: Vec<f64>,
}

/// The values the sliders hold.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Values {
    pub capital: Option<f64>,
    pub monthly_sip: Option<f64>,
    pub step_up_pct: Option<f64>,
    pub horizon_years: f64,
    pub risk: String,
}

/// Where the sliders start, and what cannot be moved.
#[derive(Debug, Serialize)]
pub struct Start {
    pub values: Values,
    pub risk_levels: Vec<String>,
    /// Why the risk level cannot be changed here; none when it can.
    pub risk_unavailable: Option<String>,
    /// What is approximate or missing for this analysis.
    pub notes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Answer {
    pub goal_outcome: Option<GoalOutcome>,
    /// Percent in each asset class.
    pub mix: Mix,
    pub notes: Vec<String>,
}

/// The parts of a finished analysis a question is answered from.
pub struct Analysis<'a> {
    pub prefs: &'a UserPrefs,
    pub assessment: &'a GoalAssessment,
    pub positions: &'a [PortfolioPosition],
    pub backtest: &'a BacktestSummary,
    /// None for analyses made before monthly returns were saved.
    pub saved: Option<&'a Saved>,
    pub id: &'a str,
}

const NOT_SAVED: &str = "This analysis was made before monthly returns were saved, so the risk level cannot be changed and moved sliders give close rather than exact figures. Run a new analysis for exact ones.";
const NOT_SAVED_TAX: &str =
    "Results after tax and costs cannot be recomputed for this older analysis.";

fn level(name: &str) -> Option<usize> {
    RISK_SLABS.iter().position(|slab| slab.0 == name)
}

impl Analysis<'_> {
    fn risk(&self) -> &str {
        match &self.prefs.risk {
            Risk::One(name) | Risk::Range(_, name) => name,
        }
    }

    fn values(&self) -> Values {
        Values {
            capital: self.prefs.capital,
            monthly_sip: self.prefs.monthly_sip,
            step_up_pct: self.prefs.step_up_pct,
            horizon_years: self.assessment.horizon_years,
            risk: self.risk().into(),
        }
    }

    fn risk_unavailable(&self) -> Option<String> {
        let Some(saved) = self.saved else {
            return Some(NOT_SAVED.into());
        };
        (!movable(&saved.holdings)).then(|| {
            "This portfolio has nothing to move money between without new holdings. Run a full analysis to try another risk level."
                .into()
        })
    }

    /// The monthly returns the report's simulation used, the most they are
    /// assumed to compound to, and what seeds its futures.
    pub fn basis(&self) -> (Vec<f64>, f64, String) {
        match self.saved {
            Some(saved) => (
                saved.returns.clone(),
                saved.return_ceiling_pct,
                saved.seed.clone(),
            ),
            None => (self.stored_returns(), self.stored_ceiling(), self.id.into()),
        }
    }

    /// The stored curve is rounded month ends after the first day.
    fn stored_returns(&self) -> Vec<f64> {
        let points: Vec<f64> = self.backtest.curve.iter().map(|p| p.portfolio).collect();
        points
            .windows(2)
            .skip(1)
            .map(|w| w[1] / w[0] - 1.0)
            .collect()
    }

    fn stored_ceiling(&self) -> f64 {
        let total: f64 = self.positions.iter().map(|p| p.weight_pct).sum();
        self.positions
            .iter()
            .map(|p| p.weight_pct / total * goals::long_run_return_pct(&p.asset_class))
            .sum()
    }

    pub fn start(&self) -> Start {
        Start {
            values: self.values(),
            risk_levels: RISK_SLABS.iter().map(|slab| slab.0.into()).collect(),
            risk_unavailable: self.risk_unavailable(),
            notes: if self.saved.is_none() {
                vec![NOT_SAVED.into()]
            } else {
                Vec::new()
            },
        }
    }

    /// Answers one question. CPU-bound.
    pub fn answer(&self, values: &Values) -> Result<Answer, String> {
        check(values)?;
        let prefs = self.prefs;
        let mut notes = Vec::new();
        let unchanged = *values == self.values();
        let mut moved = false;
        let (returns, ceiling, holdings, mix) = match self.saved {
            Some(saved) => {
                let goal = goals::resolve_goal(prefs);
                let years = self.assessment.horizon_years;
                let goal_equity = goal.profile.ideal_mix(years).get(EQUITY).copied();
                let weights = weights_at(
                    &saved.holdings,
                    self.risk(),
                    &values.risk,
                    goal_equity.unwrap_or(0.0),
                    years,
                );
                let as_saved = weights
                    .iter()
                    .zip(&saved.holdings)
                    .all(|(w, h)| *w == h.weight);
                moved = !as_saved;
                let total: f64 = weights.iter().sum();
                let mut mix = Mix::new();
                for (weight, holding) in weights.iter().zip(&saved.holdings) {
                    *mix.entry(holding.asset_class.clone()).or_insert(0.0) +=
                        100.0 * weight / total;
                }
                // Debt's assumed return depends on how long the money stays.
                let same_time = saved.ten_year_pct.is_none()
                    || values.horizon_years == self.assessment.horizon_years;
                let ceiling = if as_saved && same_time {
                    saved.return_ceiling_pct
                } else {
                    let years = values.horizon_years;
                    mix.iter()
                        .map(|(class, pct)| {
                            pct * rates::expected_pct(class, saved.ten_year_pct, years) / 100.0
                        })
                        .sum()
                };
                let returns = if as_saved {
                    saved.returns.clone()
                } else {
                    rebalanced_returns(&saved.holdings, &weights)
                };
                let holdings: Vec<Holding> = saved
                    .holdings
                    .iter()
                    .zip(&weights)
                    .map(|(h, &weight)| Holding {
                        held_at: None,
                        kind: Kind::of(&h.asset_class, &h.instrument_type, &h.ticker),
                        weight,
                        growth: h.growth,
                    })
                    .collect();
                (returns, ceiling, Some(holdings), mix)
            }
            None => {
                let mut mix = Mix::new();
                let total: f64 = self.positions.iter().map(|p| p.weight_pct).sum();
                for p in self.positions {
                    let share = p.weight_pct / total;
                    *mix.entry(p.asset_class.clone()).or_insert(0.0) += 100.0 * share;
                }
                notes.push(NOT_SAVED.into());
                if prefs.tax.is_some() && !unchanged {
                    notes.push(NOT_SAVED_TAX.into());
                }
                (self.stored_returns(), self.stored_ceiling(), None, mix)
            }
        };
        if values.risk != self.risk() {
            notes.push(
                if !moved {
                    "This level keeps the same mix: the equity in it is as much as both the level and your goal allow."
                } else if level(&values.risk) > level(self.risk()) {
                    "A higher level moves money into equity, up to that level's limit and your goal's. A full analysis may choose other holdings and company sizes."
                } else {
                    "A lower level holds no more equity than its limit, from the same holdings. A full analysis may choose other holdings and company sizes."
                }
                .into(),
            );
        }
        if !unchanged && holdings_cash(self.positions) {
            notes.push(
                "Part of the money was left not invested because of this analysis's own figures; a full analysis of yours may choose differently."
                    .into(),
            );
        }
        if values.horizon_years != self.assessment.horizon_years {
            notes.push(format!(
                "Same holdings and mix as for {} years. A full analysis for {} years may choose others.",
                g(self.assessment.horizon_years),
                g(values.horizon_years)
            ));
        }

        if values.horizon_years > MAX_HORIZON_YEARS {
            notes.push(format!(
                "Simulations run for at most {} years, so these figures are for {} years.",
                g(MAX_HORIZON_YEARS),
                g(MAX_HORIZON_YEARS)
            ));
        }

        // With nothing saved, the report's own figures are the exact ones.
        let goal_outcome = if self.saved.is_none() && unchanged {
            self.backtest.goal_outcome.clone()
        } else {
            let after_tax = prefs
                .tax
                .zip(holdings)
                .map(|(choice, holdings)| AfterInputs {
                    choice,
                    rules: &tax::RULES,
                    holdings,
                });
            simulation::goal_outcome_from(
                &returns,
                &GoalInputs {
                    horizon_years: values.horizon_years,
                    seed_text: self.saved.map_or(self.id, |s| &s.seed),
                    capital: values.capital,
                    target_amount: prefs.target_amount,
                    target_return_pct: goals::target_return_pct(&prefs.target_return),
                    return_ceiling_pct: Some(ceiling),
                    monthly_sip: values.monthly_sip,
                    step_up_pct: values.step_up_pct,
                    inflation_pct: prefs.inflation_pct,
                    target_in_todays_money: prefs.target_in_todays_money,
                    after_tax,
                },
            )
        };
        Ok(Answer {
            goal_outcome,
            mix,
            notes,
        })
    }
}

fn holdings_cash(positions: &[PortfolioPosition]) -> bool {
    positions.iter().any(|p| p.asset_class == CASH)
}

/// Whether there is equity and somewhere safer to move it.
fn movable(holdings: &[SavedHolding]) -> bool {
    let holds = |class: &str| holdings.iter().any(|h| h.asset_class == class);
    holds(EQUITY) && (holds(DEBT) || holds(GOLD) || holds(CASH))
}

/// The weights at risk level `to` of an analysis made at `from`; debt (else what was
/// left not invested, else gold) takes
/// or gives the difference. A lower level only cuts equity to its limit: what the analysis
/// holds past the goal's share, for want of another class, it would still hold. A higher
/// one adds equity up to its limit and the goal's share.
fn weights_at(
    holdings: &[SavedHolding],
    from: &str,
    to: &str,
    goal_equity: f64,
    years: f64,
) -> Vec<f64> {
    let mut weights: Vec<f64> = holdings.iter().map(|h| h.weight).collect();
    let (Some(before), Some(after)) = (level(from), level(to)) else {
        return weights;
    };
    if before == after || !movable(holdings) {
        return weights;
    }
    let into = [DEBT, CASH]
        .into_iter()
        .find(|class| holdings.iter().any(|h| h.asset_class == *class))
        .unwrap_or(GOLD);
    let of = |class: &str| {
        holdings
            .iter()
            .filter(|h| h.asset_class == class)
            .map(|h| h.weight)
            .sum::<f64>()
    };
    let total: f64 = weights.iter().sum();
    let (equity, other) = (of(EQUITY), of(into));
    let limit = selection::equity_limit_pct(years, to);
    let wanted = total * limit.min(goal_equity) / 100.0;
    let held = if after < before {
        equity.min(total * limit / 100.0)
    } else {
        wanted.max(equity).min(equity + other)
    };
    if (held - equity).abs() < 1e-9 {
        return weights;
    }
    let kept = held / equity;
    let grown = (other + equity - held) / other;
    for (weight, holding) in weights.iter_mut().zip(holdings) {
        if holding.asset_class == EQUITY {
            *weight *= kept;
        } else if holding.asset_class == into {
            *weight *= grown;
        }
    }
    weights
}

/// The limits of each slider.
fn check(values: &Values) -> Result<(), String> {
    let within = |v: Option<f64>, max: f64| v.is_none_or(|v| (0.0..=max).contains(&v));
    if !within(values.capital, CAPITAL_MAX) {
        return Err("The starting amount is out of range.".into());
    }
    if !within(values.monthly_sip, SIP_MAX) || values.monthly_sip.is_some_and(|v| v.fract() != 0.0)
    {
        return Err("The monthly amount must be whole rupees, within range.".into());
    }
    if !within(values.step_up_pct, 50.0) {
        return Err("The yearly step-up must be between 0 and 50 per cent.".into());
    }
    if !(0.5..=50.0).contains(&values.horizon_years) {
        return Err("The years must be between 0.5 and 50.".into());
    }
    if level(&values.risk).is_none() {
        return Err("That risk level is not one of the choices.".into());
    }
    Ok(())
}

/// Monthly returns of holding `weights`, reset to them every twelve months.
fn rebalanced_returns(holdings: &[SavedHolding], weights: &[f64]) -> Vec<f64> {
    let total: f64 = weights.iter().sum();
    let months = holdings.iter().map(|h| h.returns.len()).min().unwrap_or(0);
    let mut values: Vec<f64> = Vec::new();
    let mut returns = Vec::with_capacity(months);
    for month in 0..months {
        if month % MONTHS_BETWEEN_REBALANCES == 0 {
            values = weights.iter().map(|w| w / total).collect();
        }
        let before: f64 = values.iter().sum();
        for (value, holding) in values.iter_mut().zip(holdings) {
            *value *= 1.0 + holding.returns[month];
        }
        returns.push(values.iter().sum::<f64>() / before - 1.0);
    }
    returns
}

/// What to save from the histories the backtest used: each holding's month ends
/// over the dates they share, and the portfolio's own.
pub fn save(
    seed: &str,
    curve: &Series,
    holdings: Vec<(&PortfolioPosition, Holding, Series)>,
    return_ceiling_pct: f64,
    ten_year_pct: Option<f64>,
) -> Saved {
    Saved {
        seed: seed.into(),
        returns: monthly_returns(curve),
        return_ceiling_pct,
        ten_year_pct,
        holdings: holdings
            .into_iter()
            .map(|(position, holding, series)| SavedHolding {
                ticker: position.ticker.clone(),
                asset_class: position.asset_class.clone(),
                instrument_type: position.instrument_type.clone(),
                weight: holding.weight,
                growth: holding.growth,
                returns: monthly_returns(&series),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holding(asset_class: &str, weight: f64, returns: Vec<f64>) -> SavedHolding {
        SavedHolding {
            ticker: "1".into(),
            asset_class: asset_class.into(),
            instrument_type: "Mutual Funds/ETFs".into(),
            weight,
            growth: 1.0,
            returns,
        }
    }

    #[test]
    fn a_mix_is_reset_to_its_weights_every_twelve_months() {
        // One holding doubles in months 1 and 13, the other never moves.
        let mut first = vec![0.0; 13];
        (first[0], first[12]) = (1.0, 1.0);
        let holdings = [
            holding(EQUITY, 1.0, first),
            holding(DEBT, 1.0, vec![0.0; 14]),
        ];
        let returns = rebalanced_returns(&holdings, &[0.5, 0.5]);
        // Half doubles: 50% up. Reset to halves a year later, the same again.
        assert_eq!(returns.len(), 13);
        assert!((returns[0] - 0.5).abs() < 1e-12);
        assert!((returns[12] - 0.5).abs() < 1e-12);
        assert!(returns[1..12].iter().all(|r| *r == 0.0));
    }

    #[test]
    fn a_risk_level_moves_equity_to_its_limit_and_no_past_the_goal() {
        let of = |classes: [&str; 2]| classes.map(|c| holding(c, 50.0, Vec::new()));
        // A goal that would hold 85% equity, analysed at Conservative's 40 and held at 50.
        let at = |classes, from, to| weights_at(&of(classes), from, to, 85.0, 12.0);
        assert_eq!(at([EQUITY, DEBT], "Moderate", "Conservative"), [40.0, 60.0]);
        assert_eq!(
            at([EQUITY, DEBT], "Moderate", "Ultra Conservative"),
            [20.0, 80.0]
        );
        assert_eq!(at([EQUITY, GOLD], "Moderate", "Conservative"), [40.0, 60.0]);
        // Up: to the level's limit, then no further than the goal's own share.
        assert_eq!(at([EQUITY, DEBT], "Conservative", "Moderate"), [75.0, 25.0]);
        assert_eq!(
            at([EQUITY, DEBT], "Moderate", "Very Aggressive"),
            [85.0, 15.0]
        );
        assert_eq!(at([EQUITY, DEBT], "Moderate", "Unheard of"), [50.0, 50.0]);
        // A step that stays above what is held changes nothing.
        assert_eq!(at([EQUITY, DEBT], "Aggressive", "Moderate"), [50.0, 50.0]);
        for stuck in [[EQUITY, EQUITY], [DEBT, GOLD]] {
            assert!(!movable(&of(stuck)));
            assert_eq!(at(stuck, "Aggressive", "Conservative"), [50.0, 50.0]);
        }
    }
}
