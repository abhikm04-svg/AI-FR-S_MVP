//! The Rust analysis against fixtures written by the Python code (`parity/generate.py`).
//! Text, choices and rounded numbers must be equal; unrounded floats to 1e-9 relative.

use aifrs_backend::analysis::{goals, scoring};
use aifrs_backend::backtest::metrics::adjust_unit_changes;
use aifrs_backend::backtest::portfolio::Prices;
use aifrs_backend::backtest::random::Pcg64;
use aifrs_backend::model::{AssetRef, UserPrefs};
use aifrs_backend::pipeline::{analyst, backtester, researcher};
use aifrs_backend::series::Series;
use aifrs_backend::series::from_day_number;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const TOLERANCE: f64 = 1e-9;

/// One documented exception. A capped `assumed_return_pct` is the ceiling itself, a
/// weighted average such as 10.025 that sits exactly on a rounding boundary, so the
/// last bit of `log1p`/`expm1` (which NumPy computes differently from one CPU to the
/// next) decides the second decimal. One unit there is allowed.
const ON_A_ROUNDING_BOUNDARY: (&str, f64) = (".assumed_return_pct", 0.01);

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture exists"))
        .expect("the fixture is JSON")
}

/// Every place where `actual` differs from `expected`.
fn differences(path: &str, expected: &Value, actual: &Value, out: &mut Vec<String>) {
    match (expected, actual) {
        (Value::Number(e), Value::Number(a)) => {
            let (e, a) = (e.as_f64().unwrap(), a.as_f64().unwrap());
            let slack = if path.ends_with(ON_A_ROUNDING_BOUNDARY.0) {
                ON_A_ROUNDING_BOUNDARY.1
            } else {
                0.0
            };
            if (e - a).abs() > slack + TOLERANCE * e.abs().max(a.abs()).max(1.0) {
                out.push(format!("{path}: expected {e}, got {a}"));
            }
        }
        (Value::Object(e), Value::Object(a)) => {
            for key in e.keys().chain(a.keys().filter(|k| !e.contains_key(*k))) {
                let none = Value::Null;
                differences(
                    &format!("{path}.{key}"),
                    e.get(key).unwrap_or(&none),
                    a.get(key).unwrap_or(&none),
                    out,
                );
            }
        }
        (Value::Array(e), Value::Array(a)) if e.len() == a.len() => {
            for (i, (e, a)) in e.iter().zip(a).enumerate() {
                differences(&format!("{path}[{i}]"), e, a, out);
            }
        }
        _ if expected == actual => {}
        _ => out.push(format!("{path}: expected {expected}, got {actual}")),
    }
}

#[track_caller]
fn assert_matches(what: &str, expected: &Value, actual: &Value) {
    let mut found = Vec::new();
    differences(what, expected, actual, &mut found);
    let shown = found
        .iter()
        .take(12)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    assert!(found.is_empty(), "{} differences:\n{shown}", found.len());
}

fn series(entry: &Value) -> Series {
    let days: Vec<u64> = serde_json::from_value(entry[0].clone()).unwrap();
    let values: Vec<f64> = serde_json::from_value(entry[1].clone()).unwrap();
    let points = days.iter().map(|d| from_day_number(*d as i64)).zip(values);
    adjust_unit_changes(&Series::from_points(points.collect()))
}

/// Said differently here on purpose: the Python code blames the instruments where the
/// person simply did not tick gold. The new words must be exactly these.
fn said_here(expected: &Value) -> Value {
    let mut expected = expected.clone();
    let warnings = expected.get_mut("warnings").and_then(Value::as_array_mut);
    for warning in warnings.into_iter().flatten() {
        let text = warning.as_str().expect("a warning");
        if let Some(rest) =
            text.strip_prefix("Your selected instruments cannot hold gold, which is ")
        {
            let share = rest.split(' ').next().expect("a share");
            *warning = json!(format!(
                "Gold/Commodities was not ticked, so no gold was considered and its {share} share \
                 was moved to the other asset classes."
            ));
        }
    }
    expected
}

