//! What rates change in a whole analysis, on the prices of the parity fixture.

use aifrs_backend::backtest::metrics::adjust_unit_changes;
use aifrs_backend::db::Db;
use aifrs_backend::model::{AssetRef, UserPrefs};
use aifrs_backend::pipeline::{analyst, backtester, researcher, whatif};
use aifrs_backend::rates::{self, Kind, Rates, Typed};
use aifrs_backend::series::{Series, from_day_number};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

type Prices = HashMap<String, Series>;

fn fixture() -> Value {
    let path = format!(
        "{}/tests/fixtures/pipeline.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn series(entry: &Value) -> Series {
    let days: Vec<u64> = serde_json::from_value(entry[0].clone()).unwrap();
    let values: Vec<f64> = serde_json::from_value(entry[1].clone()).unwrap();
    let points = days.iter().map(|d| from_day_number(*d as i64)).zip(values);
    adjust_unit_changes(&Series::from_points(points.collect()))
}

/// The shipped rates with a 10-year yield low enough to hold debt down.
fn low_yield() -> Rates {
    let db = Db::in_memory().unwrap();
    let today = jiff::civil::date(2026, 12, 27);
    let typed = Typed {
        value_pct: 0.5,
        as_of: today,
    };
    rates::keep(&db, &[(Kind::TenYear, Some(typed))]).unwrap();
    rates::current(&db, today)
}

fn assumed(outcome: &backtester::Outcome, years: f64) -> f64 {
    let positions = &outcome.positions;
    let total: f64 = positions.iter().map(|p| p.weight_pct).sum();
    positions
        .iter()
        .map(|p| p.weight_pct / total * rates::expected_pct(&p.asset_class, Some(0.5), years))
        .sum()
}

#[test]
fn an_analysis_with_rates_uses_them_and_says_so() {
    let fixture = fixture();
    let prices: Prices = fixture["prices"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(ticker, entry)| (ticker.clone(), series(entry)))
        .collect();
    let downloaded: BTreeMap<String, Series> = fixture["benchmarks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap().to_string())
        .map(|t| (t.clone(), prices[&t].clone()))
        .collect();
    let used = low_yield();
    let mut with_debt = 0;
    for (name, scenario) in fixture["scenarios"].as_object().unwrap() {
        let prefs: UserPrefs = serde_json::from_value(scenario["prefs"].clone()).unwrap();
        let universe: Vec<AssetRef> = serde_json::from_value(scenario["universe"].clone()).unwrap();
        let metrics = researcher::universe_metrics(&universe, &prices, &Default::default());
        let screen = analyst::screen(&metrics, &prefs, &[]);
        let shortlist = analyst::shortlist(&screen.eligible, true);
        let run = |rates: Option<&Rates>, universe: &[AssetRef]| {
            backtester::analyse(&backtester::Inputs {
                rates,
                shortlist: &shortlist,
                assessment: &screen.assessment,
                prefs: &prefs,
                seed: name,
                prices: &prices,
                downloaded: &downloaded,
                universe,
            })
            .unwrap_or_else(|e| panic!("{name}: {}", e.0))
        };
        let (plain, dated) = (run(None, &universe), run(Some(&used), &universe));
        // Each return is measured against the safe rate of its own date.
        assert_ne!(
            plain.summary.portfolio.sharpe_ratio, dated.summary.portfolio.sharpe_ratio,
            "{name}"
        );
        let said = |o: &backtester::Outcome| o.summary.limitations.join(" ");
        assert!(said(&plain).contains("flat 6% a year risk-free"), "{name}");
        assert!(said(&dated).contains("yield of its own year"), "{name}");
        assert!(
            !said(&dated).contains("flat 6%"),
            "{name}: {}",
            said(&dated)
        );
        assert!(said(&dated).contains("bond yield of 0.5%"), "{name}");

        let years = screen.assessment.horizon_years;
        let Some(outcome) = &dated.summary.goal_outcome else {
            continue;
        };
        if !dated.positions.iter().any(|p| p.asset_class == "debt") {
            continue;
        }
        with_debt += 1;
        // Expected debt returns follow the bond yield.
        let history = outcome.history_return_pct.unwrap();
        let near = |found: f64, years: f64| {
            let expected = assumed(&dated, years).min(history);
            assert!(
                (found - expected).abs() <= 0.02,
                "{name}: {found} {expected}"
            );
        };
        near(outcome.assumed_return_pct.unwrap(), years);
        // Without debt funds to compare with, the benchmark is named after the yields.
        let label = |rates| run(rates, &[]).summary.benchmark_label;
        let (flat, bills) = (label(None), label(Some(&used)));
        assert!(flat.contains("6% debt accrual"), "{name}: {flat}");
        assert!(bills.contains("Treasury bill accrual"), "{name}: {bills}");
        // And, asked about another horizon, the yield's share of it changes.
        let analysis = whatif::Analysis {
            prefs: &prefs,
            assessment: &dated.assessment,
            positions: &dated.positions,
            backtest: &dated.summary,
            saved: Some(&dated.saved),
            id: name,
        };
        let mut values = analysis.start().values;
        values.horizon_years = if years > 5.0 { 1.0 } else { 9.0 };
        let other = values.horizon_years;
        let answer = analysis.answer(&values).unwrap();
        near(
            answer.goal_outcome.unwrap().assumed_return_pct.unwrap(),
            other,
        );
    }
    assert!(with_debt > 0);
}
