import numpy as np
import pandas as pd
import pytest

from backend.backtest import benchmark


def _index(n: int) -> pd.DatetimeIndex:
    return pd.date_range("2021-01-01", periods=n, freq="D")


def _random_prices(n: int, drift: float = 0.0004, vol: float = 0.01, seed: int = 1) -> pd.Series:
    rng = np.random.default_rng(seed)
    return pd.Series(100 * np.cumprod(1 + rng.normal(drift, vol, n)), index=_index(n))


def _levered(bench: pd.Series, k: float) -> pd.Series:
    rets = bench.pct_change().fillna(0.0)
    return 100 * (1 + k * rets).cumprod()


def test_double_leverage_has_beta_two_and_correlation_one():
    bench = _random_prices(900)
    stats = benchmark.benchmark_relative(_levered(bench, 2.0), bench)
    assert stats.beta == pytest.approx(2.0, abs=1e-6)
    assert stats.correlation == pytest.approx(1.0, abs=1e-6)
    assert stats.up_capture == pytest.approx(2.0, abs=1e-6)
    assert stats.down_capture == pytest.approx(2.0, abs=1e-6)


def test_identical_series_has_beta_one_zero_tracking_error_and_alpha():
    bench = _random_prices(900)
    stats = benchmark.benchmark_relative(bench.copy(), bench)
    assert stats.beta == pytest.approx(1.0, abs=1e-9)
    assert stats.tracking_error == pytest.approx(0.0, abs=1e-9)
    assert stats.alpha == pytest.approx(0.0, abs=1e-9)
    assert stats.information_ratio == 0.0


def test_constant_extra_return_shows_up_as_positive_alpha():
    bench = _random_prices(900)
    noise = np.random.default_rng(9).normal(0.0003, 0.002, len(bench))
    rets = bench.pct_change().fillna(0.0) + noise
    asset = 100 * (1 + rets).cumprod()
    stats = benchmark.benchmark_relative(asset, bench)
    assert stats.beta == pytest.approx(1.0, abs=0.05)
    assert stats.alpha > 0.05
    assert stats.information_ratio > 0


def test_too_little_overlap_returns_none():
    a = _random_prices(300)
    b = _random_prices(300, seed=2)
    b.index = b.index + pd.Timedelta(days=280)
    assert benchmark.benchmark_relative(a, b) is None


def test_align_prices_fills_short_gaps_and_drops_leading_nans():
    a = pd.Series([1.0, 2.0, 3.0, 4.0], index=pd.to_datetime(["2024-01-01", "2024-01-02", "2024-01-03", "2024-01-04"]))
    b = pd.Series([10.0, 12.0], index=pd.to_datetime(["2024-01-02", "2024-01-04"]))
    frame = benchmark.align_prices(a, b)
    assert list(frame.index.strftime("%d")) == ["02", "03", "04"]
    assert list(frame.iloc[:, 1]) == [10.0, 10.0, 12.0]


def test_rebalanced_curve_single_asset_matches_price_path():
    px = _random_prices(800)
    curve = benchmark.rebalanced_curve(pd.DataFrame({"A": px}), {"A": 1.0})
    assert curve.iloc[0] == 100.0
    assert curve.iloc[-1] == pytest.approx(px.iloc[-1] / px.iloc[0] * 100)


def test_rebalanced_curve_two_assets_never_rebalanced_vs_rebalanced_differ():
    a = _random_prices(800, drift=0.001, seed=3)
    b = _random_prices(800, drift=0.0, seed=4)
    frame = pd.DataFrame({"A": a, "B": b})
    rebalanced = benchmark.rebalanced_curve(frame, {"A": 0.5, "B": 0.5}, months=12)
    buy_hold = benchmark.rebalanced_curve(frame, {"A": 0.5, "B": 0.5}, months=1200)
    assert rebalanced.iloc[-1] != pytest.approx(buy_hold.iloc[-1])
    expected_bh = 100 * (0.5 * a.iloc[-1] / a.iloc[0] + 0.5 * b.iloc[-1] / b.iloc[0])
    assert buy_hold.iloc[-1] == pytest.approx(expected_bh)


def test_rebalanced_curve_rejects_zero_weights():
    with pytest.raises(ValueError):
        benchmark.rebalanced_curve(pd.DataFrame({"A": _random_prices(100)}), {"A": 0.0})


def test_policy_benchmark_debt_only_grows_at_risk_free():
    window = _index(730)
    curve = benchmark.policy_benchmark({"equity": 0, "debt": 100, "gold": 0}, benchmark.Benchmarks(), window)
    years = (window[-1] - window[0]).days / 365.0
    assert curve.iloc[-1] == pytest.approx(100 * 1.06**years, rel=1e-6)


def test_policy_benchmark_missing_gold_leg_redistributes_to_remaining_legs():
    window = _index(730)
    equity = _random_prices(730)
    with_gold_missing = benchmark.policy_benchmark({"equity": 50, "debt": 40, "gold": 10}, benchmark.Benchmarks(equity=equity), window)
    explicit = benchmark.policy_benchmark({"equity": 50, "debt": 40, "gold": 0}, benchmark.Benchmarks(equity=equity), window)
    assert with_gold_missing.iloc[-1] == pytest.approx(explicit.iloc[-1])


def test_intraday_data_spanning_no_days_is_not_annualised():
    index = pd.date_range("2024-01-01", periods=100, freq="min")
    prices = pd.Series(np.linspace(100, 110, 100), index=index)
    assert benchmark.benchmark_relative(prices, prices) is None


