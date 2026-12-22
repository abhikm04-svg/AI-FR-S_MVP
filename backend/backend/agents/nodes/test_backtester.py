import numpy as np
import pandas as pd
import pytest

from backend.agents.nodes import backtester as bt
from backend.data.models import AssetMetrics, AssetRef, GoalAssessment, UserPrefs

INDEX = pd.bdate_range(end="2025-12-31", periods=261 * 9 + 20)


def _series(drift, vol, seed):
    rng = np.random.default_rng(seed)
    daily = rng.normal(drift / 261, vol / np.sqrt(261), len(INDEX))
    return pd.Series(100 * np.cumprod(1 + daily), index=INDEX)


def _metric(ticker, asset_class, vol, score):
    return AssetMetrics(
        ticker=ticker, name=f"{ticker} Fund", last_price_inr=100, return_1y_pct=8,
        volatility_pct=vol, sharpe_ratio=1, trend="Bullish", instrument_type="Mutual Funds/ETFs",
        asset_class=asset_class, history_years=5, vol_hist_pct=vol, max_drawdown_pct=-5, goal_score=score,
    )


@pytest.fixture
def market():
    return _build_market()


def _build_market():
    universe, prices, shortlist = [], {}, []
    for i in range(8):
        ticker = f"E{i}"
        universe.append(AssetRef(ticker=ticker, name=f"{ticker} Equity Fund", instrument_type="Mutual Funds/ETFs"))
        prices[ticker] = _series(0.10 + 0.01 * i, 0.14 + 0.01 * i, seed=i)
        if i < 4:
            shortlist.append(_metric(ticker, "equity", 14 + i, 90 - i))
    for i in range(8):
        ticker = f"D{i}"
        universe.append(
            AssetRef(ticker=ticker, name=f"{ticker} Liquid Fund", instrument_type="Mutual Funds/ETFs",
                     category="Debt Scheme - Liquid Fund")
        )
        prices[ticker] = _series(0.06 + 0.002 * i, 0.01 + 0.002 * i, seed=100 + i)
        if i < 4:
            shortlist.append(_metric(ticker, "debt", 1 + i, 80 - i))
    benchmarks = {
        "^NSEI": _series(0.11, 0.15, seed=500),
        "GOLDBEES.NS": _series(0.09, 0.13, seed=501),
        "120716": _series(0.115, 0.15, seed=502),
    }
    return universe, prices, shortlist, benchmarks


def _assessment(**overrides):
    base = dict(
        goal_type="wealth_creation", goal_label="Wealth creation", horizon_years=10,
        ideal_mix={"equity": 60, "debt": 40, "gold": 0}, target_mix={"equity": 60.0, "debt": 40.0},
        effective_max_volatility_pct=30, goal_volatility_cap_pct=1000, user_volatility_cap_pct=30,
        max_drawdown_limit_pct=-60, min_history_years=3,
        score_weights={"cagr_pct": 0.5, "sharpe_hist": 0.5},
    )
    base.update(overrides)
    return GoalAssessment(**base)


def _prefs(**overrides):
    base = dict(instruments=["Mutual Funds/ETFs"], risk="Aggressive", target_return="12", horizon="x", goal="y",
                capital=1000000)
    base.update(overrides)
    return UserPrefs(**base)


def _analyse(market, prefs=None, assessment=None, universe_prices="all", prices=None):
    universe, all_prices, shortlist, benchmarks = market
    return bt.analyse(
        shortlist, assessment or _assessment(), prefs or _prefs(), "thread-1",
        prices if prices is not None else all_prices, benchmarks, universe,
        all_prices if universe_prices == "all" else universe_prices,
    )


def test_analyse_builds_a_portfolio_and_the_full_backtest_summary(market):
    out = _analyse(market)

    assert abs(sum(p.weight_pct for p in out.positions) - 100) < 0.5
    assert {p.asset_class for p in out.positions} == {"equity", "debt"}
    s = out.summary
    assert s.years > 8 and s.rebalance == "Annual"
    assert s.benchmark is not None and s.relative is not None
    assert s.goal_outcome is not None and s.goal_outcome.start_value_inr == 1000000
    assert s.screen_validation is not None and s.screen_validation.periods >= 1
    assert len(s.curve) > 40
    assert s.benchmark_label.startswith("Policy mix: ") and "Nifty 50 (total return)" in s.benchmark_label
    assert s.limitations[-1].startswith("Past performance")
    assert any(m.beta is not None for m in out.shortlist if m.asset_class == "equity")
    assert all(m.beta is None for m in out.shortlist if m.asset_class == "debt")


def test_analyse_is_deterministic_for_the_same_thread(market):
    a, b = _analyse(market), _analyse(market)
    assert a.summary.goal_outcome == b.summary.goal_outcome


