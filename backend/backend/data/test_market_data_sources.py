"""The NSE/Yahoo/NAV reads of market_data against the deterministic fakes, and
how each one degrades when its source misbehaves."""
import time
from datetime import date, timedelta

import pandas as pd
import pytest
from nselib import capital_market as real_capital_market

from backend.data import market_data
from backend.data.market_data import MarketDataError, MarketDataTimeout
from backend.testing import fakes


@pytest.fixture(autouse=True)
def fake_sources(monkeypatch):
    fakes.install(monkeypatch.setattr)


def _raise(*_, **__):
    raise ConnectionError("down")


def _slow(*_, **__):
    time.sleep(0.3)


async def test_blocking_passes_market_data_errors_through_unchanged():
    error = MarketDataError("already explained")

    def fail():
        raise error

    with pytest.raises(MarketDataError) as caught:
        await market_data._blocking(fail, 1, "thing")
    assert caught.value is error


async def test_the_stock_list_is_fetched_once_and_cached(monkeypatch):
    stocks = await market_data.get_all_nse_stocks()
    assert stocks["ALPHAIND.NS"] == "Alpha Industries"

    monkeypatch.setattr(market_data.capital_market, "equity_list", _raise)
    assert await market_data.get_all_nse_stocks() == stocks


async def test_an_unexpected_stock_list_is_empty_and_not_cached(monkeypatch):
    monkeypatch.setattr(market_data.capital_market, "equity_list", lambda: pd.DataFrame({"OTHER": [1]}))
    assert await market_data.get_all_nse_stocks() == {}
    assert "nse_stocks" not in market_data._nse_cache


async def test_the_nifty500_is_its_four_parts_together():
    assets = await market_data.get_nifty500_assets({"ALPHAIND.NS": "Alpha Industries"})
    assert [a.ticker for a in assets] == [f"{symbol}.NS" for symbol in fakes.STOCKS]
    assert {a.instrument_type for a in assets} == {"Stocks"}
    assert assets[0].name == "Alpha Industries" and assets[1].name == "BRAVOIND"  # an unnamed one shows its symbol


@pytest.mark.parametrize("failure", ["raises", "times out", "one part fails"])
async def test_without_the_nifty500_list_no_stocks_are_screened_rather_than_a_guess(monkeypatch, failure):
    if failure == "raises":
        for part in market_data.NIFTY500_PARTS:
            monkeypatch.setattr(market_data.capital_market, part, _raise)
    elif failure == "times out":
        monkeypatch.setattr(market_data, "UNIVERSE_TIMEOUT_S", 0.05)
        monkeypatch.setattr(market_data.capital_market, market_data.NIFTY500_PARTS[0], _slow)
    else:
        monkeypatch.setattr(market_data.capital_market, market_data.NIFTY500_PARTS[-1], _raise)

    assert await market_data.get_nifty500_assets({"ZED.NS": "Zed Ltd"}) == []


def test_every_nselib_call_the_app_makes_exists_in_the_installed_library():
    """The fakes stand in for nselib, so they must not offer a call the real library lacks
    (the NIFTY 500 list was once fetched with one that does not exist, and fell back silently)."""
    for name in (*market_data.NIFTY500_PARTS, "equity_list", "bhav_copy_with_delivery"):
        assert callable(getattr(real_capital_market, name)), name
        assert callable(getattr(fakes.FakeCapitalMarket, name)), name
    offered = {n for n in dir(fakes.FakeCapitalMarket) if not n.startswith("_")}
    assert offered <= set(dir(real_capital_market))


async def test_etfs_are_the_traded_symbols_that_are_not_companies():
    etfs = await market_data.get_all_etfs()
    assert set(etfs) == {f"{symbol}.NS" for symbol in fakes.ETFS}
    assert await market_data.get_all_etfs() is etfs  # cached


async def test_holidays_are_skipped_back_to_the_last_bhavcopy(monkeypatch):
    real = market_data.capital_market.bhav_copy_with_delivery
    asked = []

    def holiday_then_missing_then_open(day):
        asked.append(day)
        if len(asked) == 1:
            return pd.DataFrame()
        if len(asked) == 2:
            raise FileNotFoundError(day)
        return real(day)

    monkeypatch.setattr(market_data.capital_market, "bhav_copy_with_delivery", holiday_then_missing_then_open)

    assert await market_data.get_all_etfs()
    assert len(asked) == 3


