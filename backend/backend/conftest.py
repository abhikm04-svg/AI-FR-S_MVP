import asyncio
import os
import uuid
from urllib.parse import urlsplit, urlunsplit

import asyncpg
import pytest

from backend.db.apply_migrations import apply_migrations
from backend.db.connection import create_pool
from backend.data.models import (
    BacktestSummary,
    GoalAssessment,
    GoalOutcome,
    OutOfSampleResult,
    PortfolioPosition,
    PortfolioStats,
    RelativeStats,
    ScreenValidation,
    RuleResult,
)


def _stats(cagr: float, drawdown: float) -> PortfolioStats:
    return PortfolioStats(
        total_return_pct=cagr * 4, cagr_pct=cagr, volatility_pct=9.5, sharpe_ratio=0.8,
        sortino_ratio=1.1, calmar_ratio=0.7, max_drawdown_pct=drawdown, max_drawdown_days=200,
        var_95_pct=-1.2, cvar_95_pct=-1.8,
    )


@pytest.fixture
def assessment() -> GoalAssessment:
    return GoalAssessment(
        goal_type="home_purchase", goal_label="Buying a home", horizon_years=2,
        ideal_mix={"equity": 10, "debt": 85, "gold": 5}, target_mix={"equity": 10, "debt": 90},
        effective_max_volatility_pct=10, goal_volatility_cap_pct=10, user_volatility_cap_pct=20,
        max_drawdown_limit_pct=-12, min_history_years=3, score_weights={"max_drawdown_pct": 1.0},
        candidates_considered=100, candidates_eligible=12,
        constraints=["Volatility limit 10% per holding"],
        warnings=["Your risk band allows up to 20% volatility, but the goal tightened your risk band."],
    )


@pytest.fixture
def portfolio() -> list[PortfolioPosition]:
    return [
        PortfolioPosition(ticker="111", name="Liquid Fund", instrument_type="Mutual Funds/ETFs",
                          asset_class="debt", weight_pct=90, goal_score=88, amount_inr=900000),
        PortfolioPosition(ticker="NIFTYBEES.NS", name="Nifty ETF", instrument_type="Mutual Funds/ETFs",
                          asset_class="equity", weight_pct=10, goal_score=70, amount_inr=100000),
    ]


@pytest.fixture
def backtest_summary() -> BacktestSummary:
    return BacktestSummary(
        start="2021-01-01", end="2025-12-31", years=5.0, rebalance="Annual",
        benchmark_label="Policy mix: 10% Nifty 50 / 90% 6% debt accrual",
        portfolio=_stats(7.4, -3.1), benchmark=_stats(6.9, -2.5),
        relative=RelativeStats(alpha_pct=0.4, beta=0.9, tracking_error_pct=1.0, information_ratio=0.3, correlation=0.8),
        goal_outcome=GoalOutcome(
            horizon_years=2, target_description="Reach ₹1,100,000 from ₹1,000,000", probability_of_target=0.62,
            probability_of_loss=0.04, p10_multiple=1.01, p50_multiple=1.15, p90_multiple=1.3, paths=5000,
        ),
        screen_validation=ScreenValidation(
            periods=4, assets_per_period=300, top_group_size=40,
            goal_rule=RuleResult(label="Goal-aware score", mean_excess_return_pct=1.2, hit_rate_pct=75,
                                 rank_correlation=0.1, drawdown_edge_pct=1.4),
            sharpe_rule=RuleResult(label="Highest 1-year Sharpe", mean_excess_return_pct=0.3, hit_rate_pct=50,
                                   rank_correlation=0.02, drawdown_edge_pct=-0.2),
        ),
        out_of_sample=OutOfSampleResult(
            periods=4, start="2022-01-03", end="2025-12-31", years=4.0, portfolio=_stats(6.8, -3.6),
            benchmark=_stats(6.1, -2.9), periods_beating_benchmark=3,
        ),
        portfolio_notes=["Equity ended at 10% against a 10% target."],
        limitations=["Survivorship bias: only assets that exist today are tested."],
    )


DEFAULT_DSN = "postgresql://finagents:finagents@127.0.0.1:5432/finagents"


@pytest.fixture(scope="session")
def test_db_dsn():
    """A throwaway database with the real migrations applied, created once per
    run and dropped afterwards. Fails, never skips, when no Postgres is
    reachable (`docker compose up -d db`)."""
    parts = urlsplit(os.getenv("DATABASE_URL", DEFAULT_DSN))
    admin_dsn = urlunsplit(parts._replace(path="/postgres"))
    name = f"finagents_test_{uuid.uuid4().hex[:12]}"
    dsn = urlunsplit(parts._replace(path=f"/{name}"))

    async def create() -> None:
        admin = await asyncpg.connect(admin_dsn, timeout=3)
        try:
            await admin.execute(f'CREATE DATABASE "{name}"')
        finally:
            await admin.close()
        await apply_migrations(dsn)

    async def drop() -> None:
        admin = await asyncpg.connect(admin_dsn)
        try:
            await admin.execute(f'DROP DATABASE IF EXISTS "{name}" WITH (FORCE)')
        finally:
            await admin.close()

    try:
        asyncio.run(create())
    except (OSError, asyncpg.PostgresError, asyncio.TimeoutError):
        pytest.fail("Postgres is not reachable; start it with `docker compose up -d db`", pytrace=False)
    yield dsn
    asyncio.run(drop())


@pytest.fixture
async def db_pool(test_db_dsn):
    """A pool on the throwaway database, emptied after each test."""
    pool = await create_pool(test_db_dsn, max_size=4)
    try:
        yield pool
    finally:
        async with pool.acquire() as conn:
            await conn.execute(
                "TRUNCATE analysis_sessions, mf_nav_prices, mf_schemes, ingestion_runs RESTART IDENTITY CASCADE"
            )
        await pool.close()
