"""Out-of-sample test of the whole recommendation rule.

The headline backtest holds *today's* recommended portfolio over history, but
those holdings were picked using that same history, so it flatters them. Here
the rule is run as it would have been at each past date: it sees only prices up
to that day, screens, scores and builds a portfolio, and that portfolio is held
for the next year. Chaining the years gives a track record no hindsight went
into, apart from the universe itself being today's survivors.

Only one rule with no tuned parameters is tested, so there is no search over
variants that could overfit the result (Bailey et al., "The Probability of
Backtest Overfitting"); the leakage that remains is survivorship.
"""
from __future__ import annotations

from typing import Callable, Optional

import pandas as pd

from backend.backtest import benchmark as bm
from backend.backtest import portfolio as pf
from backend.backtest.metrics import clean_prices, compute_risk_stats
from backend.data.models import AssetMetrics, OutOfSampleResult

MAX_STEPS = 6
HOLD_YEARS = 1
MIN_PERIODS = 2

# What the metrics of one asset were at a past date, from the prices up to then.
MetricsAt = Callable[[str, pd.Series], Optional[AssetMetrics]]
# What the live rule would have chosen from those metrics: the shortlist (best
# first) and the asset-class mix it targeted; None when nothing passed.
Chooser = Callable[[list[AssetMetrics]], Optional[tuple[list[AssetMetrics], dict[str, float]]]]


def _one_period(
    prices: dict[str, pd.Series],
    formation: pd.Timestamp,
    metrics_at: MetricsAt,
    choose: Chooser,
    benchmarks: bm.Benchmarks,
) -> Optional[tuple[pd.Series, Optional[pd.Series]]]:
    """The portfolio the rule would have built at `formation`, followed for a
    year: its value (base 100) and that of the policy benchmark."""
    known: dict[str, pd.Series] = {}
    metrics: list[AssetMetrics] = []
    for ticker, close in prices.items():
        window = close.loc[:formation]
        if len(window) < 2:
            continue
        measured = metrics_at(ticker, window)
        if measured is not None:
            known[ticker] = window
            metrics.append(measured)

    chosen = choose(metrics)
    if chosen is None:
        return None
    shortlist, mix = chosen
    build = pf.build_portfolio(shortlist, known, mix)
    if build is None:
        return None

    exit_date = formation + pd.DateOffset(years=HOLD_YEARS)
    held = bm.align_prices(*[prices[t].loc[formation:exit_date].rename(t) for t in build.weights])
    if len(held) < bm.MIN_ALIGNED_OBSERVATIONS:
        return None
    return (
        bm.rebalanced_curve(held, build.weights),
        bm.policy_benchmark(mix, benchmarks, held.index),
    )


def _chain(parts: list[pd.Series]) -> pd.Series:
    """Joins period curves (each starting at its own 100) into one continuous curve."""
    value = 100.0
    pieces: list[pd.Series] = []
    for i, part in enumerate(parts):
        scaled = part / part.iloc[0] * value
        pieces.append(scaled if i == 0 else scaled.iloc[1:])
        value = float(scaled.iloc[-1])
    return pd.concat(pieces)


def walk_forward_portfolio(
    prices: dict[str, pd.Series],
    metrics_at: MetricsAt,
    choose: Chooser,
    benchmarks: bm.Benchmarks,
    max_steps: int = MAX_STEPS,
) -> Optional[OutOfSampleResult]:
    cleaned = {t: clean_prices(s) for t, s in prices.items()}
    cleaned = {t: s for t, s in cleaned.items() if len(s) > 1}
    if not cleaned:
        return None

    end = max(s.index[-1] for s in cleaned.values())
    periods = []
    for step in range(max_steps, 0, -1):
        formation = end - pd.DateOffset(years=step * HOLD_YEARS)
        period = _one_period(cleaned, formation, metrics_at, choose, benchmarks)
        if period is None:
            periods = []  # a gap would break the chain: keep only the run that reaches today
        else:
            periods.append(period)
    if len(periods) < MIN_PERIODS:
        return None

    # Every period holds at least MIN_ALIGNED_OBSERVATIONS prices, so the chained
    # curves always have enough points to measure.
    stats = compute_risk_stats(_chain([p for p, _ in periods]))
    # A benchmark is only reported when every year has one, so both chains cover the same years.
    complete = all(b is not None for _, b in periods)
    bench_stats = compute_risk_stats(_chain([b for _, b in periods])) if complete else None
    beating = sum(p.iloc[-1] / p.iloc[0] > b.iloc[-1] / b.iloc[0] for p, b in periods) if complete else 0
    return OutOfSampleResult(
        periods=len(periods),
        start=stats.start.isoformat(),
        end=stats.end.isoformat(),
        years=round(stats.years, 2),
        portfolio=pf.portfolio_stats(stats),
        benchmark=pf.portfolio_stats(bench_stats) if bench_stats else None,
        periods_beating_benchmark=int(beating),
    )
