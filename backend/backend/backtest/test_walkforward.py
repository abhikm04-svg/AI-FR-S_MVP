import numpy as np
import pandas as pd
import pytest

from backend.backtest import walkforward as wf

END = pd.Timestamp("2025-12-31")


def _prices(drifts, vol=0.15, years=5.3, seed=0, prefix="A"):
    rng = np.random.default_rng(seed)
    index = pd.bdate_range(end=END, periods=int(years * 261))
    out = {}
    for i, drift in enumerate(drifts):
        daily = rng.normal(drift / 261, vol / np.sqrt(261), len(index))
        out[f"{prefix}{i}"] = pd.Series(100 * np.cumprod(1 + daily), index=index)
    return out


def _cagr_rank(frame, groups):
    return frame["cagr_pct"].groupby(groups).rank(pct=True) * 100


def _one_class(prices):
    return {t: "equity" for t in prices}


def test_planted_signal_gives_positive_rank_correlation_and_excess_return():
    prices = _prices(np.linspace(-0.1, 0.5, 40))
    result = wf.walk_forward(prices, _one_class(prices), _cagr_rank)
    assert result is not None
    assert result.periods == 4
    assert result.goal_rule.rank_correlation > 0.15
    assert result.goal_rule.mean_excess_return_pct > 0
    assert result.goal_rule.hit_rate_pct >= 50


def test_pure_noise_has_no_rank_correlation():
    prices = _prices([0.08] * 40, vol=0.2, seed=3)
    result = wf.walk_forward(prices, _one_class(prices), _cagr_rank)
    assert result is not None
    assert abs(result.goal_rule.rank_correlation) < 0.2


def test_sharpe_baseline_is_scored_alongside_the_goal_rule():
    prices = _prices(np.linspace(-0.1, 0.5, 40), seed=5)
    result = wf.walk_forward(prices, _one_class(prices), _cagr_rank)
    assert result.sharpe_rule.label != result.goal_rule.label
    assert result.sharpe_rule.rank_correlation > 0.1


def test_a_reversing_signal_is_reported_as_negative():
    # Trailing leaders are, by construction, next year's laggards.
    prices = _prices(np.linspace(-0.1, 0.5, 40), seed=2)
    result = wf.walk_forward(prices, _one_class(prices), lambda f, g: -_cagr_rank(f, g))
    assert result.goal_rule.rank_correlation < -0.1
    assert result.goal_rule.mean_excess_return_pct < 0


def test_too_few_assets_per_class_returns_none():
    prices = _prices(np.linspace(0, 0.3, 4))
    assert wf.walk_forward(prices, _one_class(prices), _cagr_rank) is None


def test_period_count_is_limited_by_available_history():
    prices = _prices(np.linspace(-0.1, 0.5, 20), years=3.3)
    result = wf.walk_forward(prices, _one_class(prices), _cagr_rank)
    assert result.periods == 2


def test_classes_are_ranked_separately():
    equity = _prices(np.linspace(0.0, 0.4, 10), prefix="E")
    debt = _prices(np.linspace(0.05, 0.08, 10), vol=0.02, seed=9, prefix="D")
    prices = {**equity, **debt}
    groups = {**{t: "equity" for t in equity}, **{t: "debt" for t in debt}}
    result = wf.walk_forward(prices, groups, _cagr_rank)
    assert result.assets_per_period == 20


def test_assets_outside_the_group_map_are_ignored():
    prices = _prices(np.linspace(0, 0.3, 10))
    groups = {t: "equity" for t in list(prices)[:8]}
    result = wf.walk_forward(prices, groups, _cagr_rank)
    assert result.assets_per_period == 8


def test_snapshot_does_not_look_ahead_of_the_formation_date():
    prices = _prices(np.linspace(0, 0.3, 8))
    formation = END - pd.DateOffset(years=2)
    frame_a, forward_a, falls_a = wf._snapshot(prices, formation)

    scrambled = {}
    for ticker, close in prices.items():
        future = close.index > formation
        altered = close.copy()
        altered[future] = altered[future] * 3.0
        scrambled[ticker] = altered
    frame_b, forward_b, falls_b = wf._snapshot(scrambled, formation)

    pd.testing.assert_frame_equal(frame_a, frame_b)
    assert not np.allclose(forward_a.sort_index().to_numpy(), forward_b.sort_index().to_numpy())


