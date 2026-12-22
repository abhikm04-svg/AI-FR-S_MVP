"""Walk-forward check of the screening rule itself.

At each annual step the rule sees only the year of prices *before* that date,
ranks the assets within their class, and the top group is then followed for the
next year. If a rule has any predictive value, the top group should beat its
class average more often than not and scores should rank-correlate with what
happened next. The same test is run for a plain "highest Sharpe" rule so the
goal-aware score has something to be compared against.

Returns alone are the wrong test for a rule built to protect capital, so the
following year's worst fall is compared too: a defensive score earns its place
if the top group fell less than its class average.

The universe is today's assets, so funds and stocks that died or were merged
away are absent: results are flattered by survivorship and say nothing about
the future.
"""
from __future__ import annotations

import math
from statistics import mean, median
from typing import Callable, Optional

import numpy as np
import pandas as pd

from backend.backtest.metrics import SCORE_METRIC_KEYS, clean_prices, score_inputs
from backend.data.models import RuleResult, ScreenValidation

ScoreFn = Callable[[pd.DataFrame, pd.Series], pd.Series]

MAX_PERIODS = 8
LOOKBACK_YEARS = 1
HOLD_YEARS = 1
TOP_FRACTION = 0.25
MIN_GROUP_SIZE = 6
SLACK = pd.Timedelta(days=10)


def sharpe_score(frame: pd.DataFrame, groups: pd.Series) -> pd.Series:
    return frame["sharpe_hist"].groupby(groups).rank(pct=True) * 100


def _spearman(a: pd.Series, b: pd.Series) -> Optional[float]:
    if len(a) < 3:
        return None
    ra, rb = a.rank(), b.rank()
    if ra.std() == 0 or rb.std() == 0:
        return None
    return float(np.corrcoef(ra, rb)[0, 1])


def _worst_fall(close: pd.Series) -> float:
    return float((close / close.cummax() - 1.0).min())


def _snapshot(
    prices: dict[str, pd.Series], formation: pd.Timestamp
) -> tuple[pd.DataFrame, pd.Series, pd.Series]:
    """Metrics from the lookback year, each asset's following-year return, and
    its worst fall within that year."""
    lookback_start = formation - pd.DateOffset(years=LOOKBACK_YEARS)
    exit_date = formation + pd.DateOffset(years=HOLD_YEARS)
    rows: dict[str, dict[str, float]] = {}
    forward: dict[str, float] = {}
    falls: dict[str, float] = {}
    for ticker, close in prices.items():
        if close.index[0] > lookback_start + SLACK or close.index[-1] < exit_date - SLACK:
            continue
        inputs = score_inputs(close.loc[lookback_start:formation])
        if inputs is None:
            continue
        rows[ticker] = {key: inputs.get(key, float("nan")) for key in SCORE_METRIC_KEYS}
        forward[ticker] = close.asof(exit_date) / close.asof(formation) - 1.0
        falls[ticker] = _worst_fall(close.loc[formation:exit_date])
    frame = pd.DataFrame.from_dict(rows, orient="index", columns=list(SCORE_METRIC_KEYS))
    return frame, pd.Series(forward, dtype=float), pd.Series(falls, dtype=float)


class _Tally:
    def __init__(self) -> None:
        self.excess: list[float] = []
        self.hits: list[bool] = []
        self.rank_corr: list[float] = []
        self.shallower: list[float] = []

    def add(self, score: pd.Series, forward: pd.Series, falls: pd.Series, top_size: int) -> None:
        top = score.sort_values(ascending=False).index[:top_size]
        excess = float(forward.loc[top].mean() - forward.mean())
        self.excess.append(excess)
        self.hits.append(excess > 0)
        self.shallower.append(float(falls.loc[top].mean() - falls.mean()))
        corr = _spearman(score, forward)
        if corr is not None:
            self.rank_corr.append(corr)

    def result(self, label: str) -> RuleResult:
        return RuleResult(
            label=label,
            mean_excess_return_pct=round(mean(self.excess) * 100, 2),
            hit_rate_pct=round(100 * sum(self.hits) / len(self.hits), 1),
            rank_correlation=round(mean(self.rank_corr), 3) if self.rank_corr else 0.0,
            drawdown_edge_pct=round(mean(self.shallower) * 100, 2),
        )


def walk_forward(
    prices: dict[str, pd.Series],
    groups: dict[str, str],
    goal_score_fn: ScoreFn,
    max_periods: int = MAX_PERIODS,
    top_fraction: float = TOP_FRACTION,
    min_group_size: int = MIN_GROUP_SIZE,
) -> Optional[ScreenValidation]:
    cleaned = {t: clean_prices(s) for t, s in prices.items() if t in groups}
    cleaned = {t: s for t, s in cleaned.items() if len(s) > 1}
    if not cleaned:
        return None

    end = max(s.index[-1] for s in cleaned.values())
    goal, sharpe = _Tally(), _Tally()
    scored_per_period: list[int] = []
    top_sizes: list[int] = []

    for step in range(1, max_periods + 1):
        formation = end - pd.DateOffset(years=step)
        frame, forward, falls = _snapshot(cleaned, formation)
        if frame.empty:
            continue
        group_labels = pd.Series({t: groups[t] for t in frame.index})
        goal_scores = goal_score_fn(frame, group_labels)
        sharpe_scores = sharpe_score(frame, group_labels)

        used = 0
        for label, members in group_labels.groupby(group_labels):
            tickers = list(members.index)
            if len(tickers) < min_group_size:
                continue
            top_size = max(1, math.ceil(len(tickers) * top_fraction))
            g_score = goal_scores.loc[tickers].dropna()
            s_score = sharpe_scores.loc[tickers].dropna()
            if len(g_score) < min_group_size or len(s_score) < min_group_size:
                continue
            goal.add(g_score, forward.loc[g_score.index], falls.loc[g_score.index], top_size)
            sharpe.add(s_score, forward.loc[s_score.index], falls.loc[s_score.index], top_size)
            top_sizes.append(top_size)
            used += len(tickers)
        if used:
            scored_per_period.append(used)

    if not goal.excess:
        return None
    return ScreenValidation(
        periods=len(scored_per_period),
        assets_per_period=int(median(scored_per_period)),
        goal_rule=goal.result("Goal-aware score"),
        sharpe_rule=sharpe.result("Highest 1-year Sharpe"),
        top_group_size=int(median(top_sizes)),
    )
