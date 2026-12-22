import numpy as np
import pandas as pd
import pytest

from backend.backtest import benchmark as bm
from backend.backtest import portfolio as pf
from backend.data.models import AssetMetrics

END = pd.Timestamp("2025-12-31")
INDEX = pd.bdate_range(end=END, periods=261 * 4)


def _series(drift, vol, seed):
    rng = np.random.default_rng(seed)
    daily = rng.normal(drift / 261, vol / np.sqrt(261), len(INDEX))
    return pd.Series(100 * np.cumprod(1 + daily), index=INDEX)


def _asset(ticker, asset_class="equity", vol=15.0, score=50.0):
    return AssetMetrics(
        ticker=ticker, name=f"Fund {ticker}", last_price_inr=100, return_1y_pct=10,
        volatility_pct=vol, sharpe_ratio=1, trend="Bullish", instrument_type="Mutual Funds/ETFs",
        asset_class=asset_class, history_years=4, vol_hist_pct=vol, goal_score=score,
    )


def _market(n_equity=5, n_debt=4):
    eligible, prices = [], {}
    for i in range(n_equity):
        eligible.append(_asset(f"E{i}", "equity", vol=12 + 3 * i, score=90 - i))
        prices[f"E{i}"] = _series(0.12, 0.12 + 0.03 * i, seed=10 + i)
    for i in range(n_debt):
        eligible.append(_asset(f"D{i}", "debt", vol=1.5 + 0.5 * i, score=80 - i))
        prices[f"D{i}"] = _series(0.07, 0.015 + 0.005 * i, seed=50 + i)
    return eligible, prices


def test_weights_sum_to_one_and_follow_the_target_mix():
    eligible, prices = _market()
    build = pf.build_portfolio(eligible, prices, {"equity": 60.0, "debt": 40.0})
    assert sum(build.weights.values()) == pytest.approx(1.0)
    by_class = {}
    for p in build.positions:
        by_class[p.asset_class] = by_class.get(p.asset_class, 0) + p.weight_pct
    assert by_class["equity"] == pytest.approx(60.0, abs=1.0)
    assert by_class["debt"] == pytest.approx(40.0, abs=1.0)


def test_lower_volatility_holdings_get_larger_weights_within_a_class():
    eligible, prices = _market()
    build = pf.build_portfolio(eligible, prices, {"equity": 100.0})
    weights = [build.weights[p.ticker] for p in build.positions if p.ticker in ("E0", "E1", "E2")]
    assert weights == sorted(weights, reverse=True)


def test_number_of_positions_scales_with_bucket_weight():
    eligible, prices = _market(n_equity=6, n_debt=6)
    build = pf.build_portfolio(eligible, prices, {"equity": 75.0, "debt": 15.0, "gold": 10.0})
    counts = {}
    for p in build.positions:
        counts[p.asset_class] = counts.get(p.asset_class, 0) + 1
    assert counts["equity"] > counts["debt"] == 1
    assert "gold" not in counts


def test_no_position_exceeds_the_cap():
    eligible, prices = _market(n_equity=6, n_debt=6)
    build = pf.build_portfolio(eligible, prices, {"equity": 50.0, "debt": 50.0})
    cap = max(pf.MIN_POSITION_CAP, 1 / len(build.weights))
    assert max(build.weights.values()) <= cap + 1e-9


def test_cap_redistributes_excess_and_flags_mix_drift():
    eligible, prices = _market(n_equity=1, n_debt=1)
    build = pf.build_portfolio(eligible, prices, {"equity": 90.0, "debt": 10.0})
    assert build.weights["E0"] == pytest.approx(0.5)
    assert build.weights["D0"] == pytest.approx(0.5)
    assert any("single-position cap" in n for n in build.notes)


def test_cap_weights_helper_is_stable_and_conserves_total():
    capped = pf._cap_weights({"a": 0.7, "b": 0.2, "c": 0.1}, 0.4)
    assert sum(capped.values()) == pytest.approx(1.0)
    assert max(capped.values()) <= 0.4 + 1e-9
    assert capped["b"] > 0.2


