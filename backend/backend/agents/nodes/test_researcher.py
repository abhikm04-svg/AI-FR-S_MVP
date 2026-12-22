import pandas as pd
import pytest

from backend.agents.nodes import researcher
from backend.data import market_data
from backend.data.models import AssetRef, UserPrefs
from backend.testing import fakes

CONFIG = {"configurable": {"thread_id": "researcher-test"}}


@pytest.fixture(autouse=True)
def fake_sources(monkeypatch):
    fakes.install(monkeypatch.setattr)


def _state(*instruments: str) -> dict:
    return {
        "user_prefs": UserPrefs(
            instruments=list(instruments), risk="Moderate", target_return="12", horizon="", goal=""
        )
    }


def test_assets_without_usable_history_are_skipped():
    universe = [AssetRef(ticker=t, name=t, instrument_type="Stocks") for t in ("A.NS", "B.NS", "C.NS")]
    prices = {"A.NS": fakes.price_series("A"), "C.NS": fakes.price_series("C").iloc[:1]}

    assert [m.ticker for m in researcher.compute_universe_metrics(universe, prices)] == ["A.NS"]


async def test_missing_fund_data_is_reported_and_etfs_are_still_screened(db_pool):
    result = await researcher.researcher_node(db_pool)(_state("Mutual Funds/ETFs"), CONFIG)

    assert "not been ingested" in result["data_warnings"][0]
    assert {m.ticker for m in result["analyzed_metrics"]} == {f"{s}.NS" for s in fakes.ETFS}
    assert result["status"] == "analyzing"


def test_a_fund_that_barely_moves_is_not_equity_but_a_quiet_stock_stays_a_stock():
    days = pd.bdate_range("2022-01-03", periods=600)
    flat = pd.Series([100 + 0.01 * i for i in range(600)], index=days)
    universe = [
        AssetRef(ticker="CRYPTIC.NS", name="CRYPTIC (ETF)", instrument_type="Mutual Funds/ETFs"),
        AssetRef(ticker="QUIET.NS", name="Quiet", instrument_type="Stocks"),
        AssetRef(ticker="MOVES.NS", name="MOVES (ETF)", instrument_type="Mutual Funds/ETFs"),
    ]
    prices = {"CRYPTIC.NS": flat, "QUIET.NS": flat, "MOVES.NS": fakes.price_series("RELIANCE")}

    classes = {m.ticker: m.asset_class for m in researcher.compute_universe_metrics(universe, prices)}

    assert classes == {"CRYPTIC.NS": "debt", "QUIET.NS": "equity", "MOVES.NS": "equity"}


def test_sector_and_theme_funds_are_flagged_so_the_portfolio_can_cap_them():
    universe = [
        AssetRef(ticker="BANKBEES.NS", name="BANKBEES (ETF)", instrument_type="Mutual Funds/ETFs"),
        AssetRef(ticker="NIFTYBEES.NS", name="NIFTYBEES (ETF)", instrument_type="Mutual Funds/ETFs"),
        AssetRef(ticker="500", name="Fake Pharma Fund - Direct Plan - Growth", instrument_type="Mutual Funds/ETFs",
                 category="Equity Scheme - Sectoral/ Thematic"),
        AssetRef(ticker="BANK.NS", name="Bank Ltd", instrument_type="Stocks"),
    ]
    prices = {a.ticker: fakes.price_series("RELIANCE") for a in universe}

    flagged = {m.ticker: m.thematic for m in researcher.compute_universe_metrics(universe, prices)}

    assert flagged == {"BANKBEES.NS": True, "NIFTYBEES.NS": False, "500": True, "BANK.NS": False}


async def test_funds_unfit_for_the_goal_are_not_even_priced(monkeypatch):
    async def universe(*_):
        return [
            AssetRef(ticker="1", name="ABC Fixed Maturity Plan Series 5", instrument_type="Mutual Funds/ETFs"),
            AssetRef(ticker="2", name="ABC Multi Asset Fund", instrument_type="Mutual Funds/ETFs"),
            AssetRef(ticker="NIFTYBEES.NS", name="NIFTYBEES (ETF)", instrument_type="Mutual Funds/ETFs"),
        ]

    priced: list[str] = []

    async def prices(pool, thread_id, tickers, period):
        priced.extend(tickers)
        return {t: fakes.price_series(t) for t in tickers}

    monkeypatch.setattr(market_data, "get_asset_universe", universe)
    monkeypatch.setattr(market_data, "fetch_prices", prices)

    result = await researcher.researcher_node(None)(_state("Stocks"), CONFIG)

    assert priced == ["NIFTYBEES.NS"]
    assert [a.ticker for a in result["asset_universe"]] == ["NIFTYBEES.NS"]


async def test_an_empty_universe_is_an_error(monkeypatch):
    async def nothing(*_):
        return []

    monkeypatch.setattr(market_data, "get_asset_universe", nothing)
    with pytest.raises(market_data.MarketDataError, match="No candidate assets"):
        await researcher.researcher_node(None)(_state("Stocks"), CONFIG)


async def test_no_price_history_is_an_error(monkeypatch):
    async def nothing(*_):
        return {}

    monkeypatch.setattr(market_data, "fetch_prices", nothing)
    with pytest.raises(market_data.MarketDataError, match="No price history"):
        await researcher.researcher_node(None)(_state("Stocks"), CONFIG)


async def test_a_stock_list_that_could_not_be_loaded_is_reported(db_pool, monkeypatch):
    for part in market_data.NIFTY500_PARTS:
        monkeypatch.setattr(market_data.capital_market, part, lambda: (_ for _ in ()).throw(ConnectionError("down")))

    result = await researcher.researcher_node(db_pool)(_state("Stocks", "Mutual Funds/ETFs"), CONFIG)

    assert any("NIFTY 500 stock list could not be loaded" in w for w in result["data_warnings"])
    assert not any(m.ticker.endswith("IND.NS") for m in result["analyzed_metrics"])
    assert {m.ticker for m in result["analyzed_metrics"]}  # the ETFs were still screened


async def test_a_loaded_stock_list_raises_no_warning(db_pool):
    result = await researcher.researcher_node(db_pool)(_state("Stocks"), CONFIG)
    assert not any("NIFTY 500" in w for w in result["data_warnings"])
    assert any(m.ticker == "ALPHAIND.NS" for m in result["analyzed_metrics"])
