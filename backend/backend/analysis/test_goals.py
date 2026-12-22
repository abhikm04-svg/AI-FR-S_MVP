from dataclasses import replace

import pytest

from backend.analysis import goals
from backend.data.models import UserPrefs


@pytest.mark.parametrize("label,years", [("Long Term (5+ yrs)", 7.0), ("about 12 years", 12.0), ("someday", 5.0), ("", 5.0)])
def test_old_free_text_horizons_still_resolve(label, years):
    assert goals.legacy_horizon_years(label) == years


def test_old_sessions_without_goal_fields_are_inferred_from_their_text():
    prefs = UserPrefs(
        instruments=["Stocks"], risk="Moderate", target_return="12",
        horizon="Short Term (<1 yr)", goal="buy a flat", goal_type=None, horizon_years=None,
    )
    resolved = goals.resolve_goal(prefs)
    assert resolved.profile.key == "home_purchase"
    assert resolved.horizon_years == 1.0


def test_a_horizon_past_the_last_row_uses_the_last_row():
    assert goals._lookup(((1, "a"), (2, "b")), 9) == "b"


def test_a_profile_without_a_glide_keeps_its_full_tilt():
    profile = replace(goals.GOAL_PROFILES["retirement"], defensive_until=5, growth_by=5, max_tilt=0.7)
    assert goals.growth_tilt(profile, 1) == 0.7


@pytest.mark.parametrize("text,value", [("12", 12.0), ("30+", 30.0), (None, None), ("", None), ("lots", None)])
def test_target_return_choice_becomes_a_number(text, value):
    assert goals.target_return_pct(text) == value


@pytest.mark.parametrize("key", sorted(goals.GOAL_PROFILES))
@pytest.mark.parametrize("years", [0.5, 3, 4, 6, 8, 12, 20, 40])
def test_every_goal_defines_a_complete_rule_at_every_horizon(key, years):
    profile = goals.GOAL_PROFILES[key]
    assert sum(goals.ideal_mix(profile, years).values()) == pytest.approx(100)
    assert sum(goals.score_weights(profile, years).values()) == pytest.approx(1, abs=0.001)
    assert goals.volatility_cap_pct(profile, years) > 0
    assert goals.drawdown_limit_pct(profile, years) < 0


@pytest.mark.parametrize(
    "key,years,expected",
    [
        ("retirement", 25, 5.0),
        ("retirement", 7.5, 5.0),
        ("retirement", 7.0, 3.0),  # seven years is still the shorter-horizon rule
        ("retirement", 2, 3.0),
        ("home_purchase", 12, 5.0),
        ("emergency_fund", 30, 1.0),  # liquid funds need no long record however long the horizon
        ("emergency_fund", 1, 1.0),
    ],
)
def test_a_goal_decades_away_needs_a_longer_record_than_one_a_few_years_away(key, years, expected):
    assert goals.min_history_years(goals.GOAL_PROFILES[key], years) == expected


def test_a_long_horizon_never_lowers_the_profiles_own_minimum():
    profile = replace(goals.GOAL_PROFILES["retirement"], min_history_years=6.0, long_horizon_min_history_years=5.0)
    assert goals.min_history_years(profile, 25) == 6.0
