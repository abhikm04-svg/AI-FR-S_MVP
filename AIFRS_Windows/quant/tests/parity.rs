//! Every answer in `fixtures/parity.json` was written by the Python backend (see
//! `parity/generate.py`). Rust rebuilds the same inputs and must agree: text, counts and
//! dates exactly, numbers to within `TOLERANCE`.

use aifrs_quant::models::{AssetClass, AssetMetrics, AssetRef, GoalAssessment, Mix, Risk, UserPrefs};
use aifrs_quant::rng::Rng;
use aifrs_quant::series::Series;
use aifrs_quant::simulation::{self, GoalTarget};
use aifrs_quant::{Prices, asset, backtester, benchmark, dates, goals, metrics, pyfmt, scoring, screen};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::LazyLock;

/// Relative above 1, absolute below.
const TOLERANCE: f64 = 1e-9;
const MARKET_SEED: u32 = 99;

static FIXTURE: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("fixtures/parity.json")).expect("the fixture is JSON"));
static MARKET: LazyLock<Vec<f64>> = LazyLock::new(|| {
    let mut rng = Rng::new(MARKET_SEED);
    (0..5000).map(|_| rng.random()).collect()
});

fn list(value: &Value) -> &Vec<Value> {
    value.as_array().expect("a list")
}

fn read<T: for<'a> Deserialize<'a>>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap_or_else(|e| panic!("{e}: {value}"))
}

fn differences(path: &str, ours: &Value, theirs: &Value, out: &mut Vec<String>) {
    match (ours, theirs) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            // A capped return equals its ceiling, such as 9.575%, up to the last binary digit, and
            // that digit decides which way two decimals round. Only this field may differ by 0.01.
            let is_tie = path.ends_with(".assumed_return_pct") && (a - b).abs() < 0.0101;
            if (a - b).abs() > TOLERANCE * b.abs().max(1.0) && !is_tie {
                out.push(format!("{path}: {a} is not {b}"));
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                differences(&format!("{path}[{i}]"), a, b, out);
            }
        }
        (Value::Object(a), Value::Object(b)) if a.keys().eq(b.keys()) => {
            for (key, value) in a {
                differences(&format!("{path}.{key}"), value, &b[key], out);
            }
        }
        _ if ours == theirs => {}
        _ => out.push(format!("{path}: {ours} is not {theirs}")),
    }
}

#[track_caller]
fn check(what: &str, ours: impl Serialize, theirs: &Value) {
    let ours = serde_json::to_value(ours).expect("our answer is JSON");
    let mut wrong = Vec::new();
    differences(what, &ours, theirs, &mut wrong);
    assert!(wrong.is_empty(), "{} differences:\n{}", wrong.len(), wrong[..wrong.len().min(20)].join("\n"));
}

fn one() -> f64 {
    100.0
}

/// How `generate.py` makes a price history.
#[derive(Deserialize)]
struct Recipe {
    seed: u32,
    drift: f64,
    swing: f64,
    shared: f64,
    own: f64,
    days: i32,
    #[serde(default)]
    daily: bool,
    #[serde(default)]
    ends_before: i32,
    #[serde(default = "one")]
    start: f64,
    #[serde(default)]
    jumps: Vec<(i32, f64)>,
}

fn prices(recipe: &Value) -> Series {
    let r: Recipe = read(recipe);
    let mut rng = Rng::new(r.seed);
    let last = dates::from_civil(2026, 6, 30) - r.ends_before;
    let market_start = dates::from_civil(2014, 1, 1);
    let mut value = r.start;
    let mut series = Series::default();
    for i in 0..r.days {
        let noise = rng.random();
        let day = last - (r.days - 1 - i);
        let is_weekend = (day + 3).rem_euclid(7) >= 5; // 1 January 1970 was a Thursday
        if is_weekend && !r.daily {
            continue;
        }
        let shared = MARKET[(day - market_start) as usize];
        value *= 1.0 + r.drift + r.swing * (r.shared * (shared - 0.5) + r.own * (noise - 0.5));
        for (at, factor) in &r.jumps {
            if *at == i {
                value *= factor;
            }
        }
        series.days.push(day);
        series.values.push(value);
    }
    series
}

fn named_series(name: &str) -> Series {
    let case = list(&FIXTURE["series"]).iter().find(|c| c["name"] == name).expect("a known series");
    prices(&case["recipe"])
}

