import asyncio
from datetime import date

import numpy as np
import pandas as pd
import pytest

from backend.data import market_data
from backend.data.market_data import (
    MarketDataError,
    MarketDataTimeout,
    _blocking,
    _series_from_nav_arrays,
    _series_from_yf,
    _shape_fundamentals,
    compute_technical_metrics,
    fetch_fundamentals,
    fetch_stock_history,
    get_asset_universe,
)

EPOCH = date(1970, 1, 1)


def _epoch_days(*dates: date) -> list[int]:
    return [(d - EPOCH).days for d in dates]


def test_series_from_nav_arrays_sorts_and_converts_to_timestamps():
    days = _epoch_days(date(2024, 1, 2), date(2024, 1, 1))
    series = _series_from_nav_arrays((days, [11.0, 10.0]))
    assert list(series.values) == [10.0, 11.0]
    assert series.index[0] == pd.Timestamp("2024-01-01")
    assert series.index[1] == pd.Timestamp("2024-01-02")


def test_series_from_nav_arrays_empty():
    assert _series_from_nav_arrays(([], [])).empty


def test_blocking_turns_a_hang_into_a_timeout_error():
    import time

    async def go():
        await _blocking(lambda: time.sleep(0.5), 0.05, "slow thing")

    with pytest.raises(MarketDataTimeout, match="slow thing timed out"):
        asyncio.run(go())


def test_blocking_wraps_other_failures_with_context():
    def boom():
        raise ValueError("bad payload")

    with pytest.raises(MarketDataError, match="thing failed: bad payload"):
        asyncio.run(_blocking(boom, 1, "thing"))


def test_fetch_stock_history_keeps_chunks_that_loaded_and_raises_only_if_all_fail(monkeypatch):
    monkeypatch.setattr(market_data, "YF_CHUNK_SIZE", 2)
    good = pd.DataFrame({"Close": [1.0, 2.0]}, index=pd.date_range("2024-01-01", periods=2))
    cols = pd.MultiIndex.from_product([["A.NS", "B.NS"], ["Close"]])
    frame = pd.DataFrame([[1.0, 1.0], [2.0, 2.0]], columns=cols, index=good.index)
    calls = []

    def fake_download(chunk, period, group_by, progress):
        calls.append(chunk)
        if "C.NS" in chunk:
            raise RuntimeError("yahoo down")
        return frame

    monkeypatch.setattr(market_data.yf, "download", fake_download)
    series = asyncio.run(fetch_stock_history(["A.NS", "B.NS", "C.NS", "D.NS"]))
    assert set(series) == {"A.NS", "B.NS"}
    assert len(calls) == 2

    def always_fail(chunk, period, group_by, progress):
        raise RuntimeError("yahoo down")

    monkeypatch.setattr(market_data.yf, "download", always_fail)
    with pytest.raises(MarketDataError, match="yahoo down"):
        asyncio.run(fetch_stock_history(["A.NS", "B.NS", "C.NS"]))


def test_fetch_fundamentals_skips_mutual_fund_codes():
    result = asyncio.run(fetch_fundamentals("120503"))
    assert set(result.values()) == {"N/A"}


def test_asset_universe_carries_mutual_fund_categories(monkeypatch):
    async def no_etfs():
        return {}

    monkeypatch.setattr(market_data, "get_all_etfs", no_etfs)
    universe = asyncio.run(
        get_asset_universe(
            ["Mutual Funds/ETFs"],
            {"100": "Alpha Direct Growth", "200": "Beta Direct Growth"},
            {"100": "Debt Scheme - Liquid Fund"},
        )
    )
    by_ticker = {a.ticker: a for a in universe}
    assert by_ticker["100"].category == "Debt Scheme - Liquid Fund"
    assert by_ticker["200"].category is None


def test_series_from_yf_single_ticker_columns():
    df = pd.DataFrame({"Close": [1.0, 2.0], "Open": [1.0, 2.0]})
    result = _series_from_yf(df, "ANY.NS")
    assert list(result.values) == [1.0, 2.0]


