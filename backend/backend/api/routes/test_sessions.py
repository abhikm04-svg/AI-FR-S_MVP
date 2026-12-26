import asyncio
import datetime
import json
import uuid
from types import SimpleNamespace
from unittest.mock import AsyncMock, patch

import httpx
import pandas as pd
import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient

from backend.api.deps import get_graph, get_pool, get_stream_user_id, get_user_id
from backend.api.routes import sessions as sessions_route
from backend.data.market_data import MarketDataError
from backend.data.models import UserPrefs

USER = "test-user"


def _build_app(graph=None) -> FastAPI:
    app = FastAPI()
    app.state.background_tasks = set()
    app.state.run_start_lock = asyncio.Lock()
    app.include_router(sessions_route.router, prefix="/api")
    app.dependency_overrides[get_pool] = lambda: object()
    app.dependency_overrides[get_user_id] = lambda: USER
    app.dependency_overrides[get_stream_user_id] = lambda: USER
    app.dependency_overrides[get_graph] = lambda: graph or object()
    return app


def _client(graph=None) -> TestClient:
    return TestClient(_build_app(graph))


VALID_BODY = {
    "instruments": ["Stocks"],
    "risk": "Moderate",
    "target_return": "12",
    "goal_type": "retirement",
    "horizon_years": 20,
}


def _row(status="pending", **overrides):
    row = {
        "id": uuid.uuid4(),
        "thread_id": "thread-123",
        "goal": "Retirement",
        "status": status,
        "error_message": None,
        "created_at": datetime.datetime.now(),
        "user_prefs": UserPrefs(
            instruments=["Stocks"], risk="Moderate", target_return="12", horizon="20 years", goal="Retirement"
        ).model_dump_json(),
    }
    row.update(overrides)
    return row


def _repo(**methods):
    return patch.multiple(sessions_route.sessions_repo, **{k: AsyncMock(return_value=v) for k, v in methods.items()})


# --- create -----------------------------------------------------------------


def test_create_session_returns_summary_and_derives_the_legacy_text_fields():
    created = AsyncMock(return_value={"id": uuid.uuid4(), "thread_id": "thread-123", "status": "pending"})
    with patch.object(sessions_route.sessions_repo, "create_session", created):
        response = _client().post("/api/sessions", json={**VALID_BODY, "capital": 500000, "target_amount": 900000})
    assert response.status_code == 200
    assert response.json()["thread_id"] == "thread-123"

    prefs = created.await_args.args[2]
    assert created.await_args.args[1] == USER
    assert prefs.goal_type == "retirement" and prefs.horizon_years == 20
    assert prefs.goal == "Retirement" and prefs.horizon == "20 years"
    assert prefs.capital == 500000 and prefs.target_amount == 900000


def test_create_session_accepts_a_risk_range():
    created = AsyncMock(return_value={"id": uuid.uuid4(), "thread_id": "t", "status": "pending"})
    with patch.object(sessions_route.sessions_repo, "create_session", created):
        response = _client().post("/api/sessions", json={**VALID_BODY, "risk": ["Conservative", "Aggressive"]})
    assert response.status_code == 200
    assert created.await_args.args[2].risk == ("Conservative", "Aggressive")


@pytest.mark.parametrize(
    "override",
    [
        {"instruments": []},
        {"instruments": ["Crypto"]},
        {"instruments": ["Stocks", "Stocks"]},
        {"risk": "Reckless"},
        {"risk": ["Aggressive", "Conservative"]},
        {"risk": ["Conservative", "Moderate", "Aggressive"]},
        {"target_return": "5"},
        {"target_return": "31"},
        {"target_return": "lots"},
        {"goal_type": "lottery"},
        {"horizon_years": 0},
        {"horizon_years": 51},
        {"capital": 0},
        {"capital": -5},
        {"capital": 1e15},
        {"target_amount": 0},
    ],
)
def test_create_session_rejects_invalid_input(override):
    with patch.object(sessions_route.sessions_repo, "create_session", AsyncMock()) as created:
        response = _client().post("/api/sessions", json={**VALID_BODY, **override})
    assert response.status_code == 422
    created.assert_not_awaited()


