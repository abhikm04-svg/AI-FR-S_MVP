import pandas as pd
import pytest

from backend.analysis import goals, scoring
from backend.analysis.goals import DEBT, EQUITY, GOLD
from backend.data.models import AssetMetrics, UserPrefs


def _asset(
    ticker,
    asset_class=EQUITY,
    vol=15.0,
    dd=-15.0,
    cagr=12.0,
    sortino=1.0,
    sharpe=0.8,
    calmar=0.7,
    pos=75.0,
    worst=-10.0,
    history=5.0,
) -> AssetMetrics:
    return AssetMetrics(
        ticker=ticker,
        name=ticker,
        last_price_inr=100.0,
        return_1y_pct=cagr,
        volatility_pct=vol,
        sharpe_ratio=sharpe,
        trend="Bullish",
        instrument_type="Mutual Funds/ETFs",
        asset_class=asset_class,
        history_years=history,
        cagr_pct=cagr,
        sharpe_hist=sharpe,
        sortino_ratio=sortino,
        calmar_ratio=calmar,
        max_drawdown_pct=dd,
        vol_hist_pct=vol,
        rolling_1y_positive_pct=pos,
        worst_rolling_1y_pct=worst,
    )


def _universe(with_gold=True) -> list[AssetMetrics]:
    assets = [
        _asset("GROWTH_HI", EQUITY, vol=25, dd=-30, cagr=25, sortino=1.4, sharpe=1.0, calmar=0.8, pos=80, worst=-20),
        _asset("GROWTH_MID", EQUITY, vol=18, dd=-22, cagr=18, sortino=1.2, sharpe=0.9, calmar=0.8, pos=78, worst=-12),
        _asset("STEADY_EQ", EQUITY, vol=9, dd=-8, cagr=11, sortino=1.5, sharpe=0.7, calmar=1.4, pos=90, worst=-2),
        _asset("DEBT_A", DEBT, vol=1.5, dd=-1, cagr=7.2, sortino=3.0, sharpe=0.9, calmar=7.0, pos=100, worst=5),
        _asset("DEBT_B", DEBT, vol=2.5, dd=-2, cagr=7.8, sortino=2.4, sharpe=1.1, calmar=3.9, pos=98, worst=3),
    ]
    if with_gold:
        assets.append(
            _asset("GOLD_A", GOLD, vol=14, dd=-13, cagr=13, sortino=1.6, sharpe=0.8, calmar=1.0, pos=85, worst=-4)
        )
    return assets


def _resolved(goal_type, years):
    prefs = UserPrefs(
        instruments=["Mutual Funds/ETFs"],
        risk="Aggressive",
        target_return="12",
        horizon="x",
        goal="g",
        goal_type=goal_type,
        horizon_years=years,
    )
    return goals.resolve_goal(prefs)


ALL = ["Stocks", "Mutual Funds/ETFs", "Gold/Commodities"]


def test_same_universe_different_goal_gives_different_picks_and_mix():
    home = scoring.screen_for_goal(_universe(), _resolved("home_purchase", 2), 30.0, ALL)
    retire = scoring.screen_for_goal(_universe(), _resolved("retirement", 25), 30.0, ALL)

    assert home.assessment.target_mix != retire.assessment.target_mix
    assert retire.assessment.target_mix[EQUITY] > home.assessment.target_mix.get(EQUITY, 0)
    assert home.assessment.target_mix[DEBT] > 70

    home_tickers = {m.ticker for m in home.eligible}
    retire_tickers = {m.ticker for m in retire.eligible}
    assert "GROWTH_HI" not in home_tickers  # too volatile / too deep a drawdown for a 2-year deadline
    assert "GROWTH_HI" in retire_tickers

    def top_equity(result):
        return next(m.ticker for m in result.eligible if m.asset_class == EQUITY)

    assert top_equity(home) == "STEADY_EQ"
    assert top_equity(retire) == "GROWTH_HI"


def test_goal_only_tightens_the_users_risk_band():
    for profile in goals.GOAL_PROFILES.values():
        for years in (0.5, 2, 4, 8, 14, 30):
            goal_cap = goals.volatility_cap_pct(profile, years)
            for user_cap in (5.0, 10.0, 20.0, 40.0, 1000.0):
                effective = scoring.effective_volatility_cap(user_cap, goal_cap)
                assert effective <= user_cap
                assert effective <= goal_cap


