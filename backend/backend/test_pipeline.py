"""The whole application on a real Postgres with only the outside services faked:
startup (migrations, ingestion), the API, the LangGraph checkpointer and all
four agents."""
import asyncio
import json
import time
import uuid

import asyncpg
import pytest
from fastapi.testclient import TestClient

from backend.api import main
from backend.core.config import get_settings
from backend.data import market_data
from backend.testing import fakes, live_server


def _query(dsn: str, sql: str):
    async def go():
        conn = await asyncpg.connect(dsn)
        try:
            return await conn.fetch(sql)
        finally:
            await conn.close()

    return asyncio.run(go())


def _wait(check, what: str, timeout: float = 90):
    deadline = time.monotonic() + timeout
    while not (result := check()):
        assert time.monotonic() < deadline, f"timed out waiting for {what}"
        time.sleep(0.2)
    return result


llm_arguments: list[dict] = []


def _fake_llm(**arguments):
    llm_arguments.append(arguments)
    return fakes.FakeLLM(**arguments)


@pytest.fixture(scope="module")
def app_client(test_db_dsn):
    with pytest.MonkeyPatch.context() as mp:
        mp.setenv("DATABASE_URL", test_db_dsn)
        mp.setenv("GEMINI_API_KEY", "fake-key")
        mp.setenv("GEMINI_MODEL", "model-from-settings")
        get_settings.cache_clear()
        fakes.install(mp.setattr)
        mp.setattr(main, "ChatGoogleGenerativeAI", _fake_llm)
        with TestClient(main.create_app()) as client:
            # The scheduler finds an empty database and ingests on its own.
            _wait(
                lambda: _query(test_db_dsn, "SELECT 1 FROM ingestion_runs WHERE status = 'completed'"),
                "the startup ingestion",
            )
            yield client
    get_settings.cache_clear()


def _headers() -> dict[str, str]:
    return {"X-User-Id": str(uuid.uuid4())}


def _run(client: TestClient, headers: dict, **overrides) -> dict:
    body = {
        "instruments": ["Stocks", "Mutual Funds/ETFs", "Gold/Commodities"],
        "risk": "Aggressive",
        "target_return": "12",
        "goal_type": "retirement",
        "horizon_years": 25,
        "capital": 1_000_000,
        **overrides,
    }
    created = client.post("/api/sessions", json=body, headers=headers)
    assert created.status_code == 200, created.text
    session_id = created.json()["id"]
    assert client.post(f"/api/sessions/{session_id}/run", headers=headers).status_code == 202

    def finished():
        detail = client.get(f"/api/sessions/{session_id}", headers=headers).json()
        return detail if detail["status"] in ("completed", "failed") else None

    return _wait(finished, f"session {session_id}")


@pytest.fixture(scope="module")
def home_and_retirement(app_client):
    """Two investors who differ only in their goal and horizon."""
    headers = _headers()
    home = _run(app_client, headers, goal_type="home_purchase", horizon_years=2)
    retirement = _run(app_client, headers, goal_type="retirement", horizon_years=25)
    return headers, home, retirement


def test_health(app_client):
    assert app_client.get("/health").json() == {"status": "ok"}


def test_the_configured_model_and_key_reach_the_llm(app_client):
    assert llm_arguments == [{"model": "model-from-settings", "google_api_key": "fake-key"}]


def test_startup_ingestion_loads_every_scheme(app_client, test_db_dsn):
    [row] = _query(
        test_db_dsn,
        "SELECT count(DISTINCT scheme_code) AS schemes, count(*) AS navs FROM mf_nav_prices",
    )
    assert row["schemes"] == len(fakes.SCHEMES)
    assert row["navs"] > 1000 * len(fakes.SCHEMES)


def test_a_run_produces_every_part_of_the_report(home_and_retirement):
    _, home, retirement = home_and_retirement
    for detail in (home, retirement):
        assert detail["status"] == "completed", detail["error_message"]
        assert detail["final_thesis"] == fakes.THESIS
        assert sum(p["weight_pct"] for p in detail["portfolio"]) == pytest.approx(100, abs=0.5)
        assert sum(p["amount_inr"] for p in detail["portfolio"]) == pytest.approx(1_000_000, rel=0.01)
        backtest = detail["backtest"]
        assert backtest["years"] > 4
        assert backtest["benchmark"] and backtest["relative"]
        assert backtest["curve"] and backtest["calendar_years"]
        assert 0 <= backtest["goal_outcome"]["probability_of_target"] <= 1
        assert backtest["screen_validation"]["periods"] >= 1
        assert detail["goal_assessment"]["candidates_eligible"] > 0


