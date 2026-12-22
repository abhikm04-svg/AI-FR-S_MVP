"""Deterministic stand-ins for every outside service (NSE, Yahoo Finance, the
AMFI/mfapi NAV source and Gemini), so the whole pipeline runs without a network
or an API key and gives the same picks every time.
"""
from __future__ import annotations

import hashlib
from datetime import date
from types import SimpleNamespace
from typing import Callable

import numpy as np
import pandas as pd

from backend.agents.nodes import reporter
from backend.data import market_data
from backend.ingestion import nav_history, run

HISTORY_YEARS = 10
THESIS = "# Executive Summary\n\nA thesis written by the fake language model."

STOCKS = {
    f"{word.upper()}IND": f"{word.title()} Industries"
    for word in ("alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet")
}
ETFS = ("NIFTYBEES", "GOLDBEES", "SILVERBEES", "LIQUIDBEES")

DEBT_CATEGORY = "Debt Scheme - Liquid Fund"
EQUITY_CATEGORY = "Equity Scheme - Flexi Cap Fund"
SCHEMES: dict[str, tuple[str, str]] = {
    **{
        f"10000{i}": (f"Fake Liquid Fund {i} - Direct Plan - Growth", DEBT_CATEGORY)
        for i in range(8)
    },
    **{
        f"20000{i}": (f"Fake Flexi Cap Fund {i} - Direct Plan - Growth", EQUITY_CATEGORY)
        for i in range(8)
    },
    # The fund whose NAV stands in for the Nifty 50 total return.
    "120716": ("Fake Nifty 50 Index Fund - Direct Plan - Growth", "Other Scheme - Index Funds"),
}

# (annual drift, annual volatility)
_EQUITY = (0.13, 0.17)
_DEBT = (0.068, 0.006)
_GOLD = (0.10, 0.11)


def _profile(symbol: str) -> tuple[float, float]:
    if symbol.startswith("10000") or symbol.startswith("LIQUID"):
        return _DEBT
    if symbol.startswith(("GOLD", "SILVER")):
        return _GOLD
    return _EQUITY


def price_series(symbol: str) -> pd.Series:
    """Business-day prices ending today, the same for a given symbol on every run."""
    end = pd.Timestamp(date.today())
    index = pd.bdate_range(end=end, periods=261 * HISTORY_YEARS)
    drift, volatility = _profile(symbol)
    seed = int(hashlib.sha256(symbol.encode()).hexdigest()[:8], 16)
    rng = np.random.default_rng(seed)
    # A small per-symbol spread so rankings have something to distinguish.
    drift += (seed % 9 - 4) * volatility / 40
    steps = rng.normal(drift / 261, volatility / np.sqrt(261), len(index))
    return pd.Series(100 * np.exp(np.cumsum(steps)), index=index, name=symbol)


class FakeCapitalMarket:
    """The nselib.capital_market calls the app makes."""

    def equity_list(self) -> pd.DataFrame:
        return pd.DataFrame({"SYMBOL": list(STOCKS), "NAME OF COMPANY": list(STOCKS.values())})

    # The four parts of the NIFTY 500, which together hold every fake stock.
    def nifty50_equity_list(self) -> pd.DataFrame:
        return pd.DataFrame({"Symbol": list(STOCKS)[:3]})

    def niftynext50_equity_list(self) -> pd.DataFrame:
        return pd.DataFrame({"Symbol": list(STOCKS)[3:5]})

    def niftymidcap150_equity_list(self) -> pd.DataFrame:
        return pd.DataFrame({"Symbol": list(STOCKS)[5:8]})

    def niftysmallcap250_equity_list(self) -> pd.DataFrame:
        return pd.DataFrame({"Symbol": list(STOCKS)[8:]})

    def bhav_copy_with_delivery(self, day: str) -> pd.DataFrame:
        symbols = [*STOCKS, *ETFS]
        return pd.DataFrame({"SYMBOL": symbols, "SERIES": ["EQ"] * len(symbols)})


class FakeYahoo:
    def download(self, tickers: list[str], period: str, group_by: str, progress: bool) -> pd.DataFrame:
        frames = {t: price_series(t.removesuffix(".NS")).to_frame("Close") for t in tickers}
        return pd.concat(frames, axis=1)

    def Ticker(self, ticker: str) -> SimpleNamespace:  # noqa: N802 - yfinance's name
        return SimpleNamespace(
            info={"marketCap": 5_000_000_000, "trailingPE": 21.5, "returnOnEquity": 0.17}
        )


class FakeMftool:
    """What ingestion uses of mftool: the scheme catalog and each NAV history."""

    def disable_cache(self) -> None:
        pass

    def get_scheme_codes(self) -> dict[str, str]:
        return {code: name for code, (name, _) in SCHEMES.items()}

    def get_scheme_historical_nav(self, code: str) -> dict:
        series = price_series(code)
        return {
            "scheme_category": SCHEMES[code][1],
            "data": [
                {"date": day.strftime("%d-%m-%Y"), "nav": f"{value:.4f}"}
                for day, value in reversed(list(series.items()))
            ],
        }


class FakeLLM:
    def __init__(self, **_: object) -> None:
        self.prompts: list[str] = []

    async def ainvoke(self, prompt: str) -> SimpleNamespace:
        self.prompts.append(prompt)
        return SimpleNamespace(content=THESIS)


def install(set_attr: Callable[[object, str, object], None]) -> None:
    """Swaps every outside service for its fake. Pass `monkeypatch.setattr` in a
    test, or plain `setattr` in a throwaway server process."""
    set_attr(market_data, "capital_market", FakeCapitalMarket())
    set_attr(market_data, "yf", FakeYahoo())
    set_attr(run, "RobustMftool", FakeMftool)
    set_attr(nav_history, "_pacer", SimpleNamespace(wait=lambda: None))
    set_attr(reporter, "LLM_TIMEOUT_S", 10)
    for cache in (market_data._nse_cache, market_data._price_cache, market_data._benchmark_cache):
        cache.clear()