fn price_table(recipes: &Value) -> Prices {
    recipes.as_object().unwrap().iter().map(|(t, r)| (t.clone(), prices(r))).collect()
}

fn curve(points: &[(dates::Day, f64)]) -> Vec<(String, f64)> {
    points.iter().map(|(day, value)| (dates::iso(*day), *value)).collect()
}

#[test]
fn numpys_random_stream_is_reproduced_exactly() {
    for case in list(&FIXTURE["random"]) {
        let (seed, n) = (read(&case["seed"]), read(&case["n"]));
        let mut rng = Rng::new(seed);
        let first: Vec<u32> = (0..5).map(|_| rng.below(n)).collect();
        let doubles: Vec<f64> = (0..4).map(|_| rng.random()).collect();
        let second: Vec<u32> = (0..8).map(|_| rng.below(n)).collect();
        assert_eq!(json!([first, doubles, second]), json!([case["first"], case["doubles"], case["second"]]), "{case}");
    }
}

#[test]
fn numbers_round_and_print_as_in_python() {
    let f = &FIXTURE["formatting"];
    let numbers: Vec<f64> = read(&f["numbers"]);
    let texts = |format: fn(f64) -> String| numbers.iter().map(|n| format(*n)).collect::<Vec<_>>();
    for digits in 0..=4 {
        let rounded: Vec<f64> = numbers.iter().map(|n| pyfmt::round(*n, digits)).collect();
        assert_eq!(rounded, read::<Vec<f64>>(&f["round"][digits.to_string()]), "{digits} digits");
    }
    check("general", texts(pyfmt::g), &f["general"]);
    check("thousands", texts(pyfmt::thousands), &f["thousands"]);
    check("whole", texts(|n| format!("{n:.0}")), &f["whole"]);
    check("tenth", texts(|n| format!("{n:.1}")), &f["tenth"]);
}

#[test]
fn single_series_metrics_agree() {
    for case in list(&FIXTURE["series"]) {
        let name = case["name"].as_str().unwrap();
        let close = prices(&case["recipe"]);
        check(name, json!([close.len(), close.values.last()]), &json!([case["rows"], case["last"]]));

        let adjusted = metrics::adjust_unit_changes(&close);
        let some = [0, close.len() / 3, close.len() / 2, close.len() - 1]
            .map(|i| (dates::iso(adjusted.days[i]), adjusted.values[i]));
        check(name, some, &case["adjusted"]);

        let risk = metrics::risk_stats(&close).map(|s| {
            json!({
                "start": dates::iso(s.start), "end": dates::iso(s.end), "years": s.years,
                "periods_per_year": s.periods_per_year, "total_return": s.total_return, "cagr": s.cagr,
                "volatility": s.volatility, "downside_deviation": s.downside_deviation, "sharpe": s.sharpe,
                "sortino": s.sortino, "calmar": s.calmar, "max_drawdown": s.max_drawdown,
                "max_drawdown_days": s.max_drawdown_days, "var_95": s.var_95, "cvar_95": s.cvar_95,
            })
        });
        check(name, risk, &case["risk"]);

        let score = metrics::score_inputs(&close).map(|s| {
            let mut all = json!({"history_years": pyfmt::round(s.history_years, 2), "var_95_pct": s.var_95_pct});
            for (key, value) in metrics::SCORE_METRICS.iter().zip(s.row) {
                all[key] = json!(value);
            }
            all
        });
        check(name, score, &case["score"]);

        let rolled = metrics::rolling_year_returns(&close);
        check(name, json!({"count": rolled.len(), "total": rolled.iter().sum::<f64>()}), &case["rolling"]);
        let years: serde_json::Map<String, Value> =
            metrics::calendar_year_returns(&close).into_iter().map(|(y, r)| (y.to_string(), json!(r))).collect();
        check(name, years, &case["years"]);
        check(name, curve(&metrics::monthly_curve(&close)), &case["curve"]);
        check(name, simulation::monthly_returns(&close), &case["monthly"]);
    }
}

