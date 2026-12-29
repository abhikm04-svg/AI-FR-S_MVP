//! Goal profiles: the one table that turns "what are you saving for, and when do you
//! need it" into portfolio rules. A port of `backend/analysis/goals.py`.
//!
//! These are reasoned defaults (a shorter horizon or a hard deadline means more debt
//! and tighter limits), not validated financial advice. A goal can only tighten what
//! the person's stated risk band allows, never loosen it.

use crate::model::{Mix, UserPrefs};
use std::collections::BTreeMap;

pub const EQUITY: &str = "equity";
pub const DEBT: &str = "debt";
pub const GOLD: &str = "gold";
/// Money left not invested. It earns nothing.
pub const CASH: &str = "cash";

const INF: f64 = f64::INFINITY;

/// Most a year each asset class is assumed to earn over the long run (nominal INR,
/// %). Judgement calls, not forecasts: they stop the goal simulation from replaying
/// a few strong years over decades.
pub const LONG_RUN_EQUITY_PCT: f64 = 11.0;
pub const LONG_RUN_DEBT_PCT: f64 = 6.5;
pub const LONG_RUN_GOLD_PCT: f64 = 8.0;

pub fn long_run_return_pct(asset_class: &str) -> f64 {
    match asset_class {
        DEBT => LONG_RUN_DEBT_PCT,
        GOLD => LONG_RUN_GOLD_PCT,
        CASH => 0.0,
        _ => LONG_RUN_EQUITY_PCT,
    }
}

#[derive(Debug)]
pub struct GoalProfile {
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    /// (up to N years, [equity %, debt %, gold %]); the first row that covers the horizon.
    pub glidepath: &'static [(f64, [f64; 3])],
    /// (up to N years, annualised volatility % ceiling for any single holding)
    pub volatility_caps: &'static [(f64, f64)],
    /// (up to N years, worst acceptable peak-to-trough fall %, negative)
    pub drawdown_limits: &'static [(f64, f64)],
    pub min_history_years: f64,
    /// Score blend: fully defensive at or below `defensive_until`, reaching `max_tilt`
    /// of the growth weights at `growth_by` years; `base_tilt` is the floor.
    pub defensive_until: f64,
    pub growth_by: f64,
    pub base_tilt: f64,
    pub max_tilt: f64,
    /// Past `LONG_HORIZON_YEARS` a holding needs a longer record.
    pub long_horizon_min_history_years: f64,
    /// Income goals blend toward steady-return weights instead.
    pub stability_style: bool,
}