def test_near_duplicate_is_skipped_in_favour_of_a_distinct_holding():
    eligible, prices = _market(n_equity=5, n_debt=0)
    eligible.sort(key=lambda m: m.ticker)
    prices["E1"] = prices["E0"] * (1 + np.random.default_rng(1).normal(0, 0.0002, len(INDEX)))
    build = pf.build_portfolio(eligible, prices, {"equity": 40.0})
    tickers = {p.ticker for p in build.positions}
    assert "E0" in tickers and "E1" not in tickers
    assert any("Fund E1" in n and "Fund E0" in n for n in build.notes)


def test_near_duplicates_are_kept_when_the_bucket_has_nothing_else():
    eligible, prices = _market(n_equity=2, n_debt=0)
    prices["E1"] = prices["E0"] * (1 + np.random.default_rng(1).normal(0, 0.0002, len(INDEX)))
    build = pf.build_portfolio(eligible, prices, {"equity": 100.0})
    assert {p.ticker for p in build.positions} == {"E0", "E1"}
    assert any("despite high correlation" in n for n in build.notes)


def test_assets_without_prices_are_ignored():
    eligible, prices = _market(n_equity=3, n_debt=0)
    del prices["E0"]
    build = pf.build_portfolio(eligible, prices, {"equity": 100.0})
    assert "E0" not in build.weights


def test_returns_none_when_nothing_can_be_built():
    eligible, _ = _market(n_equity=2, n_debt=0)
    assert pf.build_portfolio(eligible, {}, {"equity": 100.0}) is None
    assert pf.build_portfolio([], {}, {"equity": 100.0}) is None


def test_rupee_amounts_follow_weights_when_capital_is_given():
    eligible, prices = _market()
    build = pf.build_portfolio(eligible, prices, {"equity": 60.0, "debt": 40.0}, capital=100000)
    assert sum(p.amount_inr for p in build.positions) == pytest.approx(100000, abs=1.0)
    assert all(p.amount_inr is None for p in pf.build_portfolio(eligible, prices, {"equity": 100.0}).positions)


def _benchmarks(debt=None, equity_key=bm.EQUITY_BENCHMARK, equity_name="Nifty 50"):
    return bm.Benchmarks(
        equity=_series(0.11, 0.15, seed=1),
        gold=_series(0.09, 0.13, seed=2),
        debt=debt,
        equity_key=equity_key,
        equity_name=equity_name,
        debt_name="Median debt fund" if debt is not None else "6% debt accrual",
    )


def test_backtest_reports_stats_curve_and_benchmark():
    eligible, prices = _market()
    mix = {"equity": 60.0, "debt": 40.0}
    build = pf.build_portfolio(eligible, prices, mix)
    result = pf.backtest_portfolio(build, prices, mix, _benchmarks())

    assert result is not None
    assert 3.5 < result.years < 4.1
    assert result.curve[0].portfolio == 100.0 and result.curve[0].benchmark == 100.0
    assert result.curve[-1].date == result.end or result.curve[-1].date <= result.end
    assert result.benchmark is not None and result.relative is not None
    assert result.portfolio.max_drawdown_pct <= 0
    assert result.portfolio.volatility_pct > 0
    assert len(result.calendar_years) >= 4
    assert "Nifty 50" in result.benchmark_label and "Gold" not in result.benchmark_label


def test_backtest_without_equity_benchmark_still_returns_portfolio_stats():
    eligible, prices = _market()
    mix = {"equity": 60.0, "debt": 40.0}
    build = pf.build_portfolio(eligible, prices, mix)
    result = pf.backtest_portfolio(build, prices, mix, bm.Benchmarks())
    assert result is not None
    assert "Nifty" not in result.benchmark_label
    assert result.benchmark is not None  # the debt accrual leg alone


