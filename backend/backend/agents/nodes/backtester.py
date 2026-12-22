"""Backtester node: turns the analyst's goal-screened shortlist into a portfolio
and puts it through the backtest pipeline -- portfolio construction, history vs
a policy benchmark, Monte Carlo goal outcome, a walk-forward check of the
screening rule and an out-of-sample run of the whole recommendation rule. No
LLM; every number the report quotes comes from here.

Price series are read from market_data's per-session cache (a miss refetches)
and only the reduced results go back into graph state.
"""
from __future__ import annotations

import asyncio
import logging
from dataclasses import dataclass
from typing import Awaitable, Callable, Optional

import asyncpg
import pandas as pd
from langchain_core.runnables import RunnableConfig

from backend.agents.nodes.analyst import risk_bounds, shortlist as pick_shortlist
from backend.agents.nodes.researcher import HISTORY_PERIOD, MF_INSTRUMENT, compute_asset_metrics
from backend.agents.state import AgentState
from backend.analysis import goals
from backend.analysis.scoring import classify_asset, score_frame, screen_for_goal
from backend.backtest import benchmark as bm
from backend.backtest import portfolio as pf
from backend.backtest import simulation
from backend.backtest.metrics import elapsed_years
from backend.backtest.oos import walk_forward_portfolio
from backend.backtest.walkforward import walk_forward
from backend.data import market_data
from backend.data.models import (
    AssetMetrics,
    AssetRef,
    BacktestSummary,
    GoalAssessment,
    OutOfSampleResult,
    PortfolioPosition,
    ScreenValidation,
    UserPrefs,
)

log = logging.getLogger(__name__)

TARGET_REALISM_MARGIN_PCT = 1.0

# S&P's SPIVA India scorecards report that roughly a quarter of funds are merged or
# closed within ten years, which is the bias a survivors-only universe carries.
SURVIVORSHIP_LIMITATION = (
    "Only funds and stocks that exist today are tested, so ones that closed or merged are "
    "missing. S&P's SPIVA India scorecards find roughly a quarter of funds disappear within "
    "ten years, so every result here looks better than a real investor's would have. Free "
    "data sources cannot remove this."
)
IN_SAMPLE_LIMITATION = (
    "The holdings in the headline backtest were chosen using the same history they are tested "
    "on, so it is optimistic about them. The out-of-sample test re-runs the whole rule as it "
    "would have run in each past year, which is the fairer guide."
)
SIMULATION_LIMITATION = (
    "The goal-outcome simulation resamples this window's monthly returns, so its swings are "
    "no worse than the window's. Its average return is capped at long-run assumptions "
    f"(equity {goals.LONG_RUN_RETURN_PCT[goals.EQUITY]:g}%, debt "
    f"{goals.LONG_RUN_RETURN_PCT[goals.DEBT]:g}%, gold {goals.LONG_RUN_RETURN_PCT[goals.GOLD]:g}% "
    "a year), which are judgement calls, not forecasts."
)
FIXED_LIMITATIONS = [
    "The first and last calendar years in the table are partial years.",
    "Sharpe and Sortino ratios use a flat 6% a year risk-free rate for the whole period.",
    "Trading costs, exit loads and taxes are not modelled. Fund returns come from NAVs, which "
    "are already net of running costs, but no free source lists each fund's expense ratio, "
    "so costs are not part of the score.",
    "Past performance does not predict future returns. This is analysis, not investment advice.",
]


def _benchmark_limitation(benchmarks: bm.Benchmarks) -> str:
    if benchmarks.equity_key == bm.EQUITY_TR_PROXY:
        equity = (
            "the equity benchmark is the Nifty 50 total return, taken from the NAV of a Nifty 50 "
            "index fund (dividends reinvested, net of its roughly 0.2% fee, so it slightly "
            "understates the index)"
        )
    else:
        equity = (
            "the equity benchmark is the Nifty 50 price index, which leaves out dividends and "
            "so understates what the market paid"
        )
    if benchmarks.debt is not None:
        debt = (
            "the debt benchmark is the median return of today's open-ended debt funds, because "
            "no free debt index series exists (it includes longer-duration funds that take more "
            "risk than a short-horizon goal would)"
        )
    else:
        debt = "the debt benchmark is a flat 6% a year accrual, because no free debt index series exists"
    return f"Benchmarks: {equity}; {debt}."


