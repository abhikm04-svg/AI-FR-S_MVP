//! The goal-aware screen and the shortlist.

use crate::analysis::goals::{GOLD, resolve_goal};
use crate::analysis::scoring::{ScreenResult, g, screen_for_goal};
use crate::model::{AssetMetrics, GoalAssessment, Risk, UserPrefs};
use crate::num;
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
    explain_missing_gold(&mut warnings, &result.assessment, metrics, prefs);
    result.assessment.warnings = warnings;
    result
}

/// Where the goal's mix holds gold and none is held, says whether that was the person's
/// choice or which limit took it out.
fn explain_missing_gold(
    warnings: &mut [String],
    assessment: &GoalAssessment,
    metrics: &[AssetMetrics],
    prefs: &UserPrefs,
) {
    let Some(share) = assessment.ideal_mix.get(GOLD).filter(|s| **s > 0.0) else {
        return;
    };
    // The general warning about the class, which this replaces.
    let Some(said) = warnings
        .iter_mut()
        .find(|w| w.contains("No gold asset passed") || w.contains("cannot hold gold"))
    else {
        return;
    };
    let moved = format!(
        "its {}% share was moved to the other asset classes",
        g(*share)
    );
    if !prefs.instruments.iter().any(|i| i == "Gold/Commodities") {
        *said = format!("Gold/Commodities was not ticked, so no gold was considered and {moved}.");
        return;
    }
    // The calmest one came nearest.
    let Some(nearest) = metrics
        .iter()
        .filter(|m| m.asset_class == GOLD)
        .min_by(|a, b| swings(a).total_cmp(&swings(b)))
    else {
        *said = format!("No gold holding could be loaded, so {moved}.");
        return;
    };
    let why = if swings(nearest) > assessment.effective_max_volatility_pct {
        format!(
            "its price swings {}% a year, above the {}% limit for each holding",
            g(num::round(swings(nearest), 1)),
            g(assessment.effective_max_volatility_pct)
        )
    } else if let Some(fall) = nearest
        .max_drawdown_pct
        .filter(|d| *d < assessment.max_drawdown_limit_pct)
    {
        format!(
            "it once fell {}%, deeper than the {}% limit",
            g(num::round(-fall, 1)),
            g(-assessment.max_drawdown_limit_pct)
        )
    } else {
        format!(
            "it has less than the {} year(s) of price history needed",
            g(assessment.min_history_years)
        )
    };
    *said = format!(
        "Gold was left out: nothing passed this goal's limits, so {moved}. The nearest was {}: {why}.",
        nearest.name
    );
}

fn swings(m: &AssetMetrics) -> f64 {
    m.volatility_pct.max(m.vol_hist_pct.unwrap_or(0.0))
}

#[cfg(test)]
mod gold_tests {
    use super::*;
    use crate::model::AssetMetrics;

    fn prefs(instruments: &[&str]) -> UserPrefs {
        serde_json::from_value(serde_json::json!({
            "instruments": instruments, "risk": "Moderate", "target_return": "12",
            "horizon": "10", "horizon_years": 10.0, "goal": "wealth_creation"
        }))
        .unwrap()
    }

    fn metrics(name: &str, class: &str, volatility: f64) -> AssetMetrics {
        serde_json::from_value(serde_json::json!({
            "ticker": name, "name": name, "instrument_type": "Mutual Funds/ETFs",
            "asset_class": class, "volatility_pct": volatility, "history_years": 8.0,
            "max_drawdown_pct": -10.0, "cagr_pct": 10.0, "sharpe_ratio": 1.0,
            "return_1y_pct": 10.0, "last_price_inr": 10.0, "trend": "Bullish"
        }))
        .unwrap()
    }

    #[test]
    fn gold_that_was_not_ticked_is_said_to_be_left_out_by_choice() {
        let shortlist = [metrics("Equity fund", "equity", 12.0)];
        let result = screen(&shortlist, &prefs(&["Mutual Funds/ETFs"]), &[]);
        let said = result.assessment.warnings.join(" ");
        assert!(said.contains("Gold/Commodities was not ticked"), "{said}");
        assert!(!said.contains("No gold asset passed"), "{said}");
    }

    #[test]
    fn gold_removed_by_a_limit_names_the_limit_and_the_nearest_fund() {
        let shortlist = [
            metrics("Equity fund", "equity", 12.0),
            metrics("Wild gold", "gold", 31.0),
            metrics("Calm gold", "gold", 22.5),
        ];
        let both = prefs(&["Mutual Funds/ETFs", "Gold/Commodities"]);
        let said = screen(&shortlist, &both, &[]).assessment.warnings.join(" ");
        assert!(
            said.contains("Calm gold") && said.contains("22.5%") && said.contains("20% limit"),
            "{said}"
        );
    }
}