#[test]
fn benchmark_comparisons_agree() {
    let f = &FIXTURE["benchmark"];
    for case in list(&f["relative"]) {
        let [asset, bench] = ["asset", "bench"].map(|k| named_series(case[k].as_str().unwrap()));
        let stats = benchmark::benchmark_relative(&asset, &bench).map(|s| {
            json!({
                "alpha": s.alpha, "beta": s.beta, "tracking_error": s.tracking_error,
                "information_ratio": s.information_ratio, "up_capture": s.up_capture, "down_capture": s.down_capture,
                "correlation": s.correlation, "observations": s.observations,
            })
        });
        check(&format!("{} against {}", case["asset"], case["bench"]), stats, &case["stats"]);
    }

    let peers: Vec<Series> = list(&f["peers"]).iter().map(prices).collect();
    let debt = benchmark::peer_median_curve(&peers.iter().collect::<Vec<_>>()).expect("a debt curve");
    check("peers", curve(&metrics::monthly_curve(&debt)), &f["peer_curve"]);
    check("peer rows", debt.len(), &f["peer_rows"]);
    assert!(f["too_few_peers"].is_null());
    assert!(benchmark::peer_median_curve(&peers[..9].iter().collect::<Vec<_>>()).is_none());
    let short: Vec<Series> = list(&f["short_peers"]).iter().map(prices).collect();
    assert!(f["short_peer_curve"].is_null());
    assert!(benchmark::peer_median_curve(&short.iter().collect::<Vec<_>>()).is_none());

    let window = named_series("falling").days;
    for case in list(&f["policies"]) {
        let have = case["have"].as_str().unwrap();
        let mut legs = benchmark::select_benchmarks(&Prices::new(), have.contains("debt").then(|| debt.clone()));
        legs.equity = match have {
            "old equity" | "old equity, gold" => Some(prices(&f["old"])),
            _ => have.contains("equity").then(|| named_series("equity")),
        };
        legs.gold = have.contains("gold").then(|| named_series("14 months"));
        let policy = benchmark::policy_benchmark(&read::<Mix>(&case["mix"]), &legs, &window);
        let what = format!("{} with {have:?}", case["mix"]);
        check(&what, policy.as_ref().map_or(0, Series::len), &case["rows"]);
        check(&what, policy.map(|p| curve(&metrics::monthly_curve(&p))), &case["curve"]);
    }
}

#[test]
fn goal_rules_agree() {
    let f = &FIXTURE["goals"];
    for case in list(&f["grid"]) {
        let profile = goals::profile(case["goal"].as_str().unwrap()).expect("a known goal");
        let goal = goals::ResolvedGoal { profile, horizon_years: read(&case["years"]) };
        let ours = json!({
            "goal": profile.key, "label": profile.label, "summary": profile.summary, "years": goal.horizon_years,
            "mix": goal.ideal_mix(), "volatility": goal.volatility_cap_pct(), "drawdown": goal.drawdown_limit_pct(),
            "history": goal.min_history_years(), "weights": goal.score_weights(),
        });
        check("goal", ours, case);
    }
    for case in list(&f["resolved"]) {
        let goal = goals::resolve_goal(&read::<UserPrefs>(&case["prefs"]));
        check(
            &case["prefs"].to_string(),
            json!([goal.profile.key, goal.horizon_years]),
            &json!([case["goal"], case["years"]]),
        );
    }
    for case in list(&f["targets"]) {
        check("target", goals::target_return_pct(case["text"].as_str().unwrap()), &case["value"]);
    }
    for case in list(&f["risks"]) {
        check("risk", screen::risk_cap_pct(&read::<Risk>(&case["risk"])), &case["cap"]);
    }
    for class in [AssetClass::Equity, AssetClass::Debt, AssetClass::Gold] {
        check(class.name(), goals::long_run_return_pct(class), &f["long_run"][class.name()]);
    }
}

#[test]
fn instruments_are_classified_alike() {
    for case in list(&FIXTURE["names"]) {
        let a: AssetRef = read(case);
        let category = a.category.as_deref();
        let investable = [2.0, 10.0].map(|years| scoring::is_investable_fund(&a.name, category, years));
        let ours = json!([asset::asset_class(&a), scoring::is_thematic_fund(&a.ticker, category), investable]);
        check(&case.to_string(), ours, &json!([case["asset_class"], case["thematic"], case["investable"]]));
    }
}

#[test]
fn simulations_agree() {
    for case in list(&FIXTURE["simulation"]) {
        let (name, args) = (case["name"].as_str().unwrap(), &case["args"]);
        let target = GoalTarget {
            horizon_years: read(&args["horizon_years"]),
            capital: args["capital"].as_f64(),
            amount: args["target_amount"].as_f64(),
            return_pct: args["target_return_pct"].as_f64(),
        };
        let history = named_series(case["series"].as_str().unwrap());
        let outcome = simulation::goal_outcome(&history, &target, name, read(&args["return_ceiling_pct"]));
        check(name, outcome, &case["outcome"]);
    }
}

