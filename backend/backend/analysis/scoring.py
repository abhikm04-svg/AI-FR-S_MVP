"""Goal-aware screening: classify assets, gate them on the goal's hard limits,
score what remains, and explain what was done.

Percentile scoring is done *within* an asset class so a liquid fund is never
ranked against a small-cap stock on raw return -- each is judged against its
own peers on the metrics the goal cares about.
"""
from __future__ import annotations

import math
import re
from dataclasses import dataclass
from typing import Iterable, Optional

import pandas as pd

from backend.analysis import goals
from backend.analysis.goals import DEBT, EQUITY, GOLD, ResolvedGoal
from backend.data.models import AssetMetrics, GoalAssessment

NO_LIMIT = 1000.0

_GOLD_NAME = re.compile(r"\b(gold|silver)\b", re.IGNORECASE)
_DEBT_NAME = re.compile(
    r"\b(liquid|overnight|gilt|debt|bond|money market|treasury|floater|floating|duration|"
    r"credit risk|banking (&|and) psu|corporate bond|ultra short|low duration|arbitrage|"
    r"conservative hybrid|fixed maturity|target maturity|sdl|g-?sec|ibx|t-?bill)\b",
    re.IGNORECASE,
)
# NSE ETF symbols are the only name an ETF has here, and they are abbreviated
# ("TATSILV", "EBBETF0430" for a Bharat Bond ETF, "BIRLALIQID").
_ETF_GOLD = ("GOLD", "SILV", "SLVR")
_ETF_DEBT = ("LIQ", "GILT", "BOND", "BBETF", "CASHIETF", "OVERNIGHT", "GSEC", "GSC", "SDL", "TBILL")

# Closed-ended and interval schemes cannot be bought or sold on demand.
_NOT_OPEN_ENDED = re.compile(
    r"\b(interval|fixed maturity plan|fixed term|fmp|capital protection|series|\d+ days)\b",
    re.IGNORECASE,
)
_SOLUTION_NAME = re.compile(r"\b(retirement|children)", re.IGNORECASE)
_TAX_SAVER_NAME = re.compile(r"\b(elss|tax ?saver)\b", re.IGNORECASE)
_BLENDED_NAME = re.compile(
    r"multi[\s-]*asset|dynamic asset allocation|balanced advantage|hybrid|equity savings|life cycle",
    re.IGNORECASE,
)
_GSEC_NAME = re.compile(r"g-?sec", re.IGNORECASE)
_EQUITY_INDEX_NAME = re.compile(r"cap|momentum", re.IGNORECASE)
# Exchange-traded sector and theme funds are known only by abbreviated NSE symbols
# ("PSUBNKBEES", "HEALTHIETF", "SBIIT"); a broad-index symbol ("QUALITY30") must not match.
_THEMATIC_SYMBOL = re.compile(
    r"BANK|BNK|PSU|CPSE|PVT|BFSI|FINIETF|INSUR|CAPM|CAPITAL|HEALTH|HOSPI|PHARMA|FMCG|CONS|"
    r"ENERGY|OIL|POWER|METAL|INFRA|AUTO|EVINDIA|EVIETF|GROWWEV|REALTY|RLTY|REIT|DEFENCE|DEFNC|"
    r"SBIDEFETF|CHEM|CEMNT|RAIL|TECH|INTERNET|GROWWNET|MNC|MANUF|MAKEINDIA|TOUR|SERVICE|IPO|"
    r"^IT$|^IT(BEES|ETF|ADD|AXIS|BETA|IETF)$|SBIIT|NIFIT"
)
ELSS_LOCK_IN_YEARS = 3
FUND_RULE = (
    "Funds that cannot be bought today (closed-ended, interval) or that already mix asset "
    "classes (hybrid, multi-asset, retirement and children's funds) are left out, as are "
    f"tax-saving funds when the goal is under {ELSS_LOCK_IN_YEARS} years"
)

# Instrument-type selections in the form -> the asset classes they can hold.
_SELECTABLE: dict[str, set[str]] = {
    "Stocks": {EQUITY},
    "Mutual Funds/ETFs": {EQUITY, DEBT, GOLD},
    "Gold/Commodities": {GOLD},
}


def classify_asset(
    ticker: str, name: str, instrument_type: str, category: Optional[str] = None
) -> str:
    if instrument_type == "Stocks":
        return EQUITY
    if instrument_type == "Gold/Commodities":
        return GOLD

    cat = (category or "").lower()
    if "gold" in cat or "silver" in cat or "commodit" in cat:
        return GOLD
    if cat == "income" or "debt" in cat or "arbitrage" in cat or "conservative hybrid" in cat:
        return DEBT

    if ".NS" in ticker:  # exchange-traded: names are ticker-like, e.g. "GOLDBEES (ETF)"
        symbol = ticker.upper().replace(".NS", "")
        if any(w in symbol for w in _ETF_GOLD):
            return GOLD
        if any(w in symbol for w in _ETF_DEBT):
            return DEBT
        return EQUITY

    if _GOLD_NAME.search(name) and "mining" not in name.lower():  # miners are shares, not metal
        return GOLD
    if _DEBT_NAME.search(name):
        return DEBT
    return EQUITY


