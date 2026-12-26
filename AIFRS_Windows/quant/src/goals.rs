//! Goal profiles: the one table that turns "what are you saving for, and when do you need
//! it" into portfolio rules. These are reasoned defaults, not validated financial advice.
//! A goal can only tighten what the investor's risk band allows, never loosen it.

use crate::models::{AssetClass, Mix, UserPrefs};
use crate::pyfmt;
use regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

const INF: f64 = f64::INFINITY;

/// Most a year each asset class is assumed to earn over the long run (nominal INR, %).
/// Judgement calls, not forecasts: they stop the simulation from compounding a few strong
/// years over decades.
pub fn long_run_return_pct(class: AssetClass) -> f64 {
    match class {
        AssetClass::Equity => 11.0,
        AssetClass::Debt => 6.5,
        AssetClass::Gold => 8.0,
    }
}

/// Rows of (up to N years, value); the first whose bound covers the horizon applies.
type Steps<T> = &'static [(f64, T)];

#[derive(Debug)]
pub struct GoalProfile {
    pub key: &'static str,
    pub label: &'static str,
    pub summary: &'static str,
    /// Equity, debt and gold percentages.
    glidepath: Steps<[f64; 3]>,
    /// Annualised volatility ceiling for any single holding, %.
    volatility_caps: Steps<f64>,
    /// Worst acceptable peak-to-trough fall, % (negative).
    drawdown_limits: Steps<f64>,
    min_history_years: f64,
    long_horizon_min_history_years: f64,
    /// Fully defensive up to `defensive_until` years, `max_tilt` of the growth weights from
    /// `growth_by` years, `base_tilt` at least.
    defensive_until: f64,
    growth_by: f64,
    base_tilt: f64,
    max_tilt: f64,
    /// Income goals blend toward steady-return weights instead of growth.
    stability_style: bool,
}

