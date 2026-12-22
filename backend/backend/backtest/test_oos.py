import numpy as np
import pandas as pd
import pytest

from backend.backtest import benchmark as bm
from backend.backtest import oos
from backend.data.models import AssetMetrics

END = pd.Timestamp("2025-12-31")
INDEX = pd.bdate_range(end=END, periods=261 * 9)


def _growing(daily, seed=0, noise=0.004, index=INDEX):
    rng = np.random.default_rng(seed)
    return pd.Series(100 * np.cumprod(1 + daily + rng.normal(0, noise, len(index))), index=index)


def _metric(ticker, asset_class="equity", score=50.0):
    return AssetMetrics(
        ticker=ticker, name=f"Fund {ticker}", last_price_inr=100, return_1y_pct=10,
        volatility_pct=12, sharpe_ratio=1, trend="Bullish", instrument_type="Mutual Funds/ETFs",
        asset_class=asset_class, history_years=5, vol_hist_pct=12, goal_score=score,
    )


def _universe(count=4):
    return {f"A{i}": _growing(0.0004 + 0.0001 * i, seed=i) for i in range(count)}


def _metrics_at(ticker, window):
    return _metric(ticker, score=50.0)


def _choose(metrics):
    return metrics, {"equity": 100.0}


def _benchmarks(daily=0.0003, seed=99):
    return bm.Benchmarks(equity=_growing(daily, seed=seed))


def test_each_year_is_held_after_a_choice_made_only_from_earlier_prices():
    seen = []

    def metrics_at(ticker, window):
        seen.append(window.index[-1])
        return _metric(ticker)

    result = oos.walk_forward_portfolio(_universe(), metrics_at, _choose, _benchmarks(), max_steps=4)

    formations = sorted({end for end in seen})
    assert len(formations) == 4
    assert formations[-1] <= END - pd.DateOffset(years=1) + pd.Timedelta(days=4)
    assert max(seen) < END - pd.DateOffset(months=11)
    assert result.periods == 4


def test_changing_prices_after_a_choice_does_not_change_that_choice():
    universe = _universe()
    # Reverse the order of the assets' prices in the last two years only.
    altered = {
        t: s.where(s.index <= END - pd.DateOffset(years=2), s * (0.2 + 0.5 * (len(universe) - i)))
        for i, (t, s) in enumerate(universe.items())
    }

    def metrics_at(ticker, window):
        return _metric(ticker, score=float(window.iloc[-1]))

    def recording(store):
        def choose(metrics):
            ranked = sorted(metrics, key=lambda m: -m.goal_score)
            store.append([m.ticker for m in ranked])
            return ranked, {"equity": 100.0}

        return choose

    base, tampered = [], []
    oos.walk_forward_portfolio(universe, metrics_at, recording(base), _benchmarks(), max_steps=3)
    oos.walk_forward_portfolio(altered, metrics_at, recording(tampered), _benchmarks(), max_steps=3)
    # The choices at 3 and 2 years back precede the rewrite; only the one at 1 year back may differ.
    assert len(base) == len(tampered) == 3
    assert base[:2] == tampered[:2]
    assert base[2] != tampered[2]  # the rewrite is big enough to matter, so the test can fail


def test_periods_are_chained_so_the_total_return_is_the_product_of_the_years():
    universe = {"A0": _growing(0.0005, noise=0.0)}
    result = oos.walk_forward_portfolio(universe, _metrics_at, _choose, _benchmarks(), max_steps=3)
    close = universe["A0"]
    start = close.asof(END - pd.DateOffset(years=3))
    assert result.portfolio.total_return_pct == pytest.approx((close.iloc[-1] / start - 1) * 100, abs=0.2)
    assert result.years == pytest.approx(3.0, abs=0.05)
    assert result.start <= (END - pd.DateOffset(years=3) + pd.Timedelta(days=4)).date().isoformat()


def test_it_counts_the_years_the_rule_beat_its_benchmark():
    universe = {"A0": _growing(0.0006, noise=0.0)}
    ahead = oos.walk_forward_portfolio(universe, _metrics_at, _choose, _benchmarks(daily=0.0001), max_steps=3)
    assert ahead.periods_beating_benchmark == 3
    behind = oos.walk_forward_portfolio(universe, _metrics_at, _choose, _benchmarks(daily=0.0015), max_steps=3)
    assert behind.periods_beating_benchmark == 0
    assert behind.benchmark.total_return_pct > behind.portfolio.total_return_pct


def test_without_a_benchmark_the_portfolio_is_still_reported():
    result = oos.walk_forward_portfolio(_universe(), _metrics_at, _choose, bm.Benchmarks(), max_steps=3)
    assert result.benchmark is None and result.periods_beating_benchmark == 0
    assert result.portfolio.total_return_pct != 0


def test_a_year_the_rule_cannot_pick_from_ends_the_chain_before_it():
    calls = []

    def choose(metrics):
        calls.append(len(calls))
        return None if len(calls) == 2 else (metrics, {"equity": 100.0})  # the second-oldest year fails

    result = oos.walk_forward_portfolio(_universe(), _metrics_at, choose, _benchmarks(), max_steps=4)
    assert result.periods == 2  # only the two years after the gap are chained


def test_fewer_than_two_usable_years_is_no_result():
    only_last = lambda ticker, window: _metric(ticker) if window.index[-1] > END - pd.DateOffset(years=2) else None
    assert oos.walk_forward_portfolio(_universe(), only_last, _choose, _benchmarks(), max_steps=5) is None


def test_nothing_chosen_means_no_result():
    assert oos.walk_forward_portfolio(_universe(), _metrics_at, lambda m: None, _benchmarks()) is None
    assert oos.walk_forward_portfolio(_universe(), lambda t, w: None, _choose, _benchmarks()) is None


def test_no_prices_means_no_result():
    assert oos.walk_forward_portfolio({}, _metrics_at, _choose, _benchmarks()) is None
    assert oos.walk_forward_portfolio({"A": pd.Series([100.0], index=[END])}, _metrics_at, _choose, _benchmarks()) is None


def test_a_portfolio_that_cannot_be_built_from_the_choice_is_skipped():
    def unbuildable(metrics):
        return [], {"equity": 100.0}

    assert oos.walk_forward_portfolio(_universe(), _metrics_at, unbuildable, _benchmarks()) is None


def test_a_year_with_too_few_shared_days_is_skipped():
    universe = _universe(2)
    universe["A1"] = universe["A1"].iloc[::40]  # a handful of prices a year: nothing to align
    assert oos.walk_forward_portfolio({"A1": universe["A1"]}, _metrics_at, _choose, _benchmarks()) is None


def test_series_too_short_at_a_past_date_are_not_measured():
    short = {"A0": _growing(0.0005, index=INDEX[INDEX >= END - pd.DateOffset(years=1)])}
    measured = []

    def metrics_at(ticker, window):
        measured.append(len(window))
        return _metric(ticker)

    assert oos.walk_forward_portfolio(short, metrics_at, _choose, _benchmarks(), max_steps=3) is None
    assert measured == []  # no formation date has two prices to look at