@pytest.mark.parametrize("missing", ["goal_type", "horizon_years", "risk", "instruments", "target_return"])
def test_create_session_requires_the_goal_inputs(missing):
    body = {k: v for k, v in VALID_BODY.items() if k != missing}
    assert _client().post("/api/sessions", json=body).status_code == 422


# --- run --------------------------------------------------------------------


def test_start_run_404_when_session_missing_or_not_the_callers():
    with _repo(get_session=None) as _:
        response = _client().post(f"/api/sessions/{uuid.uuid4()}/run")
    assert response.status_code == 404


def test_lookups_are_scoped_to_the_calling_user():
    lookup = AsyncMock(return_value=None)
    session_id = uuid.uuid4()
    with patch.object(sessions_route.sessions_repo, "get_session", lookup):
        client = _client()
        client.post(f"/api/sessions/{session_id}/run")
        client.get(f"/api/sessions/{session_id}")
        client.get(f"/api/sessions/{session_id}/price-history")
    assert len(lookup.await_args_list) == 3
    for call in lookup.await_args_list:
        assert call.args[1:] == (session_id, USER)


def test_start_run_409_when_the_session_was_already_started():
    with _repo(get_session=_row("running")):
        response = _client().post(f"/api/sessions/{uuid.uuid4()}/run")
    assert response.status_code == 409


def test_start_run_409_when_another_request_wins_the_claim():
    with _repo(get_session=_row(), count_running=0, claim_run=None):
        response = _client().post(f"/api/sessions/{uuid.uuid4()}/run")
    assert response.status_code == 409


def test_start_run_429_when_the_user_already_has_runs_in_progress():
    with _repo(get_session=_row(), count_running=sessions_route.MAX_RUNS_PER_USER) as _, patch.object(
        sessions_route.sessions_repo, "claim_run", AsyncMock()
    ) as claim:
        response = _client().post(f"/api/sessions/{uuid.uuid4()}/run")
    assert response.status_code == 429
    claim.assert_not_awaited()


def test_start_run_503_when_the_server_is_at_capacity():
    app = _build_app()
    app.state.background_tasks = set(range(sessions_route.MAX_CONCURRENT_RUNS))
    with _repo(get_session=_row(), count_running=0):
        response = TestClient(app).post(f"/api/sessions/{uuid.uuid4()}/run")
    assert response.status_code == 503
    assert response.headers["Retry-After"] == "60"


@pytest.mark.parametrize(
    "counts_runs, allowed, refusal",
    [(False, sessions_route.MAX_CONCURRENT_RUNS, 503), (True, sessions_route.MAX_RUNS_PER_USER, 429)],
    ids=["server limit", "per-user limit"],
)
async def test_a_burst_of_start_requests_cannot_exceed_a_run_limit(counts_runs, allowed, refusal):
    claimed, release = [], asyncio.Event()

    async def database(result):
        await asyncio.sleep(0.01)  # a round trip, during which the other requests arrive
        return result

    async def get_session(*_):
        return await database(_row())

    async def count_running(*_):
        return await database(len(claimed) if counts_runs else 0)

    async def claim_run(*_):
        await database(None)
        claimed.append(1)
        return _row("running")

    async def run_graph(*_):
        await release.wait()  # every run that was started is still going

    app = _build_app()
    repo = sessions_route.sessions_repo
    requests = allowed + 2
    with patch.multiple(repo, get_session=get_session, count_running=count_running, claim_run=claim_run):
        with patch.object(sessions_route, "_run_graph", run_graph):
            async with httpx.AsyncClient(transport=httpx.ASGITransport(app=app), base_url="http://test") as client:
                responses = await asyncio.gather(
                    *(client.post(f"/api/sessions/{uuid.uuid4()}/run") for _ in range(requests))
                )
            release.set()
            await asyncio.gather(*app.state.background_tasks)

    assert sorted(r.status_code for r in responses) == [202] * allowed + [refusal] * 2
    assert len(claimed) == allowed