def _limitations(benchmarks: bm.Benchmarks, notes: list[str]) -> list[str]:
    return [
        *notes,
        SURVIVORSHIP_LIMITATION,
        IN_SAMPLE_LIMITATION,
        _benchmark_limitation(benchmarks),
        SIMULATION_LIMITATION,
        *FIXED_LIMITATIONS,
    ]


class BacktestError(Exception):
    """The shortlist could not be turned into a backtestable portfolio; the
    message is safe to show to the user."""


@dataclass
class BacktestOutcome:
    shortlist: list[AssetMetrics]
    assessment: GoalAssessment
    positions: list[PortfolioPosition]
    summary: BacktestSummary


def _goal_score_fn(assessment: GoalAssessment):
    """The analyst's rule as it would have run at a past date: the same gates
    (volatility, drawdown) and score weights, on the trailing year only."""

    def score(frame: pd.DataFrame, groups: pd.Series) -> pd.Series:
        scores = score_frame(frame, assessment.score_weights, groups)
        too_volatile = frame["vol_hist_pct"] > assessment.effective_max_volatility_pct
        too_deep = frame["max_drawdown_pct"] < assessment.max_drawdown_limit_pct
        return scores.mask(too_volatile | too_deep)

    return score


def _validate_screen(
    universe: list[AssetRef],
    universe_prices: Optional[dict[str, pd.Series]],
    assessment: GoalAssessment,
) -> tuple[Optional[ScreenValidation], Optional[str]]:
    if not universe_prices:
        return None, "Screen validation was skipped because the price history was no longer cached."
    groups = {
        a.ticker: asset_class
        for a in universe
        if a.ticker in universe_prices
        and (asset_class := classify_asset(a.ticker, a.name, a.instrument_type, a.category)) in assessment.target_mix
    }
    result = walk_forward(universe_prices, groups, _goal_score_fn(assessment))
    if result is None:
        return None, "Screen validation was skipped: too few assets had enough history to test the screen."
    return result, None


def _debt_peer_curve(
    universe: list[AssetRef], universe_prices: Optional[dict[str, pd.Series]]
) -> Optional[pd.Series]:
    """What the median open-ended debt fund returned: the debt leg of the policy benchmark."""
    if not universe_prices:
        return None
    peers = [
        universe_prices[a.ticker]
        for a in universe
        if a.instrument_type == MF_INSTRUMENT
        and a.ticker in universe_prices
        and classify_asset(a.ticker, a.name, a.instrument_type, a.category) == goals.DEBT
    ]
    return bm.peer_median_curve(peers) if peers else None


def _out_of_sample(
    universe: list[AssetRef],
    universe_prices: Optional[dict[str, pd.Series]],
    prefs: UserPrefs,
    benchmarks: bm.Benchmarks,
) -> tuple[Optional[OutOfSampleResult], Optional[str]]:
    """Runs the analyst's whole rule -- gates, goal score, shortlist, portfolio --
    on the history known at each past year-end and holds the result for a year."""
    if not universe_prices:
        return None, "The out-of-sample test was skipped because the price history was no longer cached."
    resolved = goals.resolve_goal(prefs)
    _, user_cap = risk_bounds(prefs.risk)
    min_history = goals.min_history_years(resolved.profile, resolved.horizon_years)
    assets = {a.ticker: a for a in universe}
    prices = {t: s for t, s in universe_prices.items() if t in assets}

    def metrics_at(ticker: str, window: pd.Series) -> Optional[AssetMetrics]:
        if elapsed_years(window.index) < min_history:  # the gate would drop it: skip the maths
            return None
        return compute_asset_metrics(assets[ticker], window)

    def choose(metrics: list[AssetMetrics]):
        screen = screen_for_goal(metrics, resolved, user_cap, prefs.instruments)
        if not screen.eligible:
            return None
        return pick_shortlist(screen.eligible), screen.assessment.target_mix

    result = walk_forward_portfolio(prices, metrics_at, choose, benchmarks)
    if result is None:
        return None, (
            "The out-of-sample test was skipped: the stored history is too short to pick "
            f"holdings with {min_history:g} years of data at least two years before today."
        )
    return result, None


