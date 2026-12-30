//! Turns the shortlist into a portfolio and puts it through the backtest: history
//! against the policy benchmark, the goal simulation, the walk-forward check of the
//! screen and the out-of-sample run of the whole rule. Every number the report quotes
//! comes from here.

use crate::analysis::goals::{self, resolve_goal};
use crate::analysis::scoring::{
    Traits, g, is_thematic_fund, never_held, score_rows, score_with_safety, screen_for_goal,
};
use crate::analysis::selection;
use crate::backtest::benchmark::{self as bm, Benchmarks};
use crate::backtest::metrics::SafeRate;
use crate::backtest::metrics::elapsed_years;
use crate::backtest::oos::{Choice, walk_forward_portfolio};
use crate::backtest::portfolio::{self as pf, Prices};
use crate::backtest::simulation::{self, AfterInputs, GoalInputs, Holding};
use crate::backtest::tax::{self, Kind, Rules};
use crate::backtest::walkforward::walk_forward;
use crate::model::Scenarios;
use crate::model::{
    AssetMetrics, AssetRef, BacktestSummary, GoalAssessment, GoalOutcome, Mix, OutOfSampleResult,
    PortfolioPosition, Rebalancing, ScreenValidation, TaxChoice, UserPrefs,
};
use crate::num;
use crate::pipeline::analyst::{shortlist as pick_shortlist, volatility_cap};
use crate::pipeline::researcher::{MF_INSTRUMENT, asset_class_of, asset_metrics};
use crate::pipeline::scenarios::Base;
use crate::pipeline::whatif;
use crate::rates::{self, Rates};
use crate::series::Series;
use std::collections::{BTreeMap, HashMap};

const TARGET_REALISM_MARGIN_PCT: f64 = 1.0;

// S&P's SPIVA India scorecards report that roughly a quarter of funds are merged or
// closed within ten years, which is the bias a survivors-only universe carries.
pub const SURVIVORSHIP_LIMITATION: &str = "Only funds and stocks that exist today are tested, so ones that closed or merged are missing. S&P's SPIVA India scorecards find roughly a quarter of funds disappear within ten years, so every result here looks better than a real investor's would have. Free data sources cannot remove this.";
pub const IN_SAMPLE_LIMITATION: &str = "The holdings in the headline backtest were chosen using the same history they are tested on, so it is optimistic about them. The out-of-sample test re-runs the whole rule as it would have run in each past year, which is the fairer guide.";
pub const FIXED_LIMITATIONS: [&str; 4] = [
    "The first and last calendar years in the table are partial years.",
    "Sharpe and Sortino ratios use a flat 6% a year risk-free rate for the whole period.",
    "Trading costs, exit loads and taxes are not modelled. Fund returns come from NAVs, which are already net of running costs, but no free source lists each fund's expense ratio, so costs are not part of the score.",
    "Past performance does not predict future returns. This is analysis, not investment advice.",
];

/// The rates an analysis was made with, as far as the limitations name them.
#[derive(Clone, Copy)]
struct UsedRates {
    ten_year_pct: f64,
    debt_pct: f64,
}

fn simulation_limitation(rates: Option<UsedRates>) -> String {
    let debt = rates.map_or_else(
        || format!("{}%", g(goals::LONG_RUN_DEBT_PCT)),
        |used| {
            format!(
                "{}%, between today's 10-year bond yield of {}% and {}% over ten years",
                g(used.debt_pct),
                g(used.ten_year_pct),
                g(goals::LONG_RUN_DEBT_PCT)
            )
        },
    );
    format!(
        "The goal-outcome simulation resamples this window's monthly returns, so its swings are no worse than the window's. Its average return is capped at long-run assumptions (equity {}%, debt {debt}, gold {}% a year), which are judgement calls, not forecasts.",
        g(goals::LONG_RUN_EQUITY_PCT),
        g(goals::LONG_RUN_GOLD_PCT)
    )
}

const DATED_SAFE_LIMITATION: &str = "Sharpe and Sortino ratios measure each return against the 91-day Treasury bill yield of its own year.";