def test_start_run_claims_the_session_and_launches_the_graph():
    row = _row()
    run = AsyncMock()
    claim = AsyncMock(return_value=_row("running", id=row["id"]))
    with _repo(get_session=row, count_running=0), patch.object(
        sessions_route.sessions_repo, "claim_run", claim
    ), patch.object(sessions_route, "_run_graph", run):
        response = _client().post(f"/api/sessions/{row['id']}/run")
    assert response.status_code == 202
    assert claim.await_args.args[1:] == (row["id"], USER)
    run.assert_called_once()


# --- the background run -----------------------------------------------------


class FakeGraph:
    def __init__(self, final_values=None, error=None, hang=False):
        self.final_values = final_values or {"status": "done"}
        self.error = error
        self.hang = hang
        self.initial_state = None

    async def astream(self, state, config, stream_mode):
        self.initial_state = state
        if self.hang:
            import asyncio

            await asyncio.sleep(10)
        if self.error:
            raise self.error
        yield {"researcher": {}}

    async def aget_state(self, config):
        return SimpleNamespace(values=self.final_values)


async def _run(graph):
    update = AsyncMock()
    prefs = UserPrefs(instruments=["Stocks"], risk="Moderate", target_return="12", horizon="x", goal="y")
    with patch.object(sessions_route.sessions_repo, "update_status", update):
        await sessions_route._run_graph(graph, object(), uuid.uuid4(), "thread", prefs)
    return update


async def test_a_successful_run_is_marked_completed_and_starts_with_every_state_key():
    graph = FakeGraph()
    update = await _run(graph)
    assert update.await_args.args[2] == "completed"
    assert {"data_warnings", "goal_assessment", "portfolio", "backtest"} <= set(graph.initial_state)


async def test_an_error_state_from_the_graph_fails_the_session_with_its_message():
    update = await _run(FakeGraph({"status": "error", "error": "No fund passed the goal screen."}))
    assert update.await_args.args[2:] == ("failed", "No fund passed the goal screen.")


async def test_a_market_data_failure_fails_the_session_with_a_readable_message():
    update = await _run(FakeGraph(error=MarketDataError("Fetching price history timed out after 120s")))
    assert update.await_args.args[2:] == ("failed", "Fetching price history timed out after 120s")


async def test_an_unexpected_crash_fails_the_session_without_leaking_internals():
    update = await _run(FakeGraph(error=RuntimeError("connection to 10.0.0.5 refused, password=hunter2")))
    status, message = update.await_args.args[2:]
    assert status == "failed" and message == sessions_route.UNEXPECTED_FAILURE


async def test_a_hung_run_is_stopped_and_failed(monkeypatch):
    monkeypatch.setattr(sessions_route, "RUN_TIMEOUT_S", 0.05)
    update = await _run(FakeGraph(hang=True))
    status, message = update.await_args.args[2:]
    assert status == "failed" and "too long" in message


# --- detail / list / stream -------------------------------------------------


def test_get_session_detail_pending_session_omits_results():
    with _repo(get_session=_row()):
        response = _client().get(f"/api/sessions/{uuid.uuid4()}")
    assert response.status_code == 200
    body = response.json()
    assert body["status"] == "pending"
    assert "analyzed_metrics" not in body and "backtest" not in body


def test_get_session_detail_returns_the_goal_portfolio_and_backtest(assessment, portfolio, backtest_summary):
    graph = FakeGraph(
        {
            "analyzed_metrics": [], "final_thesis": "THESIS", "goal_assessment": assessment,
            "portfolio": portfolio, "backtest": backtest_summary,
        }
    )
    with _repo(get_session=_row("completed")):
        body = _client(graph).get(f"/api/sessions/{uuid.uuid4()}").json()
    assert body["final_thesis"] == "THESIS"
    assert body["goal_assessment"]["goal_label"] == "Buying a home"
    assert [p["ticker"] for p in body["portfolio"]] == ["111", "NIFTYBEES.NS"]
    assert body["backtest"]["goal_outcome"]["probability_of_target"] == 0.62
    assert body["backtest"]["screen_validation"]["goal_rule"]["label"] == "Goal-aware score"
    assert body["backtest"]["out_of_sample"]["periods_beating_benchmark"] == 3
    assert body["backtest"]["screen_validation"]["goal_rule"]["drawdown_edge_pct"] == 1.4


