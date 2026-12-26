//! The goal-aware screen: drops assets that break the goal's limits, scores the rest within
//! their asset class and explains what was done.

use crate::goals::ResolvedGoal;
use crate::metrics::MetricRow;
use crate::models::{AssetClass, AssetMetrics, FUNDS, GoalAssessment, Mix, Risk};
use crate::pyfmt::{g, round};
use crate::scoring;
use std::collections::HashMap;

const NO_LIMIT: f64 = 1000.0;
const TOP_N_PER_CATEGORY: usize = 10;
const FUND_RULE: &str = "Funds that cannot be bought today (closed-ended, interval) or that already mix asset \
    classes (hybrid, multi-asset, retirement and children's funds) are left out, as are \
    tax-saving funds when the goal is under 3 years";

/// The risk bands and the annualised volatility (%) each allows, mildest first.
pub const RISK_SLABS: [(&str, f64); 6] = [
    ("Ultra Conservative", 5.0),
    ("Conservative", 10.0),
    ("Moderate", 20.0),
    ("Aggressive", 30.0),
    ("Very Aggressive", 40.0),
    ("Speculative / High Alpha", NO_LIMIT),
];

/// The most volatility the investor accepts, %. A range counts to its upper end.
pub fn risk_cap_pct(risk: &Risk) -> f64 {
    let (Risk::One(name) | Risk::Range(_, name)) = risk;
    RISK_SLABS.iter().find(|(slab, _)| slab == name).map_or(100.0, |(_, cap)| *cap)
}

/// An asset's score metrics.
fn metric_row(m: &AssetMetrics) -> MetricRow {
    let h = &m.history;
    [
        h.cagr_pct,
        h.sharpe_hist,
        h.sortino_ratio,
        h.calmar_ratio,
        h.max_drawdown_pct,
        h.vol_hist_pct,
        h.rolling_1y_positive_pct,
        h.worst_rolling_1y_pct,
    ]
}

/// Moves the weight of classes with nothing to hold onto those that have something, in
/// proportion to their ideal weights.
pub fn adjust_mix(ideal: &Mix, available: &[AssetClass]) -> Mix {
    let held = |class: &AssetClass| available.contains(class);
    let freed: f64 = ideal.iter().filter(|(c, w)| **w > 0.0 && !held(c)).map(|(_, w)| w).sum();
    let base = ideal.iter().filter(|(c, _)| held(c));
    if freed == 0.0 {
        return base.filter(|(_, w)| **w > 0.0).map(|(c, w)| (*c, *w)).collect();
    }
    let total: f64 = base.clone().map(|(_, w)| w).sum();
    base.map(|(c, w)| {
        let share = if total > 0.0 { w / total } else { 1.0 / available.len() as f64 };
        (*c, round(w + freed * share, 2))
    })
    .filter(|(_, w)| *w > 0.0)
    .collect()
}

pub struct ScreenResult {
    /// Best goal score first.
    pub eligible: Vec<AssetMetrics>,
    pub assessment: GoalAssessment,
}