fn benchmark_limitation(benchmarks: &Benchmarks, dated: bool) -> String {
    let equity = if benchmarks.equity_key == bm::EQUITY_TR_PROXY {
        "the equity benchmark is the Nifty 50 total return, taken from the NAV of a Nifty 50 index fund (dividends reinvested, net of its roughly 0.2% fee, so it slightly understates the index)"
    } else {
        "the equity benchmark is the Nifty 50 price index, which leaves out dividends and so understates what the market paid"
    };
    let debt = if benchmarks.debt.is_some() {
        "the debt benchmark is the median return of today's open-ended debt funds, because no free debt index series exists (it includes longer-duration funds that take more risk than a short-horizon goal would)"
    } else if dated {
        "the debt benchmark grows at each year's 91-day Treasury bill yield, because no free debt index series exists"
    } else {
        "the debt benchmark is a flat 6% a year accrual, because no free debt index series exists"
    };
    format!("Benchmarks: {equity}; {debt}.")
}

/// What is said instead of "not modelled" when the after-tax view was asked for.
const TAXES_SHOWN_BESIDE: &str = "The backtest, benchmark and out-of-sample figures are before tax and costs; only the goal outcome and the rebalancing line show them. Fund returns come from NAVs, which are already net of running costs, but no free source lists each fund's expense ratio, so costs are not part of the score.";

fn limitations(
    benchmarks: &Benchmarks,
    notes: Vec<String>,
    taxed: bool,
    rates: Option<UsedRates>,
) -> Vec<String> {
    let mut out = notes;
    out.push(SURVIVORSHIP_LIMITATION.into());
    out.push(IN_SAMPLE_LIMITATION.into());
    out.push(benchmark_limitation(benchmarks, rates.is_some()));
    out.push(simulation_limitation(rates));
    out.extend(FIXED_LIMITATIONS.map(|line| {
        if rates.is_some() && line.starts_with("Sharpe and Sortino") {
            DATED_SAFE_LIMITATION.into()
        } else if taxed && line.starts_with("Trading costs, exit loads and taxes") {
            TAXES_SHOWN_BESIDE.into()
        } else {
            line.into()
        }
    }));
    out
}

/// The shortlist could not be turned into a tested portfolio; the message is safe to
/// show to the person.
#[derive(Debug, PartialEq)]
pub struct BacktestError(pub String);

pub struct Outcome {
    pub shortlist: Vec<AssetMetrics>,
    pub assessment: GoalAssessment,
    pub positions: Vec<PortfolioPosition>,
    pub summary: BacktestSummary,
    /// What later "what if?" questions are answered from.
    pub saved: whatif::Saved,
    pub scenarios: Option<Scenarios>,
}

/// The analyst's rule as it would have run at a past date: the same gates and score
/// weights, on the trailing year only. `current` is this app's rules, not the web app's.
fn goal_scores(
    assessment: &GoalAssessment,
    rows: &[BTreeMap<&str, f64>],
    groups: &[&str],
    current: bool,
) -> Vec<Option<f64>> {
    let scores = if current {
        score_with_safety(&mut rows.to_vec(), groups, &assessment.score_weights)
    } else {
        score_rows(rows, groups, &assessment.score_weights)
    };
    scores
        .into_iter()
        .zip(rows.iter().zip(groups))
        .map(|(score, (row, group))| {
            let limit = if current && *group == goals::GOLD {
                selection::GOLD_SWING_LIMIT_PCT
            } else {
                assessment.effective_max_volatility_pct
            };
            let too_volatile = row.get("vol_hist_pct").is_some_and(|v| *v > limit);
            let too_deep = row
                .get("max_drawdown_pct")
                .is_some_and(|v| *v < assessment.max_drawdown_limit_pct);
            score.filter(|_| !(too_volatile || too_deep))
        })
        .collect()
}