def test_series_from_yf_missing_ticker_in_multiindex_returns_none():
    cols = pd.MultiIndex.from_product([["AAA.NS"], ["Close", "Open"]])
    df = pd.DataFrame([[1.0, 1.0]], columns=cols)
    assert _series_from_yf(df, "ZZZ.NS") is None


def test_series_from_yf_empty_dataframe_returns_none():
    assert _series_from_yf(pd.DataFrame(), "ANY.NS") is None


def _rising_series(n: int, start: float = 100.0, step: float = 0.5) -> pd.Series:
    idx = pd.date_range("2023-01-01", periods=n, freq="D")
    values = [start + i * step for i in range(n)]
    return pd.Series(values, index=idx)


def test_compute_technical_metrics_bullish_trend_and_positive_return():
    close = _rising_series(260)
    metrics = compute_technical_metrics("AAA.NS", "AAA Ltd", "Stocks", close)
    assert metrics is not None
    assert metrics.trend == "Bullish"
    assert metrics.return_1y_pct > 0
    assert metrics.last_price_inr == round(close.iloc[-1], 2)


def test_compute_technical_metrics_empty_series_returns_none():
    assert compute_technical_metrics("AAA.NS", "AAA Ltd", "Stocks", pd.Series(dtype=float)) is None


def test_compute_technical_metrics_adds_full_history_block_and_asset_class():
    idx = pd.bdate_range(end="2025-12-31", periods=261 * 3)
    rng = np.random.default_rng(3)
    close = pd.Series(100 * np.cumprod(1 + rng.normal(0.0005, 0.01, len(idx))), index=idx)
    metrics = compute_technical_metrics("BBB.NS", "BBB Ltd", "Stocks", close, asset_class="gold")
    assert metrics.asset_class == "gold"
    assert metrics.history_years == pytest.approx(3.0, abs=0.1)
    assert metrics.max_drawdown_pct < 0
    assert metrics.cagr_pct is not None and metrics.sortino_ratio is not None
    trailing = close[close.index >= close.index[-1] - pd.Timedelta(days=365)]
    expected = (trailing.iloc[-1] / trailing.iloc[0] - 1) * 100
    assert metrics.return_1y_pct == pytest.approx(expected, abs=0.01)


def test_compute_technical_metrics_short_history_leaves_full_history_fields_empty():
    metrics = compute_technical_metrics("AAA.NS", "AAA Ltd", "Stocks", _rising_series(20))
    assert metrics is not None
    assert metrics.cagr_pct is None and metrics.sortino_ratio is None


def test_compute_technical_metrics_zero_start_price_returns_none():
    idx = pd.date_range("2023-01-01", periods=5, freq="D")
    close = pd.Series([0.0, 1.0, 2.0, 3.0, 4.0], index=idx)
    assert compute_technical_metrics("AAA.NS", "AAA Ltd", "Stocks", close) is None


def test_shape_fundamentals_formats_known_fields():
    info = {
        "marketCap": 123456789,
        "trailingPE": 15.678,
        "priceToBook": 2.5,
        "debtToEquity": 40.0,
        "returnOnEquity": 0.185,
        "trailingEps": 12.3,
        "dividendYield": 0.021,
    }
    result = _shape_fundamentals(info)
    assert result["market_cap_cr"] == "123,456,789"
    assert result["pe_ratio"] == "15.68"
    assert result["roe"] == "18.50%"
    assert result["dividend_yield"] == "2.10%"
    assert result["expense_ratio"] == "N/A"


def test_shape_fundamentals_missing_fields_are_na():
    assert _shape_fundamentals({}) == {
        "market_cap_cr": "N/A",
        "pe_ratio": "N/A",
        "pb_ratio": "N/A",
        "debt_to_equity": "N/A",
        "roe": "N/A",
        "eps_ttm": "N/A",
        "dividend_yield": "N/A",
        "expense_ratio": "N/A",
    }
