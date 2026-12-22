"""Turns the goal-screened shortlist into an actual portfolio and backtests it.

Construction: the goal's asset-class mix is split into positions by goal score
(near-duplicates skipped), weighted by inverse volatility and capped so no
single holding dominates. The backtest then holds those weights with an annual
rebalance and compares the result with a policy benchmark of the same mix.
"""
from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import Optional

import pandas as pd

from backend.backtest import benchmark as bm
from backend.backtest.metrics import (
    RISK_FREE_RATE,
    RiskStats,
    calendar_year_returns,
    compute_risk_stats,
    monthly_curve,
)
from backend.data.models import (
    AssetMetrics,
    CurvePoint,
    PortfolioPosition,
    PortfolioStats,
    RelativeStats,
    YearReturn,
)

MAX_PER_CLASS = 4
CORRELATION_LIMIT = 0.9
# Single stocks and sector or theme funds are concentrated bets. SEBI limits a mutual
# fund to 10% of its assets in any one issuer, and the usual core-satellite rule of
# thumb keeps such satellites to about a fifth of a portfolio, so a portfolio holds at
# most two of them and none above a tenth. (When a class has nothing but satellites to
# hold, e.g. a stocks-only portfolio, there is no core to shift to and none of this applies.)
MAX_SATELLITE_POSITIONS = 2
SATELLITE_CAP = 0.10
MIN_POSITION_CAP = 0.25
MIN_CORRELATION_OBSERVATIONS = 60
VOLATILITY_FLOOR_PCT = 0.5
MIX_DRIFT_NOTE_PCT = 5.0


@dataclass
class PortfolioBuild:
    positions: list[PortfolioPosition]
    weights: dict[str, float]  # ticker -> fraction, sums to 1
    notes: list[str] = field(default_factory=list)


@dataclass
class PortfolioBacktest:
    start: str
    end: str
    years: float
    benchmark_label: str
    portfolio: PortfolioStats
    benchmark: Optional[PortfolioStats]
    relative: Optional[RelativeStats]
    calendar_years: list[YearReturn]
    curve: list[CurvePoint]
    curve_series: pd.Series  # for the simulation only; never goes into graph state


def _return_correlation(a: pd.Series, b: pd.Series) -> Optional[float]:
    frame = bm.align_prices(a, b)
    if len(frame) < MIN_CORRELATION_OBSERVATIONS:
        return None
    returns = frame.pct_change().dropna()
    first, second = returns.iloc[:, 0], returns.iloc[:, 1]
    if first.std() == 0 or second.std() == 0:
        return None
    return float(first.corr(second))


def _position_count(class_weight_pct: float) -> int:
    return max(1, min(MAX_PER_CLASS, math.ceil(class_weight_pct / 20)))


def _volatility(m: AssetMetrics) -> float:
    vol = m.vol_hist_pct if m.vol_hist_pct is not None else m.volatility_pct
    return max(vol, VOLATILITY_FLOOR_PCT)


def _cap_weights(
    weights: dict[str, float],
    cap: float,
    overrides: Optional[dict[str, float]] = None,
    groups: Optional[dict[str, str]] = None,
) -> dict[str, float]:
    """Clip weights at their cap (`overrides` lowers it for named holdings) and
    hand the excess to the holdings still below theirs, in proportion to their
    weight, until nothing exceeds its cap. With `groups` (ticker -> asset class)
    the excess goes first to holdings of the same class, so clipping a holding
    does not quietly change the portfolio's asset mix."""
    limits = {key: (overrides or {}).get(key, cap) for key in weights}
    result = dict(weights)
    while over := {k: v for k, v in result.items() if v > limits[k] + 1e-12}:
        excess_by_group: dict[Optional[str], float] = {}
        for key, value in over.items():
            group = groups.get(key) if groups else None
            excess_by_group[group] = excess_by_group.get(group, 0.0) + value - limits[key]
            result[key] = limits[key]

        leftover = 0.0
        for group, excess in excess_by_group.items():
            free = {
                k: v
                for k, v in result.items()
                if v < limits[k] - 1e-12 and (not groups or groups.get(k) == group)
            }
            if not free:
                leftover += excess
                continue
            total = sum(free.values())
            for key, value in free.items():
                result[key] = value + excess * value / total
        if leftover:
            free = {k: v for k, v in result.items() if v < limits[k] - 1e-12}
            if not free:
                break
            total = sum(free.values())
            for key, value in free.items():
                result[key] = value + leftover * value / total
    return result


def _is_satellite(m: AssetMetrics) -> bool:
    return m.thematic or m.instrument_type == "Stocks"


def _satellite_overflow_note(holding: AssetMetrics) -> str:
    return (
        f"Skipped {holding.name}: the portfolio already holds {MAX_SATELLITE_POSITIONS} single stocks "
        "or sector and theme funds, the most that stays diversified."
    )


