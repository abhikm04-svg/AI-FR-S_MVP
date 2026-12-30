//! Where no debt can be held, gold is held to its share and the rest left not
//! invested only when that gives a better chance of reaching the target. Also the
//! warning on a portfolio that is all gold.

use aifrs_backend::model::{AssetRef, UserPrefs};
use aifrs_backend::pipeline::{analyst, backtester, researcher, whatif};
use aifrs_backend::series::{Series, from_day_number};
use aifrs_backend::{plans, report};
use std::collections::{BTreeMap, HashMap};

/// Ten years of weekdays: `yearly` growth with day-to-day swings of `swing`.
fn series(mut seed: u64, yearly: f64, swing: f64) -> Series {
    let mut value = 100.0;
    let points = (0..3650)
        .filter(|day| day % 7 < 5)
        .map(|day| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let noise = if seed >> 63 == 0 { swing } else { -swing };
            value *= 1.0 + yearly / 261.0 + noise;
            (from_day_number(17_000 + day), value)
        })
        .collect();
    Series::from_points(points)
}

struct Run {
    outcome: backtester::Outcome,
    prefs: UserPrefs,
}

/// A 12-year Moderate goal over equity and gold, with no debt fund to hold.
fn run(
    equity_yearly: f64,
    gold_yearly: f64,
    target_amount: Option<f64>,
    funds_ticked: bool,
) -> Run {
    run_with(
        equity_yearly,
        gold_yearly,
        target_amount,
        funds_ticked,
        serde_json::json!({}),
    )
}

fn run_with(
    equity_yearly: f64,
    gold_yearly: f64,
    target_amount: Option<f64>,
    funds_ticked: bool,
    more: serde_json::Value,
) -> Run {
    let mut instruments = vec!["Gold/Commodities", "Stocks"];
    if funds_ticked {
        instruments.push("Mutual Funds/ETFs");
    }
    let mut asked = serde_json::json!({
        "goal": "wealth", "capital": 100_000.0, "horizon": "",
        "horizon_years": 12.0, "target_return": "None", "risk": "Moderate",
        "target_amount": target_amount, "goal_type": "wealth_creation",
        "instruments": instruments,
    });
    for (name, value) in more.as_object().unwrap() {
        asked[name.as_str()] = value.clone();
    }
    let prefs: UserPrefs = serde_json::from_value(asked).unwrap();
    let asset = |ticker: &str, name: &str, category: Option<&str>| AssetRef {
        ticker: ticker.into(),
        name: name.into(),
        instrument_type: if category.is_some() {
            "Gold/Commodities"
        } else {
            "Stocks"
        }
        .into(),
        category: category.map(Into::into),
    };
    let mut universe: Vec<AssetRef> = (0..8)
        .map(|i| asset(&format!("E{i}.NS"), &format!("Company {i}"), None))
        .collect();
    universe.push(asset("GOLDBEES.NS", "Gold ETF", Some("Gold ETF")));
    let prices: HashMap<String, Series> = universe
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let history = if a.ticker == "GOLDBEES.NS" {
                series(99, gold_yearly, 0.005)
            } else {
                series(i as u64 + 1, equity_yearly, 0.006)
            };
            (a.ticker.clone(), history)
        })
        .collect();
    let metrics = researcher::universe_metrics(&universe, &prices, &Default::default());
    let screen = analyst::screen(&metrics, &prefs, &[]);
    let shortlist = analyst::shortlist(&screen.eligible, true);
    let outcome = backtester::analyse(&backtester::Inputs {
        rates: None,
        shortlist: &shortlist,
        assessment: &screen.assessment,
        prefs: &prefs,
        seed: "uninvested",
        prices: &prices,
        downloaded: &BTreeMap::new(),
        universe: &universe,
    })
    .unwrap_or_else(|e| panic!("{}", e.0));
    Run { outcome, prefs }
}

fn weight(run: &Run, class: &str) -> f64 {
    let of = run
        .outcome
        .positions
        .iter()
        .filter(|p| p.asset_class == class);
    of.map(|p| p.weight_pct).sum()
}

fn said(run: &Run) -> String {
    run.outcome.assessment.warnings.join(" ")
}

/// A target some futures miss, so the two mixes can be told apart.
const MODEST: Option<f64> = Some(200_000.0);

