"""Session endpoints: create, trigger a run, stream progress, fetch
results, and list history (plan.md Section 4).

Every lookup is scoped to the caller's X-User-Id; another user's session id
reads as 404, never 403, so ids can't be probed.
"""
from __future__ import annotations

import asyncio
import json
import logging
import uuid
from collections import Counter
from typing import Any, Optional, Union

import asyncpg
from fastapi import APIRouter, Depends, HTTPException, Request
from langgraph.graph.state import CompiledStateGraph
from pydantic import BaseModel, Field, field_validator
from sse_starlette.sse import EventSourceResponse

from backend.agents.nodes.analyst import RISK_SLABS
from backend.agents.state import AgentState
from backend.analysis.goals import GOAL_PROFILES
from backend.api.deps import get_graph, get_pool, get_stream_user_id, get_user_id
from backend.core.log_setup import session_id_var
from backend.data import market_data
from backend.data.market_data import MarketDataError
from backend.data.models import UserPrefs
from backend.repository import sessions as sessions_repo

log = logging.getLogger(__name__)

PRICE_HISTORY_TOP_N = 5
PRICE_HISTORY_PERIOD = "5y"

RUN_TIMEOUT_S = 900
MAX_CONCURRENT_RUNS = 4
MAX_RUNS_PER_USER = 2
MAX_STREAMS_PER_USER = 5
STREAM_MAX_S = RUN_TIMEOUT_S + 60

INSTRUMENTS = ("Stocks", "Mutual Funds/ETFs", "Gold/Commodities")
TARGET_RETURNS = frozenset([str(n) for n in range(6, 31)] + ["30+"])
UNEXPECTED_FAILURE = "The analysis failed unexpectedly. Please try again."

router = APIRouter(prefix="/sessions", tags=["sessions"])
_open_streams: Counter[str] = Counter()


class CreateSessionRequest(BaseModel):
    instruments: list[str] = Field(min_length=1, max_length=len(INSTRUMENTS))
    risk: Union[str, tuple[str, str]]
    target_return: str
    goal_type: str
    horizon_years: float = Field(ge=0.5, le=50)
    capital: Optional[float] = Field(default=None, gt=0, le=1e11)
    target_amount: Optional[float] = Field(default=None, gt=0, le=1e12)

    @field_validator("instruments")
    @classmethod
    def _known_unique_instruments(cls, instruments: list[str]) -> list[str]:
        if len(set(instruments)) != len(instruments):
            raise ValueError("instruments must not repeat")
        unknown = [i for i in instruments if i not in INSTRUMENTS]
        if unknown:
            raise ValueError(f"unknown instrument: {unknown[0]}")
        return instruments

    @field_validator("risk")
    @classmethod
    def _known_ordered_risk(cls, risk: Union[str, tuple[str, str]]) -> Union[str, tuple[str, str]]:
        chosen = [risk] if isinstance(risk, str) else list(risk)
        unknown = [r for r in chosen if r not in RISK_SLABS]
        if unknown:
            raise ValueError(f"unknown risk level: {unknown[0]}")
        order = list(RISK_SLABS)
        if len(chosen) == 2 and order.index(chosen[0]) > order.index(chosen[1]):
            raise ValueError("risk range must run from the lower level to the higher one")
        return risk

    @field_validator("target_return")
    @classmethod
    def _known_target_return(cls, value: str) -> str:
        if value not in TARGET_RETURNS:
            raise ValueError("target_return must be a whole percentage from 6 to 30, or '30+'")
        return value

    @field_validator("goal_type")
    @classmethod
    def _known_goal(cls, value: str) -> str:
        if value not in GOAL_PROFILES:
            raise ValueError(f"goal_type must be one of: {', '.join(GOAL_PROFILES)}")
        return value

    def to_user_prefs(self) -> UserPrefs:
        # The free-text goal/horizon are derived, never taken from the client, so
        # the stored label can't contradict the goal type that drives the screen.
        return UserPrefs(
            instruments=self.instruments,
            risk=self.risk,
            target_return=self.target_return,
            goal=GOAL_PROFILES[self.goal_type].label,
            horizon=f"{self.horizon_years:g} years",
            capital=self.capital,
            goal_type=self.goal_type,
            horizon_years=self.horizon_years,
            target_amount=self.target_amount,
        )


class SessionSummary(BaseModel):
    id: uuid.UUID
    thread_id: str
    status: str


def _dump(value: Any) -> Any:
    if isinstance(value, list):
        return [_dump(v) for v in value]
    return value.model_dump() if hasattr(value, "model_dump") else value


def _field(item: Any, name: str) -> Any:
    return getattr(item, name) if hasattr(item, name) else item[name]


_STEP_BY_NODE_STATUS = {
    "researching": "researcher",
    "analyzing": "analyst",
    "backtesting": "backtester",
    "reporting": "reporter",
}


