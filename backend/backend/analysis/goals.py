"""Goal profiles: the one table that turns "what are you saving for, and when
do you need it" into portfolio rules.

Everything a profile decides is a number in this file -- the equity/debt/gold
glidepath, per-holding volatility and drawdown limits, minimum history and how
heavily the score favours capital protection versus growth. These are reasoned
defaults (shorter horizon or a hard deadline => more debt, tighter limits), not
validated financial advice; changing a rule means editing a row here.

A goal can only *tighten* what the investor's stated risk band allows, never
loosen it (see scoring.effective_volatility_cap).
"""
from __future__ import annotations

import math
import re
from dataclasses import dataclass
from typing import Optional

from backend.data.models import UserPrefs

INF = math.inf

EQUITY, DEBT, GOLD = "equity", "debt", "gold"
ASSET_CLASSES = (EQUITY, DEBT, GOLD)

Mix = dict[str, float]

# Most a year each asset class is assumed to earn over the long run (nominal INR,
# %). Judgement calls, not forecasts: they stop the goal simulation from replaying
# a few strong years over decades. Equity sits at the low end of the roughly
# 11-12% a year the Nifty 50 total return has delivered over 20 years; debt is
# near the long-run yield of Indian government bonds; gold is set below equity
# because quoted 20-year rupee returns of 12-15% include an exceptional rally and
# several points of rupee depreciation that cannot be assumed to repeat.
LONG_RUN_RETURN_PCT: Mix = {EQUITY: 11.0, DEBT: 6.5, GOLD: 8.0}


@dataclass(frozen=True)
class GoalProfile:
    key: str
    label: str
    summary: str
    # (up to N years, (equity %, debt %, gold %)) -- first row whose bound covers the horizon.
    glidepath: tuple[tuple[float, tuple[float, float, float]], ...]
    # (up to N years, annualised volatility % ceiling for any single holding)
    volatility_caps: tuple[tuple[float, float], ...]
    # (up to N years, worst acceptable peak-to-trough fall %, negative)
    drawdown_limits: tuple[tuple[float, float], ...]
    min_history_years: float
    # Score blend: fully defensive at/below `defensive_until`, reaches `max_tilt`
    # of the growth weights at `growth_by` years; `base_tilt` is the floor.
    defensive_until: float
    growth_by: float
    base_tilt: float
    max_tilt: float
    # Past this horizon a holding needs a longer record: three years is one market mood,
    # while a goal decades away should rest on funds that have been through a fall.
    long_horizon_min_history_years: float = 5.0
    stability_style: bool = False  # income goals blend toward steady-return weights instead