async def test_no_bhavcopy_means_no_etfs_and_nothing_cached(monkeypatch):
    monkeypatch.setattr(market_data.capital_market, "bhav_copy_with_delivery", lambda day: pd.DataFrame())
    assert await market_data.get_all_etfs() == {}
    assert "etfs" not in market_data._nse_cache


async def test_an_etf_lookup_failure_does_not_stop_the_run(monkeypatch):
    monkeypatch.setattr(market_data.capital_market, "equity_list", _raise)
    assert await market_data.get_all_etfs() == {}


async def test_universe_covers_each_selected_instrument_class():
    stocks = await market_data.get_asset_universe(["Stocks"], {})
    funds = await market_data.get_asset_universe(["Mutual Funds/ETFs"], {"100": "Fund"})
    gold = await market_data.get_asset_universe(["Gold/Commodities"], {})

    assert {a.ticker for a in stocks} == {f"{symbol}.NS" for symbol in fakes.STOCKS}
    assert {a.ticker for a in funds} == {"100", *(f"{symbol}.NS" for symbol in fakes.ETFS)}
    assert {a.ticker for a in gold} == {"GOLDBEES.NS", "SILVERBEES.NS"}


@pytest.mark.parametrize("period,days", [("10y", 3650), ("5y", 1825), ("max", 36500), ("1y", 365)])
def test_each_period_maps_to_a_look_back(period, days):
    assert market_data._period_to_days(period) == days


def test_yahoo_frames_without_prices_are_ignored():
    assert market_data._series_from_yf(pd.DataFrame({"Open": [1.0]}), "A.NS") is None
    frame = pd.DataFrame([[1.0]], columns=pd.MultiIndex.from_product([["A.NS"], ["Open"]]))
    assert market_data._series_from_yf(frame, "A.NS") is None


def test_an_etf_split_yahoo_left_unadjusted_does_not_look_like_a_crash():
    index = pd.bdate_range("2024-01-01", periods=10)
    prices = [100, 101, 102, 103, 104, 1.05, 1.06, 1.07, 1.08, 1.09]  # units split 100-for-1 after day 5
    close = market_data._series_from_yf(pd.DataFrame({"Close": prices}, index=index), "GOLDBEES.NS")
    assert close.pct_change().abs().max() < 0.03
    assert close.iloc[-1] == 1.09


def test_timezone_aware_yahoo_prices_become_naive():
    index = pd.date_range("2024-01-01", periods=2, tz="Asia/Kolkata")
    close = market_data._series_from_yf(pd.DataFrame({"Close": [1.0, 2.0]}, index=index), "A.NS")
    assert close.index.tz is None


async def test_tickers_yahoo_does_not_return_are_left_out(monkeypatch):
    full = market_data.yf.download
    monkeypatch.setattr(market_data.yf, "download", lambda chunk, **kw: full(chunk[:1], **kw))
    assert set(await market_data.fetch_stock_history(["A.NS", "B.NS"])) == {"A.NS"}


async def test_nothing_is_requested_for_an_empty_list():
    assert await market_data.fetch_stock_history([]) == {}
    assert await market_data.fetch_market_data(None, []) == {}


async def test_mutual_funds_come_from_the_database_and_stocks_from_yahoo(db_pool):
    today = date.today()
    async with db_pool.acquire() as conn:
        await conn.execute("INSERT INTO mf_schemes (scheme_code, scheme_name) VALUES ('100', 'Fund'), ('200', 'Bare')")
        await conn.executemany(
            "INSERT INTO mf_nav_prices (scheme_code, nav_date, nav) VALUES ('100', $1, $2)",
            [(today - timedelta(days=1), 10), (today, 11)],
        )

    series = await market_data.fetch_market_data(db_pool, ["100", "200", "ALPHAIND.NS", "not-a-ticker"], "5y")

    assert set(series) == {"100", "ALPHAIND.NS"}
    assert list(series["100"].values) == [10.0, 11.0]


async def test_a_unit_split_in_a_funds_nav_does_not_look_like_a_crash(db_pool):
    today = date.today()
    published = [(today - timedelta(days=9 - i), 4300 + i if i < 5 else (4300 + i) / 10) for i in range(10)]
    async with db_pool.acquire() as conn:
        await conn.execute("INSERT INTO mf_schemes (scheme_code, scheme_name) VALUES ('300', 'Liquid Fund')")
        await conn.executemany(
            "INSERT INTO mf_nav_prices (scheme_code, nav_date, nav) VALUES ('300', $1, $2)", published
        )

    series = (await market_data.fetch_market_data(db_pool, ["300"], "5y"))["300"]

    assert series.pct_change().abs().max() < 0.01
    assert series.iloc[-1] == pytest.approx(430.9)  # today's NAV is as published; the history is scaled to it


