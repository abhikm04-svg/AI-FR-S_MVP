"""Benchmark-relative statistics and the policy benchmark.

A debt-heavy portfolio compared with the Nifty 50 alone would look like it
"lags the market" by design, so portfolios are measured against a *policy
benchmark*: the goal's target equity/debt/gold mix applied to index proxies,
rebalanced annually.

- Equity: the Nifty 50 *total return*. NSE publishes no free feed of it, so the
  NAV of the plain Nifty 50 index fund stands in (dividends reinvested, net of
  its ~0.2% fee). The price index ^NSEI, which leaves dividends out, is the
  fallback when that fund's history is missing or short.
- Gold: GOLDBEES.NS.
- Debt: the median daily return of the open-ended debt funds in the universe
  (what an average debt fund earned), falling back to a flat accrual.
"""
from __future__ import annotations

from dataclasses import dataclass
from typing import Iterable, Optional

import numpy as np
import pandas as pd

from backend.backtest.metrics import RISK_FREE_RATE, clean_prices, elapsed_years

EQUITY_BENCHMARK = "^NSEI"  # price index: the fallback
EQUITY_TR_PROXY = "120716"  # UTI Nifty 50 Index Fund - Direct Plan - Growth (launched 2013)
GOLD_BENCHMARK = "GOLDBEES.NS"

MIN_ALIGNED_OBSERVATIONS = 60
REBALANCE_MONTHS = 12
MIN_TR_PROXY_YEARS = 5.0
MIN_DEBT_PEERS = 10


@dataclass(frozen=True)
class Benchmarks:
    """The index legs of the policy benchmark. A missing leg is re-spread over
    the others (debt falls back to a flat accrual instead)."""

    equity: Optional[pd.Series] = None
    gold: Optional[pd.Series] = None
    debt: Optional[pd.Series] = None
    equity_key: str = EQUITY_BENCHMARK  # ticker the equity leg came from: never measured against itself
    equity_name: str = "Nifty 50"
    debt_name: str = f"{RISK_FREE_RATE * 100:g}% debt accrual"


def peer_median_curve(peers: Iterable[pd.Series], min_peers: int = MIN_DEBT_PEERS) -> Optional[pd.Series]:
    """Value (base 100) of the median fund: each day's median return across the
    funds that have a price that day, so it needs no fund to exist throughout."""
    returns = pd.concat([clean_prices(s).pct_change() for s in peers], axis=1, join="outer", sort=True)
    if returns.shape[1] < min_peers:
        return None
    daily = returns.median(axis=1).where(returns.notna().sum(axis=1) >= min_peers).dropna()
    if len(daily) < MIN_ALIGNED_OBSERVATIONS:
        return None
    return 100.0 * (1.0 + daily).cumprod()


def select_benchmarks(downloaded: dict[str, pd.Series], debt: Optional[pd.Series]) -> Benchmarks:
    """Prefers the total-return proxy for equity when it covers enough years."""
    proxy = downloaded.get(EQUITY_TR_PROXY)
    if proxy is not None and len(proxy) > 1 and elapsed_years(proxy.index) >= MIN_TR_PROXY_YEARS:
        equity, key, name = proxy, EQUITY_TR_PROXY, "Nifty 50 (total return)"
    else:
        equity, key, name = downloaded.get(EQUITY_BENCHMARK), EQUITY_BENCHMARK, "Nifty 50 (price index)"
    return Benchmarks(
        equity=equity,
        gold=downloaded.get(GOLD_BENCHMARK),
        debt=debt,
        equity_key=key,
        equity_name=name,
        debt_name="Median debt fund" if debt is not None else f"{RISK_FREE_RATE * 100:g}% debt accrual",
    )


@dataclass(frozen=True)
class BenchmarkStats:
    alpha: float  # annualised Jensen's alpha, fraction
    beta: float
    tracking_error: float  # annualised, fraction
    information_ratio: float
    up_capture: Optional[float]  # fraction of benchmark's gain captured in up periods
    down_capture: Optional[float]
    correlation: float
    observations: int


def align_prices(*series: pd.Series, max_gap_days: int = 5) -> pd.DataFrame:
    """Inner-aligns price series on a shared date index, forward-filling short
    holiday gaps (stock and NAV calendars differ) before dropping the rest."""
    frame = pd.concat([clean_prices(s) for s in series], axis=1, join="outer", sort=True)
    frame = frame.ffill(limit=max_gap_days)
    return frame.dropna()


