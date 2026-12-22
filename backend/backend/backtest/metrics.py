"""Risk/return statistics from a price (or NAV) series. numpy/pandas only.

Annualisation uses the series' own observation density (observations per
elapsed year) rather than a fixed 252, because stocks trade ~250 days a year
while mutual-fund NAVs are published on most calendar days.
"""
from __future__ import annotations

from dataclasses import dataclass
from datetime import date
from typing import Optional

import numpy as np
import pandas as pd

RISK_FREE_RATE = 0.06

MIN_OBSERVATIONS = 30
RATIO_CAP = 10.0
_EPS = 1e-12

ROLLING_WINDOW_YEARS = 1.0


@dataclass(frozen=True)
class RiskStats:
    start: date
    end: date
    years: float
    periods_per_year: float
    total_return: float
    cagr: float
    volatility: float
    downside_deviation: float
    sharpe: float
    sortino: float
    calmar: float
    max_drawdown: float  # negative fraction, e.g. -0.23
    max_drawdown_days: int  # longest stretch below a previous peak
    var_95: float  # positive 1-period loss fraction exceeded 5% of the time
    cvar_95: float  # mean loss in the worst 5% of periods


def _cap(value: float) -> float:
    return float(np.clip(value, -RATIO_CAP, RATIO_CAP))


def _ratio(numerator: float, denominator: float) -> float:
    if abs(denominator) < _EPS:
        if abs(numerator) < _EPS:
            return 0.0
        return RATIO_CAP if numerator > 0 else -RATIO_CAP
    return _cap(numerator / denominator)


def clean_prices(close: pd.Series) -> pd.Series:
    close = close.dropna()
    close = close[close > 0]
    if not close.index.is_monotonic_increasing:
        close = close.sort_index()
    return close[~close.index.duplicated(keep="last")]


# AMFI publishes NAVs as they are, so a fund that splits or consolidates its units, or changes its face
# value (overnight and liquid funds moved from 10 to 1,000), shows a one-day fall of 90% or 99%, or a
# rise of 9,900%, with no change in what an investor holds. A real move that size in a day does not
# happen, and one this close to a whole-number ratio is a change of units.
UNIT_CHANGE_MIN_FACTOR = 5.0
UNIT_CHANGE_TOLERANCE = 0.03


def adjust_unit_changes(close: pd.Series) -> pd.Series:
    """Rescales the history before each unit split or consolidation so that the
    jump disappears and the returns around it are the real ones."""
    close = clean_prices(close)
    if len(close) < 2:
        return close
    ratio = (close.to_numpy()[1:] / close.to_numpy()[:-1])
    factor = np.maximum(ratio, 1.0 / ratio)
    units = np.rint(factor)
    changed = (factor >= UNIT_CHANGE_MIN_FACTOR) & (np.abs(factor / units - 1.0) <= UNIT_CHANGE_TOLERANCE)
    if not changed.any():
        return close
    step = np.where(changed, np.where(ratio > 1, units, 1.0 / units), 1.0)  # applies to every earlier day
    scale = np.append(np.cumprod(step[::-1])[::-1], 1.0)
    return pd.Series(close.to_numpy() * scale, index=close.index)


def elapsed_years(index: pd.DatetimeIndex) -> float:
    return (index[-1] - index[0]).days / 365.25


def drawdown_series(close: pd.Series) -> pd.Series:
    return close / close.cummax() - 1.0


def _longest_underwater_days(drawdown: pd.Series) -> int:
    """Longest stretch below a previous peak, in days: from the first day under
    water to the day it recovered (or to the last day under water, if it never did)."""
    below = (drawdown < 0).to_numpy()
    if not below.any():
        return 0
    edges = np.flatnonzero(np.diff(np.concatenate(([False], below, [False])).astype(np.int8)))
    starts, ends = edges[0::2], edges[1::2]  # a run covers starts[i] .. ends[i] - 1
    last = len(below) - 1
    recovered = np.minimum(ends, last)
    return int((drawdown.index[recovered] - drawdown.index[starts]).days.max())


