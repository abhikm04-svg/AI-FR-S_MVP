import asyncio
import runpy
import socket
import sys
import threading
import time
import uuid
from pathlib import Path

import asyncpg
import httpx
import pytest

from backend.api import main as api
from backend.core.config import get_settings
from backend.testing import fakes, live_server


def _free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def _sessions_of(dsn: str, user_id: str) -> int:
    async def go():
        conn = await asyncpg.connect(dsn)
        try:
            return await conn.fetchval("SELECT count(*) FROM analysis_sessions WHERE user_id = $1", user_id)
        finally:
            await conn.close()

    return asyncio.run(go())


@pytest.mark.parametrize("ended_by", ["the stop file", "its lifetime cap"])
def test_it_serves_the_app_and_then_forgets_the_investor(monkeypatch, test_db_dsn, tmp_path, capsys, ended_by):
    monkeypatch.setenv("DATABASE_URL", test_db_dsn)
    monkeypatch.setenv("GEMINI_API_KEY", "placeholder")
    monkeypatch.setenv("CORS_ORIGINS", "[]")  # restored after serve() overwrites it
    fakes.install(monkeypatch.setattr)  # the test must not reach the real services
    monkeypatch.setattr(api, "ChatGoogleGenerativeAI", fakes.FakeLLM)
    port, stop_file, errors = _free_port(), tmp_path / "stop", []
    investor, bystander = str(uuid.uuid4()), str(uuid.uuid4())
    if ended_by == "its lifetime cap":
        monkeypatch.setattr(live_server, "MAX_LIFETIME_S", 5)  # too short to also create sessions reliably

    def run():
        loop_factory = asyncio.SelectorEventLoop if sys.platform == "win32" else None
        try:
            asyncio.run(live_server.serve(port, "http://ui.test", stop_file, investor), loop_factory=loop_factory)
        except BaseException as exc:  # surfaced to the test thread
            errors.append(exc)

    server = threading.Thread(target=run)
    server.start()
    try:
        deadline = time.monotonic() + 90
        while True:
            assert server.is_alive() and time.monotonic() < deadline, errors or "server did not start"
            try:
                health = httpx.get(f"http://127.0.0.1:{port}/health", headers={"Origin": "http://ui.test"})
                break
            except httpx.HTTPError:
                time.sleep(0.2)
        assert health.json() == {"status": "ok"}
        assert health.headers["access-control-allow-origin"] == "http://ui.test"

        if ended_by == "the stop file":
            profile = {
                "instruments": ["Stocks"],
                "risk": "Moderate",
                "target_return": "12",
                "goal_type": "retirement",
                "horizon_years": 20,
            }
            for user in (investor, bystander):
                created = httpx.post(f"http://127.0.0.1:{port}/api/sessions", json=profile, headers={"X-User-Id": user})
                assert created.status_code == 200, created.text
            assert _sessions_of(test_db_dsn, investor) == 1
    finally:
        if ended_by == "the stop file":
            stop_file.touch()
        server.join(60)
        get_settings.cache_clear()

    assert not errors and not server.is_alive()
    removed = 1 if ended_by == "the stop file" else 0
    assert f"removed {removed} session(s)" in capsys.readouterr().out
    assert _sessions_of(test_db_dsn, investor) == 0
    assert _sessions_of(test_db_dsn, bystander) == removed


def test_the_command_line_is_passed_to_the_server(monkeypatch):
    seen = {}

    async def serve(port, origin, stop_file, user_id):
        seen.update(port=port, origin=origin, stop_file=stop_file, user_id=user_id)

    monkeypatch.setattr(live_server, "serve", serve)
    for platform in ("win32", "linux"):
        monkeypatch.setattr(sys, "platform", platform)
        argv = ["live_server", "--port", "1234", "--origin", "http://ui.test", "--stop-file", "stop", "--user-id", "u"]
        monkeypatch.setattr(sys, "argv", argv)

        live_server.main()

        assert seen == {"port": 1234, "origin": "http://ui.test", "stop_file": Path("stop"), "user_id": "u"}


def test_running_the_module_calls_main(monkeypatch, capsys):
    monkeypatch.setattr(sys, "argv", ["live_server", "--help"])
    monkeypatch.delitem(sys.modules, "backend.testing.live_server")
    with pytest.raises(SystemExit) as exit_info:
        runpy.run_module("backend.testing.live_server", run_name="__main__")
    assert exit_info.value.code == 0
    assert "--user-id" in capsys.readouterr().out