def benchmark_relative(
    asset_close: pd.Series, bench_close: pd.Series, risk_free: float = RISK_FREE_RATE
) -> Optional[BenchmarkStats]:
    frame = align_prices(asset_close, bench_close)
    if len(frame) < MIN_ALIGNED_OBSERVATIONS:
        return None
    years = (frame.index[-1] - frame.index[0]).days / 365.25
    if years <= 0:
        return None

    returns = frame.pct_change().dropna()
    asset = returns.iloc[:, 0].to_numpy()
    bench = returns.iloc[:, 1].to_numpy()
    ppy = len(returns) / years
    rf_period = (1 + risk_free) ** (1 / ppy) - 1

    bench_excess = bench - rf_period
    asset_excess = asset - rf_period
    var_b = bench_excess.var(ddof=1)
    if var_b < 1e-14:
        return None
    beta = float(np.cov(asset_excess, bench_excess, ddof=1)[0, 1] / var_b)
    alpha = float((asset_excess.mean() - beta * bench_excess.mean()) * ppy)

    active = asset - bench
    tracking_error = float(active.std(ddof=1) * np.sqrt(ppy))
    information_ratio = (
        float(np.clip(active.mean() * ppy / tracking_error, -10, 10)) if tracking_error > 1e-9 else 0.0
    )

    up = bench > 0
    down = bench < 0
    up_capture = float(asset[up].mean() / bench[up].mean()) if up.sum() >= 10 else None
    down_capture = float(asset[down].mean() / bench[down].mean()) if down.sum() >= 10 else None

    correlation = float(np.corrcoef(asset, bench)[0, 1])
    return BenchmarkStats(
        alpha=alpha,
        beta=beta,
        tracking_error=tracking_error,
        information_ratio=information_ratio,
        up_capture=up_capture,
        down_capture=down_capture,
        correlation=correlation,
        observations=len(returns),
    )


def rebalanced_curve(
    prices: pd.DataFrame, weights: dict[str, float], months: int = REBALANCE_MONTHS
) -> pd.Series:
    """Value (base 100) of a portfolio that holds `weights` and resets to them
    every `months` months. `prices` must already be aligned (no gaps)."""
    columns = list(prices.columns)
    w = np.array([weights.get(c, 0.0) for c in columns], dtype=float)
    total = w.sum()
    if total <= 0:
        raise ValueError("weights must have a positive sum")
    w = w / total

    returns = prices.pct_change().iloc[1:].to_numpy()
    index = prices.index
    value = np.empty(len(index))
    value[0] = 100.0

    boundaries = [0]
    k = 1
    while True:
        cut = index.searchsorted(index[0] + pd.DateOffset(months=months * k))
        if cut >= len(index) - 1:
            break
        boundaries.append(int(cut))
        k += 1
    boundaries.append(len(index) - 1)

    for a, b in zip(boundaries[:-1], boundaries[1:]):
        # Rows a+1..b of `index` correspond to returns[a:b].
        growth = np.cumprod(1.0 + returns[a:b], axis=0)
        value[a + 1 : b + 1] = value[a] * (growth @ w)
    return pd.Series(value, index=index)


def _accrual_prices(index: pd.DatetimeIndex, rate: float) -> pd.Series:
    elapsed = np.array([(ts - index[0]).days for ts in index], dtype=float)
    return pd.Series(100.0 * (1 + rate) ** (elapsed / 365.0), index=index)


def policy_benchmark(
    mix: dict[str, float],
    benchmarks: Benchmarks,
    window: pd.DatetimeIndex,
    risk_free: float = RISK_FREE_RATE,
) -> Optional[pd.Series]:
    """Mix-weighted benchmark on the dates in `window`. Index legs that failed
    to download are dropped and their weight is re-spread over the legs that
    remain, so a missing gold series never silently zeroes the benchmark."""
    if len(window) < MIN_ALIGNED_OBSERVATIONS:
        return None

    legs: dict[str, pd.Series] = {}
    if mix.get("equity", 0) > 0 and benchmarks.equity is not None:
        legs["equity"] = benchmarks.equity
    if mix.get("gold", 0) > 0 and benchmarks.gold is not None:
        legs["gold"] = benchmarks.gold
    if mix.get("debt", 0) > 0 and benchmarks.debt is not None:
        legs["debt"] = benchmarks.debt
    weights = {k: mix[k] for k in legs}
    accrual = mix.get("debt", 0) > 0 and benchmarks.debt is None
    if accrual:
        weights["debt"] = mix["debt"]
    if not weights:
        return None

    frame = pd.DataFrame(index=window)
    for name, series in legs.items():
        frame[name] = clean_prices(series).reindex(window, method="ffill", limit=5)
    if accrual:
        frame["debt"] = _accrual_prices(window, risk_free)
    frame = frame.dropna()
    if len(frame) < MIN_ALIGNED_OBSERVATIONS:
        return None
    return rebalanced_curve(frame, weights)
