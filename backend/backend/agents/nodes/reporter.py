"""Reporter node: the one real LLM node in the pipeline -- ports
BusinessAnalyst.execute(). Researcher/analyst stay deterministic plain
functions; wrapping them in an LLM-driven agent loop would be slower, less
deterministic, and harder to test than what the current app already does
(plan.md Section 0 pushback #2).

The call is retried with backoff and bounded by a timeout; if it still fails,
the run finishes with a deterministic report of the same analysis rather than
discarding minutes of data work over a flaky API.
"""
from __future__ import annotations

import asyncio
import logging
from typing import Awaitable, Callable

from langchain_google_genai import ChatGoogleGenerativeAI
from tenacity import retry, retry_if_exception, stop_after_attempt, wait_exponential

from backend.agents.prompts import build_fallback_report, build_report_prompt
from backend.agents.state import AgentState

log = logging.getLogger(__name__)

LLM_TIMEOUT_S = 90
LLM_ATTEMPTS = 3
RATE_LIMITED = 429


def _status_code(exc: BaseException) -> int | None:
    """The HTTP status behind a Gemini failure: langchain wraps the SDK's error."""
    code = getattr(exc.__cause__ or exc, "code", None)
    return code if isinstance(code, int) else None


def _is_permanent(exc: BaseException) -> bool:
    """A refused request (bad or revoked key, bad model name) fails the same way
    every time, so retrying it only delays the fallback. Rate limits are the
    one client error worth waiting out."""
    code = _status_code(exc)
    return code is not None and 400 <= code < 500 and code != RATE_LIMITED


def _failure_reason(exc: BaseException) -> str:
    # Google answers an unknown key with 400, not 401, and says so only in the message.
    if _status_code(exc) in (401, 403) or "API key not valid" in str(exc):
        return "the Gemini API key was rejected"
    if _status_code(exc) == 404:
        return "the Gemini model was not found; set GEMINI_MODEL to one that exists"
    if _is_permanent(exc):
        return "the Gemini request was refused"
    return "the Gemini service did not answer"


@retry(
    retry=retry_if_exception(lambda exc: not _is_permanent(exc)),
    stop=stop_after_attempt(LLM_ATTEMPTS),
    wait=wait_exponential(multiplier=1, min=1, max=8),
    reraise=True,
)
async def _generate(llm: ChatGoogleGenerativeAI, prompt: str) -> str:
    response = await asyncio.wait_for(llm.ainvoke(prompt), LLM_TIMEOUT_S)
    return str(response.content)


def reporter_node(llm: ChatGoogleGenerativeAI) -> Callable[[AgentState], Awaitable[dict]]:
    async def _run(state: AgentState) -> dict:
        metrics = state["analyzed_metrics"]
        user_prefs = state["user_prefs"]

        if not metrics:
            return {
                "final_thesis": "No suitable assets found based on the analysis.",
                "status": "done",
            }

        assessment, portfolio, backtest = state["goal_assessment"], state["portfolio"], state["backtest"]
        prompt = build_report_prompt(metrics, user_prefs, assessment, portfolio, backtest)
        try:
            thesis = await _generate(llm, prompt)
        except Exception as exc:
            reason = _failure_reason(exc)
            log.exception("report generation failed (%s); using the fallback report", reason)
            thesis = build_fallback_report(user_prefs, assessment, portfolio, backtest, reason)
        return {"final_thesis": thesis, "status": "done"}

    return _run