def test_get_session_detail_for_an_older_session_has_empty_new_fields():
    graph = FakeGraph({"analyzed_metrics": [], "final_thesis": "old"})
    with _repo(get_session=_row("completed")):
        body = _client(graph).get(f"/api/sessions/{uuid.uuid4()}").json()
    assert body["goal_assessment"] is None and body["portfolio"] == [] and body["backtest"] is None


def test_get_session_detail_of_a_run_that_has_saved_nothing_yet_omits_results():
    graph = FakeGraph()
    graph.final_values = {}  # started, but no checkpoint has been written
    with _repo(get_session=_row("running")):
        body = _client(graph).get(f"/api/sessions/{uuid.uuid4()}").json()
    assert body["status"] == "running"
    assert "analyzed_metrics" not in body and "backtest" not in body


def test_list_sessions_returns_history():
    fake_rows = [
        {
            "id": uuid.uuid4(),
            "thread_id": "t1",
            "goal": "Wealth Creation",
            "status": "completed",
            "created_at": datetime.datetime.now(),
        }
    ]
    with _repo(list_sessions=fake_rows):
        response = _client().get("/api/sessions")
    assert response.status_code == 200
    assert len(response.json()) == 1


def _weekly_prices(start_value):
    index = pd.date_range("2024-01-01", periods=70, freq="D")
    return pd.Series([start_value * (1 + i / 100) for i in range(70)], index=index)


def test_price_history_charts_the_biggest_holdings_normalised_to_100(portfolio):
    graph = FakeGraph({"portfolio": portfolio, "analyzed_metrics": []})
    cached = {"111": _weekly_prices(10.0), "NIFTYBEES.NS": _weekly_prices(250.0)}
    with _repo(get_session=_row("completed")), patch.object(sessions_route.market_data, "cached_prices", lambda key: cached):
        body = _client(graph).get(f"/api/sessions/{uuid.uuid4()}/price-history").json()
    assert list(body) == ["111", "NIFTYBEES.NS"]
    assert body["111"][0]["value"] == 100
    assert body["111"][-1]["value"] > 100


def test_price_history_falls_back_to_the_shortlist_without_a_portfolio():
    metrics = [{"ticker": "AAA.NS"}, {"ticker": "BBB.NS"}]
    graph = FakeGraph({"portfolio": [], "analyzed_metrics": metrics})
    cached = {"AAA.NS": _weekly_prices(50.0), "BBB.NS": _weekly_prices(80.0)}
    with _repo(get_session=_row("failed")), patch.object(sessions_route.market_data, "cached_prices", lambda key: cached):
        body = _client(graph).get(f"/api/sessions/{uuid.uuid4()}/price-history").json()
    assert set(body) == {"AAA.NS", "BBB.NS"}


def test_price_history_refetches_only_what_the_cache_lacks(portfolio):
    graph = FakeGraph({"portfolio": portfolio})
    fetch = AsyncMock(return_value={"NIFTYBEES.NS": _weekly_prices(250.0)})
    with _repo(get_session=_row("completed")), patch.object(
        sessions_route.market_data, "cached_prices", lambda key: {"111": _weekly_prices(10.0)}
    ), patch.object(sessions_route.market_data, "fetch_market_data", fetch):
        body = _client(graph).get(f"/api/sessions/{uuid.uuid4()}/price-history").json()
    assert fetch.await_args.args[1] == ["NIFTYBEES.NS"]
    assert set(body) == {"111", "NIFTYBEES.NS"}


def test_price_history_502_when_the_market_data_source_is_down(portfolio):
    graph = FakeGraph({"portfolio": portfolio})
    fetch = AsyncMock(side_effect=MarketDataError("Fetching price history timed out"))
    with _repo(get_session=_row("completed")), patch.object(
        sessions_route.market_data, "cached_prices", lambda key: None
    ), patch.object(sessions_route.market_data, "fetch_market_data", fetch):
        response = _client(graph).get(f"/api/sessions/{uuid.uuid4()}/price-history")
    assert response.status_code == 502
    assert "timed out" in response.json()["detail"]