def _pick_for_class(
    candidates: list[AssetMetrics], prices: dict[str, pd.Series], count: int, minimum: int
) -> tuple[list[AssetMetrics], list[str]]:
    picked: list[AssetMetrics] = []
    skipped: list[tuple[AssetMetrics, AssetMetrics]] = []
    notes: list[str] = []
    has_core = any(not _is_satellite(c) for c in candidates)

    def satellites_full() -> bool:
        return has_core and sum(_is_satellite(p) for p in picked) >= MAX_SATELLITE_POSITIONS

    for candidate in candidates:
        if len(picked) >= count:
            break
        if _is_satellite(candidate) and satellites_full():
            notes.append(_satellite_overflow_note(candidate))
            continue
        close = prices[candidate.ticker]
        duplicate_of = None
        for chosen in picked:
            corr = _return_correlation(close, prices[chosen.ticker])
            if corr is not None and corr > CORRELATION_LIMIT:
                duplicate_of = chosen
                break
        if duplicate_of is not None:
            skipped.append((candidate, duplicate_of))
        else:
            picked.append(candidate)

    # A bucket needs enough holdings to stay under the position cap, so take the
    # best of the skipped near-duplicates rather than overweight what's left.
    while len(picked) < minimum and skipped:
        added, _ = skipped.pop(0)
        if _is_satellite(added) and satellites_full():
            notes.append(_satellite_overflow_note(added))
            continue
        picked.append(added)
        notes.append(f"Kept {added.name} despite high correlation: too few distinct options in this bucket.")
    for candidate, duplicate_of in skipped:
        notes.append(f"Skipped {candidate.name}: moves almost identically to {duplicate_of.name}.")
    return picked, notes


def build_portfolio(
    eligible: list[AssetMetrics],
    prices: dict[str, pd.Series],
    target_mix: dict[str, float],
    capital: Optional[float] = None,
) -> Optional[PortfolioBuild]:
    """`eligible` must already be goal-scored and sorted best-first."""
    by_class: dict[str, list[AssetMetrics]] = {}
    for m in eligible:
        if m.ticker in prices:
            by_class.setdefault(m.asset_class, []).append(m)

    notes: list[str] = []
    picks: dict[str, list[AssetMetrics]] = {}
    for asset_class, weight in target_mix.items():
        candidates = by_class.get(asset_class, [])
        if weight <= 0 or not candidates:
            continue
        chosen, class_notes = _pick_for_class(
            candidates,
            prices,
            count=_position_count(weight),
            minimum=min(len(candidates), math.ceil(weight / (MIN_POSITION_CAP * 100))),
        )
        notes.extend(class_notes)
        picks[asset_class] = chosen
    if not picks:
        return None

    covered = {c: target_mix[c] for c in picks}
    covered_total = sum(covered.values())
    raw: dict[str, float] = {}
    for asset_class, chosen in picks.items():
        class_share = covered[asset_class] / covered_total
        inverse = {m.ticker: 1.0 / _volatility(m) for m in chosen}
        inverse_total = sum(inverse.values())
        for ticker, value in inverse.items():
            raw[ticker] = class_share * value / inverse_total

    cap = max(MIN_POSITION_CAP, 1.0 / len(raw))
    members = {m.ticker: m for chosen in picks.values() for m in chosen}
    overrides: dict[str, float] = {}
    for asset_class, chosen in picks.items():
        satellites = [m.ticker for m in chosen if _is_satellite(m)]
        others = len(chosen) - len(satellites)
        if satellites and others:  # a class of nothing but satellites has nothing to shift to
            overrides.update({t: SATELLITE_CAP for t in satellites})
            # What the satellites give up must fit under the cap of the class's other holdings.
            share = covered[asset_class] / covered_total
            cap = max(cap, (share - SATELLITE_CAP * len(satellites)) / others)
    weights = _cap_weights(
        raw, cap, overrides=overrides, groups={t: m.asset_class for t, m in members.items()}
    )

    positions = [
        PortfolioPosition(
            ticker=ticker,
            name=members[ticker].name,
            instrument_type=members[ticker].instrument_type,
            asset_class=members[ticker].asset_class,
            weight_pct=round(weight * 100, 2),
            goal_score=members[ticker].goal_score,
            amount_inr=round(capital * weight, 2) if capital else None,
        )
        for ticker, weight in sorted(weights.items(), key=lambda kv: kv[1], reverse=True)
    ]

    realised: dict[str, float] = {}
    for position in positions:
        realised[position.asset_class] = realised.get(position.asset_class, 0.0) + position.weight_pct
    for asset_class, wanted in target_mix.items():
        got = realised.get(asset_class, 0.0)
        if abs(got - wanted) > MIX_DRIFT_NOTE_PCT:
            notes.append(
                f"{asset_class.capitalize()} ended at {got:.0f}% against a {wanted:.0f}% target "
                "(too few eligible holdings in some buckets to respect the single-position cap)."
            )
    return PortfolioBuild(positions=positions, weights=weights, notes=notes)


def portfolio_stats(stats: RiskStats) -> PortfolioStats:
    return PortfolioStats(
        total_return_pct=round(stats.total_return * 100, 2),
        cagr_pct=round(stats.cagr * 100, 2),
        volatility_pct=round(stats.volatility * 100, 2),
        sharpe_ratio=round(stats.sharpe, 2),
        sortino_ratio=round(stats.sortino, 2),
        calmar_ratio=round(stats.calmar, 2),
        max_drawdown_pct=round(stats.max_drawdown * 100, 2),
        max_drawdown_days=stats.max_drawdown_days,
        var_95_pct=round(stats.var_95 * 100, 2),
        cvar_95_pct=round(stats.cvar_95 * 100, 2),
    )


