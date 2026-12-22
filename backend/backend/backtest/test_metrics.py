import numpy as np
import pandas as pd
import pytest

from backend.backtest import metrics


def _daily_index(n: int, start: str = "2021-01-01") -> pd.DatetimeIndex:
    return pd.date_range(start, periods=n, freq="D")


def _compounding(annual: float, days: int, start_value: float = 100.0) -> pd.Series:
    idx = _daily_index(days)
    t = np.arange(days) / 365.25
    return pd.Series(start_value * (1 + annual) ** t, index=idx)


def test_cagr_matches_constant_growth_rate():
    stats = metrics.compute_risk_stats(_compounding(0.10, 365 * 3))
    assert stats.cagr == pytest.approx(0.10, abs=1e-3)
    assert stats.years == pytest.approx(3.0, abs=0.01)
    assert stats.max_drawdown == 0.0
    assert stats.max_drawdown_days == 0


def test_zero_volatility_growth_has_capped_sharpe_not_infinite():
    stats = metrics.compute_risk_stats(_compounding(0.12, 365 * 2))
    assert stats.volatility == pytest.approx(0.0, abs=1e-9)
    assert stats.sharpe == metrics.RATIO_CAP
    assert stats.sortino == metrics.RATIO_CAP


def test_max_drawdown_of_up_then_down_path():
    up = np.linspace(100, 200, 40)
    down = np.linspace(200, 100, 40)[1:]
    close = pd.Series(np.concatenate([up, down]), index=_daily_index(len(up) + len(down)))
    stats = metrics.compute_risk_stats(close)
    assert stats.max_drawdown == pytest.approx(-0.5)
    assert stats.max_drawdown_days == 38  # peak day to the last underwater day (never recovers)
    assert stats.calmar == pytest.approx(metrics._ratio(stats.cagr, 0.5))


def test_drawdown_series_recovers_to_zero_at_new_high():
    close = pd.Series([100, 120, 60, 90, 130], index=_daily_index(5))
    dd = metrics.drawdown_series(close)
    assert dd.iloc[2] == pytest.approx(-0.5)
    assert dd.iloc[-1] == 0.0


def test_too_short_series_returns_none():
    assert metrics.compute_risk_stats(_compounding(0.1, 10)) is None


def test_non_positive_prices_are_dropped():
    close = _compounding(0.1, 200)
    close.iloc[5] = 0.0
    close.iloc[6] = np.nan
    cleaned = metrics.clean_prices(close)
    assert len(cleaned) == 198
    assert (cleaned > 0).all()


def test_var_cvar_ordering_and_sign():
    rng = np.random.default_rng(0)
    close = pd.Series(100 * np.cumprod(1 + rng.normal(0.0004, 0.01, 800)), index=_daily_index(800))
    stats = metrics.compute_risk_stats(close)
    assert stats.var_95 > 0
    assert stats.cvar_95 >= stats.var_95


def test_rolling_stats_constant_growth_every_window_positive():
    roll = metrics.rolling_stats(_compounding(0.10, 365 * 3), target=0.08)
    assert roll.positive_pct == 100.0
    assert roll.worst == pytest.approx(0.10, abs=1e-3)
    assert roll.above_target_pct == 100.0


def test_rolling_stats_none_when_history_shorter_than_window():
    assert metrics.rolling_stats(_compounding(0.10, 200)) is None


def test_calendar_year_returns_first_year_partial():
    close = pd.Series(
        [100.0, 110.0, 121.0],
        index=pd.to_datetime(["2022-06-30", "2022-12-30", "2023-12-29"]),
    )
    assert metrics.calendar_year_returns(close) == {
        2022: pytest.approx(0.10),
        2023: pytest.approx(0.10),
    }


def test_score_inputs_has_every_score_key():
    row = metrics.score_inputs(_compounding(0.10, 365 * 3))
    assert set(metrics.SCORE_METRIC_KEYS) <= set(row)
    assert row["history_years"] == pytest.approx(3.0, abs=0.01)


def test_monthly_curve_starts_at_base_and_ends_at_last_value():
    close = _compounding(0.10, 365)
    curve = metrics.monthly_curve(close)
    assert curve[0][1] == 100.0
    assert curve[-1][0] == close.index[-1].strftime("%Y-%m-%d")
    assert curve[-1][1] == pytest.approx(close.iloc[-1] / close.iloc[0] * 100)
    assert len(curve) <= 14


def test_a_flat_series_earns_nothing_and_risks_nothing():
    flat = pd.Series(100.0, index=_daily_index(400))
    assert metrics.compute_risk_stats(flat, risk_free=0.0).sharpe == 0.0
    assert metrics.compute_risk_stats(flat, risk_free=0.06).sharpe == -metrics.RATIO_CAP


def test_prices_out_of_order_are_sorted():
    series = _compounding(0.1, 100)
    assert metrics.clean_prices(series.iloc[::-1]).equals(series)


def test_nothing_is_annualised_from_less_than_a_day():
    index = pd.date_range("2024-01-01", periods=100, freq="min")
    assert metrics.compute_risk_stats(pd.Series(np.linspace(100, 110, 100), index=index)) is None


