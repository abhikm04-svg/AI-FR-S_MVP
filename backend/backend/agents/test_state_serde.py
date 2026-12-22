import importlib

from langgraph.checkpoint.serde.jsonplus import JsonPlusSerializer

from backend.data.models import AssetMetrics, UserPrefs


def test_every_model_in_graph_state_survives_the_checkpoint_serializer(
    monkeypatch, assessment, portfolio, backtest_summary
):
    monkeypatch.setenv("GEMINI_API_KEY", "test-key")
    main = importlib.import_module("backend.api.main")
    serde = JsonPlusSerializer(allowed_msgpack_modules=main._ALLOWED_MSGPACK_MODULES)

    metric = AssetMetrics(
        ticker="A", name="A Fund", last_price_inr=1, return_1y_pct=1, volatility_pct=1,
        sharpe_ratio=1, trend="Bullish", goal_score=70,
    )
    prefs = UserPrefs(
        instruments=["Stocks"], risk=("Conservative", "Moderate"), target_return="12", horizon="2 years",
        goal="Buying a home", goal_type="home_purchase", horizon_years=2,
    )
    state = {
        "user_prefs": prefs, "analyzed_metrics": [metric], "goal_assessment": assessment,
        "portfolio": portfolio, "backtest": backtest_summary,
    }

    restored = serde.loads_typed(serde.dumps_typed(state))

    assert restored == state
