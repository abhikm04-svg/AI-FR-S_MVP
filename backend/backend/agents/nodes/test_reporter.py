from types import SimpleNamespace

import pytest

from backend.agents.nodes import reporter as reporter_module
from backend.agents.nodes.reporter import reporter_node
from backend.data.models import AssetMetrics, UserPrefs


class SdkError(Exception):
    """Stands in for google.genai's ClientError, which carries the HTTP status."""

    def __init__(self, code: int):
        super().__init__(f"{code} error")
        self.code = code


def wrapped(code: int, message: str = "Error calling model") -> Exception:
    """How langchain raises it: its own error, caused by the SDK's."""
    error = RuntimeError(message)
    error.__cause__ = SdkError(code)
    return error


class FakeLLM:
    def __init__(self, failures: int = 0, hang: bool = False, error: Exception | None = None):
        self.failures = failures
        self.hang = hang
        self.error = error
        self.calls = 0

    async def ainvoke(self, prompt):
        import asyncio

        self.calls += 1
        if self.hang:
            await asyncio.sleep(10)
        if self.error is not None:
            raise self.error
        if self.calls <= self.failures:
            raise RuntimeError("503 unavailable")
        return SimpleNamespace(content="THE THESIS")


@pytest.fixture(autouse=True)
def fast_retries(monkeypatch):
    monkeypatch.setattr(reporter_module._generate.retry, "wait", lambda *a, **k: 0)


def _state(assessment, portfolio, backtest_summary):
    metric = AssetMetrics(
        ticker="A", name="A Fund", last_price_inr=1, return_1y_pct=1, volatility_pct=1,
        sharpe_ratio=1, trend="Bullish",
    )
    prefs = UserPrefs(instruments=["Stocks"], risk="Moderate", target_return="12", horizon="x", goal="y")
    return {
        "analyzed_metrics": [metric], "user_prefs": prefs, "goal_assessment": assessment,
        "portfolio": portfolio, "backtest": backtest_summary,
    }


async def test_report_is_the_llm_text_on_success(assessment, portfolio, backtest_summary):
    llm = FakeLLM()
    result = await reporter_node(llm)(_state(assessment, portfolio, backtest_summary))
    assert result == {"final_thesis": "THE THESIS", "status": "done"}
    assert llm.calls == 1


async def test_transient_llm_failures_are_retried(assessment, portfolio, backtest_summary):
    llm = FakeLLM(failures=2)
    result = await reporter_node(llm)(_state(assessment, portfolio, backtest_summary))
    assert result["final_thesis"] == "THE THESIS"
    assert llm.calls == 3


async def test_persistent_llm_failure_falls_back_to_the_deterministic_report(
    assessment, portfolio, backtest_summary
):
    llm = FakeLLM(failures=99)
    result = await reporter_node(llm)(_state(assessment, portfolio, backtest_summary))
    assert result["status"] == "done"
    assert "commentary was unavailable" in result["final_thesis"]
    assert llm.calls == reporter_module.LLM_ATTEMPTS


async def test_a_hung_llm_call_times_out_and_falls_back(monkeypatch, assessment, portfolio, backtest_summary):
    monkeypatch.setattr(reporter_module, "LLM_TIMEOUT_S", 0.05)
    llm = FakeLLM(hang=True)
    result = await reporter_node(llm)(_state(assessment, portfolio, backtest_summary))
    assert "commentary was unavailable" in result["final_thesis"]


async def test_no_metrics_skips_the_llm():
    llm = FakeLLM()
    state = {"analyzed_metrics": [], "user_prefs": None}
    result = await reporter_node(llm)(state)
    assert result["status"] == "done" and llm.calls == 0


@pytest.mark.parametrize(
    "code,reason",
    [(403, "the Gemini API key was rejected"), (401, "the Gemini API key was rejected"),
     (404, "the Gemini model was not found; set GEMINI_MODEL to one that exists"),
     (400, "the Gemini request was refused")],
)
async def test_a_refused_request_is_not_retried_and_the_report_says_why(
    code, reason, assessment, portfolio, backtest_summary
):
    llm = FakeLLM(error=wrapped(code))
    result = await reporter_node(llm)(_state(assessment, portfolio, backtest_summary))
    assert llm.calls == 1
    assert f"commentary was unavailable ({reason})" in result["final_thesis"]


async def test_an_unknown_key_is_recognised_although_google_answers_400(assessment, portfolio, backtest_summary):
    llm = FakeLLM(error=wrapped(400, "400 INVALID_ARGUMENT. API key not valid. Please pass a valid API key."))
    result = await reporter_node(llm)(_state(assessment, portfolio, backtest_summary))
    assert llm.calls == 1
    assert "commentary was unavailable (the Gemini API key was rejected)" in result["final_thesis"]


async def test_a_rate_limit_is_still_retried(assessment, portfolio, backtest_summary):
    llm = FakeLLM(error=wrapped(429))
    result = await reporter_node(llm)(_state(assessment, portfolio, backtest_summary))
    assert llm.calls == reporter_module.LLM_ATTEMPTS
    assert "(the Gemini service did not answer)" in result["final_thesis"]