#[test]
fn the_pipeline_matches_python() {
    let fixture = fixture("pipeline");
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

    for (name, scenario) in fixture["scenarios"].as_object().unwrap() {
        let mut prefs: UserPrefs = serde_json::from_value(scenario["prefs"].clone()).unwrap();
        // The web app's selection rules: this app's own differ on purpose (PLAN.md).
        prefs.web_rules = true;
        let universe: Vec<AssetRef> = serde_json::from_value(scenario["universe"].clone()).unwrap();

        let mut metrics = researcher::universe_metrics(&universe, &prices, &Default::default());
        // The category is kept for this app's own rules; the web app's metrics lack it.
        metrics.iter_mut().for_each(|m| m.category = None);
        assert_matches(
            &format!("{name} metrics"),
            &scenario["metrics"],
            &json!(metrics),
        );

        let screen = analyst::screen(&metrics, &prefs, &[]);
        assert_matches(
            &format!("{name} screen"),
            &said_here(&scenario["screen"]),
            &json!(screen.assessment),
        );
        let eligible: Vec<Value> = screen
            .eligible
            .iter()
            .map(|m| json!([m.ticker, m.goal_score]))
            .collect();
        assert_matches(
            &format!("{name} eligible"),
            &scenario["eligible"],
            &json!(eligible),
        );
        assert_eq!(
            scenario["no_match"],
            json!(scoring::no_match_message(&screen.assessment))
        );

        let shortlist = analyst::shortlist(&screen.eligible, false);
        let outcome = backtester::analyse(&backtester::Inputs {
            rates: None,
            shortlist: &shortlist,
            assessment: &screen.assessment,
            prefs: &prefs,
            seed: &format!("seed-{name}"),
            prices: &prices,
            downloaded: &downloaded,
            universe: &universe,
        })
        .unwrap_or_else(|e| panic!("{name}: {}", e.0));
        let mut actual = json!({
            "shortlist": outcome.shortlist,
            "assessment": outcome.assessment,
            "positions": outcome.positions,
            "summary": outcome.summary,
        });
        // The monthly amount worked back from a target is new here; the Python
        // code has no figure to compare it with. Every other figure must match.
        if let Some(goal) = actual["summary"]["goal_outcome"].as_object_mut() {
            for added in [
                "needed_for_inr",
                "needed_monthly_inr",
                "needed_monthly_likely_inr",
            ] {
                assert_eq!(
                    goal.remove(added).is_some(),
                    prefs.target_amount.is_some(),
                    "{name} {added}"
                );
            }
        }
        // Rupees are grouped the Indian way here and in thousands there: the digits must be the same.
        let mut expected = scenario["result"].clone();
        expected["assessment"] = said_here(&expected["assessment"]);
        for side in [&mut expected, &mut actual] {
            if let Some(text) = side.pointer_mut("/summary/goal_outcome/target_description") {
                let plain = text.as_str().expect("a description").replace(',', "");
                *text = json!(plain);
            }
        }
        assert_matches(&format!("{name} result"), &expected, &actual);
    }
}

#[test]
fn the_random_stream_matches_numpy() {
    for case in fixture("random").as_array().unwrap() {
        let seed = u32::try_from(case["seed"].as_u64().unwrap()).unwrap();
        let n = u32::try_from(case["n"].as_u64().unwrap()).unwrap();
        let mut rng = Pcg64::new(seed);
        let first: Vec<u32> = (0..7).map(|_| rng.integer_below(n)).collect();
        let flags: Vec<f64> = (0..5).map(|_| rng.random()).collect();
        let second: Vec<u32> = (0..8).map(|_| rng.integer_below(n)).collect();
        let third: Vec<f64> = (0..3).map(|_| rng.random()).collect();
        assert_eq!(case["first"], json!(first), "seed {seed}");
        assert_eq!(case["flags"], json!(flags), "seed {seed}");
        assert_eq!(case["second"], json!(second), "seed {seed}");
        assert_eq!(case["third"], json!(third), "seed {seed}");
    }
}

#[test]
fn classification_matches_python() {
    let fixture = fixture("classification");
    let rows = fixture.as_array().unwrap();
    assert!(rows.len() > 500);
    for row in rows {
        let text = |key: &str| row[key].as_str().unwrap();
        let (ticker, name) = (text("ticker"), text("name"));
        let category = row["category"].as_str();
        let actual = json!({
            "ticker": ticker,
            "name": name,
            "instrument_type": text("instrument_type"),
            "category": category,
            "asset_class": scoring::classify_asset(ticker, name, text("instrument_type"), category),
            "thematic": scoring::is_thematic_fund(ticker, category),
            "investable_2y": scoring::is_investable_fund(name, category, 2.0),
            "investable_10y": scoring::is_investable_fund(name, category, 10.0),
            "goal_from_text": goals::classify_goal_text(name),
            "legacy_years": goals::legacy_horizon_years(name),
        });
        assert_matches(name, row, &actual);
    }
}