GOAL_PROFILES: dict[str, GoalProfile] = {
    "emergency_fund": GoalProfile(
        key="emergency_fund",
        label="Emergency fund",
        summary="Money you must be able to reach at full value on short notice: liquid debt, no equity.",
        glidepath=((INF, (0, 100, 0)),),
        volatility_caps=((INF, 3.0),),
        drawdown_limits=((INF, -3.0),),
        min_history_years=1.0,
        long_horizon_min_history_years=1.0,
        defensive_until=INF, growth_by=INF, base_tilt=0.0, max_tilt=0.0,
    ),
    "home_purchase": GoalProfile(
        key="home_purchase",
        label="Buying a home",
        summary="A fixed purchase date: protect the down payment as the date nears.",
        glidepath=(
            (3, (10, 85, 5)),
            (5, (30, 65, 5)),
            (7, (40, 50, 10)),
            (INF, (50, 40, 10)),
        ),
        volatility_caps=((3, 10.0), (5, 15.0), (7, 20.0), (INF, 30.0)),
        drawdown_limits=((3, -12.0), (5, -20.0), (7, -30.0), (INF, -40.0)),
        min_history_years=3.0,
        defensive_until=3, growth_by=11, base_tilt=0.0, max_tilt=0.6,
    ),
    "child_education": GoalProfile(
        key="child_education",
        label="Child's education",
        summary="A fixed future bill: grow while far away, de-risk as fees come due.",
        glidepath=(
            (3, (15, 80, 5)),
            (6, (35, 60, 5)),
            (10, (55, 40, 5)),
            (15, (70, 25, 5)),
            (INF, (75, 20, 5)),
        ),
        volatility_caps=((3, 10.0), (6, 16.0), (10, 25.0), (INF, 40.0)),
        drawdown_limits=((3, -12.0), (6, -22.0), (10, -35.0), (INF, -50.0)),
        min_history_years=3.0,
        defensive_until=3, growth_by=13, base_tilt=0.0, max_tilt=0.85,
    ),
    "retirement": GoalProfile(
        key="retirement",
        label="Retirement",
        summary="Long accumulation: equity-led while decades remain, steadier as retirement nears.",
        glidepath=(
            (5, (30, 60, 10)),
            (10, (50, 40, 10)),
            (15, (65, 25, 10)),
            (INF, (75, 15, 10)),
        ),
        volatility_caps=((5, 14.0), (10, 22.0), (15, 32.0), (INF, 45.0)),
        drawdown_limits=((5, -22.0), (10, -35.0), (15, -45.0), (INF, -55.0)),
        min_history_years=3.0,
        defensive_until=3, growth_by=15, base_tilt=0.25, max_tilt=1.0,
    ),
    "wealth_creation": GoalProfile(
        key="wealth_creation",
        label="Wealth creation",
        summary="No fixed deadline: maximise long-run growth within your risk band.",
        glidepath=(
            (3, (40, 50, 10)),
            (5, (60, 30, 10)),
            (10, (75, 15, 10)),
            (INF, (85, 5, 10)),
        ),
        volatility_caps=((3, 18.0), (5, 28.0), (INF, 1000.0)),
        drawdown_limits=((3, -25.0), (5, -35.0), (INF, -60.0)),
        min_history_years=3.0,
        defensive_until=1, growth_by=8, base_tilt=0.4, max_tilt=1.0,
    ),
    "regular_income": GoalProfile(
        key="regular_income",
        label="Regular income",
        summary="Steady, low-drama returns to draw from: debt-led, shallow drawdowns.",
        glidepath=((3, (15, 80, 5)), (INF, (25, 70, 5))),
        volatility_caps=((3, 10.0), (INF, 14.0)),
        drawdown_limits=((3, -10.0), (INF, -15.0)),
        min_history_years=3.0,
        defensive_until=0, growth_by=1, base_tilt=1.0, max_tilt=1.0,
        stability_style=True,
    ),
}

DEFAULT_GOAL = "wealth_creation"

# Percentile-score weights over backtest metrics; each set sums to 1.
DEFENSIVE_WEIGHTS: dict[str, float] = {
    "max_drawdown_pct": 0.25,
    "sortino_ratio": 0.20,
    "vol_hist_pct": 0.20,
    "worst_rolling_1y_pct": 0.15,
    "rolling_1y_positive_pct": 0.15,
    "cagr_pct": 0.05,
}
GROWTH_WEIGHTS: dict[str, float] = {
    "cagr_pct": 0.30,
    "sharpe_hist": 0.20,
    "sortino_ratio": 0.15,
    "calmar_ratio": 0.10,
    "rolling_1y_positive_pct": 0.15,
    "max_drawdown_pct": 0.10,
}
STABILITY_WEIGHTS: dict[str, float] = {
    "rolling_1y_positive_pct": 0.25,
    "vol_hist_pct": 0.20,
    "max_drawdown_pct": 0.20,
    "sortino_ratio": 0.15,
    "cagr_pct": 0.20,
}
# +1: higher is better; -1: lower is better. max_drawdown_pct is negative, so
# closer to zero (a higher value) is better.
SCORE_DIRECTION: dict[str, int] = {
    "cagr_pct": 1,
    "sharpe_hist": 1,
    "sortino_ratio": 1,
    "calmar_ratio": 1,
    "max_drawdown_pct": 1,
    "vol_hist_pct": -1,
    "rolling_1y_positive_pct": 1,
    "worst_rolling_1y_pct": 1,
}

