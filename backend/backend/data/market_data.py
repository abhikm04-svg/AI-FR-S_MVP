"""Market data access and per-asset metrics, with no UI dependency: caching is
an explicit TTLCache, progress is returned/logged. Stock/ETF history comes from
yfinance; mutual-fund NAV history comes from the local Postgres `mf_nav_prices`
table in one batched read (repository.nav_prices) rather than a live mftool
call per scheme -- the N+1 fix described in plan1.md.

Every call to an outside service has a timeout and fails with MarketDataError
(or MarketDataTimeout), so a hung Yahoo/NSE request ends a run with a readable
message instead of leaving it "running" forever.
"""
from __future__ import annotations

import asyncio
import logging
import math
from datetime import date, datetime, timedelta
from typing import Callable, Optional, TypeVar

import asyncpg
import numpy as np
import pandas as pd
import yfinance as yf
from cachetools import TTLCache
from nselib import capital_market

from backend.backtest.benchmark import EQUITY_BENCHMARK, EQUITY_TR_PROXY, GOLD_BENCHMARK
from backend.backtest.metrics import RISK_FREE_RATE, adjust_unit_changes, score_inputs
from backend.data.models import AssetMetrics, AssetRef
from backend.repository.nav_prices import NavArrays, get_nav_series_batch

log = logging.getLogger(__name__)

T = TypeVar("T")

_CACHE_TTL_SECONDS = 3600
_nse_cache: TTLCache = TTLCache(maxsize=8, ttl=_CACHE_TTL_SECONDS)
# Fetched price series, keyed by session thread_id, so the backtester reuses what
# the researcher already downloaded. Raw series must never enter graph state (the
# checkpointer blobs the whole state), so they live here and a miss just refetches.
_price_cache: TTLCache = TTLCache(maxsize=4, ttl=_CACHE_TTL_SECONDS)
_benchmark_cache: TTLCache = TTLCache(maxsize=2, ttl=_CACHE_TTL_SECONDS)

UNIVERSE_TIMEOUT_S = 90
HISTORY_CHUNK_TIMEOUT_S = 120
FUNDAMENTALS_TIMEOUT_S = 20
YF_CHUNK_SIZE = 100
TRAILING_DAYS = 365


class MarketDataError(RuntimeError):
    """An outside data source failed. The message is safe to show to the user."""


class MarketDataTimeout(MarketDataError):
    pass


async def _blocking(fn: Callable[[], T], timeout: float, what: str) -> T:
    """Runs a blocking call in a thread. On timeout the caller stops waiting
    (the thread itself can't be cancelled and finishes on its own)."""
    try:
        return await asyncio.wait_for(asyncio.to_thread(fn), timeout)
    except asyncio.TimeoutError as exc:
        raise MarketDataTimeout(f"{what} timed out after {timeout:g}s") from exc
    except MarketDataError:
        raise
    except Exception as exc:
        raise MarketDataError(f"{what} failed: {exc}") from exc


# ---------------------------------------------------------------------------
# NSE universe discovery (stocks/ETFs), cached in-process since equity/ETF
# caching in Postgres was explicitly deferred (plan1.md decisions).
# ---------------------------------------------------------------------------


async def get_all_nse_stocks() -> dict[str, str]:
    """{ticker: name} for all NSE equities."""
    if "nse_stocks" in _nse_cache:
        return _nse_cache["nse_stocks"]

    def _fetch() -> dict[str, str]:
        df = capital_market.equity_list()
        if "SYMBOL" not in df.columns:
            return {}
        mapping: dict[str, str] = {}
        for _, row in df.iterrows():
            ticker = f"{row['SYMBOL']}.NS"
            name = row.get("NAME OF COMPANY", row["SYMBOL"]).title()
            mapping[ticker] = name
        return mapping

    result = await _blocking(_fetch, UNIVERSE_TIMEOUT_S, "NSE equity list")
    if result:
        _nse_cache["nse_stocks"] = result
    return result


# NSE defines the NIFTY 500 as the NIFTY 50, NIFTY Next 50, NIFTY Midcap 150 and NIFTY Smallcap 250
# together, and nselib has no single call for it.
NIFTY500_PARTS = (
    "nifty50_equity_list",
    "niftynext50_equity_list",
    "niftymidcap150_equity_list",
    "niftysmallcap250_equity_list",
)