def test_user_band_stricter_than_goal_is_respected():
    result = scoring.screen_for_goal(_universe(), _resolved("retirement", 25), 10.0, ALL)
    assert result.assessment.effective_max_volatility_pct == 10.0
    assert all(max(m.volatility_pct, m.vol_hist_pct) <= 10.0 for m in result.eligible)


def test_goal_tightening_surfaces_a_warning():
    result = scoring.screen_for_goal(_universe(), _resolved("home_purchase", 2), 30.0, ALL)
    assert any("tightened your risk band" in w for w in result.assessment.warnings)


def test_unfilled_asset_class_weight_moves_to_the_others():
    # Gold is too volatile for a 2-year home goal (14% > 10%), so its share moves.
    result = scoring.screen_for_goal(_universe(), _resolved("home_purchase", 2), 30.0, ALL)
    assert GOLD not in result.assessment.target_mix
    assert sum(result.assessment.target_mix.values()) == pytest.approx(100.0, abs=0.1)


def test_a_material_class_with_no_eligible_asset_is_warned():
    result = scoring.screen_for_goal(_universe(with_gold=False), _resolved("retirement", 25), 30.0, ALL)
    assert GOLD not in result.assessment.target_mix
    assert sum(result.assessment.target_mix.values()) == pytest.approx(100.0, abs=0.1)
    assert any("gold" in w.lower() for w in result.assessment.warnings)


def test_instrument_selection_that_cannot_hold_debt_is_called_out():
    stocks_only = [m for m in _universe() if m.asset_class == EQUITY]
    result = scoring.screen_for_goal(stocks_only, _resolved("home_purchase", 2), 30.0, ["Stocks"])
    assert any("cannot hold debt" in w for w in result.assessment.warnings)


def test_nothing_eligible_gives_empty_result_and_actionable_message():
    result = scoring.screen_for_goal(
        [_asset("WILD", vol=60, dd=-70)], _resolved("home_purchase", 2), 30.0, ALL
    )
    assert result.eligible == []
    assert result.assessment.target_mix == {}
    message = scoring.no_match_message(result.assessment)
    assert "home" in message.lower()
    assert "Mutual Funds/ETFs" in message


def test_insufficient_history_is_excluded_and_counted():
    young = _asset("YOUNG", history=1.2)
    result = scoring.screen_for_goal([young, _asset("OLD")], _resolved("wealth_creation", 10), 30.0, ALL)
    assert [m.ticker for m in result.eligible] == ["OLD"]
    assert any("too little history" in c for c in result.assessment.constraints)


def test_asset_with_no_full_history_metrics_is_excluded():
    legacy = AssetMetrics(
        ticker="LEGACY", name="L", last_price_inr=1, return_1y_pct=1, volatility_pct=5,
        sharpe_ratio=1, trend="Bullish",
    )
    result = scoring.screen_for_goal([legacy], _resolved("wealth_creation", 10), 30.0, ALL)
    assert result.eligible == []


def test_scores_are_ranked_within_asset_class_not_across():
    # Each asset is the best (only) one in its class, so both score 100 even
    # though a 7% debt CAGR would lose to a 20% equity CAGR on raw return.
    result = scoring.screen_for_goal(
        [_asset("EQ", EQUITY, cagr=20), _asset("DB", DEBT, vol=2, dd=-1, cagr=7)],
        _resolved("wealth_creation", 10), 30.0, ALL,
    )
    scores = {m.ticker: m.goal_score for m in result.eligible}
    assert scores["EQ"] == scores["DB"] == 100.0


def test_score_frame_renormalises_over_missing_metrics():
    frame = pd.DataFrame(
        {"cagr_pct": [10.0, 20.0, 30.0], "worst_rolling_1y_pct": [float("nan")] * 3},
        index=["a", "b", "c"],
    )
    groups = pd.Series(["x", "x", "x"], index=frame.index)
    score = scoring.score_frame(frame, {"cagr_pct": 0.5, "worst_rolling_1y_pct": 0.5}, groups)
    assert score["c"] == pytest.approx(100.0)
    assert score["a"] == pytest.approx(100 / 3)


def test_score_direction_lower_volatility_scores_higher():
    frame = pd.DataFrame({"vol_hist_pct": [5.0, 15.0, 30.0]}, index=["lo", "mid", "hi"])
    groups = pd.Series(["x"] * 3, index=frame.index)
    score = scoring.score_frame(frame, {"vol_hist_pct": 1.0}, groups)
    assert score["lo"] > score["mid"] > score["hi"]