_KEYWORDS: tuple[tuple[str, tuple[str, ...]], ...] = (
    ("emergency_fund", ("emergency", "rainy", "contingency", "buffer")),
    ("retirement", ("retire", "pension", "golden years")),
    ("home_purchase", ("house", "home", "flat", "apartment", "property", "down payment", "real estate")),
    ("child_education", ("child", "kid", "education", "college", "school", "tuition", "study", "university")),
    ("regular_income", ("income", "dividend", "monthly payout", "passive", "withdraw")),
)

_LEGACY_HORIZON_YEARS = {
    "short term (<1 yr)": 1.0,
    "medium term (3-5 yrs)": 4.0,
    "long term (5+ yrs)": 7.0,
}


@dataclass(frozen=True)
class ResolvedGoal:
    profile: GoalProfile
    horizon_years: float


def classify_goal_text(text: str) -> str:
    lowered = (text or "").lower()
    for key, words in _KEYWORDS:
        if any(w in lowered for w in words):
            return key
    return DEFAULT_GOAL


def legacy_horizon_years(label: str) -> float:
    known = _LEGACY_HORIZON_YEARS.get((label or "").strip().lower())
    if known is not None:
        return known
    match = re.search(r"\d+(?:\.\d+)?", label or "")
    return float(match.group()) if match else 5.0


def resolve_goal(prefs: UserPrefs) -> ResolvedGoal:
    """Explicit goal_type/horizon_years win; older sessions (and free-text
    goals) fall back to keyword and legacy-bucket inference."""
    key = prefs.goal_type if prefs.goal_type in GOAL_PROFILES else classify_goal_text(prefs.goal)
    years = prefs.horizon_years if prefs.horizon_years else legacy_horizon_years(prefs.horizon)
    return ResolvedGoal(profile=GOAL_PROFILES[key], horizon_years=float(years))


def _lookup(table: tuple[tuple[float, object], ...], years: float):
    for max_years, value in table:
        if years <= max_years:
            return value
    return table[-1][1]


def ideal_mix(profile: GoalProfile, years: float) -> Mix:
    equity, debt, gold = _lookup(profile.glidepath, years)
    return {EQUITY: float(equity), DEBT: float(debt), GOLD: float(gold)}


LONG_HORIZON_YEARS = 7.0


def min_history_years(profile: GoalProfile, years: float) -> float:
    if years > LONG_HORIZON_YEARS:
        return max(profile.min_history_years, profile.long_horizon_min_history_years)
    return profile.min_history_years


def volatility_cap_pct(profile: GoalProfile, years: float) -> float:
    return float(_lookup(profile.volatility_caps, years))


def drawdown_limit_pct(profile: GoalProfile, years: float) -> float:
    return float(_lookup(profile.drawdown_limits, years))


def growth_tilt(profile: GoalProfile, years: float) -> float:
    if profile.growth_by <= profile.defensive_until:
        return profile.max_tilt
    span = (years - profile.defensive_until) / (profile.growth_by - profile.defensive_until)
    span = min(max(span, 0.0), 1.0)
    return profile.base_tilt + (profile.max_tilt - profile.base_tilt) * span


def score_weights(profile: GoalProfile, years: float) -> dict[str, float]:
    """Blend defensive weights toward growth (or stability, for income goals)
    as the horizon lengthens. Returned weights sum to 1."""
    tilt = growth_tilt(profile, years)
    target = STABILITY_WEIGHTS if profile.stability_style else GROWTH_WEIGHTS
    keys = set(DEFENSIVE_WEIGHTS) | set(target)
    blended = {
        k: (1 - tilt) * DEFENSIVE_WEIGHTS.get(k, 0.0) + tilt * target.get(k, 0.0) for k in keys
    }
    return {k: round(v, 4) for k, v in sorted(blended.items()) if v > 1e-9}


def target_return_pct(text: Optional[str]) -> Optional[float]:
    """The form's target-return choice ("12", "30+") as a number."""
    if not text:
        return None
    match = re.search(r"\d+(?:\.\d+)?", str(text))
    return float(match.group()) if match else None