async def get_nifty500_assets(stock_map: dict[str, str]) -> list[AssetRef]:
    """The NIFTY 500 stocks. If the list can't be fetched there are none:
    guessing (the first 500 listed stocks are all names starting with A or B,
    mostly micro-caps) would put unscreened penny stocks into a portfolio."""

    def _fetch() -> Optional[list[str]]:
        try:
            symbols: list[str] = []
            for part in NIFTY500_PARTS:
                symbols += [f"{sym}.NS" for sym in getattr(capital_market, part)()["Symbol"].tolist()]
            return symbols
        except Exception:
            return None

    try:
        targets = await _blocking(_fetch, UNIVERSE_TIMEOUT_S, "NIFTY 500 list")
    except MarketDataError as exc:
        log.warning("%s", exc)
        targets = None
    if targets is None:
        log.warning("no stocks will be screened: the NIFTY 500 list could not be fetched")
        return []

    return [
        AssetRef(ticker=t, name=stock_map.get(t, t.replace(".NS", "")), instrument_type="Stocks")
        for t in targets
    ]


async def get_all_etfs() -> dict[str, str]:
    """{ticker: name} for listed ETFs, found by diffing bhavcopy-traded
    EQ-series symbols against the known equity list."""
    if "etfs" in _nse_cache:
        return _nse_cache["etfs"]

    def _fetch() -> dict[str, str]:
        equity_df = capital_market.equity_list()
        equity_symbols = set(equity_df["SYMBOL"]) if "SYMBOL" in equity_df.columns else set()

        bhav_df = pd.DataFrame()
        for i in range(5):
            date_check = (datetime.now() - timedelta(days=i)).strftime("%d-%m-%Y")
            try:
                bhav_df = capital_market.bhav_copy_with_delivery(date_check)
                if not bhav_df.empty:
                    break
            except Exception:
                continue

        if bhav_df.empty or "SERIES" not in bhav_df.columns or "SYMBOL" not in bhav_df.columns:
            return {}

        traded_symbols = set(bhav_df[bhav_df["SERIES"] == "EQ"]["SYMBOL"])
        etf_symbols = traded_symbols - equity_symbols
        return {f"{sym}.NS": f"{sym} (ETF)" for sym in etf_symbols}

    try:
        result = await _blocking(_fetch, UNIVERSE_TIMEOUT_S, "NSE ETF list")
    except MarketDataError as exc:
        log.warning("%s; continuing without exchange-traded funds", exc)
        return {}
    if result:
        _nse_cache["etfs"] = result  # an empty result is a failed lookup: don't cache it
    else:
        log.warning("no ETFs found in the last 5 bhavcopy days; continuing without exchange-traded funds")
    return result


async def get_asset_universe(
    instruments: list[str],
    mf_schemes: dict[str, str],
    mf_categories: Optional[dict[str, str]] = None,
) -> list[AssetRef]:
    """Maps user instrument-category selections to a candidate asset list.
    mf_schemes is the Direct+Growth catalog and mf_categories its AMFI
    categories, both already loaded from the DB by the caller
    (repository.schemes) -- this function does not touch the database itself.
    """
    mf_categories = mf_categories or {}
    assets: dict[str, AssetRef] = {}

    if "Stocks" in instruments:
        stock_map = await get_all_nse_stocks()
        for ref in await get_nifty500_assets(stock_map):
            assets[ref.ticker] = ref

    if "Mutual Funds/ETFs" in instruments:
        for ticker, name in (await get_all_etfs()).items():
            assets[ticker] = AssetRef(ticker=ticker, name=name, instrument_type="Mutual Funds/ETFs")
        for code, name in mf_schemes.items():
            assets[code] = AssetRef(
                ticker=code,
                name=name,
                instrument_type="Mutual Funds/ETFs",
                category=mf_categories.get(code),
            )

    if "Gold/Commodities" in instruments:
        for ticker, name in (await get_all_etfs()).items():
            if "GOLD" in ticker or "SILVER" in ticker:
                assets[ticker] = AssetRef(ticker=ticker, name=name, instrument_type="Gold/Commodities")

    return list(assets.values())


# ---------------------------------------------------------------------------
# Price history: yfinance for stocks/ETFs, batched Postgres read for MFs.
# ---------------------------------------------------------------------------


def _period_to_days(period: str) -> int:
    if period == "5y":
        return 365 * 5
    if period == "10y":
        return 365 * 10
    if period == "max":
        return 365 * 100
    return 365


