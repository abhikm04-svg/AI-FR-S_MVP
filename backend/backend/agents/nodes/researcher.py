"""Researcher node: ports MarketResearcher.execute(). Asset universe
discovery + raw price fetch (up to 10 years), reduced immediately to metrics so
raw OHLC/NAV series never enter the checkpointed graph state (plan.md Section 4).
The fetched series stay in market_data's per-session cache for the backtester.
No LLM -- deterministic data + math.
"""
from __future__ import annotations

import asyncio
import logging
from typing import Awaitable, Callable, Optional

import asyncpg
import pandas as pd
from langchain_core.runnables import RunnableConfig

from backend.agents.state import AgentState
from backend.analysis.goals import DEBT, EQUITY, resolve_goal
from backend.analysis.scoring import classify_asset, is_investable_fund, is_thematic_fund
from backend.data import market_data
from backend.data.models import AssetMetrics, AssetRef
from backend.repository.schemes import get_direct_growth_schemes, get_scheme_categories

log = logging.getLogger(__name__)

HISTORY_PERIOD = "10y"
MF_INSTRUMENT = "Mutual Funds/ETFs"
MIN_EQUITY_VOLATILITY_PCT = 5.0


def compute_asset_metrics(asset: AssetRef, close: pd.Series) -> Optional[AssetMetrics]:
    """One asset's metrics from the prices in `close`: the live screen runs it on
    the full history, the out-of-sample test on the history up to a past date."""
    asset_class = classify_asset(asset.ticker, asset.name, asset.instrument_type, asset.category)
    metrics = market_data.compute_technical_metrics(
        asset.ticker, asset.name, asset.instrument_type, close, asset_class
    )
    if not metrics:
        return None
    if asset.instrument_type == MF_INSTRUMENT and is_thematic_fund(asset.ticker, asset.category):
        metrics = metrics.model_copy(update={"thematic": True})
    # A fund that barely moves is not equity, whatever its abbreviated name suggests.
    if (
        asset.instrument_type == MF_INSTRUMENT
        and asset_class == EQUITY
        and max(metrics.volatility_pct, metrics.vol_hist_pct or 0.0) < MIN_EQUITY_VOLATILITY_PCT
    ):
        metrics = metrics.model_copy(update={"asset_class": DEBT})
    return metrics


def compute_universe_metrics(
    universe: list[AssetRef], prices: dict[str, pd.Series]
) -> list[AssetMetrics]:
    """CPU-bound: ~thousands of series, so callers run it off the event loop."""
    scanned: list[AssetMetrics] = []
    for asset in universe:
        close = prices.get(asset.ticker)
        if close is None:
            continue
        metrics = compute_asset_metrics(asset, close)
        if metrics:
            scanned.append(metrics)
    return scanned


def researcher_node(pool: asyncpg.Pool) -> Callable[[AgentState, RunnableConfig], Awaitable[dict]]:
    async def _run(state: AgentState, config: RunnableConfig) -> dict:
        thread_id = config["configurable"]["thread_id"]
        user_prefs = state["user_prefs"]
        warnings: list[str] = []

        mf_schemes: dict[str, str] = {}
        mf_categories: dict[str, str] = {}
        if MF_INSTRUMENT in user_prefs.instruments:
            mf_schemes = await get_direct_growth_schemes(pool)
            mf_categories = await get_scheme_categories(pool)
            if not mf_schemes:
                warnings.append(
                    "Mutual-fund data has not been ingested yet, so only exchange-traded "
                    "funds were considered. Run `python -m backend.ingestion.run` to load it."
                )

        asset_universe = await market_data.get_asset_universe(
            user_prefs.instruments, mf_schemes, mf_categories
        )
        if "Stocks" in user_prefs.instruments and not any(a.instrument_type == "Stocks" for a in asset_universe):
            warnings.append(
                "The NIFTY 500 stock list could not be loaded, so no individual stocks were considered."
            )
        horizon_years = resolve_goal(user_prefs).horizon_years
        asset_universe = [
            a
            for a in asset_universe
            if a.instrument_type == "Stocks" or is_investable_fund(a.name, a.category, horizon_years)
        ]
        if not asset_universe:
            raise market_data.MarketDataError(
                "No candidate assets were found for the selected instruments."
            )

        tickers = [a.ticker for a in asset_universe]
        prices = await market_data.fetch_prices(pool, thread_id, tickers, HISTORY_PERIOD)
        if not prices:
            raise market_data.MarketDataError(
                "No price history could be loaded for the selected instruments."
            )
        log.info("researcher: %d of %d assets have price history", len(prices), len(tickers))

        scanned = await asyncio.to_thread(compute_universe_metrics, asset_universe, prices)

        return {
            "asset_universe": asset_universe,
            "analyzed_metrics": scanned,
            "data_warnings": warnings,
            "status": "analyzing",
        }

    return _run
