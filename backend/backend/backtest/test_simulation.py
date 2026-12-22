import numpy as np
import pandas as pd
import pytest

from backend.backtest import simulation


def test_zero_volatility_returns_are_deterministic():
    returns = np.full(60, 0.01)
    result = simulation.simulate(returns, years=5, target_multiple=1.5, seed=1)
    expected = 1.01**60
    assert result.p10_multiple == pytest.approx(expected)
    assert result.p50_multiple == pytest.approx(expected)
    assert result.p90_multiple == pytest.approx(expected)
    assert result.probability_of_target == 1.0
    assert result.probability_of_loss == 0.0


def test_unreachable_target_has_zero_probability():
    result = simulation.simulate(np.full(60, 0.005), years=3, target_multiple=5.0, seed=1)
    assert result.probability_of_target == 0.0


def test_same_seed_same_result_different_seed_differs():
    rng = np.random.default_rng(0)
    returns = rng.normal(0.008, 0.04, 60)
    a = simulation.simulate(returns, 10, 2.0, seed=7)
    b = simulation.simulate(returns, 10, 2.0, seed=7)
    c = simulation.simulate(returns, 10, 2.0, seed=8)
    assert a == b
    assert a != c


def test_longer_horizon_widens_the_distribution():
    rng = np.random.default_rng(0)
    returns = rng.normal(0.008, 0.04, 60)
    short = simulation.simulate(returns, 2, seed=3)
    long = simulation.simulate(returns, 15, seed=3)
    assert (long.p90_multiple - long.p10_multiple) > (short.p90_multiple - short.p10_multiple)


def test_negative_drift_has_high_loss_probability():
    result = simulation.simulate(np.full(60, -0.01), years=2, seed=1)
    assert result.probability_of_loss == 1.0


def test_too_few_observations_returns_none():
    assert simulation.simulate(np.full(10, 0.01), years=5) is None


def test_no_target_leaves_probability_none():
    assert simulation.simulate(np.full(60, 0.01), years=5).probability_of_target is None


def test_seed_from_is_stable_and_distinct():
    assert simulation.seed_from("thread-a") == simulation.seed_from("thread-a")
    assert simulation.seed_from("thread-a") != simulation.seed_from("thread-b")


def test_monthly_returns_from_curve():
    idx = pd.date_range("2022-01-01", periods=90, freq="D")
    curve = pd.Series(np.linspace(100, 130, 90), index=idx)
    r = simulation.monthly_returns(curve)
    assert len(r) == 2  # Jan (base), Feb, Mar -> two returns
    assert (r > 0).all()