def analyse(
    shortlist: list[AssetMetrics],
    assessment: GoalAssessment,
    prefs: UserPrefs,
    seed: str,
    prices: dict[str, pd.Series],
    downloaded: dict[str, pd.Series],
    universe: list[AssetRef],
    universe_prices: Optional[dict[str, pd.Series]],
) -> BacktestOutcome:
    """CPU-bound; callers run it off the event loop."""
    benchmarks = bm.select_benchmarks(downloaded, _debt_peer_curve(universe, universe_prices))
    shortlist = pf.attach_benchmark_stats(shortlist, prices, benchmarks)

    build = pf.build_portfolio(shortlist, prices, assessment.target_mix, prefs.capital)
    if build is None:
        raise BacktestError(
            "None of the shortlisted assets have enough price history to build a portfolio from."
        )
    backtest = pf.backtest_portfolio(build, prices, assessment.target_mix, benchmarks)
    if backtest is None:
        raise BacktestError(
            "The recommended holdings do not share enough overlapping price history to backtest."
        )

    target_return = goals.target_return_pct(prefs.target_return)
    long_run_pct = sum(
        p.weight_pct * goals.LONG_RUN_RETURN_PCT[p.asset_class] for p in build.positions
    ) / sum(p.weight_pct for p in build.positions)
    outcome = simulation.goal_outcome(
        backtest.curve_series,
        assessment.horizon_years,
        seed,
        capital=prefs.capital,
        target_amount=prefs.target_amount,
        target_return_pct=target_return,
        return_ceiling_pct=long_run_pct,
    )
    validation, validation_note = _validate_screen(universe, universe_prices, assessment)
    out_of_sample, oos_note = _out_of_sample(universe, universe_prices, prefs, benchmarks)

    warnings = list(assessment.warnings)
    if target_return is not None and target_return > backtest.portfolio.cagr_pct + TARGET_REALISM_MARGIN_PCT:
        warnings.append(
            f"Your target of {target_return:g}% a year is above this portfolio's historical "
            f"{backtest.portfolio.cagr_pct:g}% a year; reaching it would need a better market "
            "than the one tested, or more risk than your goal allows."
        )
    elif target_return is not None and target_return > long_run_pct + TARGET_REALISM_MARGIN_PCT:
        warnings.append(
            f"Your target of {target_return:g}% a year is above the {long_run_pct:.1f}% this mix is "
            "assumed to earn over the long run, even though the tested years did better."
        )

    notes = [note for note in (validation_note, oos_note) if note]

    summary = BacktestSummary(
        start=backtest.start,
        end=backtest.end,
        years=backtest.years,
        rebalance="Annual",
        benchmark_label=backtest.benchmark_label,
        portfolio=backtest.portfolio,
        benchmark=backtest.benchmark,
        relative=backtest.relative,
        calendar_years=backtest.calendar_years,
        curve=backtest.curve,
        goal_outcome=outcome,
        screen_validation=validation,
        out_of_sample=out_of_sample,
        portfolio_notes=build.notes,
        limitations=_limitations(benchmarks, notes),
    )
    return BacktestOutcome(
        shortlist=shortlist,
        assessment=assessment.model_copy(update={"warnings": warnings}),
        positions=build.positions,
        summary=summary,
    )


def backtester_node(pool: asyncpg.Pool) -> Callable[[AgentState, RunnableConfig], Awaitable[dict]]:
    async def _run(state: AgentState, config: RunnableConfig) -> dict:
        thread_id = config["configurable"]["thread_id"]
        shortlist = state["analyzed_metrics"]

        prices = await market_data.fetch_prices(
            pool, thread_id, [m.ticker for m in shortlist], HISTORY_PERIOD
        )
        benchmarks = await market_data.fetch_benchmarks(pool, HISTORY_PERIOD)
        cached = market_data.cached_prices(thread_id)

        try:
            result = await asyncio.to_thread(
                analyse,
                shortlist,
                state["goal_assessment"],
                state["user_prefs"],
                thread_id,
                prices,
                benchmarks,
                state["asset_universe"],
                dict(cached) if cached else None,
            )
        except BacktestError as exc:
            log.warning("backtest failed: %s", exc)
            return {"status": "error", "error": str(exc)}

        return {
            "analyzed_metrics": result.shortlist,
            "goal_assessment": result.assessment,
            "portfolio": result.positions,
            "backtest": result.summary,
            "status": "reporting",
        }

    return _run