def _failed_step(values: dict) -> Optional[str]:
    """Which agent a failed run stopped in, from the last checkpoint. Each node
    leaves the status of the step that comes *next*, so a crash leaves the status
    naming the step that was running. The two nodes that fail deliberately both
    leave "error"; only the analyst does so before it has produced a shortlist."""
    status = values.get("status")
    if status == "error":
        return "backtester" if values.get("analyzed_metrics") else "analyst"
    return _STEP_BY_NODE_STATUS.get(status)


@router.post("", response_model=SessionSummary)
async def create_session(
    body: CreateSessionRequest,
    pool: asyncpg.Pool = Depends(get_pool),
    user_id: str = Depends(get_user_id),
) -> SessionSummary:
    row = await sessions_repo.create_session(pool, user_id, body.to_user_prefs())
    return SessionSummary(id=row["id"], thread_id=row["thread_id"], status=row["status"])


async def _stream_graph(graph: CompiledStateGraph, state: AgentState, config: dict) -> None:
    async for _ in graph.astream(state, config=config, stream_mode="updates"):
        pass


async def _run_graph(
    graph: CompiledStateGraph,
    pool: asyncpg.Pool,
    session_id: uuid.UUID,
    thread_id: str,
    user_prefs: UserPrefs,
) -> None:
    session_id_var.set(str(session_id))
    config = {"configurable": {"thread_id": thread_id}}
    try:
        initial_state: AgentState = {
            "user_prefs": user_prefs,
            "asset_universe": [],
            "analyzed_metrics": [],
            "data_warnings": [],
            "goal_assessment": None,
            "portfolio": [],
            "backtest": None,
            "final_thesis": "",
            "status": "researching",
            "error": None,
        }
        await asyncio.wait_for(_stream_graph(graph, initial_state, config), RUN_TIMEOUT_S)

        final_state = await graph.aget_state(config)
        if final_state.values.get("status") == "error":
            await sessions_repo.update_status(
                pool, session_id, "failed", final_state.values.get("error")
            )
        else:
            await sessions_repo.update_status(pool, session_id, "completed")
    except asyncio.TimeoutError:
        log.error("run exceeded %ss and was stopped", RUN_TIMEOUT_S)
        await sessions_repo.update_status(
            pool, session_id, "failed", "The analysis took too long and was stopped. Please try again."
        )
    except MarketDataError as exc:  # message is written for the user
        log.warning("market data failure: %s", exc)
        await sessions_repo.update_status(pool, session_id, "failed", str(exc))
    except Exception:  # a crashed run must still be reflected in status
        log.exception("run crashed")
        await sessions_repo.update_status(pool, session_id, "failed", UNEXPECTED_FAILURE)


@router.post("/{session_id}/run", status_code=202)
async def start_run(
    session_id: uuid.UUID,
    request: Request,
    pool: asyncpg.Pool = Depends(get_pool),
    graph: CompiledStateGraph = Depends(get_graph),
    user_id: str = Depends(get_user_id),
) -> dict:
    row = await sessions_repo.get_session(pool, session_id, user_id)
    if row is None:
        raise HTTPException(status_code=404, detail="Session not found")
    if row["status"] != "pending":
        raise HTTPException(status_code=409, detail="This analysis has already been started")

    background_tasks: set = request.app.state.background_tasks
    # One start at a time: the limit checks and the claim wait on the database,
    # so a burst of requests would otherwise all pass before any of them counted.
    async with request.app.state.run_start_lock:
        if len(background_tasks) >= MAX_CONCURRENT_RUNS:
            raise HTTPException(
                status_code=503,
                detail="The server is busy with other analyses. Please try again in a few minutes.",
                headers={"Retry-After": "60"},
            )
        if await sessions_repo.count_running(pool, user_id) >= MAX_RUNS_PER_USER:
            raise HTTPException(
                status_code=429, detail="You already have analyses running. Wait for one to finish."
            )

        claimed = await sessions_repo.claim_run(pool, session_id, user_id)
        if claimed is None:
            raise HTTPException(status_code=409, detail="This analysis has already been started")

        user_prefs = UserPrefs.model_validate_json(claimed["user_prefs"])

        # Detached task, not awaited here -- this is what makes "close the
        # browser, come back later" work. Keep a strong reference on app.state
        # so it isn't garbage-collected mid-run (a real asyncio gotcha for
        # fire-and-forget tasks).
        task = asyncio.create_task(_run_graph(graph, pool, session_id, claimed["thread_id"], user_prefs))
        background_tasks.add(task)
        task.add_done_callback(background_tasks.discard)

    return {"status": "started"}


@router.get("/{session_id}")
async def get_session_detail(
    session_id: uuid.UUID,
    pool: asyncpg.Pool = Depends(get_pool),
    graph: CompiledStateGraph = Depends(get_graph),
    user_id: str = Depends(get_user_id),
) -> dict:
    row = await sessions_repo.get_session(pool, session_id, user_id)
    if row is None:
        raise HTTPException(status_code=404, detail="Session not found")

    result: dict = {
        "id": str(row["id"]),
        "thread_id": row["thread_id"],
        "goal": row["goal"],
        "status": row["status"],
        "error_message": row["error_message"],
        "created_at": row["created_at"].isoformat(),
    }

    if row["status"] in ("running", "completed", "failed"):
        config = {"configurable": {"thread_id": row["thread_id"]}}
        state = await graph.aget_state(config)
        if state.values:
            result["analyzed_metrics"] = _dump(state.values.get("analyzed_metrics", []))
            result["final_thesis"] = state.values.get("final_thesis", "")
            result["goal_assessment"] = _dump(state.values.get("goal_assessment"))
            result["portfolio"] = _dump(state.values.get("portfolio", []))
            result["backtest"] = _dump(state.values.get("backtest"))

    return result