/// The assets the screen check ranks, each with its class.
fn ranked(
    universe: &[AssetRef],
    universe_prices: &Prices,
    assessment: &GoalAssessment,
    risk: Option<&str>,
) -> Vec<(String, String)> {
    universe
        .iter()
        .filter(|a| universe_prices.contains_key(&a.ticker))
        .filter_map(|a| {
            let class = asset_class_of(a);
            // What these rules never hold is not ranked either.
            let never = risk.is_some_and(|risk| {
                let traits = Traits {
                    class,
                    ticker: &a.ticker,
                    name: &a.name,
                    category: a.category.as_deref(),
                    thematic: a.instrument_type == MF_INSTRUMENT
                        && is_thematic_fund(&a.ticker, a.category.as_deref()),
                };
                never_held(&traits, assessment.horizon_years, risk).is_some()
            });
            (!never && assessment.target_mix.contains_key(class))
                .then(|| (a.ticker.clone(), class.to_string()))
        })
        .collect()
}

fn validate_screen(
    universe: &[AssetRef],
    universe_prices: &Prices,
    assessment: &GoalAssessment,
    safe: &SafeRate,
    risk: Option<&str>,
) -> Result<ScreenValidation, &'static str> {
    let groups = ranked(universe, universe_prices, assessment, risk);
    walk_forward(
        universe_prices,
        &groups,
        &|rows, labels| goal_scores(assessment, rows, labels, risk.is_some()),
        safe,
    )
    .ok_or("Screen validation was skipped: too few assets had enough history to test the screen.")
}

/// What the median open-ended debt fund returned: the debt leg of the benchmark.
pub fn debt_peer_curve(universe: &[AssetRef], universe_prices: &Prices) -> Option<Series> {
    let peers: Vec<&Series> = universe
        .iter()
        .filter(|a| a.instrument_type == MF_INSTRUMENT && asset_class_of(a) == goals::DEBT)
        .filter_map(|a| universe_prices.get(&a.ticker))
        .collect();
    bm::peer_median_curve(&peers)
}

/// Runs the whole rule (gates, goal score, shortlist, portfolio) on the history known
/// at each past year-end and holds the result for a year.
/// The whole rule as it would have run at each past year-end.
pub fn out_of_sample(
    universe: &[AssetRef],
    universe_prices: &Prices,
    prefs: &UserPrefs,
    benchmarks: &Benchmarks,
    uninvested: bool,
) -> Result<OutOfSampleResult, String> {
    let resolved = resolve_goal(prefs);
    let user_cap = volatility_cap(&prefs.risk);
    let min_history = resolved.profile.min_history_years(resolved.horizon_years);
    let assets: HashMap<&str, &AssetRef> =
        universe.iter().map(|a| (a.ticker.as_str(), a)).collect();
    let tickers: Vec<&str> = universe.iter().map(|a| a.ticker.as_str()).collect();
    walk_forward_portfolio(
        universe_prices,
        &tickers,
        &|ticker, window| {
            if elapsed_years(window) < min_history {
                return None; // the gate would drop it: skip the maths
            }
            asset_metrics(assets[ticker], window, &benchmarks.safe)
        },
        &|metrics| {
            let screen = screen_for_goal(
                metrics,
                resolved,
                user_cap,
                &prefs.instruments,
                selection::risk_level(prefs),
            );
            (!screen.eligible.is_empty()).then(|| Choice {
                shortlist: pick_shortlist(
                    &screen.eligible,
                    selection::risk_level(prefs).is_some(),
                ),
                gold_share_pct: screen
                    .assessment
                    .gold_share_exceeded_pct
                    .filter(|_| uninvested),
                mix: screen.assessment.target_mix,
            })
        },
        benchmarks,
        selection::split_for(prefs, resolved.horizon_years),
    )
    .ok_or_else(|| {
        format!(
            "The out-of-sample test was skipped: the stored history is too short to pick holdings with {} years of data at least two years before today.",
            g(min_history)
        )
    })
}

pub struct Inputs<'a> {
    pub shortlist: &'a [AssetMetrics],
    pub assessment: &'a GoalAssessment,
    pub prefs: &'a UserPrefs,
    /// Seeds the simulation, so a run repeats exactly.
    pub seed: &'a str,
    /// Histories of the candidates, at least those of the shortlist.
    pub prices: &'a Prices,
    /// The benchmark downloads.
    pub downloaded: &'a BTreeMap<String, Series>,
    pub universe: &'a [AssetRef],
    /// The rates to judge it by; `None` for the fixed ones of the original app.
    pub rates: Option<&'a Rates>,
}