def test_snapshot_skips_assets_without_a_full_lookback_year():
    prices = _prices(np.linspace(0, 0.3, 8))
    prices["SHORT"] = prices["A0"].iloc[-300:]  # only ~1.1y of history
    frame, forward, falls = wf._snapshot(prices, END - pd.DateOffset(years=1))
    assert "SHORT" not in frame.index
    assert "SHORT" not in forward.index
    assert "SHORT" not in falls.index


def test_spearman_handles_degenerate_inputs():
    assert wf._spearman(pd.Series([1.0, 2.0]), pd.Series([1.0, 2.0])) is None
    assert wf._spearman(pd.Series([1.0, 1.0, 1.0]), pd.Series([1.0, 2.0, 3.0])) is None
    assert wf._spearman(pd.Series([1.0, 2.0, 3.0]), pd.Series([10.0, 20.0, 30.0])) == pytest.approx(1.0)


def test_an_asset_too_sparse_to_measure_is_left_out():
    prices = _prices([0.1] * 8)
    prices["SPARSE"] = prices["A0"].iloc[::-30].sort_index()  # about nine prices a year
    frame, forward, falls = wf._snapshot(prices, END - pd.DateOffset(years=1))
    assert "SPARSE" not in frame.index and "A0" in forward.index


def test_tied_scores_have_no_rank_correlation():
    prices = _prices([0.1] * 10)
    tied = lambda frame, groups: pd.Series(1.0, index=frame.index)
    assert wf.walk_forward(prices, _one_class(prices), tied).goal_rule.rank_correlation == 0.0


def test_nothing_to_rank_gives_no_result():
    assert wf.walk_forward(_prices([0.1] * 10), {}, _cagr_rank) is None


def test_a_period_where_the_rule_cannot_score_enough_assets_is_skipped():
    prices = _prices([0.1] * 10)
    unscored = lambda frame, groups: pd.Series(float("nan"), index=frame.index)
    assert wf.walk_forward(prices, _one_class(prices), unscored) is None


def test_two_points_have_no_rank_correlation():
    assert wf._spearman(pd.Series([1.0, 2.0]), pd.Series([2.0, 1.0])) is None


def _varied_vol_prices(seed=4):
    rng = np.random.default_rng(seed)
    index = pd.bdate_range(end=END, periods=int(5.3 * 261))
    out = {}
    for i, vol in enumerate(np.linspace(0.05, 0.45, 40)):
        daily = rng.normal(0.08 / 261, vol / np.sqrt(261), len(index))
        out[f"V{i}"] = pd.Series(100 * np.cumprod(1 + daily), index=index)
    return out


def test_a_calm_score_earns_a_positive_drawdown_edge():
    prices = _varied_vol_prices()
    calm = lambda frame, groups: -frame["vol_hist_pct"].groupby(groups).rank(pct=True) * 100
    result = wf.walk_forward(prices, _one_class(prices), calm)
    assert result.goal_rule.drawdown_edge_pct > 1.0


def test_a_score_that_picks_the_wildest_assets_has_a_negative_drawdown_edge():
    prices = _varied_vol_prices()
    wild = lambda frame, groups: frame["vol_hist_pct"].groupby(groups).rank(pct=True) * 100
    result = wf.walk_forward(prices, _one_class(prices), wild)
    assert result.goal_rule.drawdown_edge_pct < -1.0


def test_worst_fall_is_the_deepest_peak_to_trough_loss():
    close = pd.Series([100.0, 120.0, 90.0, 110.0])
    assert wf._worst_fall(close) == pytest.approx(-0.25)
    assert wf._worst_fall(pd.Series([100.0, 101.0, 102.0])) == 0.0


def test_forward_fall_is_measured_only_after_the_formation_date():
    prices = _prices(np.linspace(0, 0.3, 8))
    formation = END - pd.DateOffset(years=2)
    _, _, falls = wf._snapshot(prices, formation)
    crashed = {}
    for ticker, close in prices.items():
        before = close.index <= formation
        altered = close.copy()
        altered[before] = altered[before] * 0.2  # a deep fall in the past only
        crashed[ticker] = altered
    _, _, falls_after = wf._snapshot(crashed, formation)
    pd.testing.assert_series_equal(falls.sort_index(), falls_after.sort_index(), atol=0.02, rtol=0)
