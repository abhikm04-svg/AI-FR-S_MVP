//! The goal-aware screen and the shortlist.

use crate::analysis::goals::{DEBT, EQUITY, GOLD, resolve_goal};
use crate::analysis::scoring::{ScreenResult, g, screen_for_goal};
use crate::analysis::selection;
use crate::backtest::construct;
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
const TOP_PER_LIMITED: usize = 3;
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
///
/// With `by_size`, the top picks are also counted by company size for equity and by
/// category for debt, so that each still has something to offer.
pub fn shortlist(eligible: &[AssetMetrics], by_size: bool) -> Vec<AssetMetrics> {
    let mut counts: HashMap<(&str, &str, String), usize> = HashMap::new();
    eligible
        .iter()
        .filter(|m| {
            let mut most = TOP_N_PER_CATEGORY;
            let kind = match m.asset_class.as_str() {
                EQUITY if by_size => {
                    let category = construct::category(m);
                    // One of a limited category is held, so a few stand for it.
                    if category.is_some() {
                        most = TOP_PER_LIMITED;
                    }
                    let size = construct::main_size(construct::size_of(m));
                    format!("{size} {category:?}")
                }
                DEBT if by_size => construct::debt_category(m),
                _ => String::new(),
            };
            let count = counts
                .entry((m.instrument_type.as_str(), m.asset_class.as_str(), kind))
                .or_default();
            *count += 1;
            *count <= most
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
        selection::risk_level(prefs),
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
    // This app's rules judge gold on its whole history, and leave silver out.
    let current = selection::risk_level(prefs).is_some();
    let swung = |m: &AssetMetrics| {
        if current {
            m.vol_hist_pct.unwrap_or(m.volatility_pct)
        } else {
            swings(m)
        }
    };
    let limit = if current {
        selection::GOLD_SWING_LIMIT_PCT
    } else {
        assessment.effective_max_volatility_pct
    };
    // The calmest one came nearest.
    let Some(nearest) = metrics
        .iter()
        .filter(|m| m.asset_class == GOLD)
        .filter(|m| !current || !selection::is_silver(&m.ticker, &m.name, m.category.as_deref()))
        .min_by(|a, b| swung(a).total_cmp(&swung(b)))
    else {
        *said = format!("No gold holding could be loaded, so {moved}.");
        return;
    };
    let why = if swung(nearest) > limit {
        format!(
            "its price swings {}% a year, above the {}% limit for {}",
            g(num::round(swung(nearest), 1)),
            g(limit),
            if current { "gold" } else { "each holding" }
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
    fn risk_and_time_limit_what_is_held() {
        let shortlist: Vec<AssetMetrics> = [
            ("Equity fund", "equity"),
            ("Theme fund", "equity"),
            ("Liquid fund", "debt"),
            ("ABC Credit Risk Fund", "debt"),
        ]
        .iter()
        .map(|(name, class)| {
            let mut m = metrics(name, class, 8.0);
            m.thematic = *name == "Theme fund";
            m
        })
        .collect();
        let held = |risk: &str, years: f64| {
            let mut wanted = prefs(&["Mutual Funds/ETFs"]);
            wanted.risk = Risk::One(risk.into());
            wanted.horizon_years = Some(years);
            let screened = screen(&shortlist, &wanted, &[]);
            let mut names: Vec<_> = screened.eligible.iter().map(|m| m.name.clone()).collect();
            names.sort();
            (names, screened.assessment.target_mix)
        };
        let screened = screen(&shortlist, &prefs(&["Mutual Funds/ETFs"]), &[]);
        let said = screened.assessment.constraints.join(" ");
        for part in [
            "20% mid",
            "A multi-cap fund counts as 50% large",
            "count as 70/20/10: an assumption",
            "not a fresh test",
            "at most 20% of the portfolio",
            "Gold is judged",
            "own judgement",
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
        let (names, mix) = held("Moderate", 12.0);
        assert_eq!(names, ["Equity fund", "Liquid fund", "Theme fund"]);
        assert_eq!(mix["equity"], 75.0);
        let (names, mix) = held("Aggressive", 5.0);
        assert_eq!(names.len(), 4, "{names:?}");
        assert!(mix["equity"] <= 85.0);
        assert_eq!(
            held("Aggressive", 4.0).0,
            ["ABC Credit Risk Fund", "Equity fund", "Liquid fund"]
        );
        let (names, mix) = held("Aggressive", 1.0);
        assert_eq!(names, ["ABC Credit Risk Fund", "Liquid fund"]);
        assert!(!mix.contains_key("equity"), "{mix:?}");
    }

    #[test]
    fn a_crowded_category_does_not_push_out_the_funds_that_keep_the_limits() {
        let fund = |name: &str, category: &str, score: f64| {
            let mut m = metrics(name, "equity", 14.0);
            m.category = Some(category.into());
            m.goal_score = Some(score);
            m
        };
        let mut ranked: Vec<_> = (0..12)
            .map(|i| fund(&format!("Flexi {i}"), "Flexi Cap Fund", 90.0))
            .collect();
        for name in ["Nifty 50 index", "Nifty 100 index"] {
            ranked.push(fund(name, "Index Funds", 50.0));
        }
        ranked.push(fund("Mid fund", "Mid Cap Fund", 40.0));
        ranked.push(fund("Small fund", "Small Cap Fund", 30.0));
        let held = shortlist(&ranked, true);
        let prices = held
            .iter()
            .map(|m| (m.ticker.clone(), Default::default()))
            .collect();
        let mix = [("equity".to_string(), 75.0)].into();
        let (picked, notes) = construct::fill(&held, &prices, &mix, [0.60, 0.25, 0.15]);
        assert!(notes.is_empty(), "{notes:?}");
        let flexi: f64 = picked
            .iter()
            .filter(|p| p.asset.name.starts_with("Flexi"))
            .map(|p| p.weight)
            .sum();
        assert!(flexi <= 20.0, "{flexi}");
        assert!(picked.iter().all(|p| p.weight <= 25.0));
    }

    #[test]
    fn a_higher_target_return_never_brings_riskier_holdings() {
        let shortlist = [
            metrics("Calm fund", "equity", 12.0),
            metrics("Wild fund", "equity", 45.0),
            metrics("Liquid fund", "debt", 2.0),
        ];
        let chosen = |target: &str| {
            let mut wanted = prefs(&["Mutual Funds/ETFs"]);
            wanted.target_return = target.into();
            let screened = screen(&shortlist, &wanted, &[]);
            let names: Vec<_> = screened.eligible.iter().map(|m| m.name.clone()).collect();
            (names, screened.assessment.target_mix)
        };
        assert_eq!(chosen("40"), chosen("6"));
        assert!(!chosen("40").0.contains(&"Wild fund".to_string()));
    }

    #[test]
    fn retirement_at_moderate_risk_holds_gold_and_spread_debt_and_no_credit_risk() {
        let fund = |name: &str, class: &str, category: &str, swing: f64| {
            let mut m = metrics(name, class, swing);
            m.category = Some(category.into());
            m.history_years = Some(9.0);
            m
        };
        let funds = [
            fund("Nifty 50 index", "equity", "Index Funds", 14.0),
            fund("Big fund", "equity", "Large Cap Fund", 15.0),
            fund("Mid fund", "equity", "Mid Cap Fund", 17.0),
            fund("Small fund", "equity", "Small Cap Fund", 19.0),
            fund("XYZ Credit Risk Fund", "debt", "Credit Risk Fund", 1.5),
            fund("Liquid fund", "debt", "Liquid Fund", 0.2),
            fund("Gilt fund", "debt", "Gilt Fund", 4.0),
            fund("Gold ETF", "gold", "Gold ETF", 15.0),
        ];
        let mut wanted = prefs(&["Mutual Funds/ETFs", "Gold/Commodities"]);
        wanted.goal = "Retirement".into();
        wanted.goal_type = Some("retirement".into());
        wanted.horizon_years = Some(25.0);
        wanted.capital = Some(1_000_000.0);
        wanted.monthly_sip = Some(30_000.0);
        let screened = screen(&funds, &wanted, &[]);
        let held = shortlist(&screened.eligible, true);
        let prices = held
            .iter()
            .map(|m| (m.ticker.clone(), Default::default()))
            .collect();
        let split = selection::split_for(&wanted, 25.0).expect("this app's rules");
        let (picked, notes) =
            construct::fill(&held, &prices, &screened.assessment.target_mix, split);
        let of = |class: &str| {
            picked
                .iter()
                .filter(|p| p.asset.asset_class == class)
                .count()
        };
        assert_eq!(of("gold"), 1, "{notes:?}");
        assert!(of("debt") > 1, "{notes:?}");
        assert!(picked.iter().all(|p| !p.asset.name.contains("Credit Risk")));
        assert!(picked.iter().all(|p| p.weight <= 25.0), "{notes:?}");
        let total: f64 = picked.iter().map(|p| p.weight).sum();
        assert!((total - 100.0).abs() < 1e-6, "{total} {notes:?}");
    }

    #[test]
    fn gold_does_not_take_the_share_of_a_class_with_nothing_to_hold() {
        let shortlist = [
            metrics("Liquid fund", "debt", 2.0),
            metrics("Plain gold", "gold", 15.0),
        ];
        let mut wanted = prefs(&["Mutual Funds/ETFs", "Gold/Commodities"]);
        let mix = screen(&shortlist, &wanted, &[]).assessment.target_mix;
        assert_eq!((mix["gold"], mix["debt"]), (10.0, 90.0));
        wanted.web_rules = true;
        let mix = screen(&shortlist, &wanted, &[]).assessment.target_mix;
        assert!(mix["gold"] > 10.0, "{mix:?}");
        // Gold alone is what was asked for.
        wanted.web_rules = false;
        let only = screen(&shortlist[1..], &wanted, &[]).assessment.target_mix;
        assert_eq!(only["gold"], 100.0);
    }

    #[test]
    fn equity_keeps_to_the_risk_limit_whenever_anything_else_can_be_held() {
        let shortlist = [
            metrics("Equity fund", "equity", 12.0),
            metrics("Liquid fund", "debt", 2.0),
            metrics("Plain gold", "gold", 15.0),
        ];
        let [equity, debt, gold] = [&shortlist[0], &shortlist[1], &shortlist[2]].map(Clone::clone);
        let mut wanted = prefs(&["Mutual Funds/ETFs", "Gold/Commodities"]);
        wanted.horizon_years = Some(12.0);
        let assessed = |held: &[AssetMetrics]| screen(held, &wanted, &[]).assessment;
        let limit = selection::equity_limit_pct(12.0, "Moderate");

        // No debt to hold: gold takes what equity may not, and the result says so.
        let without_debt = assessed(&[equity.clone(), gold.clone()]);
        let mix = &without_debt.target_mix;
        assert_eq!((mix["equity"], mix["gold"]), (limit, 100.0 - limit));
        let said = without_debt.warnings.join(" ");
        assert!(said.contains("gold takes 25% of the portfolio"), "{said}");
        assert!(!said.contains("Nothing but equity"), "{said}");

        // Equity alone: nothing else can take it.
        let alone = assessed(std::slice::from_ref(&equity));
        assert_eq!(alone.target_mix["equity"], 100.0);
        let said = alone.warnings.join(" ");
        assert!(said.contains("Nothing but equity"), "{said}");

        // With debt, gold keeps to its share.
        let both = assessed(&[equity, debt, gold]);
        let share = both.ideal_mix["gold"];
        let mix = &both.target_mix;
        assert_eq!(mix["gold"], share);
        assert_eq!(mix["equity"] + mix["debt"] + mix["gold"], 100.0);
        assert!(mix["equity"] <= limit, "{mix:?}");
        let said = both.warnings.join(" ");
        assert!(!said.contains("gold takes"), "{said}");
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
            metrics("Calm gold", "gold", 27.5),
        ];
        let both = prefs(&["Mutual Funds/ETFs", "Gold/Commodities"]);
        let said = screen(&shortlist, &both, &[]).assessment.warnings.join(" ");
        assert!(
            said.contains("Calm gold")
                && said.contains("27.5%")
                && said.contains("25% limit for gold"),
            "{said}"
        );
    }

    #[test]
    fn gold_has_its_own_limit_and_silver_is_not_gold() {
        // Above Moderate's 20% for a holding, inside gold's 25%.
        let shortlist = [
            metrics("Equity fund", "equity", 12.0),
            metrics("Plain gold", "gold", 22.5),
            metrics("ABC Silver ETF FoF", "gold", 12.0),
        ];
        let mut both = prefs(&["Mutual Funds/ETFs", "Gold/Commodities"]);
        let held = |prefs: &UserPrefs| {
            let screened = screen(&shortlist, prefs, &[]);
            let names: Vec<_> = screened.eligible.iter().map(|m| m.name.clone()).collect();
            (names, screened.assessment.constraints.join(" "))
        };
        let (names, said) = held(&both);
        assert!(names.contains(&"Plain gold".to_string()), "{names:?}");
        assert!(!names.iter().any(|n| n.contains("Silver")), "{names:?}");
        assert!(said.contains("silver is not gold"), "{said}");
        both.web_rules = true;
        let (names, _) = held(&both);
        assert!(!names.contains(&"Plain gold".to_string()), "{names:?}");
        assert!(
            names.contains(&"ABC Silver ETF FoF".to_string()),
            "{names:?}"
        );
    }
}