def test_stream_ends_with_the_final_status_and_releases_its_slot():
    with _repo(get_session=_row("completed")):
        response = _client().get(f"/api/sessions/{uuid.uuid4()}/stream")
    assert response.status_code == 200
    assert '"session_status": "completed"' in response.text
    assert sessions_route._open_streams[USER] == 0


def test_stream_reports_where_a_failed_run_stopped_and_why():
    graph = FakeGraph({"status": "analyzing"})
    with _repo(get_session=_row("failed", error_message="Fetching price history timed out")):
        response = _client(graph).get(f"/api/sessions/{uuid.uuid4()}/stream")
    assert '"failed_step": "analyst"' in response.text
    assert '"error_message": "Fetching price history timed out"' in response.text


@pytest.mark.parametrize(
    "values, step",
    [
        ({"status": "researching"}, "researcher"),
        ({"status": "analyzing"}, "analyst"),
        ({"status": "backtesting"}, "backtester"),
        ({"status": "reporting"}, "reporter"),
        ({"status": "error", "analyzed_metrics": []}, "analyst"),
        ({"status": "error", "analyzed_metrics": [object()]}, "backtester"),
        ({}, None),
        ({"status": "done"}, None),
    ],
)
def test_failed_step_names_the_agent_the_run_stopped_in(values, step):
    assert sessions_route._failed_step(values) == step


def test_stream_429_when_the_user_has_too_many_open():
    sessions_route._open_streams[USER] = sessions_route.MAX_STREAMS_PER_USER
    try:
        with _repo(get_session=_row("completed")):
            response = _client().get(f"/api/sessions/{uuid.uuid4()}/stream")
    finally:
        del sessions_route._open_streams[USER]
    assert response.status_code == 429


def test_price_history_leaves_out_series_that_cannot_be_normalised(portfolio):
    graph = FakeGraph({"portfolio": portfolio})
    cached = {"111": pd.Series(dtype=float), "NIFTYBEES.NS": pd.Series([0.0, 1.0], index=_weekly_prices(1).index[:2])}
    with _repo(get_session=_row("completed")), patch.object(sessions_route.market_data, "cached_prices", lambda key: cached):
        body = _client(graph).get(f"/api/sessions/{uuid.uuid4()}/price-history").json()
    assert body == {}


def _statuses(response) -> list[str]:
    return [line for line in response.text.splitlines() if line.startswith("data: ")]


def test_stream_sends_each_change_once_while_a_run_progresses(monkeypatch):
    monkeypatch.setattr(sessions_route.asyncio, "sleep", AsyncMock())
    rows = AsyncMock(side_effect=[_row("running"), _row("running"), _row("running"), _row("completed")])

    class Progressing(FakeGraph):
        states = iter([{}, {"status": "analyzing"}, {"status": "analyzing"}])

        async def aget_state(self, config):
            return SimpleNamespace(values=next(self.states))

    with patch.object(sessions_route.sessions_repo, "get_session", rows):
        response = _client(Progressing()).get(f"/api/sessions/{uuid.uuid4()}/stream")

    assert [json.loads(line[6:]) for line in _statuses(response)] == [
        {"session_status": "running", "node_status": None},
        {"session_status": "running", "node_status": "analyzing"},
        {"session_status": "completed", "node_status": None},
    ]


def test_stream_reports_a_session_that_does_not_exist():
    with _repo(get_session=None):
        response = _client().get(f"/api/sessions/{uuid.uuid4()}/stream")
    assert _statuses(response) == ["data: session not found"]


def test_stream_gives_up_after_its_time_limit(monkeypatch):
    monkeypatch.setattr(sessions_route, "STREAM_MAX_S", 0)
    with _repo(get_session=_row("running")):
        response = _client().get(f"/api/sessions/{uuid.uuid4()}/stream")
    assert _statuses(response) == []


def test_finishing_one_stream_keeps_the_count_of_the_others():
    sessions_route._open_streams[USER] = 2
    try:
        with _repo(get_session=_row("completed")):
            _client().get(f"/api/sessions/{uuid.uuid4()}/stream")
        assert sessions_route._open_streams[USER] == 2
    finally:
        del sessions_route._open_streams[USER]