pub static GOAL_PROFILES: [GoalProfile; 6] = [
    GoalProfile {
        key: "emergency_fund",
        label: "Emergency fund",
        summary: "Money you must be able to reach at full value on short notice: liquid debt, no equity.",
        glidepath: &[(INF, [0.0, 100.0, 0.0])],
        volatility_caps: &[(INF, 3.0)],
        drawdown_limits: &[(INF, -3.0)],
        min_history_years: 1.0,
        long_horizon_min_history_years: 1.0,
        defensive_until: INF,
        growth_by: INF,
        base_tilt: 0.0,
        max_tilt: 0.0,
        stability_style: false,
    },
    GoalProfile {
        key: "home_purchase",
        label: "Buying a home",
        summary: "A fixed purchase date: protect the down payment as the date nears.",
        glidepath: &[
            (3.0, [10.0, 85.0, 5.0]),
            (5.0, [30.0, 65.0, 5.0]),
            (7.0, [40.0, 50.0, 10.0]),
            (INF, [50.0, 40.0, 10.0]),
        ],
        volatility_caps: &[(3.0, 10.0), (5.0, 15.0), (7.0, 20.0), (INF, 30.0)],
        drawdown_limits: &[(3.0, -12.0), (5.0, -20.0), (7.0, -30.0), (INF, -40.0)],
        min_history_years: 3.0,
        long_horizon_min_history_years: 5.0,
        defensive_until: 3.0,
        growth_by: 11.0,
        base_tilt: 0.0,
        max_tilt: 0.6,
        stability_style: false,
    },
    GoalProfile {
        key: "child_education",
        label: "Child's education",
        summary: "A fixed future bill: grow while far away, de-risk as fees come due.",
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
        long_horizon_min_history_years: 5.0,
        defensive_until: 3.0,
        growth_by: 13.0,
        base_tilt: 0.0,
        max_tilt: 0.85,
        stability_style: false,
    },
    GoalProfile {
        key: "retirement",
        label: "Retirement",
        summary: "Long accumulation: equity-led while decades remain, steadier as retirement nears.",
        glidepath: &[
            (5.0, [30.0, 60.0, 10.0]),
            (10.0, [50.0, 40.0, 10.0]),
            (15.0, [65.0, 25.0, 10.0]),
            (INF, [75.0, 15.0, 10.0]),
        ],
        volatility_caps: &[(5.0, 14.0), (10.0, 22.0), (15.0, 32.0), (INF, 45.0)],
        drawdown_limits: &[(5.0, -22.0), (10.0, -35.0), (15.0, -45.0), (INF, -55.0)],
        min_history_years: 3.0,
        long_horizon_min_history_years: 5.0,
        defensive_until: 3.0,
        growth_by: 15.0,
        base_tilt: 0.25,
        max_tilt: 1.0,
        stability_style: false,
    },
    GoalProfile {
        key: "wealth_creation",
        label: "Wealth creation",
        summary: "No fixed deadline: maximise long-run growth within your risk band.",
        glidepath: &[
            (3.0, [40.0, 50.0, 10.0]),
            (5.0, [60.0, 30.0, 10.0]),
            (10.0, [75.0, 15.0, 10.0]),
            (INF, [85.0, 5.0, 10.0]),
        ],
        volatility_caps: &[(3.0, 18.0), (5.0, 28.0), (INF, 1000.0)],
        drawdown_limits: &[(3.0, -25.0), (5.0, -35.0), (INF, -60.0)],
        min_history_years: 3.0,
        long_horizon_min_history_years: 5.0,
        defensive_until: 1.0,
        growth_by: 8.0,
        base_tilt: 0.4,
        max_tilt: 1.0,
        stability_style: false,
    },
    GoalProfile {
        key: "regular_income",
        label: "Regular income",
        summary: "Steady, low-drama returns to draw from: debt-led, shallow drawdowns.",
        glidepath: &[(3.0, [15.0, 80.0, 5.0]), (INF, [25.0, 70.0, 5.0])],
        volatility_caps: &[(3.0, 10.0), (INF, 14.0)],
        drawdown_limits: &[(3.0, -10.0), (INF, -15.0)],
        min_history_years: 3.0,
        long_horizon_min_history_years: 5.0,
        defensive_until: 0.0,
        growth_by: 1.0,
        base_tilt: 1.0,
        max_tilt: 1.0,
        stability_style: true,
    },
];

const DEFAULT_GOAL: &str = "wealth_creation";
/// Past this horizon a holding needs a longer record.
const LONG_HORIZON_YEARS: f64 = 7.0;

// Weights of the percentile score; each set sums to 1.
const DEFENSIVE_WEIGHTS: &[(&str, f64)] = &[
    ("max_drawdown_pct", 0.25),
    ("sortino_ratio", 0.20),
    ("vol_hist_pct", 0.20),
    ("worst_rolling_1y_pct", 0.15),
    ("rolling_1y_positive_pct", 0.15),
    ("cagr_pct", 0.05),
];
const GROWTH_WEIGHTS: &[(&str, f64)] = &[
    ("cagr_pct", 0.30),
    ("sharpe_hist", 0.20),
    ("sortino_ratio", 0.15),
    ("calmar_ratio", 0.10),
    ("rolling_1y_positive_pct", 0.15),
    ("max_drawdown_pct", 0.10),
];
const STABILITY_WEIGHTS: &[(&str, f64)] = &[
    ("rolling_1y_positive_pct", 0.25),
    ("vol_hist_pct", 0.20),
    ("max_drawdown_pct", 0.20),
    ("sortino_ratio", 0.15),
    ("cagr_pct", 0.20),
];

const KEYWORDS: &[(&str, &[&str])] = &[
    ("emergency_fund", &["emergency", "rainy", "contingency", "buffer"]),
    ("retirement", &["retire", "pension", "golden years"]),
    ("home_purchase", &["house", "home", "flat", "apartment", "property", "down payment", "real estate"]),
    ("child_education", &["child", "kid", "education", "college", "school", "tuition", "study", "university"]),
    ("regular_income", &["income", "dividend", "monthly payout", "passive", "withdraw"]),
];