async def test_funds_only_requests_do_not_call_yahoo(db_pool, monkeypatch):
    monkeypatch.setattr(market_data.yf, "download", _raise)
    assert await market_data.fetch_market_data(db_pool, ["100"], "1y") == {}


async def test_an_empty_stored_series_is_left_out(monkeypatch):
    async def batch(pool, codes, since):
        return {"100": ([], [])}

    monkeypatch.setattr(market_data, "get_nav_series_batch", batch)
    assert await market_data.fetch_market_data(None, ["100"]) == {}


async def test_a_session_only_downloads_what_it_does_not_have(monkeypatch):
    first = await market_data.fetch_prices(None, "session", ["ALPHAIND.NS"])
    monkeypatch.setattr(market_data.yf, "download", _raise)

    again = await market_data.fetch_prices(None, "session", ["ALPHAIND.NS"])

    assert again["ALPHAIND.NS"] is first["ALPHAIND.NS"]
    assert market_data.cached_prices("session").keys() == {"ALPHAIND.NS"}
    assert market_data.cached_prices("another") is None


async def _store_index_fund(db_pool, days=3):
    today = date.today()
    async with db_pool.acquire() as conn:
        await conn.execute(
            "INSERT INTO mf_schemes (scheme_code, scheme_name) VALUES ($1, 'UTI Nifty 50 Index Fund')",
            market_data.EQUITY_TR_PROXY,
        )
        await conn.executemany(
            "INSERT INTO mf_nav_prices (scheme_code, nav_date, nav) VALUES ($1, $2, $3)",
            [(market_data.EQUITY_TR_PROXY, today - timedelta(days=i), 100 - i) for i in range(days)],
        )


async def test_benchmarks_are_the_index_prices_and_the_index_fund_nav_and_are_cached(db_pool, monkeypatch):
    await _store_index_fund(db_pool)
    first = await market_data.fetch_benchmarks(db_pool)
    assert set(first) == {"^NSEI", "GOLDBEES.NS", market_data.EQUITY_TR_PROXY}
    monkeypatch.setattr(market_data.yf, "download", _raise)
    assert await market_data.fetch_benchmarks(db_pool) is first


async def test_the_index_fund_nav_is_still_used_when_yahoo_is_down(db_pool, monkeypatch):
    await _store_index_fund(db_pool)
    monkeypatch.setattr(market_data.yf, "download", _raise)
    assert set(await market_data.fetch_benchmarks(db_pool)) == {market_data.EQUITY_TR_PROXY}


async def test_missing_benchmarks_do_not_stop_the_run_and_are_retried(db_pool, monkeypatch):
    monkeypatch.setattr(market_data.yf, "download", _raise)
    assert await market_data.fetch_benchmarks(db_pool) == {}

    monkeypatch.setattr(market_data.yf, "download", lambda *a, **k: pd.DataFrame())
    assert await market_data.fetch_benchmarks(db_pool) == {}
    assert "benchmarks" not in market_data._benchmark_cache


def test_one_recent_price_is_not_enough_to_measure():
    close = pd.Series([1.0, 2.0], index=pd.to_datetime(["2020-01-01", "2024-01-01"]))
    assert market_data.compute_technical_metrics("A.NS", "A", "Stocks", close) is None


def test_non_numeric_values_are_dropped_or_kept_as_text():
    assert market_data._finite("n/a") is None
    assert market_data._finite(None) is None
    assert market_data._finite(float("inf")) is None
    assert market_data._shape_fundamentals({"trailingPE": "Infinity"})["pe_ratio"] == "Infinity"


async def test_fundamentals_are_formatted_from_yahoo():
    assert (await market_data.fetch_fundamentals("ALPHAIND.NS"))["pe_ratio"] == "21.50"


@pytest.mark.parametrize("failure", ["raises", "times out"])
async def test_unavailable_fundamentals_are_reported_as_missing(monkeypatch, failure):
    if failure == "raises":
        monkeypatch.setattr(market_data.yf, "Ticker", _raise)
    else:
        monkeypatch.setattr(market_data, "FUNDAMENTALS_TIMEOUT_S", 0.05)
        monkeypatch.setattr(market_data.yf, "Ticker", _slow)

    assert set((await market_data.fetch_fundamentals("A.NS")).values()) == {"N/A"}


def test_timeout_is_a_market_data_error():
    assert issubclass(MarketDataTimeout, MarketDataError)
