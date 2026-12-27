//! The goal-aware screen and the shortlist.

use crate::analysis::goals::resolve_goal;
use crate::analysis::scoring::{ScreenResult, screen_for_goal};
use crate::model::{AssetMetrics, Risk, UserPrefs};
use std::collections::HashMap;

/// Volatility slabs (annualised standard deviation, %), for Indian equity markets
/// (the Nifty about 12-15%, single stocks 20-40%).
pub const RISK_SLABS: [(&str, f64, f64); 6] = [
    ("Ultra Conservative", 0.0, 5.0),
    ("Conservative", 5.0, 10.0),
    ("Moderate", 10.0, 20.0),
    ("Aggressive", 20.0, 30.0),
    ("Very Aggressive", 30.0, 40.0),
    ("Speculative / High Alpha", 40.0, 1000.0),
];

const TOP_N_PER_CATEGORY: usize = 10;
const UNKNOWN_RISK_CAP: f64 = 100.0;

/// Only the upper bound of the chosen slab (or range) is a limit: the goal decides how
/// much sits in low-volatility holdings, so a floor would defeat that.
pub fn volatility_cap(risk: &Risk) -> f64 {
    let name = match risk {
        Risk::One(name) | Risk::Range(_, name) => name,
    };
    RISK_SLABS
        .iter()
        .find(|slab| slab.0 == name)
        .map_or(UNKNOWN_RISK_CAP, |slab| slab.2)
}

/// The top picks per instrument type and asset class, best goal score first, so a
/// small group (two gold ETFs) is not crowded out by a large pool of funds.
pub fn shortlist(eligible: &[AssetMetrics]) -> Vec<AssetMetrics> {
    let mut counts: HashMap<(&str, &str), usize> = HashMap::new();
    eligible
        .iter()
        .filter(|m| {
            let count = counts
                .entry((m.instrument_type.as_str(), m.asset_class.as_str()))
                .or_default();
            *count += 1;
            *count <= TOP_N_PER_CATEGORY
        })
        .cloned()
        .collect()
}

/// Screens for the goal. `data_warnings` (from the researcher) come first.
pub fn screen(
    metrics: &[AssetMetrics],
    prefs: &UserPrefs,
    data_warnings: &[String],
) -> ScreenResult {
    let mut result = screen_for_goal(
        metrics,
        resolve_goal(prefs),
        volatility_cap(&prefs.risk),
        &prefs.instruments,
    );
    let mut warnings = data_warnings.to_vec();
    warnings.append(&mut result.assessment.warnings);
    result.assessment.warnings = warnings;
    result
}