#[derive(Debug, Clone, Copy)]
pub struct ResolvedGoal {
    pub profile: &'static GoalProfile,
    pub horizon_years: f64,
}

pub fn profile(key: &str) -> Option<&'static GoalProfile> {
    GOAL_PROFILES.iter().find(|p| p.key == key)
}

pub fn classify_goal_text(text: &str) -> &'static str {
    let lowered = text.to_lowercase();
    KEYWORDS.iter().find(|(_, words)| words.iter().any(|w| lowered.contains(w))).map_or(DEFAULT_GOAL, |(key, _)| key)
}

/// The first number in a text.
fn first_number(text: &str) -> Option<f64> {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]+(?:\.[0-9]+)?").expect("valid regex"));
    NUMBER.find(text).and_then(|m| m.as_str().parse().ok())
}

fn horizon_from_label(label: &str) -> f64 {
    match label.trim().to_lowercase().as_str() {
        "short term (<1 yr)" => 1.0,
        "medium term (3-5 yrs)" => 4.0,
        "long term (5+ yrs)" => 7.0,
        _ => first_number(label).unwrap_or(5.0),
    }
}

/// An explicit goal type and horizon win; otherwise both are inferred from the texts.
pub fn resolve_goal(prefs: &UserPrefs) -> ResolvedGoal {
    let explicit = prefs.goal_type.as_deref().and_then(profile);
    ResolvedGoal {
        profile: explicit
            .or_else(|| profile(classify_goal_text(&prefs.goal)))
            .expect("every keyword maps to a profile"),
        horizon_years: prefs
            .horizon_years
            .filter(|years| *years != 0.0)
            .unwrap_or_else(|| horizon_from_label(&prefs.horizon)),
    }
}

fn step<T: Copy>(steps: Steps<T>, years: f64) -> T {
    steps.iter().find(|(up_to, _)| years <= *up_to).expect("the last bound is infinite").1
}

impl ResolvedGoal {
    pub fn ideal_mix(&self) -> Mix {
        let [equity, debt, gold] = step(self.profile.glidepath, self.horizon_years);
        Mix::from([(AssetClass::Equity, equity), (AssetClass::Debt, debt), (AssetClass::Gold, gold)])
    }

    pub fn min_history_years(&self) -> f64 {
        let p = self.profile;
        if self.horizon_years > LONG_HORIZON_YEARS {
            p.min_history_years.max(p.long_horizon_min_history_years)
        } else {
            p.min_history_years
        }
    }

    pub fn volatility_cap_pct(&self) -> f64 {
        step(self.profile.volatility_caps, self.horizon_years)
    }

    pub fn drawdown_limit_pct(&self) -> f64 {
        step(self.profile.drawdown_limits, self.horizon_years)
    }

    fn growth_tilt(&self) -> f64 {
        let p = self.profile;
        if p.growth_by <= p.defensive_until {
            return p.max_tilt;
        }
        let span = ((self.horizon_years - p.defensive_until) / (p.growth_by - p.defensive_until)).clamp(0.0, 1.0);
        p.base_tilt + (p.max_tilt - p.base_tilt) * span
    }

    /// Defensive weights blended toward growth (or stability) as the horizon lengthens.
    pub fn score_weights(&self) -> BTreeMap<String, f64> {
        let tilt = self.growth_tilt();
        let target = if self.profile.stability_style { STABILITY_WEIGHTS } else { GROWTH_WEIGHTS };
        let mut blended: BTreeMap<String, f64> = BTreeMap::new();
        for (key, weight) in DEFENSIVE_WEIGHTS {
            *blended.entry(key.to_string()).or_default() += (1.0 - tilt) * weight;
        }
        for (key, weight) in target {
            *blended.entry(key.to_string()).or_default() += tilt * weight;
        }
        blended.retain(|_, w| *w > 1e-9);
        blended.values_mut().for_each(|w| *w = pyfmt::round(*w, 4));
        blended
    }
}

/// The form's target-return choice ("12", "30+") as a number.
pub fn target_return_pct(text: &str) -> Option<f64> {
    first_number(text)
}