pub const PROFILES: [GoalProfile; 6] = [
    GoalProfile {
        key: "emergency_fund",
        label: "Emergency fund",
        hint: "Money you may need at short notice",
        glidepath: &[(INF, [0.0, 100.0, 0.0])],
        volatility_caps: &[(INF, 3.0)],
        drawdown_limits: &[(INF, -3.0)],
        min_history_years: 1.0,
        defensive_until: INF,
        growth_by: INF,
        base_tilt: 0.0,
        max_tilt: 0.0,
        long_horizon_min_history_years: 1.0,
        stability_style: false,
    },
    GoalProfile {
        key: "home_purchase",
        label: "Buying a home",
        hint: "A fixed purchase date; protect the down payment",
        glidepath: &[
            (3.0, [10.0, 85.0, 5.0]),
            (5.0, [30.0, 65.0, 5.0]),
            (7.0, [40.0, 50.0, 10.0]),
            (INF, [50.0, 40.0, 10.0]),
        ],
        volatility_caps: &[(3.0, 10.0), (5.0, 15.0), (7.0, 20.0), (INF, 30.0)],
        drawdown_limits: &[(3.0, -12.0), (5.0, -20.0), (7.0, -30.0), (INF, -40.0)],
        min_history_years: 3.0,
        defensive_until: 3.0,
        growth_by: 11.0,
        base_tilt: 0.0,
        max_tilt: 0.6,
        long_horizon_min_history_years: 5.0,
        stability_style: false,
    },
    GoalProfile {
        key: "child_education",
        label: "Child's education",
        hint: "A fixed future bill; de-risk as fees come due",
        glidepath: &[
            (3.0, [15.0, 80.0, 5.0]),
            (6.0, [35.0, 60.0, 5.0]),
            (10.0, [55.0, 40.0, 5.0]),
            (15.0, [70.0, 25.0, 5.0]),
            (INF, [75.0, 20.0, 5.0]),
        ],
        volatility_caps: &[(3.0, 10.0), (6.0, 16.0), (10.0, 25.0), (INF, 40.0)],
        drawdown_limits: &[(3.0, -12.0), (6.0, -22.0), (10.0, -35.0), (INF, -50.0)],
        min_history_years: 3.0,
        defensive_until: 3.0,
        growth_by: 13.0,
        base_tilt: 0.0,
        max_tilt: 0.85,
        long_horizon_min_history_years: 5.0,
        stability_style: false,
    },
    GoalProfile {
        key: "retirement",
        label: "Retirement",
        hint: "Long accumulation, equity-led while decades remain",
        glidepath: &[
            (5.0, [30.0, 60.0, 10.0]),
            (10.0, [50.0, 40.0, 10.0]),
            (15.0, [65.0, 25.0, 10.0]),
            (INF, [75.0, 15.0, 10.0]),
        ],
        volatility_caps: &[(5.0, 14.0), (10.0, 22.0), (15.0, 32.0), (INF, 45.0)],
        drawdown_limits: &[(5.0, -22.0), (10.0, -35.0), (15.0, -45.0), (INF, -55.0)],
        min_history_years: 3.0,
        defensive_until: 3.0,
        growth_by: 15.0,
        base_tilt: 0.25,
        max_tilt: 1.0,
        long_horizon_min_history_years: 5.0,
        stability_style: false,
    },
    GoalProfile {
        key: "wealth_creation",
        label: "Wealth creation",
        hint: "No deadline; long-run growth",
        glidepath: &[
            (3.0, [40.0, 50.0, 10.0]),
            (5.0, [60.0, 30.0, 10.0]),
            (10.0, [75.0, 15.0, 10.0]),
            (INF, [85.0, 5.0, 10.0]),
        ],
        volatility_caps: &[(3.0, 18.0), (5.0, 28.0), (INF, 1000.0)],
        drawdown_limits: &[(3.0, -25.0), (5.0, -35.0), (INF, -60.0)],
        min_history_years: 3.0,
        defensive_until: 1.0,
        growth_by: 8.0,
        base_tilt: 0.4,
        max_tilt: 1.0,
        long_horizon_min_history_years: 5.0,
        stability_style: false,
    },
    GoalProfile {
        key: "regular_income",
        label: "Regular income",
        hint: "Steady, low-drama returns to draw from",
        glidepath: &[(3.0, [15.0, 80.0, 5.0]), (INF, [25.0, 70.0, 5.0])],
        volatility_caps: &[(3.0, 10.0), (INF, 14.0)],
        drawdown_limits: &[(3.0, -10.0), (INF, -15.0)],
        min_history_years: 3.0,
        defensive_until: 0.0,
        growth_by: 1.0,
        base_tilt: 1.0,
        max_tilt: 1.0,
        long_horizon_min_history_years: 5.0,
        stability_style: true,
    },
];

const DEFAULT_GOAL: &str = "wealth_creation";

pub fn profile(key: &str) -> Option<&'static GoalProfile> {
    PROFILES.iter().find(|p| p.key == key)
}

/// Percentile-score weights over the backtest metrics; each set sums to 1.
const DEFENSIVE_WEIGHTS: [(&str, f64); 6] = [
    ("max_drawdown_pct", 0.25),
    ("sortino_ratio", 0.20),
    ("vol_hist_pct", 0.20),
    ("worst_rolling_1y_pct", 0.15),
    ("rolling_1y_positive_pct", 0.15),
    ("cagr_pct", 0.05),
];
const GROWTH_WEIGHTS: [(&str, f64); 6] = [
    ("cagr_pct", 0.30),
    ("sharpe_hist", 0.20),
    ("sortino_ratio", 0.15),
    ("calmar_ratio", 0.10),
    ("rolling_1y_positive_pct", 0.15),
    ("max_drawdown_pct", 0.10),
];
const STABILITY_WEIGHTS: [(&str, f64); 5] = [
    ("rolling_1y_positive_pct", 0.25),
    ("vol_hist_pct", 0.20),
    ("max_drawdown_pct", 0.20),
    ("sortino_ratio", 0.15),
    ("cagr_pct", 0.20),
];

const KEYWORDS: [(&str, &[&str]); 5] = [
    (
        "emergency_fund",
        &["emergency", "rainy", "contingency", "buffer"],
    ),
    ("retirement", &["retire", "pension", "golden years"]),
    (
        "home_purchase",
        &[
            "house",
            "home",
            "flat",
            "apartment",
            "property",
            "down payment",
            "real estate",
        ],
    ),
    (
        "child_education",
        &[
            "child",
            "kid",
            "education",
            "college",
            "school",
            "tuition",
            "study",
            "university",
        ],
    ),
    (
        "regular_income",
        &[
            "income",
            "dividend",
            "monthly payout",
            "passive",
            "withdraw",
        ],
    ),
];

#[derive(Clone, Copy)]
pub struct ResolvedGoal {
    pub profile: &'static GoalProfile,
    pub horizon_years: f64,
}