def compute_risk_stats(close: pd.Series, risk_free: float = RISK_FREE_RATE) -> Optional[RiskStats]:
    close = clean_prices(close)
    if len(close) < MIN_OBSERVATIONS:
        return None
    years = elapsed_years(close.index)
    if years <= 0:
        return None

    returns = close.pct_change().dropna().to_numpy()
    ppy = len(returns) / years
    rf_period = (1 + risk_free) ** (1 / ppy) - 1

    total_return = float(close.iloc[-1] / close.iloc[0] - 1)
    cagr = float((close.iloc[-1] / close.iloc[0]) ** (1 / years) - 1) if years >= 0.25 else total_return
    vol = float(returns.std(ddof=1) * np.sqrt(ppy))

    excess = returns - rf_period
    downside = np.minimum(excess, 0.0)
    downside_dev = float(np.sqrt(np.mean(downside**2)) * np.sqrt(ppy))

    sharpe = _ratio(float(excess.mean() * ppy), vol)
    sortino = _ratio(float(excess.mean() * ppy), downside_dev)

    drawdown = drawdown_series(close)
    max_dd = float(drawdown.min())
    calmar = _ratio(cagr, abs(max_dd))

    tail_cut = np.percentile(returns, 5)
    var_95 = float(max(-tail_cut, 0.0))
    tail = returns[returns <= tail_cut]
    cvar_95 = float(max(-tail.mean(), 0.0)) if len(tail) else var_95

    return RiskStats(
        start=close.index[0].date(),
        end=close.index[-1].date(),
        years=float(years),
        periods_per_year=float(ppy),
        total_return=total_return,
        cagr=cagr,
        volatility=vol,
        downside_deviation=downside_dev,
        sharpe=sharpe,
        sortino=sortino,
        calmar=calmar,
        max_drawdown=max_dd,
        max_drawdown_days=_longest_underwater_days(drawdown),
        var_95=var_95,
        cvar_95=cvar_95,
    )


def rolling_returns(close: pd.Series, window_years: float = ROLLING_WINDOW_YEARS) -> pd.Series:
    """Annualised return over every trailing `window_years` window that fits
    inside the series (each point looks back to the last price on or before
    the window start)."""
    close = clean_prices(close)
    if len(close) < 2:
        return pd.Series(dtype=float)
    window = pd.Timedelta(days=round(window_years * 365.25))
    cutoff = close.index[0] + window
    ends = close.index[close.index >= cutoff]
    if len(ends) == 0:
        return pd.Series(dtype=float)
    starts = close.asof(ends - window)
    growth = close.loc[ends].to_numpy() / starts.to_numpy()
    annualised = growth ** (1 / window_years) - 1
    return pd.Series(annualised, index=ends).dropna()


@dataclass(frozen=True)
class RollingStats:
    worst: float
    median: float
    positive_pct: float  # % of windows with a positive return
    above_target_pct: Optional[float]
    windows: int


def rolling_stats(
    close: pd.Series, window_years: float = ROLLING_WINDOW_YEARS, target: Optional[float] = None
) -> Optional[RollingStats]:
    rolled = rolling_returns(close, window_years)
    if len(rolled) < 20:
        return None
    return RollingStats(
        worst=float(rolled.min()),
        median=float(rolled.median()),
        positive_pct=float((rolled > 0).mean() * 100),
        above_target_pct=float((rolled >= target).mean() * 100) if target is not None else None,
        windows=len(rolled),
    )


def calendar_year_returns(close: pd.Series) -> dict[int, float]:
    """Return per calendar year; the first and last years are partial."""
    close = clean_prices(close)
    if len(close) < 2:
        return {}
    year_end = close.groupby(close.index.year).last()
    prev = year_end.shift(1)
    prev.iloc[0] = close.iloc[0]
    returns = year_end / prev - 1
    return {int(year): float(r) for year, r in returns.items()}


# Metrics the goal scorer ranks on. Keys double as AssetMetrics field names so
# the screen, the walk-forward validation and the report all read one source.
SCORE_METRIC_KEYS = (
    "cagr_pct",
    "sharpe_hist",
    "sortino_ratio",
    "calmar_ratio",
    "max_drawdown_pct",
    "vol_hist_pct",
    "rolling_1y_positive_pct",
    "worst_rolling_1y_pct",
)


def score_inputs(close: pd.Series) -> Optional[dict[str, float]]:
    """Percent-denominated metric row for one asset, from whatever history is
    passed in -- the full lookback for the live screen, a trailing slice for
    walk-forward validation."""
    stats = compute_risk_stats(close)
    if stats is None:
        return None
    rolled = rolling_stats(close)
    return {
        "history_years": round(stats.years, 2),
        "cagr_pct": stats.cagr * 100,
        "sharpe_hist": stats.sharpe,
        "sortino_ratio": stats.sortino,
        "calmar_ratio": stats.calmar,
        "max_drawdown_pct": stats.max_drawdown * 100,
        "vol_hist_pct": stats.volatility * 100,
        "var_95_pct": stats.var_95 * 100,
        "rolling_1y_positive_pct": rolled.positive_pct if rolled else float("nan"),
        "worst_rolling_1y_pct": rolled.worst * 100 if rolled else float("nan"),
    }


def monthly_curve(series: pd.Series, base: float = 100.0) -> list[tuple[str, float]]:
    """Last observation of each month rebased to `base`, for charting without
    shipping thousands of daily points."""
    series = series.dropna()
    if series.empty:
        return []
    first = series.iloc[0]
    month_ends = series.groupby(series.index.to_period("M")).tail(1)
    points = [(series.index[0].strftime("%Y-%m-%d"), base)]
    points += [(ts.strftime("%Y-%m-%d"), float(v / first * base)) for ts, v in month_ends.items()]
    return points