def test_backtest_returns_none_when_series_do_not_overlap():
    build = pf.PortfolioBuild(positions=[], weights={"X": 0.5, "Y": 0.5})
    early = _series(0.1, 0.1, 1).iloc[:300]
    late = _series(0.1, 0.1, 2).iloc[-300:]
    assert pf.backtest_portfolio(build, {"X": early, "Y": late}, {"equity": 100.0}, bm.Benchmarks()) is None


def test_benchmark_label_drops_legs_that_could_not_be_fetched():
    mix = {"equity": 50.0, "debt": 40.0, "gold": 10.0}
    full = pf.benchmark_label(mix, _benchmarks())
    assert "50% Nifty 50" in full and "10% Gold ETF" in full and "40% 6% debt accrual" in full
    no_gold = bm.Benchmarks(equity=_series(0.1, 0.1, 1))
    partial = pf.benchmark_label(mix, no_gold)
    assert "Gold" not in partial and "56% Nifty 50" in partial


def test_benchmark_label_names_the_total_return_proxy_and_the_debt_peers():
    peers = bm.peer_median_curve([_series(0.07, 0.015, seed=i) for i in range(12)])
    benchmarks = bm.select_benchmarks(
        {bm.EQUITY_TR_PROXY: _long(1), bm.GOLD_BENCHMARK: _long(2)}, peers
    )
    label = pf.benchmark_label({"equity": 60.0, "debt": 30.0, "gold": 10.0}, benchmarks)
    assert label == "Policy mix: 60% Nifty 50 (total return) / 10% Gold ETF / 30% Median debt fund"


def _long(seed):
    index = pd.bdate_range(end=END, periods=261 * 6)
    rng = np.random.default_rng(seed)
    return pd.Series(100 * np.cumprod(1 + rng.normal(0.0004, 0.01, len(index))), index=index)


def test_attach_benchmark_stats_never_measures_a_fund_against_itself():
    eligible, prices = _market(n_equity=2, n_debt=0)
    benchmarks = _benchmarks()
    prices["^NSEI"] = benchmarks.equity
    eligible.append(_asset("^NSEI", "equity"))
    result = {m.ticker: m for m in pf.attach_benchmark_stats(eligible, prices, benchmarks)}

    assert result["E0"].benchmark == "Nifty 50"
    assert result["E0"].beta is not None and result["E0"].alpha_pct is not None
    assert result["^NSEI"].benchmark is None


def test_the_total_return_proxy_fund_is_not_measured_against_itself():
    eligible, prices = _market(n_equity=1, n_debt=0)
    benchmarks = _benchmarks(equity_key="120716", equity_name="Nifty 50 (total return)")
    prices["120716"] = benchmarks.equity
    eligible.append(_asset("120716", "equity"))
    result = {m.ticker: m for m in pf.attach_benchmark_stats(eligible, prices, benchmarks)}
    assert result["E0"].benchmark == "Nifty 50 (total return)"
    assert result["120716"].benchmark is None


def test_debt_funds_are_measured_against_the_median_debt_fund_when_there_is_one():
    eligible, prices = _market(n_equity=0, n_debt=2)
    peers = bm.peer_median_curve([_series(0.07, 0.015, seed=100 + i) for i in range(12)])
    benchmarks = bm.select_benchmarks({}, peers)
    result = {m.ticker: m for m in pf.attach_benchmark_stats(eligible, prices, benchmarks)}
    assert result["D0"].benchmark == "Median debt fund"
    assert result["D0"].beta is not None
    assert all(m.benchmark is None for m in pf.attach_benchmark_stats(eligible, prices, bm.Benchmarks()))


def test_attach_benchmark_stats_skips_when_the_index_could_not_be_fetched():
    eligible, prices = _market(n_equity=2, n_debt=0)
    result = pf.attach_benchmark_stats(eligible, prices, bm.Benchmarks())
    assert all(m.benchmark is None for m in result)