pub fn classify_goal_text(text: &str) -> &'static str {
    let lowered = text.to_lowercase();
    KEYWORDS
        .iter()
        .find(|(_, words)| words.iter().any(|w| lowered.contains(w)))
        .map_or(DEFAULT_GOAL, |(key, _)| key)
}

/// The first number written in `text` ("12", "30+", "about 4.5 years").
fn first_number(text: &str) -> Option<f64> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let rest = &text[start..];
    let mut end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if let Some(fraction) = rest[end..].strip_prefix('.') {
        let digits = fraction
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(fraction.len());
        if digits > 0 {
            end += 1 + digits;
        }
    }
    rest[..end].parse().ok()
}

pub fn legacy_horizon_years(label: &str) -> f64 {
    match label.trim().to_lowercase().as_str() {
        "short term (<1 yr)" => 1.0,
        "medium term (3-5 yrs)" => 4.0,
        "long term (5+ yrs)" => 7.0,
        _ => first_number(label).unwrap_or(5.0),
    }
}

/// The stated goal type and horizon win; free-text goals fall back to keywords.
pub fn resolve_goal(prefs: &UserPrefs) -> ResolvedGoal {
    let chosen = prefs
        .goal_type
        .as_deref()
        .and_then(profile)
        .or_else(|| profile(classify_goal_text(&prefs.goal)))
        .expect("the default goal has a profile");
    let years = prefs
        .horizon_years
        .filter(|y| *y != 0.0)
        .unwrap_or_else(|| legacy_horizon_years(&prefs.horizon));
    ResolvedGoal {
        profile: chosen,
        horizon_years: years,
    }
}

fn lookup<T: Copy>(table: &[(f64, T)], years: f64) -> T {
    table
        .iter()
        .find(|(max_years, _)| years <= *max_years)
        .unwrap_or_else(|| table.last().expect("tables are not empty"))
        .1
}

pub const LONG_HORIZON_YEARS: f64 = 7.0;

/// The score weights for something held for safety, whatever the goal.
pub fn defensive_weights() -> BTreeMap<String, f64> {
    DEFENSIVE_WEIGHTS
        .iter()
        .map(|(key, weight)| ((*key).to_string(), *weight))
        .collect()
}

impl GoalProfile {
    pub fn ideal_mix(&self, years: f64) -> Mix {
        let [equity, debt, gold] = lookup(self.glidepath, years);
        Mix::from([
            (EQUITY.into(), equity),
            (DEBT.into(), debt),
            (GOLD.into(), gold),
        ])
    }

    pub fn min_history_years(&self, years: f64) -> f64 {
        if years > LONG_HORIZON_YEARS {
            self.min_history_years
                .max(self.long_horizon_min_history_years)
        } else {
            self.min_history_years
        }
    }

    pub fn volatility_cap_pct(&self, years: f64) -> f64 {
        lookup(self.volatility_caps, years)
    }

    pub fn drawdown_limit_pct(&self, years: f64) -> f64 {
        lookup(self.drawdown_limits, years)
    }

    pub fn growth_tilt(&self, years: f64) -> f64 {
        if self.growth_by <= self.defensive_until {
            return self.max_tilt;
        }
        let span = (years - self.defensive_until) / (self.growth_by - self.defensive_until);
        self.base_tilt + (self.max_tilt - self.base_tilt) * span.clamp(0.0, 1.0)
    }

    /// Defensive weights blended toward growth (or stability, for income goals) as
    /// the horizon lengthens. The weights sum to 1.
    pub fn score_weights(&self, years: f64) -> BTreeMap<String, f64> {
        let tilt = self.growth_tilt(years);
        let target: &[(&str, f64)] = if self.stability_style {
            &STABILITY_WEIGHTS
        } else {
            &GROWTH_WEIGHTS
        };
        let weight_in = |set: &[(&str, f64)], key: &str| {
            set.iter().find(|(k, _)| *k == key).map_or(0.0, |(_, w)| *w)
        };
        DEFENSIVE_WEIGHTS
            .iter()
            .chain(target)
            .filter_map(|(key, _)| {
                let blended = (1.0 - tilt) * weight_in(&DEFENSIVE_WEIGHTS, key)
                    + tilt * weight_in(target, key);
                (blended > 1e-9).then(|| ((*key).to_string(), crate::num::round(blended, 4)))
            })
            .collect()
    }
}

/// The form's target-return choice ("12", "30+") as a number.
pub fn target_return_pct(text: &str) -> Option<f64> {
    first_number(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_read_from_text() {
        assert_eq!(first_number("30+"), Some(30.0));
        assert_eq!(first_number("about 4.5 years"), Some(4.5));
        assert_eq!(first_number("12."), Some(12.0));
        assert_eq!(first_number("none"), None);
    }
}
