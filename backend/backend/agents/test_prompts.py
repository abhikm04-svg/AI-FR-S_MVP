from backend.agents.prompts import build_fallback_report, build_report_prompt
from backend.data.models import AssetMetrics, UserPrefs


def _metric(ticker: str, goal_score: float) -> AssetMetrics:
    return AssetMetrics(
        ticker=ticker,
        name=f"{ticker} Fund",
        last_price_inr=100.0,
        return_1y_pct=12.0,
        volatility_pct=15.0,
        sharpe_ratio=1.0,
        trend="Bullish",
        goal_score=goal_score,
    )


def _prefs() -> UserPrefs:
    return UserPrefs(
        instruments=["Stocks"],
        risk="Moderate",
        target_return="12",
        horizon="Short Term (1-3 yrs)",
        goal="Wealth Creation",
        goal_type="home_purchase",
        horizon_years=2,
        capital=1000000,
        target_amount=1100000,
    )


def test_prompt_includes_top_5_in_json_context_but_no_ranked_picks_section(assessment, portfolio, backtest_summary):
    # The UI renders its own deterministic per-category "Top Recommendations"
    # grid from the quantitative data -- the prompt must not also ask the LLM
    # for a ranked picks list, which could disagree with it.
    metrics = [_metric(t, s) for t, s in [("A", 90), ("B", 80), ("C", 70), ("D", 60), ("E", 50), ("F", 40)]]
    prompt = build_report_prompt(metrics, _prefs(), assessment, portfolio, backtest_summary)
    assert '"A Fund"' in prompt
    assert '"E Fund"' in prompt
    assert '"F Fund"' not in prompt  # 6th asset excluded, only top 5 passed
    assert "Top 3 Recommendations" not in prompt
    assert "# **Top" not in prompt


def test_prompt_carries_the_goal_not_the_stale_legacy_text(assessment, portfolio, backtest_summary):
    prompt = build_report_prompt([_metric("A", 90)], _prefs(), assessment, portfolio, backtest_summary)
    assert "Moderate Investor" in prompt
    assert "Goal: Buying a home" in prompt
    assert "2 years" in prompt
    assert "Goal: Wealth Creation" not in prompt


def test_prompt_feeds_the_model_the_goal_portfolio_and_backtest_facts(assessment, portfolio, backtest_summary):
    prompt = build_report_prompt([_metric("A", 90)], _prefs(), assessment, portfolio, backtest_summary)
    assert "Liquid Fund" in prompt and '"weight_pct": 90' in prompt
    assert "Volatility limit 10% per holding" in prompt
    assert "goal tightened your risk band" in prompt
    assert '"probability_of_target": 0.62' in prompt
    assert "Survivorship bias" in prompt
    assert '"curve"' not in prompt  # the chart series is for the UI, not the model


def test_prompt_forbids_invented_numbers(assessment, portfolio, backtest_summary):
    prompt = build_report_prompt([_metric("A", 90)], _prefs(), assessment, portfolio, backtest_summary)
    assert "Never invent" in prompt


def test_fallback_report_restates_the_analysis_and_says_it_is_not_ai_commentary(
    assessment, portfolio, backtest_summary
):
    report = build_fallback_report(_prefs(), assessment, portfolio, backtest_summary)
    assert "commentary was unavailable" in report
    assert "Liquid Fund: 90%" in report
    assert "7.4% a year" in report
    assert "62%" in report
    assert "Survivorship bias" in report
    assert "Disclaimer" in report


def test_fallback_report_omits_a_goal_chance_it_does_not_have(assessment, portfolio, backtest_summary):
    backtest_summary.goal_outcome = None
    report = build_fallback_report(_prefs(), assessment, portfolio, backtest_summary)
    assert "Simulated chance" not in report
    assert "Risk Factors" in report


def test_prompt_asks_for_the_out_of_sample_figures_and_the_fact_sheet_carries_them(
    assessment, portfolio, backtest_summary
):
    prompt = build_report_prompt([_metric("A", 90)], _prefs(), assessment, portfolio, backtest_summary)
    assert "out_of_sample" in prompt and "periods_beating_benchmark" in prompt


def test_fallback_report_gives_the_out_of_sample_result_against_its_benchmark(
    assessment, portfolio, backtest_summary
):
    report = build_fallback_report(_prefs(), assessment, portfolio, backtest_summary)
    assert "4 past years" in report and "6.8% a year against 6.1%" in report
    assert "beat the benchmark in 3 of them" in report


def test_fallback_report_without_an_out_of_sample_benchmark_or_result(assessment, portfolio, backtest_summary):
    backtest_summary.out_of_sample.benchmark = None
    report = build_fallback_report(_prefs(), assessment, portfolio, backtest_summary)
    assert "it returned 6.8% a year." in report and "beat the benchmark" not in report
    backtest_summary.out_of_sample = None
    assert "past years" not in build_fallback_report(_prefs(), assessment, portfolio, backtest_summary)