def test_target_far_above_the_historical_return_is_flagged(market):
    cagr = _analyse(market).summary.portfolio.cagr_pct

    ambitious = _analyse(market, prefs=_prefs(target_return=str(int(cagr) + 5)))
    assert any("above this portfolio's historical" in w for w in ambitious.assessment.warnings)

    modest = _analyse(market, prefs=_prefs(target_return=str(max(1, int(cagr) - 1))))
    assert not any("above this portfolio's historical" in w for w in modest.assessment.warnings)


def test_a_bull_window_is_not_projected_over_the_horizon(market):
    universe, prices, shortlist, benchmarks = market
    bull = {t: _series(0.30, 0.10, seed=i) for i, t in enumerate(prices)}
    out = _analyse((universe, bull, shortlist, benchmarks), prefs=_prefs(target_return="14"),
                   assessment=_assessment(horizon_years=25))

    outcome = out.summary.goal_outcome
    weights = {p.asset_class: 0.0 for p in out.positions}
    for p in out.positions:
        weights[p.asset_class] += p.weight_pct / 100
    assumed = weights["equity"] * 11.0 + weights["debt"] * 6.5

    assert outcome.history_return_pct > 14
    assert outcome.assumed_return_pct == pytest.approx(assumed, abs=0.01)
    assert outcome.probability_of_target < 0.2
    assert any("assumed to earn over the long run" in w for w in out.assessment.warnings)
    assert any("capped at long-run assumptions" in line for line in out.summary.limitations)


def test_missing_price_cache_skips_validation_and_says_so(market):
    out = _analyse(market, universe_prices=None)
    assert out.summary.screen_validation is None
    assert "no longer cached" in out.summary.limitations[0]


def test_validation_is_skipped_with_a_reason_when_groups_are_too_small(market):
    universe, prices, shortlist, benchmarks = market
    few = {t: prices[t] for t in ["E0", "E1", "D0", "D1"]}
    out = _analyse(market, universe_prices=few)
    assert out.summary.screen_validation is None
    assert "too few assets" in out.summary.limitations[0]


def test_no_prices_for_the_shortlist_is_a_clear_error(market):
    with pytest.raises(bt.BacktestError, match="enough price history"):
        _analyse(market, prices={})


def test_non_overlapping_histories_are_a_clear_error(market):
    universe, prices, shortlist, benchmarks = market
    disjoint = {t: prices[t].iloc[:300] if t.startswith("E") else prices[t].iloc[-300:] for t in prices}
    with pytest.raises(bt.BacktestError, match="overlapping"):
        _analyse(market, prices=disjoint)


def test_walk_forward_gate_matches_the_analyst_limits(market):
    universe, prices, _, _ = market
    assessment = _assessment(effective_max_volatility_pct=10)
    score = bt._goal_score_fn(assessment)
    frame = pd.DataFrame(
        {"vol_hist_pct": [5.0, 25.0, 6.0], "max_drawdown_pct": [-5.0, -5.0, -70.0],
         "cagr_pct": [10.0, 20.0, 30.0], "sharpe_hist": [1.0, 2.0, 3.0]},
        index=["ok", "too_volatile", "too_deep"],
    )
    result = score(frame, pd.Series("equity", index=frame.index))
    assert not np.isnan(result["ok"])
    assert np.isnan(result["too_volatile"]) and np.isnan(result["too_deep"])


async def test_node_returns_reduced_state_only(market, monkeypatch):
    universe, prices, shortlist, benchmarks = market

    async def fake_prices(pool, key, tickers, period):
        assert key == "thread-9"
        return {t: prices[t] for t in tickers}

    async def fake_benchmarks(pool, period):
        return benchmarks

    monkeypatch.setattr(bt.market_data, "fetch_prices", fake_prices)
    monkeypatch.setattr(bt.market_data, "fetch_benchmarks", fake_benchmarks)
    monkeypatch.setattr(bt.market_data, "cached_prices", lambda key: prices)

    state = {
        "analyzed_metrics": shortlist, "goal_assessment": _assessment(), "user_prefs": _prefs(),
        "asset_universe": universe,
    }
    result = await bt.backtester_node(None)(state, {"configurable": {"thread_id": "thread-9"}})

    assert result["status"] == "reporting"
    assert result["backtest"] is not None and result["portfolio"]
    assert "curve_series" not in result["backtest"].model_dump()


async def test_node_reports_unbuildable_portfolio_as_an_error_state(market, monkeypatch):
    universe, prices, shortlist, benchmarks = market

    async def no_prices(pool, key, tickers, period):
        return {}

    async def fake_benchmarks(pool, period):
        return {}

    monkeypatch.setattr(bt.market_data, "fetch_prices", no_prices)
    monkeypatch.setattr(bt.market_data, "fetch_benchmarks", fake_benchmarks)
    monkeypatch.setattr(bt.market_data, "cached_prices", lambda key: None)

    state = {
        "analyzed_metrics": shortlist, "goal_assessment": _assessment(), "user_prefs": _prefs(),
        "asset_universe": universe,
    }
    result = await bt.backtester_node(None)(state, {"configurable": {"thread_id": "t"}})
    assert result["status"] == "error" and "price history" in result["error"]