def is_thematic_fund(ticker: str, category: Optional[str]) -> bool:
    """A sector or theme fund (AMFI "Sectoral/Thematic" categories) or ETF."""
    if ".NS" in ticker:
        return bool(_THEMATIC_SYMBOL.search(ticker.upper().replace(".NS", "")))
    cat = (category or "").lower()
    return "sectoral" in cat or "thematic" in cat


def is_investable_fund(name: str, category: Optional[str], horizon_years: float) -> bool:
    """Whether a fund or ETF belongs in a goal portfolio at all. It must be
    buyable today, not locked up beyond the goal, and hold one asset class --
    a fund that is itself a mix would make the portfolio's mix meaningless."""
    cat = (category or "").lower()
    if cat == "income" or "fixed term" in cat or _NOT_OPEN_ENDED.search(name):
        return False
    # Retirement and children's funds carry a lock-in and each plan sets its own mix.
    if cat.startswith(("solution", "life cycle", "children")) or _SOLUTION_NAME.search(name):
        return False
    if horizon_years < ELSS_LOCK_IN_YEARS and ("elss" in cat or _TAX_SAVER_NAME.search(name)):
        return False
    text = f"{cat} {name.lower()}"
    if "arbitrage" in text or "conservative hybrid" in text:  # debt-like, classed as debt
        return True
    if "hybrid" in cat or _BLENDED_NAME.search(name):
        return False
    return not (_GSEC_NAME.search(name) and _EQUITY_INDEX_NAME.search(name))


def selectable_classes(instruments: Iterable[str]) -> set[str]:
    classes: set[str] = set()
    for instrument in instruments:
        classes |= _SELECTABLE.get(instrument, set())
    return classes


def effective_volatility_cap(user_cap_pct: float, goal_cap_pct: float) -> float:
    """The goal may only tighten the investor's stated risk band."""
    return min(user_cap_pct, goal_cap_pct)


def score_frame(frame: pd.DataFrame, weights: dict[str, float], groups: pd.Series) -> pd.Series:
    """0-100 weighted average of within-group percentile ranks.

    Metrics that are missing for a row (e.g. rolling windows on a short
    history) are skipped and the remaining weights are renormalised for that
    row, rather than scoring the gap as zero.
    """
    weighted = pd.DataFrame(0.0, index=frame.index, columns=["num", "den"])
    for key, weight in weights.items():
        if key not in frame.columns or weight <= 0:
            continue
        ascending = goals.SCORE_DIRECTION[key] > 0
        pct = frame[key].groupby(groups).rank(pct=True, ascending=ascending)
        valid = pct.notna()
        weighted["num"] += pct.fillna(0.0) * weight
        weighted["den"] += valid.astype(float) * weight
    score = 100.0 * weighted["num"] / weighted["den"].where(weighted["den"] > 0)
    return score


def _metrics_frame(metrics: list[AssetMetrics]) -> pd.DataFrame:
    rows = {
        m.ticker: {k: getattr(m, k) for k in goals.SCORE_DIRECTION} for m in metrics
    }
    return pd.DataFrame.from_dict(rows, orient="index").astype(float)


def _gate_reason(m: AssetMetrics, min_history: float, vol_cap: float, dd_limit: float) -> Optional[str]:
    if m.history_years is None or m.history_years < min_history:
        return "history"
    worst_vol = max(m.volatility_pct, m.vol_hist_pct or 0.0)
    if worst_vol > vol_cap:
        return "volatility"
    if m.max_drawdown_pct is not None and m.max_drawdown_pct < dd_limit:
        return "drawdown"
    return None


def adjust_mix(ideal: dict[str, float], available: set[str]) -> dict[str, float]:
    """Move the weight of classes with nothing to hold onto the classes that
    have something, in proportion to their ideal weights."""
    missing = {c: w for c, w in ideal.items() if w > 0 and c not in available}
    if not available:
        return {}
    if not missing:
        return {c: w for c, w in ideal.items() if c in available and w > 0}

    freed = sum(missing.values())
    base = {c: ideal.get(c, 0.0) for c in available}
    base_total = sum(base.values())
    if base_total <= 0:
        base = {c: 1.0 for c in available}
        base_total = float(len(available))
    mix = {c: ideal.get(c, 0.0) + freed * w / base_total for c, w in base.items()}
    return {c: round(w, 2) for c, w in mix.items() if w > 0}


@dataclass
class ScreenResult:
    eligible: list[AssetMetrics]
    assessment: GoalAssessment


def _horizon_text(years: float) -> str:
    return f"{years:g}-year"