def test_the_goal_changes_what_is_recommended(home_and_retirement):
    _, home, retirement = home_and_retirement

    def weight(detail, asset_class):
        return sum(p["weight_pct"] for p in detail["portfolio"] if p["asset_class"] == asset_class)

    assert weight(home, "debt") > weight(retirement, "debt") + 30
    assert weight(retirement, "equity") > weight(home, "equity") + 30
    assert {p["ticker"] for p in home["portfolio"]} != {p["ticker"] for p in retirement["portfolio"]}
    assert home["backtest"]["portfolio"]["volatility_pct"] < retirement["backtest"]["portfolio"]["volatility_pct"]


def test_price_history_list_and_stream_for_a_finished_run(app_client, home_and_retirement):
    headers, home, retirement = home_and_retirement
    history = app_client.get(f"/api/sessions/{home['id']}/price-history", headers=headers).json()
    assert history and set(history) <= {p["ticker"] for p in home["portfolio"]}
    assert all(points[0]["value"] == 100 for points in history.values())

    listed = app_client.get("/api/sessions", headers=headers).json()
    assert {home["id"], retirement["id"]} <= {s["id"] for s in listed}

    stream = app_client.get(f"/api/sessions/{home['id']}/stream?user_id={headers['X-User-Id']}")
    payloads = [json.loads(line[6:]) for line in stream.text.splitlines() if line.startswith("data: ")]
    assert payloads[-1]["session_status"] == "completed"


def test_another_user_cannot_read_the_session(app_client, home_and_retirement):
    _, home, _ = home_and_retirement
    for path in ("", "/price-history"):
        assert app_client.get(f"/api/sessions/{home['id']}{path}", headers=_headers()).status_code == 404


def test_an_outage_ends_the_run_with_a_readable_reason(app_client, monkeypatch):
    def down(*_, **__):
        raise ConnectionError("no route to host")

    monkeypatch.setattr(market_data.yf, "download", down)
    headers = _headers()
    detail = _run(app_client, headers, instruments=["Stocks"])

    assert detail["status"] == "failed"
    assert "Yahoo Finance price download failed" in detail["error_message"]
    stream = app_client.get(f"/api/sessions/{detail['id']}/stream?user_id={headers['X-User-Id']}")
    assert '"failed_step": "researcher"' in stream.text


def test_a_restart_fails_the_runs_it_interrupted(app_client, test_db_dsn):
    session_id = app_client.post(
        "/api/sessions",
        json={
            "instruments": ["Stocks"],
            "risk": "Moderate",
            "target_return": "12",
            "goal_type": "retirement",
            "horizon_years": 20,
        },
        headers=_headers(),
    ).json()["id"]
    _query(test_db_dsn, f"UPDATE analysis_sessions SET status = 'running' WHERE id = '{session_id}'")

    with TestClient(main.create_app()):
        [row] = _query(test_db_dsn, f"SELECT status, error_message FROM analysis_sessions WHERE id = '{session_id}'")

    assert row["status"] == "failed"
    assert row["error_message"]


def test_forgetting_an_investor_removes_their_sessions_and_saved_graph_state(app_client, test_db_dsn):
    gone, kept = _headers(), _headers()
    gone_run, kept_run = _run(app_client, gone), _run(app_client, kept)

    def graph_rows(detail: dict) -> int:
        return sum(
            _query(test_db_dsn, f"SELECT count(*) AS n FROM {table} WHERE thread_id = '{detail['thread_id']}'")[0]["n"]
            for table in live_server.CHECKPOINT_TABLES
        )

    assert graph_rows(gone_run) > 0 and graph_rows(kept_run) > 0
    kept_before = graph_rows(kept_run)

    assert asyncio.run(live_server.forget_investor(test_db_dsn, gone["X-User-Id"])) == 1

    assert graph_rows(gone_run) == 0
    assert app_client.get(f"/api/sessions/{gone_run['id']}", headers=gone).status_code == 404
    assert graph_rows(kept_run) == kept_before
    assert app_client.get(f"/api/sessions/{kept_run['id']}", headers=kept).status_code == 200