def _relative_stats(stats: bm.BenchmarkStats) -> RelativeStats:
    return RelativeStats(
        alpha_pct=round(stats.alpha * 100, 2),
        beta=round(stats.beta, 2),
        tracking_error_pct=round(stats.tracking_error * 100, 2),
        information_ratio=round(stats.information_ratio, 2),
        up_capture=round(stats.up_capture, 2) if stats.up_capture is not None else None,
        down_capture=round(stats.down_capture, 2) if stats.down_capture is not None else None,
        correlation=round(stats.correlation, 2),
    )


def attach_benchmark_stats(
    shortlist: list[AssetMetrics],
    prices: dict[str, pd.Series],
    benchmarks: bm.Benchmarks,
) -> list[AssetMetrics]:
    """Alpha/beta/capture of each holding against the index leg for its asset
    class. An index fund is not measured against itself."""
    legs = {
        "equity": (benchmarks.equity, benchmarks.equity_name, benchmarks.equity_key),
        "gold": (benchmarks.gold, "Gold ETF (GOLDBEES)", bm.GOLD_BENCHMARK),
        "debt": (benchmarks.debt, benchmarks.debt_name, ""),
    }
    out: list[AssetMetrics] = []
    for m in shortlist:
        series, label, index_ticker = legs.get(m.asset_class, (None, "", ""))
        close = prices.get(m.ticker)
        stats = (
            bm.benchmark_relative(close, series)
            if series is not None and close is not None and m.ticker != index_ticker
            else None
        )
        if stats is None:
            out.append(m)
            continue
        rel = _relative_stats(stats)
        out.append(
            m.model_copy(
                update={
                    "benchmark": label,
                    "alpha_pct": rel.alpha_pct,
                    "beta": rel.beta,
                    "tracking_error_pct": rel.tracking_error_pct,
                    "information_ratio": rel.information_ratio,
                    "up_capture": rel.up_capture,
                    "down_capture": rel.down_capture,
                }
            )
        )
    return out


def benchmark_label(mix: dict[str, float], benchmarks: bm.Benchmarks) -> str:
    legs: dict[str, float] = {}
    if mix.get("equity", 0) > 0 and benchmarks.equity is not None:
        legs[benchmarks.equity_name] = mix["equity"]
    if mix.get("gold", 0) > 0 and benchmarks.gold is not None:
        legs["Gold ETF"] = mix["gold"]
    if mix.get("debt", 0) > 0:
        legs[benchmarks.debt_name] = mix["debt"]
    total = sum(legs.values())
    if total <= 0:
        return "Policy benchmark"
    parts = " / ".join(f"{100 * w / total:.0f}% {name}" for name, w in legs.items())
    return f"Policy mix: {parts}"


def backtest_portfolio(
    build: PortfolioBuild,
    prices: dict[str, pd.Series],
    target_mix: dict[str, float],
    benchmarks: bm.Benchmarks,
    risk_free: float = RISK_FREE_RATE,
) -> Optional[PortfolioBacktest]:
    tickers = list(build.weights)
    frame = bm.align_prices(*[prices[t].rename(t) for t in tickers])
    if len(frame) < bm.MIN_ALIGNED_OBSERVATIONS:
        return None

    curve = bm.rebalanced_curve(frame, build.weights)
    stats = compute_risk_stats(curve, risk_free)
    if stats is None:
        return None

    bench_curve = bm.policy_benchmark(target_mix, benchmarks, frame.index, risk_free)
    bench_stats = compute_risk_stats(bench_curve, risk_free) if bench_curve is not None else None
    relative = bm.benchmark_relative(curve, bench_curve, risk_free) if bench_curve is not None else None

    portfolio_years = calendar_year_returns(curve)
    bench_years = calendar_year_returns(bench_curve) if bench_curve is not None else {}
    calendar = [
        YearReturn(
            year=year,
            portfolio_pct=round(ret * 100, 2),
            benchmark_pct=round(bench_years[year] * 100, 2) if year in bench_years else None,
        )
        for year, ret in sorted(portfolio_years.items())
    ]

    bench_points = dict(monthly_curve(bench_curve)) if bench_curve is not None else {}
    points = [
        CurvePoint(
            date=day,
            portfolio=round(value, 2),
            benchmark=round(bench_points[day], 2) if day in bench_points else None,
        )
        for day, value in monthly_curve(curve)
    ]

    label = benchmark_label(target_mix, benchmarks)
    return PortfolioBacktest(
        start=stats.start.isoformat(),
        end=stats.end.isoformat(),
        years=round(stats.years, 2),
        benchmark_label=label,
        portfolio=portfolio_stats(stats),
        benchmark=portfolio_stats(bench_stats) if bench_stats else None,
        relative=_relative_stats(relative) if relative else None,
        calendar_years=calendar,
        curve=points,
        curve_series=curve,
    )