def screen_for_goal(
    metrics: list[AssetMetrics],
    resolved: ResolvedGoal,
    user_cap_pct: float,
    instruments: list[str],
) -> ScreenResult:
    profile, years = resolved.profile, resolved.horizon_years
    goal_cap = goals.volatility_cap_pct(profile, years)
    vol_cap = effective_volatility_cap(user_cap_pct, goal_cap)
    dd_limit = goals.drawdown_limit_pct(profile, years)
    min_history = goals.min_history_years(profile, years)
    weights = goals.score_weights(profile, years)
    ideal = goals.ideal_mix(profile, years)

    rejected = {"history": 0, "volatility": 0, "drawdown": 0}
    survivors: list[AssetMetrics] = []
    for m in metrics:
        reason = _gate_reason(m, min_history, vol_cap, dd_limit)
        if reason:
            rejected[reason] += 1
        else:
            survivors.append(m)

    scored: list[AssetMetrics] = []
    if survivors:
        frame = _metrics_frame(survivors)
        groups = pd.Series({m.ticker: m.asset_class for m in survivors})
        scores = score_frame(frame, weights, groups)
        for m in survivors:
            value = scores.get(m.ticker)
            scored.append(
                m.model_copy(
                    update={"goal_score": None if value is None or math.isnan(value) else round(float(value), 1)}
                )
            )
        scored.sort(key=lambda m: m.goal_score or 0.0, reverse=True)

    available = {m.asset_class for m in scored}
    mix = adjust_mix(ideal, available)

    constraints = [
        f"Volatility limit {vol_cap:g}% per holding" if vol_cap < NO_LIMIT else "No volatility limit",
        f"Maximum drawdown no worse than {dd_limit:g}%",
        f"At least {min_history:g} year(s) of price history",
    ]
    if "Mutual Funds/ETFs" in instruments:
        constraints.append(FUND_RULE)
    if rejected["history"]:
        constraints.append(f"Excluded {rejected['history']} assets with too little history")
    if rejected["volatility"]:
        constraints.append(f"Excluded {rejected['volatility']} assets above the volatility limit")
    if rejected["drawdown"]:
        constraints.append(f"Excluded {rejected['drawdown']} assets with deeper drawdowns than the limit")

    warnings = _warnings(profile.label, years, ideal, available, instruments, user_cap_pct, goal_cap)

    assessment = GoalAssessment(
        goal_type=profile.key,
        goal_label=profile.label,
        horizon_years=years,
        ideal_mix=ideal,
        target_mix=mix,
        effective_max_volatility_pct=vol_cap,
        goal_volatility_cap_pct=goal_cap,
        user_volatility_cap_pct=user_cap_pct,
        max_drawdown_limit_pct=dd_limit,
        min_history_years=min_history,
        score_weights=weights,
        candidates_considered=len(metrics),
        candidates_eligible=len(scored),
        constraints=constraints,
        warnings=warnings,
    )
    return ScreenResult(eligible=scored, assessment=assessment)


def _warnings(
    goal_label: str,
    years: float,
    ideal: dict[str, float],
    available: set[str],
    instruments: list[str],
    user_cap: float,
    goal_cap: float,
) -> list[str]:
    out: list[str] = []
    horizon = _horizon_text(years)

    if goal_cap < user_cap:
        allowed = "no volatility limit" if user_cap >= NO_LIMIT else f"up to {user_cap:g}% volatility"
        out.append(
            f"Your risk band allows {allowed}, but a {horizon} {goal_label.lower()} goal "
            f"limits each holding to {goal_cap:g}%, so the goal tightened your risk band."
        )
    elif user_cap < goal_cap and ideal.get(EQUITY, 0) >= 50 and user_cap < 15:
        out.append(
            f"Your risk band (up to {user_cap:g}% volatility) excludes most equity, which a "
            f"{horizon} {goal_label.lower()} goal normally relies on for growth; "
            "expect lower returns than this goal usually targets."
        )

    selectable = selectable_classes(instruments)
    for asset_class, weight in ideal.items():
        if weight < 10 or asset_class in available:
            continue
        if asset_class not in selectable:
            out.append(
                f"Your selected instruments cannot hold {asset_class}, which is {weight:g}% of the "
                f"recommended mix for a {horizon} {goal_label.lower()} goal. "
                "Add Mutual Funds/ETFs (or Gold/Commodities) to cover it."
            )
        else:
            out.append(
                f"No {asset_class} asset passed this goal's limits, so its {weight:g}% share "
                "was moved to the other asset classes."
            )
    return out


def no_match_message(assessment: GoalAssessment) -> str:
    a = assessment
    return (
        f"No assets met the limits for a {_horizon_text(a.horizon_years)} {a.goal_label.lower()} goal "
        f"(volatility up to {a.effective_max_volatility_pct:g}%, drawdown no worse than "
        f"{a.max_drawdown_limit_pct:g}%, at least {a.min_history_years:g} year(s) of history). "
        "Try adding Mutual Funds/ETFs to the instruments, loosening the risk band, or "
        "lengthening the horizon."
    )