def test_defensive_weights_for_short_horizon_growth_weights_for_long():
    short = goals.score_weights(goals.GOAL_PROFILES["home_purchase"], 2)
    long_ = goals.score_weights(goals.GOAL_PROFILES["retirement"], 30)
    assert short["max_drawdown_pct"] > long_["max_drawdown_pct"]
    assert long_["cagr_pct"] > short["cagr_pct"]
    assert sum(short.values()) == pytest.approx(1.0, abs=0.01)
    assert sum(long_.values()) == pytest.approx(1.0, abs=0.01)


def test_emergency_fund_is_all_debt_regardless_of_horizon():
    for years in (1, 5, 30):
        assert goals.ideal_mix(goals.GOAL_PROFILES["emergency_fund"], years) == {
            EQUITY: 0.0, DEBT: 100.0, GOLD: 0.0,
        }


def test_every_glidepath_row_sums_to_100():
    for profile in goals.GOAL_PROFILES.values():
        for _, mix in profile.glidepath:
            assert sum(mix) == 100


def test_equity_share_never_falls_as_horizon_lengthens():
    for profile in goals.GOAL_PROFILES.values():
        shares = [goals.ideal_mix(profile, y)[EQUITY] for y in (1, 2, 4, 6, 9, 12, 20, 40)]
        assert shares == sorted(shares)


@pytest.mark.parametrize(
    "text,expected",
    [
        ("Saving for my retirement", "retirement"),
        ("Buy a house", "home_purchase"),
        ("daughter's college fund", "child_education"),
        ("emergency corpus", "emergency_fund"),
        ("monthly income", "regular_income"),
        ("Wealth Creation", "wealth_creation"),
        ("", "wealth_creation"),
    ],
)
def test_free_text_goal_classification(text, expected):
    assert goals.classify_goal_text(text) == expected


def test_legacy_session_without_goal_fields_resolves():
    prefs = UserPrefs(
        instruments=["Stocks"], risk="Moderate", target_return="12",
        horizon="Medium Term (3-5 yrs)", goal="Buy a flat",
    )
    resolved = goals.resolve_goal(prefs)
    assert resolved.profile.key == "home_purchase"
    assert resolved.horizon_years == 4.0


def test_explicit_goal_fields_override_free_text():
    prefs = UserPrefs(
        instruments=["Stocks"], risk="Moderate", target_return="12", horizon="Long Term (5+ yrs)",
        goal="Buy a flat", goal_type="retirement", horizon_years=22,
    )
    resolved = goals.resolve_goal(prefs)
    assert resolved.profile.key == "retirement"
    assert resolved.horizon_years == 22


@pytest.mark.parametrize(
    "ticker,name,itype,category,expected",
    [
        ("RELIANCE.NS", "Reliance", "Stocks", None, EQUITY),
        ("GOLDBEES.NS", "GOLDBEES (ETF)", "Mutual Funds/ETFs", None, GOLD),
        ("LIQUIDBEES.NS", "LIQUIDBEES (ETF)", "Mutual Funds/ETFs", None, DEBT),
        ("NIFTYBEES.NS", "NIFTYBEES (ETF)", "Mutual Funds/ETFs", None, EQUITY),
        ("100001", "XYZ Liquid Fund - Direct Plan - Growth Option", "Mutual Funds/ETFs", None, DEBT),
        ("100002", "ABC Flexi Cap Fund", "Mutual Funds/ETFs", "Equity Schemes - Flexi Cap Fund", EQUITY),
        ("100003", "ABC Fund", "Mutual Funds/ETFs", "Income/Debt Oriented Schemes - Liquid Fund", DEBT),
        ("100004", "ABC Fund", "Mutual Funds/ETFs", "Hybrid Scheme - Arbitrage Fund", DEBT),
        ("100005", "Goldman Sachs Nifty Fund", "Mutual Funds/ETFs", None, EQUITY),
        ("100006", "ABC Gold ETF FoF", "Mutual Funds/ETFs", None, GOLD),
        ("SILVERBEES.NS", "SILVERBEES (ETF)", "Gold/Commodities", None, GOLD),
    ],
)
def test_asset_class_classification(ticker, name, itype, category, expected):
    assert scoring.classify_asset(ticker, name, itype, category) == expected


@pytest.mark.parametrize("category", ["Other Scheme - Gold ETF", "FoF - Silver", "Commodities Fund"])
def test_commodity_categories_are_gold(category):
    assert scoring.classify_asset("100", "Some Fund", "Mutual Funds/ETFs", category) == GOLD