def _series_from_yf(yf_data: pd.DataFrame, ticker: str) -> Optional[pd.Series]:
    if yf_data.empty:
        return None
    if isinstance(yf_data.columns, pd.MultiIndex):
        try:
            df = yf_data[ticker]
        except KeyError:
            return None
    else:
        if "Close" not in yf_data.columns:
            return None
        df = yf_data
    if "Close" not in df.columns:
        return None
    close = df["Close"].dropna()
    if isinstance(close.index, pd.DatetimeIndex) and close.index.tz is not None:
        close.index = close.index.tz_localize(None)  # NAV series are tz-naive; keep every series comparable
    # Yahoo leaves some ETF unit splits unadjusted (GOLDBEES shows a 99% fall and a 130x rise).
    return adjust_unit_changes(close)


def _series_from_nav_arrays(arrays: NavArrays) -> pd.Series:
    days, navs = arrays
    if not days:
        return pd.Series(dtype=float)
    index = pd.to_datetime(np.asarray(days, dtype="int64"), unit="D")
    return adjust_unit_changes(pd.Series(np.asarray(navs, dtype=float), index=index))


async def fetch_stock_history(tickers: list[str], period: str = "10y") -> dict[str, pd.Series]:
    """Downloads in chunks so one bad batch doesn't void the rest. Raises only
    if every chunk failed; otherwise the tickers that did load are returned."""
    if not tickers:
        return {}

    def _download(chunk: list[str]) -> pd.DataFrame:
        return yf.download(chunk, period=period, group_by="ticker", progress=False)

    series: dict[str, pd.Series] = {}
    failures: list[MarketDataError] = []
    chunks = [tickers[i : i + YF_CHUNK_SIZE] for i in range(0, len(tickers), YF_CHUNK_SIZE)]
    for chunk in chunks:
        try:
            frame = await _blocking(
                lambda chunk=chunk: _download(chunk), HISTORY_CHUNK_TIMEOUT_S, "Yahoo Finance price download"
            )
        except MarketDataError as exc:
            log.warning("%s (%d tickers skipped)", exc, len(chunk))
            failures.append(exc)
            continue
        for ticker in chunk:
            close = _series_from_yf(frame, ticker)
            if close is not None and not close.empty:
                series[ticker] = close

    if failures and len(failures) == len(chunks):
        raise failures[-1]
    return series


async def fetch_market_data(
    pool: asyncpg.Pool, tickers: list[str], period: str = "1y"
) -> dict[str, pd.Series]:
    """Fetches price history for a mixed list of tickers -- yfinance for
    stocks/ETFs (strings containing '.NS'), the batched Postgres read
    (repository.nav_prices.get_nav_series_batch) for mutual funds (numeric
    scheme codes). Returns {ticker: close_price_series}.
    """
    if not tickers:
        return {}

    yf_tickers = [t for t in tickers if isinstance(t, str) and ".NS" in t]
    mf_codes = [t for t in tickers if isinstance(t, str) and t.isdigit()]

    series: dict[str, pd.Series] = {}

    if yf_tickers:
        series.update(await fetch_stock_history(yf_tickers, period=period))

    if mf_codes:
        since = date.today() - timedelta(days=_period_to_days(period))
        for code, arrays in (await get_nav_series_batch(pool, mf_codes, since)).items():
            close = _series_from_nav_arrays(arrays)
            if not close.empty:
                series[code] = close

    return series


async def fetch_prices(
    pool: asyncpg.Pool, key: str, tickers: list[str], period: str = "10y"
) -> dict[str, pd.Series]:
    """fetch_market_data through the per-session cache: only tickers not
    already fetched under `key` are requested."""
    book = _price_cache.get(key)
    if book is None:
        book = {}
        _price_cache[key] = book
    missing = [t for t in tickers if t not in book]
    if missing:
        book.update(await fetch_market_data(pool, missing, period))
    return {t: book[t] for t in tickers if t in book}


def cached_prices(key: str) -> Optional[dict[str, pd.Series]]:
    return _price_cache.get(key)


async def fetch_benchmarks(pool: asyncpg.Pool, period: str = "10y") -> dict[str, pd.Series]:
    """{'^NSEI': ..., 'GOLDBEES.NS': ..., '120716': ...}: the index price series
    from Yahoo and the total-return proxy's NAV from the local database. Legs
    that can't be fetched are simply absent (the policy benchmark re-spreads
    their weight)."""
    cached = _benchmark_cache.get("benchmarks")
    if cached is not None:
        return cached
    series: dict[str, pd.Series] = {}
    try:
        series.update(await fetch_stock_history([EQUITY_BENCHMARK, GOLD_BENCHMARK], period))
    except MarketDataError as exc:
        log.warning("benchmark download failed: %s", exc)
    series.update(await fetch_market_data(pool, [EQUITY_TR_PROXY], period))
    if series:
        _benchmark_cache["benchmarks"] = series
    return series


