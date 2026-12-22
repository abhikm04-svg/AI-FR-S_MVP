"""Analyst node: the goal-aware screen. Resolves the investor's goal and
horizon into limits and score weights (analysis.goals), drops assets that break
them, scores the rest within their asset class (analysis.scoring), and keeps a
shortlist per instrument type and asset class. Fundamentals are fetched for
the shortlist only. No LLM -- the per-asset metrics were computed by the
researcher.
"""
from __future__ import annotations

import asyncio
from typing import Union

from backend.agents.state import AgentState
from backend.analysis import goals
from backend.analysis.scoring import no_match_message, screen_for_goal
from backend.data.market_data import fetch_fundamentals
from backend.data.models import AssetMetrics

# Volatility slabs (annualized SD), adjusted for Indian equity markets
# (Nifty ~12-15%, individual stocks ~20-40%). Ported from
# FinancialAnalyst.execute()'s risk_slabs dict.
RISK_SLABS: dict[str, tuple[float, float]] = {
    "Ultra Conservative": (0, 5),
    "Conservative": (5, 10),
    "Moderate": (10, 20),
    "Aggressive": (20, 30),
    "Very Aggressive": (30, 40),
    "Speculative / High Alpha": (40, 1000),
}

TOP_N_PER_CATEGORY = 10
FUNDAMENTALS_CONCURRENCY = 8


def risk_bounds(risk: Union[str, tuple[str, str]]) -> tuple[float, float]:
    """risk is either a single slab name, or a (start, end) tuple for a
    range selection -- mirrors the Streamlit apps' Allow Range Selection
    toggle."""
    if isinstance(risk, (tuple, list)):
        start, end = risk
        return RISK_SLABS[start][0], RISK_SLABS[end][1]
    return RISK_SLABS.get(risk, (0, 100))


def shortlist(eligible: list[AssetMetrics]) -> list[AssetMetrics]:
    """Top picks per (instrument type, asset class), best goal score first.
    Grouped (not one flat cut) so a small category, e.g. 2 gold ETFs, isn't
    crowded out by a much larger fund pool."""
    counts: dict[tuple[str, str], int] = {}
    picked: list[AssetMetrics] = []
    for m in eligible:  # already sorted best-first
        key = (m.instrument_type, m.asset_class)
        if counts.get(key, 0) < TOP_N_PER_CATEGORY:
            counts[key] = counts.get(key, 0) + 1
            picked.append(m)
    return picked


async def _with_fundamentals(picks: list[AssetMetrics]) -> list[AssetMetrics]:
    gate = asyncio.Semaphore(FUNDAMENTALS_CONCURRENCY)

    async def one(m: AssetMetrics) -> AssetMetrics:
        async with gate:
            funds = await fetch_fundamentals(m.ticker)
        return m.model_copy(update=funds)

    return list(await asyncio.gather(*(one(m) for m in picks)))


async def analyst_node(state: AgentState) -> dict:
    prefs = state["user_prefs"]
    resolved = goals.resolve_goal(prefs)
    # Only the slab's upper bound is a limit; the goal decides how much of the
    # portfolio sits in low-volatility holdings, so a floor would defeat that.
    _, user_cap = risk_bounds(prefs.risk)

    screen = screen_for_goal(state["analyzed_metrics"], resolved, user_cap, prefs.instruments)
    assessment = screen.assessment.model_copy(
        update={"warnings": [*state.get("data_warnings", []), *screen.assessment.warnings]}
    )

    if not screen.eligible:
        return {
            "analyzed_metrics": [],
            "goal_assessment": assessment,
            "status": "error",
            "error": no_match_message(assessment),
        }

    picks = await _with_fundamentals(shortlist(screen.eligible))
    return {"analyzed_metrics": picks, "goal_assessment": assessment, "status": "backtesting"}