# Real AMFI names and categories that used to be counted as equity.
@pytest.mark.parametrize(
    "name,category,expected",
    [
        ("Nippon India Interval Fund-Quarterly Interval Fund Serie-II", "Income", DEBT),
        ("Kotak FMP Series 304", "Income", DEBT),
        ("UTI Nifty 10 yr Benchmark G-Sec ETF", "Exchange Traded Funds (ETFs) - Debt ETF", DEBT),
        ("HDFC Nifty G-Sec Jun 2036 Index Fund", "Other Scheme - Index Funds", DEBT),
        ("SBI Nifty G-sec Jul 2031 Index Fund", "Other Scheme - Index Funds", DEBT),
        ("Nippon India CRISIL - IBX AAA Financial Services - Dec 2026 Index Fund", "Other Scheme - Index Funds", DEBT),
        ("Motilal Oswal 5 Year G-Sec Fund of Fund", "Other Scheme - FoF Domestic", DEBT),
        ("ABC Index Fund", "Index Funds - Debt Funds", DEBT),
        ("DSP World Gold Mining Overseas Equity Omni FoF", "Other Scheme - FoF Overseas", EQUITY),
        ("HDFC Nifty 50 Index Fund", "Other Scheme - Index Funds", EQUITY),
    ],
)
def test_real_fund_names_land_in_the_right_class(name, category, expected):
    assert scoring.classify_asset("100", name, "Mutual Funds/ETFs", category) == expected


@pytest.mark.parametrize(
    "symbol,expected",
    [
        ("EBBETF0430", DEBT),
        ("BBETF0432", DEBT),
        ("CASHIETF", DEBT),
        ("BIRLALIQID", DEBT),
        ("GROWWLIQID", DEBT),
        ("SBILIQETF", DEBT),
        ("LIQGRWBEES", DEBT),
        ("LICNETFGSC", DEBT),
        ("TATSILV", GOLD),
        ("GROWWSLVR", GOLD),
        ("BBNPNBETF", EQUITY),
        ("JUNIORBEES", EQUITY),
    ],
)
def test_abbreviated_etf_symbols(symbol, expected):
    assert scoring.classify_asset(f"{symbol}.NS", f"{symbol} (ETF)", "Mutual Funds/ETFs") == expected


@pytest.mark.parametrize(
    "name,category",
    [
        # cannot be bought on demand
        ("Nippon India Fixed Maturity Plan - XLV - Series 5", "Income"),
        ("Nippon India Interval Fund-Quarterly Interval Fund Serie-II", "Income"),
        ("Aditya Birla Sun Life Fixed Maturity Plan -Series VD (93 Days)", "Income/Debt Oriented Schemes - Fixed Term Plan"),
        ("UTI Annual Interval Fund - I", "Income/Debt Oriented Schemes - Other Debt Scheme"),
        ("SBI Capital Protection Oriented Fund", None),
        ("BANK OF INDIA MID CAP TAX FUND SERIES 1", "ELSS"),
        # already a mix of asset classes
        ("DSP Multi Asset Allocation Fund", "Hybrid Schemes - Multi Asset Allocation Fund"),
        ("ABC Fund", "Hybrid Scheme - Equity Savings"),
        ("ABC Fund", "Hybrid Scheme - Dynamic Asset Allocation or Balanced Advantage"),
        ("Nippon India Multi - Asset Omni FoF", "Fund of Funds Scheme (Domestic) - Fund of Funds Scheme (Domestic)"),
        ("Franklin India Dynamic Asset Allocation Active Fund of Funds", "Other Scheme - FoF Domestic"),
        ("HYBRIDETF (ETF)", None),
        ("Zerodha CASE Nifty LargeMidcap250 Plus 8-13 Yr G-Sec 70:30 Index Fund", "Index Funds - Hybrid Fund"),
        ("Edelweiss Nifty LargeMidcap250 Plus 8-13yr G-Sec 70:30 Index Fund", "Other Scheme - Index Funds"),
        ("Mirae Asset Life Cycle Fund 2056", "Life Cycle Funds - Life Cycle Fund with Maturity of 30 Years"),
        # lock-in and a mix set by the plan
        ("HDFC Retirement Fund - Equity Plan", "Solution Oriented Schemes ** - Retirement Fund"),
        ("Tata Childrens Fund", "Solution Oriented Scheme - Children’s Fund"),
        ("Axis Children's Fund", None),
    ],
)
def test_funds_that_do_not_belong_in_a_goal_portfolio(name, category):
    assert not scoring.is_investable_fund(name, category, horizon_years=25)