/// What each holding of the portfolio is for tax, in the order of its weights.
fn kinds_of(build: &pf::PortfolioBuild) -> Vec<Kind> {
    build
        .weights
        .iter()
        .map(|(ticker, _)| {
            build
                .positions
                .iter()
                .find(|p| &p.ticker == ticker)
                .map_or(Kind::EquityFund, |p| {
                    Kind::of(&p.asset_class, &p.instrument_type, ticker)
                })
        })
        .collect()
}

/// The portfolio as the after-tax replay needs it: each holding's kind, weight
/// and average monthly growth over the tested years.
fn holdings_of(build: &pf::PortfolioBuild, prices: &Prices) -> Vec<Holding> {
    held_series(build, prices)
        .into_iter()
        .map(|h| h.1)
        .collect()
}

/// Replays the yearly rebalancing lot by lot, with nothing to pay, with costs,
/// and with costs and tax, and applies the difference to the backtest's return.
fn rebalancing(
    build: &pf::PortfolioBuild,
    prices: &Prices,
    capital: Option<f64>,
    choice: TaxChoice,
    before_cagr_pct: f64,
) -> Rebalancing {
    let held: Vec<&Series> = build.weights.iter().map(|(t, _)| &prices[t]).collect();
    let weights: Vec<f64> = build.weights.iter().map(|w| w.1).collect();
    let frame = bm::align_prices(&held);
    let kinds = kinds_of(build);
    let years = elapsed_years(&bm::rebalanced_curve(&frame, &weights));
    let nothing = Rules {
        equity_short_pct: 0.0,
        long_pct: 0.0,
        cess_pct: 0.0,
        share_stt_pct: 0.0,
        equity_unit_sale_stt_pct: 0.0,
        fund_stamp_pct: 0.0,
        exchange_stamp_pct: 0.0,
        ..tax::RULES
    };
    let no_costs = TaxChoice {
        exit_load_pct: 0.0,
        trading_cost_pct: 0.0,
        ..choice
    };
    let value = |rules: &Rules, choice: &TaxChoice, taxed: bool| {
        tax::rebalanced_value(&frame, &weights, &kinds, rules, choice, capital, taxed)
    };
    let free = value(&nothing, &no_costs, false);
    let keep = |v: f64| (v / free).powf(1.0 / years);
    let after = |k: f64| num::round(((1.0 + before_cagr_pct / 100.0) * k - 1.0) * 100.0, 2);
    Rebalancing {
        before_cagr_pct,
        after_costs_cagr_pct: after(keep(value(&tax::RULES, &choice, false))),
        after_tax_cagr_pct: after(keep(value(&tax::RULES, &choice, true))),
        rules_year: tax::RULES.year.into(),
        rules_valid_to: tax::RULES.valid_to.to_string(),
        assumptions: tax::assumptions(&tax::RULES, &choice),
    }
}

/// Each holding of the portfolio, as the replay sees it, with its history over
/// the dates they all share. In the order of the weights.
fn held_series<'a>(
    build: &'a pf::PortfolioBuild,
    prices: &Prices,
) -> Vec<(&'a PortfolioPosition, Holding, Series)> {
    let held: Vec<&Series> = build.weights.iter().map(|(t, _)| &prices[t]).collect();
    let weights: Vec<f64> = build.weights.iter().map(|w| w.1).collect();
    let frame = bm::align_prices(&held);
    let months = 12.0 * elapsed_years(&bm::rebalanced_curve(&frame, &weights));
    build
        .weights
        .iter()
        .zip(kinds_of(build))
        .zip(&frame.columns)
        .filter_map(|(((ticker, weight), kind), column)| {
            let position = build.positions.iter().find(|p| &p.ticker == ticker)?;
            let holding = Holding {
                held_at: None,
                kind,
                weight: *weight,
                growth: (column[column.len() - 1] / column[0]).powf(1.0 / months),
            };
            let points = frame.dates.iter().copied().zip(column.iter().copied());
            Some((position, holding, Series::from_points(points.collect())))
        })
        .collect()
}