def test_single_point_series_have_no_returns():
    one = pd.Series([100.0], index=_daily_index(1))
    assert metrics.rolling_returns(one, 1).empty
    assert metrics.calendar_year_returns(one) == {}
    assert metrics.monthly_curve(pd.Series(dtype=float)) == []


def test_too_little_history_has_no_score_inputs():
    assert metrics.score_inputs(_compounding(0.1, 10)) is None


def _underwater_days_by_walking(drawdown: pd.Series) -> int:
    """The obvious day-by-day definition the vectorised version must agree with."""
    longest, start, last_below = 0, None, None
    for ts, value in drawdown.items():
        if value < 0:
            start = ts if start is None else start
            last_below = ts
        elif start is not None:
            longest, start = max(longest, (ts - start).days), None
    if start is not None:
        longest = max(longest, (last_below - start).days)
    return longest


@pytest.mark.parametrize("seed", range(8))
def test_underwater_days_match_the_day_by_day_definition(seed):
    rng = np.random.default_rng(seed)
    close = pd.Series(100 * np.cumprod(1 + rng.normal(0.0003, 0.01, 400)), index=pd.bdate_range("2022-01-03", periods=400))
    drawdown = metrics.drawdown_series(close)
    assert metrics._longest_underwater_days(drawdown) == _underwater_days_by_walking(drawdown)


def test_a_series_that_never_recovers_counts_to_its_last_day_under_water():
    close = pd.Series([100.0, 90.0, 80.0, 85.0], index=pd.bdate_range("2024-01-01", periods=4))
    assert metrics._longest_underwater_days(metrics.drawdown_series(close)) == 2  # Jan 2 (first fall) to Jan 4


def _unsplit(days: int = 400) -> pd.Series:
    rng = np.random.default_rng(5)
    return pd.Series(100 * np.cumprod(1 + rng.normal(0.0004, 0.004, days)), index=_daily_index(days))


def _split_after(close: pd.Series, day: int, ratio: float) -> pd.Series:
    """What a feed would publish if units were multiplied by `ratio` after `day`."""
    published = close.copy()
    published.iloc[day:] = published.iloc[day:] / ratio
    return published


@pytest.mark.parametrize("ratio", [10, 100, 1000, 5])
def test_a_unit_split_leaves_no_fall_in_the_adjusted_history(ratio):
    truth = _unsplit()
    adjusted = metrics.adjust_unit_changes(_split_after(truth, 200, ratio))
    assert adjusted.pct_change().min() > -0.05
    assert (adjusted / adjusted.iloc[-1]).to_numpy() == pytest.approx((truth / truth.iloc[-1]).to_numpy(), rel=0.03)
    assert adjusted.iloc[-1] == pytest.approx(truth.iloc[-1] / ratio)  # today's price is never rescaled


@pytest.mark.parametrize("ratio", [10, 100, 99])
def test_a_face_value_change_that_multiplies_the_price_is_adjusted_the_same_way(ratio):
    truth = _unsplit()
    adjusted = metrics.adjust_unit_changes(_split_after(truth, 150, 1 / ratio))
    assert adjusted.pct_change().max() < 0.05
    assert adjusted.iloc[-1] == pytest.approx(truth.iloc[-1] * ratio)


def test_a_one_day_bad_print_that_comes_straight_back_leaves_the_history_flat():
    truth = pd.Series(100.0, index=_daily_index(30))
    published = truth.copy()
    published.iloc[15] = 1.6  # a 62-to-1 fall and the rise back
    adjusted = metrics.adjust_unit_changes(published)
    assert adjusted.to_numpy() == pytest.approx(100.0, rel=0.02)


def test_several_unit_changes_compound():
    truth = _unsplit(600)
    published = _split_after(_split_after(truth, 200, 10), 400, 10)
    adjusted = metrics.adjust_unit_changes(published)
    assert adjusted.pct_change().abs().max() < 0.05
    assert adjusted.iloc[-1] == pytest.approx(truth.iloc[-1] / 100)


@pytest.mark.parametrize("fall", [0.5, 0.4, 0.27])
def test_a_real_crash_is_not_mistaken_for_a_split(fall):
    # A segregated portfolio or a silver crash: large, but nowhere near a whole-number ratio of 5 or more.
    crash = _split_after(_unsplit(), 200, 1.0 / (1 - fall))
    assert metrics.adjust_unit_changes(crash).equals(metrics.clean_prices(crash))


def test_a_move_that_is_large_but_not_a_whole_number_ratio_is_left_alone():
    published = _split_after(_unsplit(), 200, 7.5)  # a 7.5-to-1 fall is not a unit change
    assert metrics.adjust_unit_changes(published).equals(metrics.clean_prices(published))


def test_series_too_short_to_have_a_jump_are_returned_cleaned():
    one = pd.Series([100.0], index=_daily_index(1))
    assert metrics.adjust_unit_changes(one).equals(one)
    assert metrics.adjust_unit_changes(pd.Series(dtype=float)).empty