def test_correlation_needs_shared_movement_to_mean_anything():
    moving = _series(0.1, 0.1, 1)
    assert pf._return_correlation(moving, moving.iloc[:30]) is None
    assert pf._return_correlation(moving, pd.Series(100.0, index=INDEX)) is None


def test_when_every_holding_is_at_the_cap_the_excess_is_dropped():
    assert pf._cap_weights({"a": 0.9, "b": 0.1}, 0.3) == pytest.approx({"a": 0.3, "b": 0.3})


def test_benchmark_label_without_debt_and_without_any_leg():
    assert pf.benchmark_label({"equity": 100.0}, _benchmarks()) == "Policy mix: 100% Nifty 50"
    assert pf.benchmark_label({"equity": 100.0}, bm.Benchmarks()) == "Policy benchmark"


def test_a_history_spanning_no_days_cannot_be_backtested():
    index = pd.date_range("2024-01-01", periods=100, freq="min")
    prices = {"X": pd.Series(np.linspace(100, 110, 100), index=index)}
    build = pf.PortfolioBuild(positions=[], weights={"X": 1.0}, notes=[])
    assert pf.backtest_portfolio(build, prices, {"equity": 100.0}, bm.Benchmarks()) is None


def test_the_total_return_benchmark_is_used_when_it_is_in_the_set():
    eligible, prices = _market()
    mix = {"equity": 60.0, "debt": 40.0}
    build = pf.build_portfolio(eligible, prices, mix)
    peers = bm.peer_median_curve([_series(0.07, 0.015, seed=200 + i) for i in range(12)])
    result = pf.backtest_portfolio(build, prices, mix, _benchmarks(debt=peers, equity_name="Nifty 50 (total return)"))
    assert result.benchmark_label == "Policy mix: 60% Nifty 50 (total return) / 40% Median debt fund"


def _thematic(eligible, *tickers):
    return [m.model_copy(update={"thematic": m.ticker in tickers}) for m in eligible]


def test_sector_funds_are_held_at_no_more_than_a_tenth_each():
    eligible, prices = _market(n_equity=6, n_debt=4)
    build = pf.build_portfolio(_thematic(eligible, "E0", "E1"), prices, {"equity": 75.0, "debt": 25.0})
    assert build.weights["E0"] == pytest.approx(pf.SATELLITE_CAP)
    assert build.weights["E1"] == pytest.approx(pf.SATELLITE_CAP)
    assert sum(build.weights.values()) == pytest.approx(1.0)


def test_capping_sector_funds_does_not_shift_the_equity_share_to_debt():
    eligible, prices = _market(n_equity=6, n_debt=4)
    build = pf.build_portfolio(_thematic(eligible, "E0", "E1"), prices, {"equity": 75.0, "debt": 25.0})
    equity = sum(p.weight_pct for p in build.positions if p.asset_class == "equity")
    assert equity == pytest.approx(75.0, abs=0.5)
    assert not any("target" in n for n in build.notes)


def test_a_portfolio_with_nothing_but_sector_funds_keeps_them_uncapped():
    eligible, prices = _market(n_equity=2, n_debt=0)
    build = pf.build_portfolio(_thematic(eligible, "E0", "E1"), prices, {"equity": 100.0})
    assert sum(build.weights.values()) == pytest.approx(1.0)
    assert max(build.weights.values()) > pf.SATELLITE_CAP


def test_no_more_than_two_sector_funds_are_chosen_and_the_skips_are_explained():
    eligible, prices = _market(n_equity=6, n_debt=0)
    build = pf.build_portfolio(_thematic(eligible, "E0", "E1", "E2"), prices, {"equity": 100.0})
    held = {p.ticker for p in build.positions}
    assert {"E0", "E1", "E2"} - held == {"E2"}
    assert any("Skipped Fund E2" in n and "single stocks or sector and theme funds" in n for n in build.notes)


