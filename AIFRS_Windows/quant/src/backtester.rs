//! The whole backtest stage: portfolio construction, history against the policy benchmark,
//! the goal simulation, the walk-forward check of the screen and the out-of-sample run.

use crate::Prices;
use crate::asset::{asset_class, compute_asset_metrics};
use crate::benchmark::{self as bm, Benchmarks};
use crate::goals::{self, ResolvedGoal};
use crate::metrics::{self, MAX_DRAWDOWN, VOLATILITY};
use crate::models::{
    AssetClass, AssetMetrics, AssetRef, BacktestSummary, FUNDS, GoalAssessment, OutOfSampleResult, PortfolioPosition,
    ScreenValidation, UserPrefs,
};
use crate::oos::walk_forward_portfolio;
use crate::portfolio as pf;
use crate::pyfmt::g;
use crate::scoring;
use crate::screen;
use crate::series::Series;
use crate::simulation::{self, GoalTarget};
use crate::walkforward::walk_forward;
use indexmap::IndexMap;
use std::collections::HashMap;

const TARGET_REALISM_MARGIN_PCT: f64 = 1.0;

const SURVIVORSHIP_LIMITATION: &str = "Only funds and stocks that exist today are tested, so ones that closed or \
    merged are missing. S&P's SPIVA India scorecards find roughly a quarter of funds disappear within ten years, so \
    every result here looks better than a real investor's would have. Free data sources cannot remove this.";
const IN_SAMPLE_LIMITATION: &str = "The holdings in the headline backtest were chosen using the same history they \
    are tested on, so it is optimistic about them. The out-of-sample test re-runs the whole rule as it would have run \
    in each past year, which is the fairer guide.";
const FIXED_LIMITATIONS: [&str; 4] = [
    "The first and last calendar years in the table are partial years.",
    "Sharpe and Sortino ratios use a flat 6% a year risk-free rate for the whole period.",
    "Trading costs, exit loads and taxes are not modelled. Fund returns come from NAVs, which are already net of \
     running costs, but no free source lists each fund's expense ratio, so costs are not part of the score.",
    "Past performance does not predict future returns. This is analysis, not investment advice.",
];

fn limitations(benchmarks: &Benchmarks, notes: impl Iterator<Item = String>) -> Vec<String> {
    let equity = if benchmarks.equity_key == bm::EQUITY_TR_PROXY {
        "the equity benchmark is the Nifty 50 total return, taken from the NAV of a Nifty 50 index fund (dividends \
         reinvested, net of its roughly 0.2% fee, so it slightly understates the index)"
    } else {
        "the equity benchmark is the Nifty 50 price index, which leaves out dividends and so understates what the \
         market paid"
    };
    let debt = if benchmarks.debt.is_some() {
        "the debt benchmark is the median return of today's open-ended debt funds, because no free debt index series \
         exists (it includes longer-duration funds that take more risk than a short-horizon goal would)"
    } else {
        "the debt benchmark is a flat 6% a year accrual, because no free debt index series exists"
    };
    let [equity_pct, debt_pct, gold_pct] =
        [AssetClass::Equity, AssetClass::Debt, AssetClass::Gold].map(|c| g(goals::long_run_return_pct(c)));
    let mut out: Vec<String> = notes.collect();
    out.extend([
        SURVIVORSHIP_LIMITATION.into(),
        IN_SAMPLE_LIMITATION.into(),
        format!("Benchmarks: {equity}; {debt}."),
        format!(
            "The goal-outcome simulation resamples this window's monthly returns, so its swings are no worse than \
             the window's. Its average return is capped at long-run assumptions (equity {equity_pct}%, debt \
             {debt_pct}%, gold {gold_pct}% a year), which are judgement calls, not forecasts."
        ),
    ]);
    out.extend(FIXED_LIMITATIONS.map(String::from));
    out
}

/// Everything the backtest works from.
pub struct Input<'a> {
    pub shortlist: Vec<AssetMetrics>,
    pub assessment: GoalAssessment,
    pub prefs: &'a UserPrefs,
    /// Names the run, so that its simulation can be repeated exactly.
    pub seed: &'a str,
    /// Prices of the shortlist.
    pub prices: &'a Prices,
    /// Prices of the benchmark indices.
    pub indices: &'a Prices,
    pub universe: &'a [AssetRef],
    /// Prices of the whole universe, if still at hand.
    pub universe_prices: Option<&'a Prices>,
}

#[derive(Debug)]
pub struct Outcome {
    pub shortlist: Vec<AssetMetrics>,
    pub assessment: GoalAssessment,
    pub positions: Vec<PortfolioPosition>,
    pub summary: BacktestSummary,
}

fn debt_peer_curve(universe: &[AssetRef], prices: &Prices) -> Option<Series> {
    let peers: Vec<&Series> = universe
        .iter()
        .filter(|a| a.instrument_type == FUNDS && asset_class(a) == AssetClass::Debt)
        .filter_map(|a| prices.get(&a.ticker))
        .collect();
    bm::peer_median_curve(&peers)
}