#[test]
fn poor_gold_is_held_to_its_share_and_the_rest_not_invested() {
    let run = run(0.06, -0.05, MODEST, true);
    let share = run.outcome.assessment.ideal_mix["gold"];
    assert!(
        (weight(&run, "gold") - share).abs() < 0.02,
        "{}",
        said(&run)
    );
    let cash = weight(&run, "cash");
    assert!(cash > 1.0, "{}", said(&run));
    let total: f64 = run.outcome.positions.iter().map(|p| p.weight_pct).sum();
    assert!((total - 100.0).abs() < 0.05, "{total}");
    let mix = &run.outcome.assessment.target_mix;
    assert!((mix.values().sum::<f64>() - 100.0).abs() < 1e-9);
    assert!(mix["cash"] > 0.0);
    let amounts: f64 = run
        .outcome
        .positions
        .iter()
        .filter_map(|p| p.amount_inr)
        .sum();
    assert!((amounts - 100_000.0).abs() < 1.0, "{amounts}");
    assert!(said(&run).contains("not invested"), "{}", said(&run));
    assert!(
        said(&run).contains("chance of reaching the target"),
        "{}",
        said(&run)
    );
    assert!(!said(&run).contains("gold takes"), "{}", said(&run));
    let summary = &run.outcome.summary;
    assert!(
        summary.benchmark_label.contains("cash"),
        "{}",
        summary.benchmark_label
    );
    assert!(
        summary
            .limitations
            .iter()
            .any(|l| l.contains("earn nothing"))
    );
    let past = summary
        .out_of_sample
        .as_ref()
        .expect("an out-of-sample run");
    assert!(
        past.yearly_holdings
            .iter()
            .all(|y| y.iter().any(|h| h.0 == "CASH"))
    );

    // What if: the part stays out, earning nothing, at any level.
    let analysis = whatif::Analysis {
        prefs: &run.prefs,
        assessment: &run.outcome.assessment,
        positions: &run.outcome.positions,
        backtest: summary,
        saved: Some(&run.outcome.saved),
        id: "uninvested",
    };
    let start = analysis.start();
    assert_eq!(start.risk_unavailable, None);
    let same = analysis.answer(&start.values).unwrap();
    assert!((same.mix["cash"] - cash).abs() < 0.05);
    let mut lower = start.values.clone();
    lower.risk = "Conservative".into();
    let lower = analysis.answer(&lower).unwrap();
    assert!(lower.mix["cash"] > same.mix["cash"]);
    assert!((lower.mix["gold"] - same.mix["gold"]).abs() < 1e-9);
}

