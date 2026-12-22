from unittest.mock import AsyncMock, patch

from backend.agents.nodes import analyst as analyst_module
from backend.agents.nodes.analyst import TOP_N_PER_CATEGORY, analyst_node, risk_bounds, shortlist
from backend.data.models import AssetMetrics, UserPrefs


def _metric(
    ticker: str,
    volatility: float = 15.0,
    cagr: float = 12.0,
    instrument_type: str = "Stocks",
    asset_class: str = "equity",
    max_drawdown: float = -15.0,
    goal_score: float | None = None,
) -> AssetMetrics:
    return AssetMetrics(
        ticker=ticker,
        name=ticker,
        last_price_inr=100.0,
        return_1y_pct=10.0,
        volatility_pct=volatility,
        sharpe_ratio=1.0,
        trend="Bullish",
        instrument_type=instrument_type,
        asset_class=asset_class,
        history_years=5.0,
        cagr_pct=cagr,
        sharpe_hist=cagr / max(volatility, 1.0),
        sortino_ratio=cagr / max(volatility, 1.0),
        calmar_ratio=cagr / abs(max_drawdown),
        max_drawdown_pct=max_drawdown,
        vol_hist_pct=volatility,
        rolling_1y_positive_pct=80.0,
        worst_rolling_1y_pct=-5.0,
        goal_score=goal_score,
    )


def test_risk_bounds_single_slab():
    assert risk_bounds("Moderate") == (10, 20)


def test_risk_bounds_unknown_slab_defaults_wide_open():
    assert risk_bounds("Not A Slab") == (0, 100)


def test_risk_bounds_range_spans_min_of_start_to_max_of_end():
    assert risk_bounds(("Conservative", "Moderate")) == (5, 20)


def test_shortlist_caps_each_instrument_and_class_group_separately():
    n = TOP_N_PER_CATEGORY
    stocks = [_metric(f"S{i}", goal_score=100 - i) for i in range(n + 5)]
    gold = [_metric("G1", instrument_type="Gold/Commodities", asset_class="gold", goal_score=10)]
    funds = [_metric(f"D{i}", instrument_type="Mutual Funds/ETFs", asset_class="debt", goal_score=50 - i) for i in range(3)]

    picked = shortlist(sorted(stocks + gold + funds, key=lambda m: m.goal_score, reverse=True))

    assert [m.ticker for m in picked if m.ticker.startswith("S")] == [f"S{i}" for i in range(n)]
    assert {"G1", "D0", "D1", "D2"} <= {m.ticker for m in picked}


def _prefs(**overrides) -> UserPrefs:
    base = dict(
        instruments=["Stocks", "Mutual Funds/ETFs", "Gold/Commodities"],
        risk="Aggressive",
        target_return="12",
        horizon="Long Term (5+ yrs)",
        goal="Wealth Creation",
    )
    base.update(overrides)
    return UserPrefs(**base)


async def _run(metrics, prefs, data_warnings=None):
    state = {"analyzed_metrics": metrics, "user_prefs": prefs, "data_warnings": data_warnings or []}
    with patch.object(analyst_module, "fetch_fundamentals", AsyncMock(return_value={"pe_ratio": "20.00"})):
        return await analyst_node(state)


async def test_analyst_node_keeps_small_category_alongside_large_one():
    stocks = [_metric(f"S{i}", volatility=15, cagr=20.0 + i) for i in range(50)]
    golds = [
        _metric("GOLD1", volatility=12, cagr=6, instrument_type="Gold/Commodities", asset_class="gold"),
        _metric("GOLD2", volatility=12, cagr=5, instrument_type="Gold/Commodities", asset_class="gold"),
    ]

    result = await _run(stocks + golds, _prefs(risk="Moderate"))

    tickers = {m.ticker for m in result["analyzed_metrics"]}
    assert {"GOLD1", "GOLD2"} <= tickers
    assert result["status"] == "backtesting"
    assert result["goal_assessment"].candidates_considered == 52


async def test_analyst_node_attaches_goal_scores_and_fundamentals():
    result = await _run([_metric("A"), _metric("B", cagr=20)], _prefs())
    assert all(m.goal_score is not None for m in result["analyzed_metrics"])
    assert all(m.pe_ratio == "20.00" for m in result["analyzed_metrics"])


async def test_analyst_node_errors_with_an_actionable_message_when_nothing_is_eligible():
    result = await _run([_metric("A", volatility=50)], _prefs(risk="Moderate"))

    assert result["analyzed_metrics"] == []
    assert result["status"] == "error"
    assert "volatility up to" in result["error"] and "Try" in result["error"]
    assert result["goal_assessment"] is not None


async def test_only_the_slab_upper_bound_limits_risk():
    # A Moderate (10-20%) investor saving for a house in 2 years must still be
    # offered a 3%-volatility debt fund; the old slab floor would have dropped it.
    debt = _metric("LIQ", volatility=3, cagr=7, instrument_type="Mutual Funds/ETFs", asset_class="debt", max_drawdown=-1)
    result = await _run([debt], _prefs(risk="Moderate", goal_type="home_purchase", horizon_years=2))
    assert [m.ticker for m in result["analyzed_metrics"]] == ["LIQ"]


async def test_different_goals_get_different_shortlists_from_the_same_universe():
    universe = [
        _metric("STOCK", volatility=25, cagr=22, max_drawdown=-35),
        _metric("EQFUND", volatility=12, cagr=14, instrument_type="Mutual Funds/ETFs", max_drawdown=-14),
        _metric("LIQ", volatility=3, cagr=7, instrument_type="Mutual Funds/ETFs", asset_class="debt", max_drawdown=-1),
    ]

    house = await _run(universe, _prefs(goal_type="home_purchase", horizon_years=2))
    retire = await _run(universe, _prefs(goal_type="retirement", horizon_years=25))

    assert {m.ticker for m in house["analyzed_metrics"]} == {"LIQ"}
    assert {m.ticker for m in retire["analyzed_metrics"]} == {"STOCK", "EQFUND", "LIQ"}
    assert house["goal_assessment"].target_mix != retire["goal_assessment"].target_mix


async def test_goal_tightening_the_risk_band_is_reported():
    result = await _run([_metric("LIQ", volatility=3, asset_class="debt", max_drawdown=-1)],
                        _prefs(goal_type="home_purchase", horizon_years=2))
    assert any("tightened your risk band" in w for w in result["goal_assessment"].warnings)


async def test_data_warnings_from_the_researcher_reach_the_assessment():
    result = await _run([_metric("A")], _prefs(), data_warnings=["Mutual-fund data has not been ingested yet"])
    assert result["goal_assessment"].warnings[0] == "Mutual-fund data has not been ingested yet"