@router.get("/{session_id}/price-history")
async def get_price_history(
    session_id: uuid.UUID,
    pool: asyncpg.Pool = Depends(get_pool),
    graph: CompiledStateGraph = Depends(get_graph),
    user_id: str = Depends(get_user_id),
) -> dict[str, list[dict]]:
    """Chart-worthy price history for the results page. Raw per-ticker series
    are deliberately never stored in the checkpoint (plan.md Section 4), so this
    reads the session's price cache and refetches only what has expired.
    """
    row = await sessions_repo.get_session(pool, session_id, user_id)
    if row is None:
        raise HTTPException(status_code=404, detail="Session not found")

    config = {"configurable": {"thread_id": row["thread_id"]}}
    state = await graph.aget_state(config)
    values = state.values or {}
    # The biggest holdings of the recommended portfolio; sessions without one
    # (failed runs, older checkpoints) fall back to the top-ranked shortlist.
    positions = sorted(values.get("portfolio") or [], key=lambda p: _field(p, "weight_pct"), reverse=True)
    chosen = positions or values.get("analyzed_metrics") or []
    top_tickers = [_field(item, "ticker") for item in chosen[:PRICE_HISTORY_TOP_N]]

    cached = market_data.cached_prices(row["thread_id"]) or {}
    series = {t: cached[t] for t in top_tickers if t in cached}
    missing = [t for t in top_tickers if t not in series]
    if missing:
        try:
            series.update(await market_data.fetch_market_data(pool, missing, PRICE_HISTORY_PERIOD))
        except MarketDataError as exc:
            raise HTTPException(status_code=502, detail=str(exc)) from exc

    result: dict[str, list[dict]] = {}
    for ticker, close in series.items():
        if close.empty or close.iloc[0] == 0:
            continue
        weekly = close.resample("W").last().dropna()
        normalized = (weekly / weekly.iloc[0]) * 100
        result[ticker] = [
            {"date": idx.strftime("%Y-%m-%d"), "value": round(float(val), 2)}
            for idx, val in normalized.items()
        ]
    return result


@router.get("")
async def list_sessions(
    pool: asyncpg.Pool = Depends(get_pool), user_id: str = Depends(get_user_id)
) -> list[dict]:
    rows = await sessions_repo.list_sessions(pool, user_id)
    return [
        {
            "id": str(r["id"]),
            "thread_id": r["thread_id"],
            "goal": r["goal"],
            "status": r["status"],
            "created_at": r["created_at"].isoformat(),
        }
        for r in rows
    ]


@router.get("/{session_id}/stream")
async def stream_session(
    session_id: uuid.UUID,
    pool: asyncpg.Pool = Depends(get_pool),
    graph: CompiledStateGraph = Depends(get_graph),
    user_id: str = Depends(get_stream_user_id),
) -> EventSourceResponse:
    """Emits both the coarse analysis_sessions.status (pending/running/
    completed/failed) and the finer-grained graph node status
    (researching/analyzing/backtesting/reporting/done/error) so the frontend
    can show per-agent progress cards, not just a single spinner.
    """
    if _open_streams[user_id] >= MAX_STREAMS_PER_USER:
        raise HTTPException(status_code=429, detail="Too many progress streams are open")

    async def _events():
        _open_streams[user_id] += 1
        deadline = asyncio.get_running_loop().time() + STREAM_MAX_S
        last_payload: Optional[dict] = None
        try:
            while asyncio.get_running_loop().time() < deadline:
                row = await sessions_repo.get_session(pool, session_id, user_id)
                if row is None:
                    yield {"event": "error", "data": "session not found"}
                    return

                session_status = row["status"]
                node_status = None
                if session_status == "running":
                    config = {"configurable": {"thread_id": row["thread_id"]}}
                    state = await graph.aget_state(config)
                    if state.values:
                        node_status = state.values.get("status")

                payload = {"session_status": session_status, "node_status": node_status}
                if session_status == "failed":
                    config = {"configurable": {"thread_id": row["thread_id"]}}
                    state = await graph.aget_state(config)
                    payload["failed_step"] = _failed_step(state.values or {})
                    payload["error_message"] = row["error_message"]
                if payload != last_payload:
                    yield {"event": "status", "data": json.dumps(payload)}
                    last_payload = payload

                if session_status in ("completed", "failed"):
                    return
                await asyncio.sleep(1.0)
        finally:
            _open_streams[user_id] -= 1
            if _open_streams[user_id] <= 0:
                del _open_streams[user_id]

    return EventSourceResponse(_events())