/// What the simulation makes of a portfolio, with the return its mix is assumed
/// to earn over the long run.
fn simulate(
    inputs: &Inputs,
    build: &pf::PortfolioBuild,
    prices: &Prices,
    curve: &Series,
) -> (f64, Option<GoalOutcome>) {
    let Inputs {
        assessment, prefs, ..
    } = *inputs;
    let weight_total = num::py_sum(build.positions.iter().map(|p| p.weight_pct));
    let ten_year = inputs.rates.map(|r| r.value(rates::Kind::TenYear));
    let long_run_pct = num::py_sum(build.positions.iter().map(|p| {
        p.weight_pct * rates::expected_pct(&p.asset_class, ten_year, assessment.horizon_years)
    })) / weight_total;
    let after_inputs = prefs.tax.map(|choice| AfterInputs {
        choice,
        rules: &tax::RULES,
        holdings: holdings_of(build, prices),
    });
    let outcome = simulation::goal_outcome(curve, &goal_inputs(inputs, long_run_pct, after_inputs));
    (long_run_pct, outcome)
}

fn goal_inputs<'a>(
    inputs: &Inputs<'a>,
    long_run_pct: f64,
    after_tax: Option<AfterInputs<'a>>,
) -> GoalInputs<'a> {
    let Inputs {
        assessment, prefs, ..
    } = *inputs;
    GoalInputs {
        horizon_years: assessment.horizon_years,
        seed_text: inputs.seed,
        capital: prefs.capital,
        target_amount: prefs.target_amount,
        target_return_pct: goals::target_return_pct(&prefs.target_return),
        return_ceiling_pct: Some(long_run_pct),
        monthly_sip: prefs.monthly_sip,
        step_up_pct: prefs.step_up_pct,
        inflation_pct: prefs.inflation_pct,
        target_in_todays_money: prefs.target_in_todays_money,
        after_tax,
    }
}

/// The chance of the target on the basis the report leads with.
fn chance(outcome: Option<&GoalOutcome>) -> Option<f64> {
    let outcome = outcome?;
    outcome
        .after_tax
        .as_ref()
        .map_or(outcome.probability_of_target, |a| a.probability_of_target)
}

/// How the screen's warning about gold taking more than its share begins.
pub const GOLD_OVER_WARNING: &str = "With no debt to hold, ";

/// How the warning about a portfolio that is all gold begins. The app shows the
/// warning that starts so beside the portfolio.
pub const GOLD_ONLY_WARNING: &str = "Everything in this portfolio is in one asset: gold.";
/// How the screen's note on gold swinging more than it has done begins.
const GOLD_SWING_NOTE: &str = "Gold swung about ";

/// Puts an explicit warning on a portfolio that is all gold, at any risk level.
/// `screened` are the candidates that passed, so it can say why no debt fund is held.
pub fn warn_gold_only(
    assessment: &mut GoalAssessment,
    positions: &[PortfolioPosition],
    screened: &[AssetMetrics],
    instruments: &[String],
) {
    let all_gold = !positions.is_empty() && positions.iter().all(|p| p.asset_class == goals::GOLD);
    let warnings = &mut assessment.warnings;
    if !all_gold || warnings.iter().any(|w| w.starts_with(GOLD_ONLY_WARNING)) {
        return;
    }
    let mut text = format!("{GOLD_ONLY_WARNING} Gold prices can fall a lot");
    // The deepest fall of any gold holding over its own tested history.
    let worst = screened
        .iter()
        .filter(|m| positions.iter().any(|p| p.ticker == m.ticker))
        .filter_map(|m| m.max_drawdown_pct)
        .min_by(f64::total_cmp)
        .filter(|fall| *fall < 0.0);
    if let Some(fall) = worst {
        text.push_str(&format!(
            "; over its tested history, the gold held here once fell {}% from a high",
            g(num::round(-fall, 1))
        ));
    }
    text.push_str(
        ". Debt mutual funds or liquid mutual funds, or a mix of debt funds and gold, would be the safer choice, though they can lose money too. ",
    );
    text.push_str(if !instruments.iter().any(|i| i == "Mutual Funds/ETFs") {
        "Tick Mutual Funds/ETFs so that they can be considered."
    } else if screened.iter().any(|m| m.asset_class == goals::DEBT) {
        "Some passed the screen, but this goal's mix and limits left none in the portfolio."
    } else {
        "None passed this goal's limits in this screen."
    });
    // One warning about gold, not two.
    if let Some(at) = warnings.iter().position(|w| w.starts_with(GOLD_SWING_NOTE)) {
        text = format!("{text} {}", warnings.remove(at));
    }
    warnings.insert(0, text);
}