def test_a_flat_benchmark_has_no_beta():
    flat = pd.Series(100.0, index=_index(300))
    assert benchmark.benchmark_relative(_random_prices(300), flat) is None


def test_policy_benchmark_needs_enough_shared_days():
    equity = _random_prices(300)
    assert benchmark.policy_benchmark({"equity": 100}, benchmark.Benchmarks(equity=equity), _index(30)) is None
    assert benchmark.policy_benchmark({"equity": 100}, benchmark.Benchmarks(equity=equity.iloc[-30:]), _index(300)) is None


def test_policy_benchmark_without_any_usable_leg_is_absent():
    assert benchmark.policy_benchmark({"equity": 100}, benchmark.Benchmarks(), _index(300)) is None


def test_policy_benchmark_equity_only_follows_the_index():
    equity = _random_prices(300)
    curve = benchmark.policy_benchmark({"equity": 100}, benchmark.Benchmarks(equity=equity), _index(300))
    assert curve.iloc[-1] == pytest.approx(100 * equity.iloc[-1] / equity.iloc[0])


def test_policy_benchmark_blends_the_gold_leg():
    equity, gold = _random_prices(300, seed=1), _random_prices(300, seed=2)
    blended = benchmark.policy_benchmark({"equity": 50, "gold": 50}, benchmark.Benchmarks(equity=equity, gold=gold), _index(300))
    ends = sorted([equity.iloc[-1] / equity.iloc[0], gold.iloc[-1] / gold.iloc[0]])
    assert 100 * ends[0] * 0.95 <= blended.iloc[-1] <= 100 * ends[1] * 1.05


def _debt_fund(seed: int, drift: float = 0.00022, n: int = 400) -> pd.Series:
    return _random_prices(n, drift=drift, vol=0.0008, seed=seed)


def test_policy_benchmark_debt_leg_follows_the_peer_curve_instead_of_a_flat_rate():
    window = _index(400)
    peers = benchmark.peer_median_curve([_debt_fund(i) for i in range(12)])
    curve = benchmark.policy_benchmark({"debt": 100}, benchmark.Benchmarks(debt=peers), window)
    flat = benchmark.policy_benchmark({"debt": 100}, benchmark.Benchmarks(), window)
    assert curve.iloc[-1] != pytest.approx(flat.iloc[-1], rel=1e-3)
    assert curve.iloc[-1] / curve.iloc[0] == pytest.approx(peers.iloc[-1] / peers.iloc[0], rel=1e-2)


def test_peer_median_curve_is_the_median_daily_return_across_funds():
    base = _debt_fund(0)
    peers = [base, base * 1.0, _debt_fund(1, drift=0.0006)]  # the median follows the two identical funds
    curve = benchmark.peer_median_curve(peers, min_peers=3)
    assert curve.iloc[-1] == pytest.approx(100 * base.iloc[-1] / base.iloc[0], rel=1e-6)


def test_peer_median_curve_needs_enough_funds_and_days():
    assert benchmark.peer_median_curve([_debt_fund(i) for i in range(3)], min_peers=10) is None
    short = [_debt_fund(i, n=30) for i in range(12)]
    assert benchmark.peer_median_curve(short) is None


def test_peer_median_curve_tolerates_funds_that_start_later():
    early = [_debt_fund(i, n=400) for i in range(10)]
    late = _debt_fund(99, n=400).iloc[200:]
    curve = benchmark.peer_median_curve([*early, late], min_peers=10)
    assert curve.index[0] <= early[0].index[1]
    assert curve.notna().all()


def _long_series(years: float, seed: int = 3) -> pd.Series:
    n = int(years * 365)
    return _random_prices(n, seed=seed)


def test_select_benchmarks_prefers_the_total_return_proxy_when_it_is_long_enough():
    downloaded = {
        benchmark.EQUITY_BENCHMARK: _long_series(6, 1),
        benchmark.EQUITY_TR_PROXY: _long_series(7, 2),
        benchmark.GOLD_BENCHMARK: _long_series(6, 3),
    }
    chosen = benchmark.select_benchmarks(downloaded, None)
    assert chosen.equity is downloaded[benchmark.EQUITY_TR_PROXY]
    assert chosen.equity_key == benchmark.EQUITY_TR_PROXY
    assert chosen.equity_name == "Nifty 50 (total return)"
    assert chosen.gold is downloaded[benchmark.GOLD_BENCHMARK]
    assert chosen.debt is None and chosen.debt_name == "6% debt accrual"


def test_select_benchmarks_falls_back_to_the_price_index_when_the_proxy_is_short_or_missing():
    price_index = _long_series(6, 1)
    short_proxy = {benchmark.EQUITY_BENCHMARK: price_index, benchmark.EQUITY_TR_PROXY: _long_series(2, 2)}
    for downloaded in (short_proxy, {benchmark.EQUITY_BENCHMARK: price_index}):
        chosen = benchmark.select_benchmarks(downloaded, None)
        assert chosen.equity is price_index
        assert chosen.equity_key == benchmark.EQUITY_BENCHMARK
        assert chosen.equity_name == "Nifty 50 (price index)"


def test_select_benchmarks_names_the_debt_peer_median():
    peers = benchmark.peer_median_curve([_debt_fund(i) for i in range(12)])
    chosen = benchmark.select_benchmarks({}, peers)
    assert chosen.debt is peers and chosen.debt_name == "Median debt fund"
    assert chosen.equity is None and chosen.gold is None