fn run_scenario(case: &Value) {
    let f = &FIXTURE["pipeline"];
    let name = case["name"].as_str().unwrap();
    let prefs: UserPrefs = read(&case["prefs"]);
    let keep = case["keep"].as_i64().unwrap_or(0) as i32;

    let mut universe: Vec<AssetRef> = Vec::new();
    let mut history = Prices::new();
    for member in list(&f["universe"]) {
        let a: AssetRef = read(&member["asset"]);
        let is_wanted = match case["only"].as_array() {
            Some(only) => only.iter().any(|ticker| *ticker == a.ticker),
            None => member["on_request"] == false,
        };
        if !is_wanted || !prefs.instruments.contains(&a.instrument_type) {
            continue;
        }
        if !member["recipe"].is_null() {
            let mut recipe = member["recipe"].clone();
            if keep > 0 {
                recipe["days"] = json!(recipe["days"].as_i64().unwrap().min(keep.into()));
            }
            history.insert(a.ticker.clone(), prices(&recipe));
        }
        universe.push(a);
    }

    let scanned = asset::compute_universe_metrics(&universe, &history);
    check(name, &scanned, &case["metrics"]);
    let goal = goals::resolve_goal(&prefs);
    let screened = screen::screen_for_goal(&scanned, &goal, screen::risk_cap_pct(&prefs.risk), &prefs.instruments);
    check(name, &screened.assessment, &case["assessment"]);
    check(name, screen::no_match_message(&screened.assessment), &case["message"]);
    // What is stored must come back unchanged.
    assert_eq!(read::<GoalAssessment>(&case["assessment"]).target_mix, screened.assessment.target_mix);
    if screened.eligible.is_empty() {
        assert!(case["shortlist"].is_null(), "{name}: Python shortlisted something");
        return;
    }

    let shortlist = screen::shortlist(&screened.eligible);
    check(name, &shortlist, &case["shortlist"]);
    assert_eq!(read::<Vec<AssetMetrics>>(&case["shortlist"]), shortlist, "{name}");

    let mut held: Prices = shortlist.iter().map(|m| (m.ticker.clone(), history[&m.ticker].clone())).collect();
    if keep < 0 {
        for series in held.values_mut() {
            *series = Series::new(
                series.days[series.len() - keep.unsigned_abs() as usize..].to_vec(),
                series.values[series.len() - keep.unsigned_abs() as usize..].to_vec(),
            );
        }
    } else if case["keep"] == 0 {
        held.clear();
    }
    let indices = match case["indices"].as_str().unwrap() {
        "all" => price_table(&f["indices"]),
        "young proxy" => price_table(&f["young_proxy"]),
        _ => Prices::new(),
    };
    let result = backtester::analyse(backtester::Input {
        shortlist,
        assessment: screened.assessment,
        prefs: &prefs,
        seed: name,
        prices: &held,
        indices: &indices,
        universe: &universe,
        universe_prices: case["cached"].as_bool().unwrap().then_some(&history),
    });
    match result {
        Err(message) => check(name, message, &case["error"]),
        Ok(o) => {
            let mut ours = json!({
                "shortlist": o.shortlist, "assessment": o.assessment, "positions": o.positions, "summary": o.summary,
            });
            let mut theirs = case["result"].clone();
            // Python orders holdings of equal weight by the last binary digit of the weight.
            for side in [&mut ours, &mut theirs] {
                let positions = side["positions"].as_array_mut().unwrap();
                assert!(positions.is_sorted_by_key(|p| -p["weight_pct"].as_f64().unwrap()), "{name}: largest first");
                positions.sort_by(|a, b| {
                    let key = |p: &Value| (-p["weight_pct"].as_f64().unwrap(), p["ticker"].to_string());
                    key(a).partial_cmp(&key(b)).unwrap()
                });
            }
            check(name, ours, &theirs);
        }
    }
}

/// The screen, portfolio, backtest, simulation, walk-forward and out-of-sample results of
/// whole runs. Each scenario gets a thread, so the test takes as long as the slowest one.
#[test]
fn whole_runs_agree() {
    std::thread::scope(|threads| {
        for case in list(&FIXTURE["pipeline"]["scenarios"]) {
            threads.spawn(|| run_scenario(case));
        }
    });
}