struct Invested {
    build: pf::PortfolioBuild,
    backtest: pf::PortfolioBacktest,
    mix: Mix,
    /// The candidates' prices and, where some is not invested, cash's.
    prices: Option<Prices>,
}

/// Where gold took more than its share so that equity keeps its limit, holds it
/// to its share and leaves the rest not invested if that, and only that, gives a
/// better chance of the target. Says which was done, and why.
fn settle_gold(
    inputs: &Inputs,
    assessment: &mut GoalAssessment,
    all: &mut Invested,
    benchmarks: &Benchmarks,
) {
    let Some(share) = assessment.gold_share_exceeded_pct else {
        return;
    };
    let capital = inputs.prefs.capital;
    let held = all
        .build
        .positions
        .iter()
        .filter(|p| p.asset_class == goals::GOLD)
        .map(|p| p.weight_pct)
        .sum::<f64>();
    let mut build = all.build.clone();
    let mut mix = all.mix.clone();
    if !pf::uninvest(&mut build, &mut mix, share, capital) {
        return;
    }
    let mut prices: Prices = all
        .build
        .weights
        .iter()
        .map(|(t, _)| (t.clone(), inputs.prices[t].clone()))
        .collect();
    let cash = pf::cash_series(prices.values());
    prices.insert(pf::CASH_TICKER.into(), cash);
    let Some(backtest) = pf::backtest_portfolio(&build, &prices, &mix, benchmarks) else {
        return;
    };
    let with_gold = chance(
        simulate(
            inputs,
            &all.build,
            inputs.prices,
            &all.backtest.curve_series,
        )
        .1
        .as_ref(),
    );
    let with_cash = chance(
        simulate(inputs, &build, &prices, &backtest.curve_series)
            .1
            .as_ref(),
    );
    let out: f64 = build
        .positions
        .iter()
        .filter(|p| p.asset_class == goals::CASH)
        .map(|p| p.weight_pct)
        .sum();
    let said = |p: f64| g(num::round(p * 100.0, 1));
    let uninvested = matches!((with_gold, with_cash), (Some(a), Some(b)) if b > a);
    let mut text = match (with_gold, with_cash) {
        (Some(a), Some(b)) if uninvested => format!(
            "{GOLD_OVER_WARNING}{}% of the portfolio is left not invested, earning nothing, and gold keeps its {}% share of this goal's mix: the simulated chance of reaching the target was {}% this way, against {}% with gold taking that part.",
            g(num::round(out, 2)),
            g(share),
            said(b),
            said(a)
        ),
        _ => {
            let why = match (with_gold, with_cash) {
                (Some(a), Some(b)) => format!(
                    "Leaving the extra not invested instead gave a {}% simulated chance of reaching the target, against {}%, so it stays in gold.",
                    said(b),
                    said(a)
                ),
                _ => "There was no chance of reaching a target to compare with leaving the extra not invested, so it stays in gold.".into(),
            };
            format!(
                "{GOLD_OVER_WARNING}gold takes {}% of the portfolio, more than its {}% share of this goal's mix, so that equity stays within the limit for your risk level. {why}",
                g(num::round(held, 2)),
                g(share)
            )
        }
    };
    let largest = |class: &str| {
        all.mix
            .get(class)
            .is_some_and(|w| all.mix.values().all(|other| other <= w))
    };
    if !uninvested && largest(goals::GOLD) {
        text.push_str(" That is a lot in one asset and not a cautious mix.");
    }
    if !inputs
        .prefs
        .instruments
        .iter()
        .any(|i| i == "Mutual Funds/ETFs")
    {
        text.push_str(" Tick Mutual Funds/ETFs so that debt funds can be considered.");
    }
    match assessment
        .warnings
        .iter_mut()
        .find(|w| w.starts_with(GOLD_OVER_WARNING))
    {
        Some(warning) => *warning = text,
        None => assessment.warnings.push(text),
    }
    if uninvested {
        assessment.target_mix = mix.clone();
        *all = Invested {
            build,
            backtest,
            mix,
            prices: Some(prices),
        };
    }
}