#[test]
fn the_part_not_invested_reaches_tax_monthly_amounts_plans_and_reports() {
    let tax = serde_json::json!({
        "slab_pct": 30.0, "slab_chosen": true, "surcharge_pct": 0.0,
        "exit_load_pct": 1.0, "trading_cost_pct": 0.1,
    });
    let run = run_with(
        0.06,
        -0.05,
        Some(450_000.0),
        true,
        serde_json::json!({"monthly_sip": 1000.0, "tax": tax}),
    );
    assert!(weight(&run, "cash") > 1.0, "{}", said(&run));
    let monthly: f64 = run.outcome.positions.iter().filter_map(|p| p.sip_inr).sum();
    assert_eq!(monthly, 1000.0);
    let summary = &run.outcome.summary;
    assert!(summary.rebalancing.is_some());
    let outcome = summary.goal_outcome.as_ref().unwrap();
    // The chances quoted are the ones after tax and costs, which the report leads with.
    let after = outcome
        .after_tax
        .as_ref()
        .unwrap()
        .probability_of_target
        .unwrap();
    let quoted = format!("was {}% this way", (after * 1000.0).round() / 10.0);
    assert!(said(&run).contains(&quoted), "{quoted}: {}", said(&run));

    let analysis = whatif::Analysis {
        prefs: &run.prefs,
        assessment: &run.outcome.assessment,
        positions: &run.outcome.positions,
        backtest: summary,
        saved: Some(&run.outcome.saved),
        id: "uninvested",
    };
    let made = jiff::civil::date(2026, 12, 29);
    assert!(plans::plan_of(&analysis, made).is_ok());

    let facts = report::Facts {
        metrics: &run.outcome.shortlist,
        prefs: &run.prefs,
        assessment: &run.outcome.assessment,
        portfolio: &run.outcome.positions,
        backtest: summary,
        rates: None,
        after_inflation: None,
        date: made,
    };
    assert!(report::plain(&facts, "Note").contains("% not invested"));
    let sheet = report::fact_sheet(&facts);
    assert!(
        sheet["target_asset_class_mix_pct"]["cash"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    let held = sheet["illustrative_portfolio"].as_array().unwrap();
    assert!(held.iter().any(|p| p["asset_class"] == "cash"));
    assert!(report::prompt(&facts).contains("Cash, earning nothing"));
}

#[test]
fn good_gold_takes_the_excess_as_before() {
    let run = run(0.13, 0.16, Some(400_000.0), true);
    assert_eq!(weight(&run, "cash"), 0.0, "{}", said(&run));
    assert!(weight(&run, "gold") > run.outcome.assessment.ideal_mix["gold"] + 1.0);
    assert!(said(&run).contains("gold takes"), "{}", said(&run));
    assert!(
        said(&run).contains("chance of reaching the target"),
        "{}",
        said(&run)
    );
}

#[test]
fn a_tie_or_no_chance_to_compare_keeps_gold() {
    for target in [Some(1.0), None] {
        let run = run(0.06, -0.05, target, true);
        assert_eq!(weight(&run, "cash"), 0.0, "{target:?}: {}", said(&run));
        assert!(said(&run).contains("gold takes"), "{}", said(&run));
    }
}

#[test]
fn debt_funds_are_suggested_only_when_not_ticked() {
    assert!(!said(&run(0.13, 0.16, MODEST, true)).contains("Tick Mutual Funds/ETFs"));
    assert!(said(&run(0.13, 0.16, MODEST, false)).contains("Tick Mutual Funds/ETFs"));
}

/// No equity passes at Conservative over these histories, so only gold is left.
fn all_gold(funds_ticked: bool) -> Run {
    let calm = serde_json::json!({"risk": "Conservative"});
    run_with(-0.2, 0.05, MODEST, funds_ticked, calm)
}

fn gold_only_warnings(run: &Run) -> Vec<&String> {
    let warnings = run.outcome.assessment.warnings.iter();
    warnings
        .filter(|w| w.starts_with(backtester::GOLD_ONLY_WARNING))
        .collect()
}

#[test]
fn all_gold_is_said_plainly_with_what_would_be_safer() {
    for (ticked, next) in [
        (
            false,
            "Tick Mutual Funds/ETFs so that they can be considered.",
        ),
        (true, "None passed this goal's limits in this screen."),
    ] {
        let run = all_gold(ticked);
        assert!(
            (weight(&run, "gold") - 100.0).abs() < 0.05,
            "{}",
            said(&run)
        );
        let found = gold_only_warnings(&run);
        assert_eq!(found.len(), 1, "{}", said(&run));
        for part in [
            "Gold prices can fall a lot",
            "once fell ",
            "Debt mutual funds or liquid mutual funds, or a mix of debt funds and gold, would be the safer choice, though they can lose money too.",
            next,
        ] {
            assert!(found[0].contains(part), "{part}: {}", found[0]);
        }
        assert_eq!(found[0].contains("Tick "), !ticked, "{}", found[0]);
        // Nothing else warns about gold.
        assert!(!said(&run).contains("Gold swung"), "{}", said(&run));
        assert!(!said(&run).contains("gold takes"), "{}", said(&run));
    }
}

#[test]
fn gold_beside_something_else_gets_no_such_warning() {
    for run in [
        run(0.06, -0.05, MODEST, true),
        run(0.13, 0.16, MODEST, false),
    ] {
        assert!(weight(&run, "gold") < 99.0);
        assert!(gold_only_warnings(&run).is_empty(), "{}", said(&run));
    }
}

/// A debt fund passed and the mix still has none: that is said, not "none passed".
/// The swing note is part of the one warning.
#[test]
fn a_passing_debt_fund_left_out_is_said_and_gold_is_warned_about_once() {
    let run = all_gold(true);
    let mut assessment = run.outcome.assessment.clone();
    assessment.warnings = vec!["Gold swung about 30% over the past year.".into()];
    let mut screened = run.outcome.shortlist.clone();
    let mut debt = screened[0].clone();
    debt.asset_class = "debt".into();
    screened.push(debt);
    backtester::warn_gold_only(
        &mut assessment,
        &run.outcome.positions,
        &screened,
        &run.prefs.instruments,
    );
    assert_eq!(assessment.warnings.len(), 1);
    let text = &assessment.warnings[0];
    assert!(text.contains("Some passed the screen"), "{text}");
    assert!(
        text.ends_with("Gold swung about 30% over the past year."),
        "{text}"
    );
}
