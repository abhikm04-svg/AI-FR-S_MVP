import numpy as np
import pandas as pd
import pytest

from backend.backtest import simulation as sim

INDEX = pd.bdate_range("2021-01-01", periods=261 * 4)


def _curve(drift=0.10, vol=0.12, seed=0):
    rng = np.random.default_rng(seed)
    daily = rng.normal(drift / 261, vol / np.sqrt(261), len(INDEX))
    return pd.Series(100 * np.cumprod(1 + daily), index=INDEX)


def test_a_strong_window_is_capped_at_the_long_run_assumption():
    bull = _curve(drift=0.30, vol=0.10)
    raw = sim.goal_outcome(bull, 25, "t", target_return_pct=12)
    capped = sim.goal_outcome(bull, 25, "t", target_return_pct=12, return_ceiling_pct=10)

    assert raw.probability_of_target > 0.99 and raw.assumed_return_pct == raw.history_return_pct
    assert capped.history_return_pct == raw.history_return_pct > 20
    assert capped.assumed_return_pct == 10
    assert capped.probability_of_target < 0.5
    assert 0.6 * 1.1**25 < capped.p50_multiple < 1.4 * 1.1**25


def test_capping_keeps_the_month_to_month_swings():
    returns = sim.monthly_returns(_curve(drift=0.30))
    capped = sim.cap_annual_return(returns, 10)
    assert np.std(np.log1p(capped)) == pytest.approx(np.std(np.log1p(returns)))
    assert sim.annual_return_pct(capped) == pytest.approx(10)


def test_a_weak_window_is_never_lifted_to_the_assumption():
    weak = _curve(drift=0.02)
    assert sim.goal_outcome(weak, 10, "t", return_ceiling_pct=11) == sim.goal_outcome(weak, 10, "t")


def test_no_history_gives_no_outcome_even_with_a_ceiling():
    assert sim.goal_outcome(_curve().iloc[:1], 10, "t", return_ceiling_pct=10) is None


def test_same_seed_text_gives_identical_outcome():
    a = sim.goal_outcome(_curve(), 10, "thread-1", target_return_pct=12)
    b = sim.goal_outcome(_curve(), 10, "thread-1", target_return_pct=12)
    assert a == b


def test_different_seed_text_changes_the_paths():
    a = sim.goal_outcome(_curve(), 10, "thread-1", target_return_pct=12)
    b = sim.goal_outcome(_curve(), 10, "thread-2", target_return_pct=12)
    assert a.p50_multiple != b.p50_multiple


def test_rupee_target_uses_capital_and_reports_rupee_values():
    outcome = sim.goal_outcome(_curve(), 8, "t", capital=500000, target_amount=1000000)
    assert outcome.target_inr == 1000000
    assert outcome.start_value_inr == 500000
    assert outcome.p50_inr == pytest.approx(500000 * outcome.p50_multiple, rel=1e-3)
    assert "1,000,000" in outcome.target_description
    assert 0.0 <= outcome.probability_of_target <= 1.0


def test_target_return_compounds_over_the_horizon():
    outcome = sim.goal_outcome(_curve(), 5, "t", capital=100000, target_return_pct=10)
    assert outcome.target_inr == pytest.approx(100000 * 1.1**5, abs=1)
    assert "10% a year for 5 years" in outcome.target_description


def test_without_capital_only_multiples_are_reported():
    outcome = sim.goal_outcome(_curve(), 5, "t", target_return_pct=10)
    assert outcome.p50_inr is None and outcome.target_inr is None
    assert outcome.p10_multiple <= outcome.p50_multiple <= outcome.p90_multiple


def test_no_target_still_reports_the_range_of_outcomes():
    outcome = sim.goal_outcome(_curve(), 5, "t")
    assert outcome.probability_of_target is None
    assert "No target" in outcome.target_description


def test_amount_without_capital_falls_back_to_the_return_target():
    outcome = sim.goal_outcome(_curve(), 5, "t", target_amount=1000000, target_return_pct=12)
    assert "12% a year" in outcome.target_description


def test_higher_target_is_less_likely():
    easy = sim.goal_outcome(_curve(), 10, "t", target_return_pct=5)
    hard = sim.goal_outcome(_curve(), 10, "t", target_return_pct=25)
    assert hard.probability_of_target < easy.probability_of_target


def test_too_little_history_returns_none():
    assert sim.goal_outcome(_curve().iloc[:200], 10, "t", target_return_pct=10) is None


def test_horizon_is_capped():
    outcome = sim.goal_outcome(_curve(), 100, "t")
    assert outcome.horizon_years == sim.MAX_HORIZON_YEARS


def test_capital_without_any_target_reports_rupees_but_no_target():
    outcome = sim.goal_outcome(_curve(), 5, "t", capital=100000)
    assert outcome.p50_inr and outcome.target_inr is None