/// CPU-bound.
pub fn analyse(inputs: &Inputs) -> Result<Outcome, BacktestError> {
    let Inputs {
        assessment,
        prefs,
        prices,
        universe,
        ..
    } = *inputs;
    let mut benchmarks =
        bm::select_benchmarks(inputs.downloaded, debt_peer_curve(universe, prices));
    if inputs.rates.is_some() {
        benchmarks.use_dated_safe_rate(rates::safe_rate());
    }
    let shortlist = pf::attach_benchmark_stats(inputs.shortlist, prices, &benchmarks);

    let build = pf::build_portfolio(
        &shortlist,
        prices,
        &assessment.target_mix,
        prefs.capital,
        selection::split_for(prefs, assessment.horizon_years),
    )
    .ok_or_else(|| {
        BacktestError(
            "None of the shortlisted assets have enough price history to build a portfolio from."
                .into(),
        )
    })?;
    let backtest = pf::backtest_portfolio(&build, prices, &assessment.target_mix, &benchmarks)
        .ok_or_else(|| {
            BacktestError("The illustrative portfolio's holdings do not share enough overlapping price history to backtest.".into())
        })?;

    let mut assessment = assessment.clone();
    let mut invested = Invested {
        mix: assessment.target_mix.clone(),
        build,
        backtest,
        prices: None,
    };
    settle_gold(inputs, &mut assessment, &mut invested, &benchmarks);
    let uninvested = invested.prices.is_some();
    let Invested {
        build,
        backtest,
        prices: with_cash,
        ..
    } = invested;
    let held_prices = with_cash.as_ref().unwrap_or(prices);
    warn_gold_only(
        &mut assessment,
        &build.positions,
        &shortlist,
        &prefs.instruments,
    );

    let target_return = goals::target_return_pct(&prefs.target_return);
    let ten_year = inputs.rates.map(|r| r.value(rates::Kind::TenYear));
    let (long_run_pct, outcome) = simulate(inputs, &build, held_prices, &backtest.curve_series);
    let rebalanced = prefs.tax.map(|choice| {
        rebalancing(
            &build,
            held_prices,
            prefs.capital,
            choice,
            backtest.portfolio.cagr_pct,
        )
    });
    let inputs_used = goal_inputs(
        inputs,
        long_run_pct,
        prefs.tax.map(|choice| AfterInputs {
            choice,
            rules: &tax::RULES,
            holdings: holdings_of(&build, held_prices),
        }),
    );
    // Only an analysis made with rates has anything to move them from.
    let scenarios = ten_year.filter(|_| outcome.is_some()).map(|_| {
        Base {
            curve: &backtest.curve_series,
            positions: &build.positions,
            inputs: inputs_used,
        }
        .scenarios()
    });
    let validation = validate_screen(
        universe,
        prices,
        &assessment,
        &benchmarks.safe,
        selection::risk_level(prefs),
    );
    let oos = out_of_sample(universe, prices, prefs, &benchmarks, uninvested);

    let saved = whatif::save(
        inputs.seed,
        &backtest.curve_series,
        held_series(&build, held_prices),
        long_run_pct,
        ten_year,
    );
    let mut positions = build.positions;
    if let Some(monthly) = prefs.monthly_sip {
        pf::split_monthly(&mut positions, monthly);
    }
    let used_rates = inputs.rates.map(|r| UsedRates {
        ten_year_pct: r.value(rates::Kind::TenYear),
        debt_pct: r.debt_return_pct(assessment.horizon_years),
    });
    let cagr = backtest.portfolio.cagr_pct;
    if let Some(target) = target_return {
        if target > cagr + TARGET_REALISM_MARGIN_PCT {
            assessment.warnings.push(format!(
                "Your target of {}% a year is above this portfolio's historical {}% a year; reaching it would need a better market than the one tested, or more risk than your goal allows.",
                g(target),
                g(cagr)
            ));
        } else if target > long_run_pct + TARGET_REALISM_MARGIN_PCT {
            assessment.warnings.push(format!(
                "Your target of {}% a year is above the {long_run_pct:.1}% this mix is assumed to earn over the long run, even though the tested years did better.",
                g(target)
            ));
        }
    }

    let mut notes: Vec<String> = validation
        .as_ref()
        .err()
        .map(|n| n.to_string())
        .into_iter()
        .chain(oos.as_ref().err().cloned())
        .collect();
    if prefs.monthly_sip.is_some() {
        notes.push(
            "The backtest figures are for a one-time investment. The simulation invests the monthly amount at the start of each month and raises it every 12 months by any step-up."
                .into(),
        );
    }

    if let Some(rate) = prefs.inflation_pct
        && outcome.as_ref().is_some_and(|o| o.has_todays_figures())
    {
        notes.push(format!(
            "Amounts in today's rupees assume inflation of {}% in every year. Actual inflation will differ, and some costs, such as education or healthcare, can rise faster.",
            g(rate)
        ));
    }

    if prefs.tax.is_some() {
        notes.push(
            "Results after tax and costs rest on the assumptions listed with them: one tax year's rules, an assumed exit load and trading cost, and simplifications that are not tax advice."
                .into(),
        );
    }

    if uninvested {
        notes.push("The part not invested is taken to earn nothing in the backtest, the out-of-sample test and the simulation, and the benchmark holds the same share in cash.".into());
    }

    Ok(Outcome {
        shortlist,
        assessment,
        positions,
        saved,
        scenarios,
        summary: BacktestSummary {
            start: backtest.start,
            end: backtest.end,
            years: backtest.years,
            rebalance: "Annual".into(),
            benchmark_label: backtest.benchmark_label,
            portfolio: backtest.portfolio,
            benchmark: backtest.benchmark,
            relative: backtest.relative,
            calendar_years: backtest.calendar_years,
            curve: backtest.curve,
            goal_outcome: outcome,
            screen_validation: validation.ok(),
            out_of_sample: oos.ok(),
            rebalancing: rebalanced,
            portfolio_notes: build.notes,
            limitations: limitations(&benchmarks, notes, prefs.tax.is_some(), used_rates),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_check_ranks_no_theme_under_five_years() {
        let universe: Vec<AssetRef> = [
            ("1", "Equity Scheme - Sectoral/ Thematic"),
            ("2", "Equity Scheme - Large Cap Fund"),
        ]
        .iter()
        .map(|(ticker, category)| AssetRef {
            ticker: (*ticker).into(),
            name: format!("Fund {ticker}"),
            instrument_type: MF_INSTRUMENT.into(),
            category: Some((*category).into()),
        })
        .collect();
        let prices: Prices = universe
            .iter()
            .map(|a| (a.ticker.clone(), Series::default()))
            .collect();
        let at = |years: f64| {
            let assessment: GoalAssessment = serde_json::from_value(serde_json::json!({
                "goal_type": "wealth_creation", "goal_label": "Wealth creation",
                "horizon_years": years, "ideal_mix": {"equity": 100.0},
                "target_mix": {"equity": 100.0}, "effective_max_volatility_pct": 20.0,
                "goal_volatility_cap_pct": 20.0, "user_volatility_cap_pct": 20.0,
                "max_drawdown_limit_pct": -30.0, "min_history_years": 3.0, "score_weights": {},
                "candidates_considered": 2, "candidates_eligible": 2,
                "constraints": [], "warnings": []
            }))
            .expect("an assessment");
            ranked(&universe, &prices, &assessment, Some("Moderate")).len()
        };
        assert_eq!((at(4.0), at(5.0)), (1, 2));
    }
}
