//! No input, however wrong, may make the analysis panic or overflow.

use aifrs_backend::analysis::{goals, scoring};
use aifrs_backend::backtest::portfolio::Prices;
use aifrs_backend::backtest::{metrics, simulation};
use aifrs_backend::model::{AssetRef, Risk, UserPrefs};
use aifrs_backend::pipeline::{analyst, backtester, researcher};
use aifrs_backend::report;
use aifrs_backend::series::{self, Series};
use aifrs_backend::sessions::RunState;
use proptest::prelude::*;
use std::collections::BTreeMap;

/// Prices a source could send: mostly ordinary, sometimes nonsense.
fn price() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => 1.0..1000.0,
        1 => Just(0.0),
        1 => Just(-5.0),
        1 => Just(1e-300),
        1 => Just(1e300),
        1 => Just(f64::NAN),
        1 => Just(f64::INFINITY),
    ]
}

/// Any number of days, anywhere from 1900 to 2100, with gaps, repeats and no order.
fn any_series() -> impl Strategy<Value = Series> {
    prop::collection::vec((-25_000_i64..47_000, price()), 0..60).prop_map(|points| {
        Series::from_points(
            points
                .into_iter()
                .map(|(day, v)| (series::from_day_number(day), v))
                .collect(),
        )
    })
}

/// Years of history that a screen would take seriously: a gentle climb with a
/// wobble, and in one case in four some nonsense in it or no movement at all.
fn long_series() -> impl Strategy<Value = Series> {
    (
        0_i64..30,
        900_usize..1600,
        2_i64..5,
        0.0..0.03,
        0.00005..0.001,
        any::<u8>(),
        prop::collection::vec(price(), 1..8),
    )
        .prop_map(|(start, count, step, wobble, climb, kind, odd)| {
            Series::from_points(
                (0..count)
                    .map(|i| {
                        let t = i as f64;
                        let usual = 100.0 * (1.0 + climb * t) * (1.0 + wobble * (t * 1.7).sin());
                        let value = match kind % 8 {
                            0 if i % 97 == 13 => odd[i % odd.len()],
                            1 => 100.0,
                            _ => usual,
                        };
                        let day = 18_000 + start + i as i64 * step;
                        (series::from_day_number(day), value)
                    })
                    .collect(),
            )
        })
}

fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        "[ 0-9.+a-z%₹-]{0,40}",
        "(buy|sell|hold|target|price|guaranteed|return|retire|home|₹|İ|ß|\n|#| |Disclaimer){0,30}",
    ]
}

fn exercise(close: &Series) {
    let cleaned = metrics::clean_prices(close);
    let adjusted = metrics::adjust_unit_changes(&cleaned);
    for s in [close, &cleaned, &adjusted] {
        let _ = (s.returns(), s.month_ends(), s.weekly(), s.last_date());
        let _ = metrics::drawdowns(&s.values);
        let _ = metrics::compute_risk_stats(s, &Default::default());
        let _ = metrics::rolling_returns(s);
        let _ = metrics::rolling_stats(s);
        let _ = metrics::calendar_year_returns(s);
        let _ = metrics::score_inputs(s, &Default::default());
        let _ = metrics::monthly_curve(s);
        let monthly = simulation::monthly_returns(s);
        let _ = simulation::annual_return_pct(&monthly);
        let _ = simulation::cap_annual_return(&monthly, 12.0);
    }
}

fn prefs(target: &str, capital: Option<f64>, amount: Option<f64>, years: f64) -> UserPrefs {
    UserPrefs {
        monthly_sip: capital.map(|c| c / 10.0),
        step_up_pct: amount.map(|_| 10.0),
        inflation_pct: capital.map(|_| 6.0),
        target_in_todays_money: capital.is_some() && amount.is_some(),
        tax: Some(aifrs_backend::model::TaxChoice {
            slab_pct: 30.0,
            slab_chosen: false,
            surcharge_pct: 25.0,
            exit_load_pct: 5.0,
            trading_cost_pct: 2.0,
        }),
        web_rules: false,
        instruments: vec!["Stocks".into(), "Mutual Funds/ETFs".into()],
        risk: Risk::One("Aggressive".into()),
        target_return: target.into(),
        horizon: String::new(),
        goal: "retirement".into(),
        capital,
        goal_type: Some("retirement".into()),
        horizon_years: Some(years),
        target_amount: amount,
    }
}

/// The whole analysis, screen to backtest, over whatever prices these are.
fn whole_run(histories: Vec<Series>, prefs: &UserPrefs) {
    let universe: Vec<AssetRef> = (0..histories.len())
        .map(|i| AssetRef {
            ticker: format!("A{i}.NS"),
            name: format!("Asset {i}"),
            instrument_type: if i % 2 == 0 {
                "Stocks"
            } else {
                "Mutual Funds/ETFs"
            }
            .into(),
            category: (i % 2 == 1).then(|| "Debt Scheme - Liquid Fund".into()),
        })
        .collect();
    let prices: Prices = universe
        .iter()
        .map(|a| a.ticker.clone())
        .zip(histories)
        .collect();
    let found = researcher::universe_metrics(&universe, &prices, &Default::default());
    let screened = analyst::screen(&found, prefs, &[]);
    let assessment = screened.assessment;
    let shortlist = analyst::shortlist(&screened.eligible, true);
    let result = backtester::analyse(&backtester::Inputs {
        rates: None,
        shortlist: &shortlist,
        assessment: &assessment,
        prefs,
        seed: "any",
        prices: &prices,
        downloaded: &BTreeMap::new(),
        universe: &universe,
    });
    // What is stored must read back: a non-finite figure would not.
    if let Ok(outcome) = result {
        let state = RunState {
            analyzed_metrics: outcome.shortlist,
            goal_assessment: Some(outcome.assessment),
            portfolio: outcome.positions,
            backtest: Some(outcome.summary),
            ..RunState::default()
        };
        let stored = serde_json::to_string(&state).unwrap();
        if let Err(error) = serde_json::from_str::<RunState>(&stored) {
            panic!("{error}: {stored}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn the_metrics_take_any_series(close in any_series()) {
        exercise(&close);
    }

    #[test]
    fn words_from_anywhere_are_safe(words in text(), name in text()) {
        let _ = goals::classify_goal_text(&words);
        let _ = goals::legacy_horizon_years(&words);
        let _ = goals::target_return_pct(&words);
        let _ = goals::resolve_goal(&prefs(&words, None, None, 5.0));
        let _ = scoring::classify_asset(&words, &name, &words, Some(&name));
        let _ = scoring::is_thematic_fund(&words, Some(&name));
        let _ = scoring::is_investable_fund(&words, Some(&name), 3.0);
        let _ = report::advice_wording(&words);
        let safe = report::with_disclaimer(&words);
        prop_assert!(safe.trim_end().ends_with(report::DISCLAIMER.trim()));
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn the_metrics_take_long_histories(close in long_series()) {
        exercise(&close);
    }

    #[test]
    fn a_whole_run_takes_any_prices(
        histories in prop::collection::vec(prop_oneof![long_series(), any_series()], 0..9),
        capital in prop::option::of(prop_oneof![1.0..1e11, Just(1e-9)]),
        amount in prop::option::of(1.0..1e12),
        years in 0.5..50.0,
        target in "(12|30\\+|6|)",
    ) {
        whole_run(histories, &prefs(&target, capital, amount, years));
    }
}