def _with_debt_peers(market, count=12):
    universe, prices, shortlist, benchmarks = market
    universe, prices = list(universe), dict(prices)
    for i in range(count):
        ticker = f"P{i}"
        universe.append(
            AssetRef(ticker=ticker, name=f"{ticker} Liquid Fund", instrument_type="Mutual Funds/ETFs",
                     category="Debt Scheme - Liquid Fund")
        )
        prices[ticker] = _series(0.065, 0.01, seed=300 + i)
    return universe, prices, shortlist, benchmarks


def test_the_debt_benchmark_is_the_median_debt_fund_when_there_are_enough_peers(market):
    out = _analyse(_with_debt_peers(market))
    assert "Median debt fund" in out.summary.benchmark_label
    assert any("median return of today's open-ended debt funds" in line for line in out.summary.limitations)
    assert any(m.benchmark == "Median debt fund" for m in out.shortlist if m.asset_class == "debt")


def test_the_debt_benchmark_is_a_flat_rate_without_enough_peers(market):
    out = _analyse(market)
    assert "6% debt accrual" in out.summary.benchmark_label
    assert any("flat 6% a year accrual" in line for line in out.summary.limitations)


def test_the_price_index_is_the_equity_benchmark_without_the_index_fund_history(market):
    universe, prices, shortlist, benchmarks = market
    without_proxy = {k: v for k, v in benchmarks.items() if k != "120716"}
    out = _analyse((universe, prices, shortlist, without_proxy))
    assert "Nifty 50 (price index)" in out.summary.benchmark_label
    assert any("price index, which leaves out dividends" in line for line in out.summary.limitations)


def test_the_total_return_benchmark_is_described_in_the_limitations(market):
    out = _analyse(market)
    assert any("Nifty 50 total return" in line and "0.2% fee" in line for line in out.summary.limitations)


def test_debt_peers_are_open_ended_debt_funds_in_the_universe_cache_only(market):
    universe, prices, _, _ = _with_debt_peers(market)
    assert bt._debt_peer_curve(universe, None) is None
    assert bt._debt_peer_curve(universe, prices) is not None
    assert bt._debt_peer_curve(universe[:5], prices) is None  # equity funds are not debt peers
    no_debt = [a for a in universe if not a.ticker.startswith(("D", "P"))]
    assert bt._debt_peer_curve(no_debt, prices) is None
    stocks = [a.model_copy(update={"instrument_type": "Stocks"}) for a in universe]
    assert bt._debt_peer_curve(stocks, prices) is None


def test_the_whole_rule_is_tested_out_of_sample_and_reported(market):
    out = _analyse(market)
    oos = out.summary.out_of_sample
    assert oos is not None and oos.periods >= 2
    assert oos.benchmark is not None
    assert 0 <= oos.periods_beating_benchmark <= oos.periods
    assert 1 < oos.years <= oos.periods + 0.1
    assert any("holdings in the headline backtest were chosen using the same history" in line
               for line in out.summary.limitations)


def test_rewriting_the_final_year_changes_only_what_the_last_holding_earned(market):
    universe, prices, shortlist, benchmarks = market
    first = _analyse(market).summary.out_of_sample

    # Rewrite only the final year: every earlier choice was made before it and must not move.
    end = max(s.index[-1] for s in prices.values())
    cutoff = end - pd.DateOffset(years=1)
    changed = {}
    for ticker, close in prices.items():
        altered = close.copy()
        altered[altered.index > cutoff] = altered[altered.index > cutoff] * 0.5
        changed[ticker] = altered
    second = _analyse((universe, changed, shortlist, benchmarks), prices=prices, universe_prices=changed).summary.out_of_sample

    assert second.periods == first.periods
    assert second.portfolio.total_return_pct != first.portfolio.total_return_pct  # the last year is held


def test_a_missing_price_cache_skips_the_out_of_sample_test_and_says_so(market):
    out = _analyse(market, universe_prices=None)
    assert out.summary.out_of_sample is None
    assert any("out-of-sample test was skipped because the price history" in n for n in out.summary.limitations)


def test_too_little_stored_history_skips_the_out_of_sample_test_with_a_reason(market):
    universe, prices, shortlist, benchmarks = market
    short = {t: s.iloc[-261 * 3:] for t, s in prices.items()}
    out = _analyse(market, universe_prices=short)
    assert out.summary.out_of_sample is None
    assert any("out-of-sample test was skipped: the stored history is too short" in n
               for n in out.summary.limitations)


def test_a_rule_that_finds_nothing_to_hold_in_the_past_is_skipped(market):
    universe, prices, shortlist, benchmarks = market
    strict = _prefs(risk="Ultra Conservative", instruments=["Mutual Funds/ETFs"])
    equity_only = {t: s for t, s in prices.items() if t.startswith("E")}
    out = _analyse(market, prefs=strict, universe_prices=equity_only)
    assert out.summary.out_of_sample is None