def test_a_sector_fund_is_not_pulled_back_in_to_fill_a_bucket():
    eligible, prices = _market(n_equity=4, n_debt=0)
    # E1 is a near-copy of E0 and was skipped while there was room for a sector fund; E2 and E3
    # then used up both places, so E1 may not be recalled to make up the numbers.
    prices["E1"] = prices["E0"] * (1 + np.random.default_rng(1).normal(0, 0.0002, len(INDEX)))
    build = pf.build_portfolio(_thematic(eligible, "E1", "E2", "E3"), prices, {"equity": 100.0})
    assert {p.ticker for p in build.positions} == {"E0", "E2", "E3"}
    assert any("Skipped Fund E1" in n and "single stocks or sector and theme funds" in n for n in build.notes)


def test_cap_weights_overrides_lower_the_limit_for_named_holdings_and_stay_in_the_asset_class():
    weights = {"a": 0.4, "b": 0.3, "c": 0.2, "d": 0.1}
    groups = {"a": "equity", "b": "equity", "c": "debt", "d": "debt"}
    capped = pf._cap_weights(weights, 0.5, overrides={"a": 0.2}, groups=groups)
    assert capped["a"] == pytest.approx(0.2)
    assert capped["b"] == pytest.approx(0.5)  # absorbed the equity excess, up to its cap
    assert capped["c"] + capped["d"] == pytest.approx(0.3)
    assert sum(capped.values()) == pytest.approx(1.0)


def test_cap_weights_spills_across_classes_only_when_the_class_is_full():
    groups = {"a": "equity", "b": "equity", "c": "debt"}
    capped = pf._cap_weights({"a": 0.5, "b": 0.3, "c": 0.2}, 0.4, groups=groups)
    assert capped["a"] == pytest.approx(0.4) and capped["b"] == pytest.approx(0.4)
    assert capped["c"] == pytest.approx(0.2)
    full = pf._cap_weights({"a": 0.7, "b": 0.2, "c": 0.1}, 0.4, groups={"a": "x", "b": "x", "c": "y"})
    assert full["a"] == pytest.approx(0.4) and sum(full.values()) == pytest.approx(1.0)


def _stocks(eligible, *tickers):
    return [
        m.model_copy(update={"instrument_type": "Stocks"}) if m.ticker in tickers else m for m in eligible
    ]


def test_a_single_stock_among_funds_is_held_at_no_more_than_a_tenth():
    eligible, prices = _market(n_equity=6, n_debt=4)
    build = pf.build_portfolio(_stocks(eligible, "E0"), prices, {"equity": 75.0, "debt": 25.0})
    assert build.weights["E0"] == pytest.approx(pf.SATELLITE_CAP)
    equity = sum(p.weight_pct for p in build.positions if p.asset_class == "equity")
    assert equity == pytest.approx(75.0, abs=0.5)


def test_stocks_and_sector_funds_share_the_two_satellite_places():
    eligible, prices = _market(n_equity=6, n_debt=0)
    mixed = [m.model_copy(update={"thematic": m.ticker == "E1"}) for m in _stocks(eligible, "E0", "E2")]
    build = pf.build_portfolio(mixed, prices, {"equity": 100.0})
    held = {p.ticker for p in build.positions}
    assert "E0" in held and "E1" in held and "E2" not in held
    assert any("Skipped Fund E2" in n and "single stocks or sector and theme funds" in n for n in build.notes)


def test_a_portfolio_of_nothing_but_stocks_is_not_limited_to_two_of_them():
    eligible, prices = _market(n_equity=6, n_debt=0)
    build = pf.build_portfolio(_stocks(eligible, *[m.ticker for m in eligible]), prices, {"equity": 100.0})
    assert len(build.positions) > pf.MAX_SATELLITE_POSITIONS
    assert max(build.weights.values()) <= max(pf.MIN_POSITION_CAP, 1 / len(build.weights)) + 1e-9