/// The analyst's rule as it would have run at a past date: the same limits and score weights,
/// on the trailing year only.
fn validate_screen(universe: &[AssetRef], prices: &Prices, assessment: &GoalAssessment) -> Option<ScreenValidation> {
    let classes: IndexMap<String, AssetClass> = universe
        .iter()
        .map(|a| (a.ticker.clone(), asset_class(a)))
        .filter(|(_, class)| assessment.target_mix.contains_key(class))
        .collect();
    walk_forward(prices, &classes, |rows, row_classes| {
        let mut scores = scoring::scores(rows, row_classes, &assessment.score_weights);
        for (score, row) in scores.iter_mut().zip(rows) {
            if row[VOLATILITY].is_some_and(|v| v > assessment.effective_max_volatility_pct)
                || row[MAX_DRAWDOWN].is_some_and(|d| d < assessment.max_drawdown_limit_pct)
            {
                *score = None;
            }
        }
        scores
    })
}

fn out_of_sample(
    universe: &[AssetRef],
    prices: &Prices,
    prefs: &UserPrefs,
    goal: &ResolvedGoal,
    benchmarks: &Benchmarks,
) -> Option<OutOfSampleResult> {
    let cap = screen::risk_cap_pct(&prefs.risk);
    let min_history = goal.min_history_years();
    let assets: HashMap<&str, &AssetRef> = universe.iter().map(|a| (a.ticker.as_str(), a)).collect();
    walk_forward_portfolio(
        prices,
        |ticker, window| {
            let asset = assets.get(ticker)?;
            // The history limit would drop it anyway: skip the maths.
            (metrics::elapsed_years(&window.days) >= min_history).then(|| compute_asset_metrics(asset, window))?
        },
        |measured| {
            let screened = screen::screen_for_goal(measured, goal, cap, &prefs.instruments);
            (!screened.eligible.is_empty())
                .then(|| (screen::shortlist(&screened.eligible), screened.assessment.target_mix))
        },
        benchmarks,
    )
}

/// The error is safe to show to the user.
pub fn analyse(input: Input) -> Result<Outcome, &'static str> {
    let Input { mut shortlist, mut assessment, prefs, seed, prices, indices, universe, universe_prices } = input;
    let universe_prices = universe_prices.filter(|p| !p.is_empty());
    let benchmarks = bm::select_benchmarks(indices, universe_prices.and_then(|p| debt_peer_curve(universe, p)));
    pf::attach_benchmark_stats(&mut shortlist, prices, &benchmarks);

    let build = pf::build_portfolio(&shortlist, prices, &assessment.target_mix, prefs.capital)
        .ok_or("None of the shortlisted assets have enough price history to build a portfolio from.")?;
    let backtest = pf::backtest_portfolio(&build, prices, &assessment.target_mix, &benchmarks)
        .ok_or("The recommended holdings do not share enough overlapping price history to backtest.")?;

    let held: f64 = build.positions.iter().map(|p| p.weight_pct).sum();
    let long_run_pct =
        build.positions.iter().map(|p| p.weight_pct * goals::long_run_return_pct(p.asset_class)).sum::<f64>() / held;
    let target_return = goals::target_return_pct(&prefs.target_return);
    let target = GoalTarget {
        horizon_years: assessment.horizon_years,
        capital: prefs.capital,
        amount: prefs.target_amount,
        return_pct: target_return,
    };
    let goal_outcome = simulation::goal_outcome(&backtest.curve_series, &target, seed, long_run_pct);

    let goal = goals::resolve_goal(prefs);
    let mut notes = Vec::new();
    let (mut screen_validation, mut oos) = (None, None);
    if let Some(all) = universe_prices {
        screen_validation = validate_screen(universe, all, &assessment);
        if screen_validation.is_none() {
            notes.push(
                "Screen validation was skipped: too few assets had enough history to test the screen.".to_string(),
            );
        }
        oos = out_of_sample(universe, all, prefs, &goal, &benchmarks);
        if oos.is_none() {
            notes.push(format!(
                "The out-of-sample test was skipped: the stored history is too short to pick holdings with {} years \
                 of data at least two years before today.",
                g(goal.min_history_years())
            ));
        }
    } else {
        notes.push("Screen validation was skipped because the price history was no longer cached.".into());
        notes.push("The out-of-sample test was skipped because the price history was no longer cached.".into());
    }

    let achieved = backtest.portfolio.cagr_pct;
    if let Some(wanted) = target_return {
        if wanted > achieved + TARGET_REALISM_MARGIN_PCT {
            assessment.warnings.push(format!(
                "Your target of {}% a year is above this portfolio's historical {}% a year; reaching it would need a \
                 better market than the one tested, or more risk than your goal allows.",
                g(wanted),
                g(achieved)
            ));
        } else if wanted > long_run_pct + TARGET_REALISM_MARGIN_PCT {
            assessment.warnings.push(format!(
                "Your target of {}% a year is above the {long_run_pct:.1}% this mix is assumed to earn over the long \
                 run, even though the tested years did better.",
                g(wanted)
            ));
        }
    }

    Ok(Outcome {
        shortlist,
        assessment,
        positions: build.positions,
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
            goal_outcome,
            screen_validation,
            out_of_sample: oos,
            portfolio_notes: build.notes,
            limitations: limitations(&benchmarks, notes.into_iter()),
        },
    })
}
