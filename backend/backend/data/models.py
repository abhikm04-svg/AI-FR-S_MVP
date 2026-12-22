"""Shared data shapes for the researcher/analyst/reporter pipeline. Replaces
the ad hoc dicts/DataFrame rows used across the two Streamlit copies.
"""
from __future__ import annotations

from typing import Optional, Union

from pydantic import BaseModel


class AssetRef(BaseModel):
    """A candidate instrument before any metrics have been computed."""

    ticker: str
    name: str
    instrument_type: str
    # AMFI scheme category for mutual funds; drives asset-class mapping.
    category: Optional[str] = None


class AssetMetrics(BaseModel):
    """Technical + fundamental metrics for one instrument, post-analysis."""

    ticker: str
    name: str
    last_price_inr: float
    return_1y_pct: float
    volatility_pct: float
    sharpe_ratio: float
    trend: str
    # Default covers sessions checkpointed before this field existed (no DB
    # migration involved -- analyzed_metrics lives only in the LangGraph
    # checkpoint blob).
    instrument_type: str = "Other"

    market_cap_cr: str = "N/A"
    pe_ratio: str = "N/A"
    pb_ratio: str = "N/A"
    debt_to_equity: str = "N/A"
    roe: str = "N/A"
    eps_ttm: str = "N/A"
    dividend_yield: str = "N/A"
    expense_ratio: str = "N/A"

    # Everything below defaults so sessions checkpointed before the goal-aware
    # pipeline existed still deserialize.
    asset_class: str = "equity"  # equity | debt | gold
    # A sector or theme fund/ETF: concentrated by design, so a portfolio holds only a few.
    thematic: bool = False

    # Full-history (up to 10y) risk/return profile -- the 1y fields above stay
    # as the legacy screen. None when the series is too short to measure.
    history_years: Optional[float] = None
    cagr_pct: Optional[float] = None
    sharpe_hist: Optional[float] = None
    sortino_ratio: Optional[float] = None
    calmar_ratio: Optional[float] = None
    max_drawdown_pct: Optional[float] = None
    vol_hist_pct: Optional[float] = None
    var_95_pct: Optional[float] = None
    rolling_1y_positive_pct: Optional[float] = None
    worst_rolling_1y_pct: Optional[float] = None

    # Set by the analyst (0-100 percentile blend within the asset class).
    goal_score: Optional[float] = None

    # Set by the backtester for equity/gold shortlist members.
    benchmark: Optional[str] = None
    alpha_pct: Optional[float] = None
    beta: Optional[float] = None
    tracking_error_pct: Optional[float] = None
    information_ratio: Optional[float] = None
    up_capture: Optional[float] = None
    down_capture: Optional[float] = None


class UserPrefs(BaseModel):
    """Mirrors the sidebar/profile-form inputs from the Streamlit apps."""

    instruments: list[str]
    risk: Union[str, tuple[str, str]]
    target_return: str
    horizon: str
    goal: str
    capital: Optional[float] = None
    # Goal-aware inputs. goal/horizon above are kept for display and for
    # sessions created before these existed; goals.resolve_goal reconciles them.
    goal_type: Optional[str] = None
    horizon_years: Optional[float] = None
    target_amount: Optional[float] = None


class GoalAssessment(BaseModel):
    """How the investor's goal shaped the screen -- shown to the user and fed
    to the report so the rationale is auditable, not just asserted."""

    goal_type: str
    goal_label: str
    horizon_years: float
    ideal_mix: dict[str, float]
    target_mix: dict[str, float]  # after redistributing classes with no eligible asset
    effective_max_volatility_pct: float
    goal_volatility_cap_pct: float
    user_volatility_cap_pct: float
    max_drawdown_limit_pct: float
    min_history_years: float
    score_weights: dict[str, float]
    candidates_considered: int = 0
    candidates_eligible: int = 0
    constraints: list[str] = []
    warnings: list[str] = []


class PortfolioPosition(BaseModel):
    ticker: str
    name: str
    instrument_type: str
    asset_class: str
    weight_pct: float
    goal_score: Optional[float] = None
    amount_inr: Optional[float] = None


class PortfolioStats(BaseModel):
    total_return_pct: float
    cagr_pct: float
    volatility_pct: float
    sharpe_ratio: float
    sortino_ratio: float
    calmar_ratio: float
    max_drawdown_pct: float
    max_drawdown_days: int
    var_95_pct: float
    cvar_95_pct: float


class RelativeStats(BaseModel):
    alpha_pct: float
    beta: float
    tracking_error_pct: float
    information_ratio: float
    up_capture: Optional[float] = None
    down_capture: Optional[float] = None
    correlation: float


class CurvePoint(BaseModel):
    date: str
    portfolio: float
    benchmark: Optional[float] = None


class YearReturn(BaseModel):
    year: int
    portfolio_pct: float
    benchmark_pct: Optional[float] = None


class GoalOutcome(BaseModel):
    horizon_years: float
    target_description: str
    probability_of_target: Optional[float] = None  # 0-1; None if no target to test
    probability_of_loss: float
    p10_multiple: float
    p50_multiple: float
    p90_multiple: float
    start_value_inr: Optional[float] = None
    p10_inr: Optional[float] = None
    p50_inr: Optional[float] = None
    p90_inr: Optional[float] = None
    target_inr: Optional[float] = None
    paths: int
    # What the tested window compounded to a year, and the rate the simulation
    # used: the same, or lower where the long-run assumption capped it.
    history_return_pct: Optional[float] = None
    assumed_return_pct: Optional[float] = None


class RuleResult(BaseModel):
    label: str
    mean_excess_return_pct: float
    hit_rate_pct: float
    rank_correlation: float
    # How much shallower the top group's worst fall in the following year was than
    # its asset-class average, in percentage points (positive = shallower).
    drawdown_edge_pct: Optional[float] = None


class ScreenValidation(BaseModel):
    """Walk-forward check of the screening rule itself: ranked on trailing
    data only, did the top group beat its asset-class average afterwards?"""

    periods: int
    assets_per_period: int
    goal_rule: RuleResult
    sharpe_rule: RuleResult
    top_group_size: int


class OutOfSampleResult(BaseModel):
    """The whole recommendation rule re-run at past dates using only the data
    available then, each portfolio held for the next year and the years chained
    together: a track record no hindsight went into (apart from today's
    surviving universe)."""

    periods: int
    start: str
    end: str
    years: float
    portfolio: PortfolioStats
    benchmark: Optional[PortfolioStats] = None
    periods_beating_benchmark: int = 0


class BacktestSummary(BaseModel):
    start: str
    end: str
    years: float
    rebalance: str
    benchmark_label: str
    portfolio: PortfolioStats
    benchmark: Optional[PortfolioStats] = None
    relative: Optional[RelativeStats] = None
    calendar_years: list[YearReturn] = []
    curve: list[CurvePoint] = []
    goal_outcome: Optional[GoalOutcome] = None
    screen_validation: Optional[ScreenValidation] = None
    out_of_sample: Optional[OutOfSampleResult] = None
    portfolio_notes: list[str] = []
    limitations: list[str] = []