pub fn screen_for_goal(
    metrics: &[AssetMetrics],
    goal: &ResolvedGoal,
    user_cap_pct: f64,
    instruments: &[String],
) -> ScreenResult {
    let goal_cap = goal.volatility_cap_pct();
    let cap = user_cap_pct.min(goal_cap);
    let drawdown_limit = goal.drawdown_limit_pct();
    let min_history = goal.min_history_years();
    let weights = goal.score_weights();
    let ideal = goal.ideal_mix();

    let (mut short, mut volatile, mut deep) = (0, 0, 0);
    let mut eligible: Vec<AssetMetrics> = Vec::new();
    for m in metrics {
        let h = &m.history;
        if h.history_years.is_none_or(|years| years < min_history) {
            short += 1;
        } else if m.volatility_pct.max(h.vol_hist_pct.unwrap_or(0.0)) > cap {
            volatile += 1;
        } else if h.max_drawdown_pct.is_some_and(|fall| fall < drawdown_limit) {
            deep += 1;
        } else {
            eligible.push(m.clone());
        }
    }

    let rows: Vec<MetricRow> = eligible.iter().map(metric_row).collect();
    let classes: Vec<AssetClass> = eligible.iter().map(|m| m.asset_class).collect();
    for (m, score) in eligible.iter_mut().zip(scoring::scores(&rows, &classes, &weights)) {
        m.goal_score = score.map(|s| round(s, 1));
    }
    eligible.sort_by(|a, b| b.goal_score.unwrap_or(0.0).total_cmp(&a.goal_score.unwrap_or(0.0)));

    let mut available = classes;
    available.sort_unstable();
    available.dedup();

    let mut constraints = vec![
        if cap < NO_LIMIT { format!("Volatility limit {}% per holding", g(cap)) } else { "No volatility limit".into() },
        format!("Maximum drawdown no worse than {}%", g(drawdown_limit)),
        format!("At least {} year(s) of price history", g(min_history)),
    ];
    if instruments.iter().any(|i| i == FUNDS) {
        constraints.push(FUND_RULE.into());
    }
    for (count, why) in [
        (short, "with too little history"),
        (volatile, "above the volatility limit"),
        (deep, "with deeper drawdowns than the limit"),
    ] {
        if count > 0 {
            constraints.push(format!("Excluded {count} assets {why}"));
        }
    }

    let assessment = GoalAssessment {
        goal_type: goal.profile.key.into(),
        goal_label: goal.profile.label.into(),
        horizon_years: goal.horizon_years,
        target_mix: adjust_mix(&ideal, &available),
        effective_max_volatility_pct: cap,
        goal_volatility_cap_pct: goal_cap,
        user_volatility_cap_pct: user_cap_pct,
        max_drawdown_limit_pct: drawdown_limit,
        min_history_years: min_history,
        score_weights: weights,
        candidates_considered: metrics.len(),
        candidates_eligible: eligible.len(),
        constraints,
        warnings: warnings(goal, &ideal, &available, instruments, user_cap_pct, goal_cap),
        ideal_mix: ideal,
    };
    ScreenResult { eligible, assessment }
}

fn warnings(
    goal: &ResolvedGoal,
    ideal: &Mix,
    available: &[AssetClass],
    instruments: &[String],
    user_cap: f64,
    goal_cap: f64,
) -> Vec<String> {
    let mut out = Vec::new();
    let subject = format!("{}-year {} goal", g(goal.horizon_years), goal.profile.label.to_lowercase());

    if goal_cap < user_cap {
        let allowed = if user_cap >= NO_LIMIT {
            "no volatility limit".into()
        } else {
            format!("up to {}% volatility", g(user_cap))
        };
        out.push(format!(
            "Your risk band allows {allowed}, but a {subject} limits each holding to {}%, so the goal \
             tightened your risk band.",
            g(goal_cap)
        ));
    } else if user_cap < goal_cap && ideal[&AssetClass::Equity] >= 50.0 && user_cap < 15.0 {
        out.push(format!(
            "Your risk band (up to {}% volatility) excludes most equity, which a {subject} normally relies on \
             for growth; expect lower returns than this goal usually targets.",
            g(user_cap)
        ));
    }

    for (class, weight) in ideal {
        if *weight < 10.0 || available.contains(class) {
            continue;
        }
        let (class_name, weight) = (class.name(), g(*weight));
        out.push(if scoring::is_selectable(*class, instruments) {
            format!(
                "No {class_name} asset passed this goal's limits, so its {weight}% share was moved to the other \
                 asset classes."
            )
        } else {
            format!(
                "Your selected instruments cannot hold {class_name}, which is {weight}% of the recommended mix for \
                 a {subject}. Add Mutual Funds/ETFs (or Gold/Commodities) to cover it."
            )
        });
    }
    out
}

pub fn no_match_message(a: &GoalAssessment) -> String {
    format!(
        "No assets met the limits for a {}-year {} goal (volatility up to {}%, drawdown no worse than {}%, at least \
         {} year(s) of history). Try adding Mutual Funds/ETFs to the instruments, loosening the risk band, or \
         lengthening the horizon.",
        g(a.horizon_years),
        a.goal_label.to_lowercase(),
        g(a.effective_max_volatility_pct),
        g(a.max_drawdown_limit_pct),
        g(a.min_history_years)
    )
}

/// Top picks per instrument type and asset class, so that a small category is not crowded
/// out by a larger one. `eligible` must be sorted best first.
pub fn shortlist(eligible: &[AssetMetrics]) -> Vec<AssetMetrics> {
    let mut counts: HashMap<(&str, AssetClass), usize> = HashMap::new();
    eligible
        .iter()
        .filter(|m| {
            let count = counts.entry((&m.instrument_type, m.asset_class)).or_default();
            *count += 1;
            *count <= TOP_N_PER_CATEGORY
        })
        .cloned()
        .collect()
}