@pytest.mark.parametrize(
    "name,category",
    [
        ("HDFC Nifty 50 Index Fund", "Other Scheme - Index Funds"),
        ("ICICI Prudential Arbitrage Fund", "Hybrid Scheme - Arbitrage Fund"),
        ("ABC Fund", "Hybrid Schemes - Conservative Hybrid Fund"),
        ("Axis Income Plus Arbitrage Omni FOF", "Other Scheme - FoF Domestic"),
        ("DSP Nifty SDL Plus G-Sec Jun 2028 30:70 Index Fund", "Other Scheme - Index Funds"),
        ("Tata BSE Multicap Consumption 50:30:20 Index Fund", "Other Scheme - Index Funds"),
        ("NIFTYBEES (ETF)", None),
    ],
)
def test_open_ended_single_class_funds_are_kept(name, category):
    assert scoring.is_investable_fund(name, category, horizon_years=2)


@pytest.mark.parametrize(
    "name,category",
    [("Quant ELSS Tax Saver Fund", "Equity Schemes - ELSS- Tax Saver Fund"), ("ABC Tax Saver Fund", None)],
)
def test_tax_saving_funds_are_kept_only_when_the_goal_outlasts_the_lock_in(name, category):
    assert not scoring.is_investable_fund(name, category, horizon_years=2)
    assert scoring.is_investable_fund(name, category, horizon_years=3)


def test_the_fund_rule_is_disclosed_only_when_funds_are_screened():
    with_funds = scoring.screen_for_goal(_universe(), _resolved("retirement", 20), 30.0, ALL)
    stocks_only = scoring.screen_for_goal(_universe(), _resolved("retirement", 20), 30.0, ["Stocks"])
    assert scoring.FUND_RULE in with_funds.assessment.constraints
    assert scoring.FUND_RULE not in stocks_only.assessment.constraints


def test_weights_for_unknown_or_unused_metrics_are_ignored():
    frame = pd.DataFrame({"cagr_pct": [1.0, 2.0]}, index=["A", "B"])
    groups = pd.Series(EQUITY, index=frame.index)
    score = scoring.score_frame(frame, {"cagr_pct": 1.0, "sharpe_ratio_missing": 0.5, "max_drawdown_pct": 0.0}, groups)
    assert score.to_dict() == {"A": 50.0, "B": 100.0}


def test_a_deep_fall_is_rejected_and_named_in_the_constraints():
    crashed = _asset("CRASHED", EQUITY, vol=5, dd=-60)
    result = scoring.screen_for_goal([*_universe(), crashed], _resolved("home_purchase", 2), 30.0, ALL)
    assert "CRASHED" not in {m.ticker for m in result.eligible}
    assert any("deeper drawdowns" in c for c in result.assessment.constraints)


def test_unwanted_classes_share_the_weight_when_nothing_wanted_is_available():
    assert scoring.adjust_mix({EQUITY: 0, DEBT: 100}, {EQUITY, GOLD}) == {EQUITY: 50.0, GOLD: 50.0}


@pytest.mark.parametrize(
    "symbol",
    ["BANKBEES", "PSUBNKBEES", "HEALTHIETF", "PHARMABEES", "ITBEES", "IT", "ITETF", "SBIIT", "CPSEETF",
     "AUTOBEES", "INFRABEES", "CONSUMBEES", "FMCGIETF", "METALIETF", "ENERGY", "MAKEINDIA"],
)
def test_sector_and_theme_etfs_are_recognised_by_their_nse_symbol(symbol):
    assert scoring.is_thematic_fund(f"{symbol}.NS", None)


@pytest.mark.parametrize(
    "symbol",
    ["NIFTYBEES", "JUNIORBEES", "MID150BEES", "QUALITY30", "MOM100", "GOLDBEES", "LIQUIDBEES", "HDFCSENSEX",
     "SILVERBEES", "NEXT50", "ITC"],
)
def test_broad_market_and_commodity_etfs_are_not_sector_funds(symbol):
    assert not scoring.is_thematic_fund(f"{symbol}.NS", None)


@pytest.mark.parametrize(
    "category,expected",
    [
        ("Equity Scheme - Sectoral/ Thematic", True),
        ("Equity Scheme - Thematic", True),
        ("Equity Scheme - Flexi Cap Fund", False),
        ("Equity Scheme - Large Cap Fund", False),
        ("Debt Scheme - Liquid Fund", False),
        (None, False),
    ],
)
def test_mutual_funds_are_thematic_by_their_amfi_category(category, expected):
    assert scoring.is_thematic_fund("119551", category) is expected