# ---------------------------------------------------------------------------
# Technical + fundamental metrics. The 1y fields are the original screen; the
# full-history block comes from backtest.metrics.score_inputs and works
# identically for yfinance- and NAV-derived series.
# ---------------------------------------------------------------------------


def _finite(value: object, digits: int = 2) -> Optional[float]:
    try:
        number = float(value)  # type: ignore[arg-type]
    except (TypeError, ValueError):
        return None
    return round(number, digits) if math.isfinite(number) else None


def compute_technical_metrics(
    ticker: str,
    name: str,
    instrument_type: str,
    close: pd.Series,
    asset_class: str = "equity",
) -> Optional[AssetMetrics]:
    close = close.dropna()
    if close.empty:
        return None

    recent = close[close.index >= close.index[-1] - pd.Timedelta(days=TRAILING_DAYS)]
    if len(recent) < 2:
        return None
    current_price = recent.iloc[-1]
    start_price = recent.iloc[0]
    if start_price == 0:
        return None

    daily_return = recent.pct_change()
    sma_50 = recent.rolling(window=50).mean()
    sma_200 = recent.rolling(window=200).mean()

    volatility = daily_return.std() * np.sqrt(252)
    total_return = (current_price - start_price) / start_price

    sharpe_ratio = (total_return - RISK_FREE_RATE) / volatility if volatility else 0.0
    trend = "Bullish" if sma_50.iloc[-1] > sma_200.iloc[-1] else "Bearish"

    full = score_inputs(close) or {}
    return AssetMetrics(
        ticker=ticker,
        name=name,
        last_price_inr=round(float(current_price), 2),
        return_1y_pct=round(float(total_return) * 100, 2),
        volatility_pct=round(float(volatility) * 100, 2),
        sharpe_ratio=round(float(sharpe_ratio), 2),
        trend=trend,
        instrument_type=instrument_type,
        asset_class=asset_class,
        history_years=_finite(full.get("history_years")),
        cagr_pct=_finite(full.get("cagr_pct")),
        sharpe_hist=_finite(full.get("sharpe_hist")),
        sortino_ratio=_finite(full.get("sortino_ratio")),
        calmar_ratio=_finite(full.get("calmar_ratio")),
        max_drawdown_pct=_finite(full.get("max_drawdown_pct")),
        vol_hist_pct=_finite(full.get("vol_hist_pct")),
        var_95_pct=_finite(full.get("var_95_pct")),
        rolling_1y_positive_pct=_finite(full.get("rolling_1y_positive_pct"), 1),
        worst_rolling_1y_pct=_finite(full.get("worst_rolling_1y_pct")),
    )


def _shape_fundamentals(info: dict) -> dict[str, str]:
    def get_val(key: str, fmt: str = "{:.2f}") -> str:
        val = info.get(key)
        if val is None:
            return "N/A"
        if isinstance(val, (int, float)):
            return fmt.format(val)
        return str(val)

    def get_pct(key: str) -> str:
        val = info.get(key)
        if val is None:
            return "N/A"
        return f"{val * 100:.2f}%"

    return {
        "market_cap_cr": get_val("marketCap", "{:,.0f}"),
        "pe_ratio": get_val("trailingPE"),
        "pb_ratio": get_val("priceToBook"),
        "debt_to_equity": get_val("debtToEquity"),
        "roe": get_pct("returnOnEquity"),
        "eps_ttm": get_val("trailingEps"),
        "dividend_yield": get_pct("dividendYield"),
        "expense_ratio": get_val("annualReportExpenseRatio") if "annualReportExpenseRatio" in info else "N/A",
    }


async def fetch_fundamentals(ticker: str) -> dict[str, str]:
    """Best-effort: fundamentals are supporting context, so a failure or
    timeout yields N/A fields rather than failing the run."""
    if ticker.isdigit():  # AMFI scheme code -- Yahoo has nothing for these
        return _shape_fundamentals({})

    def _fetch() -> dict:
        try:
            return yf.Ticker(ticker).info
        except Exception:
            return {}

    try:
        info = await _blocking(_fetch, FUNDAMENTALS_TIMEOUT_S, f"fundamentals for {ticker}")
    except MarketDataError as exc:
        log.warning("%s", exc)
        info = {}
    return _shape_fundamentals(info)
