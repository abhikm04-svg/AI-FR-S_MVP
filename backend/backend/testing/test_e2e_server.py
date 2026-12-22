import asyncio
import runpy
import socket
import sys
import threading
import time
from pathlib import Path

import asyncpg
import httpx
import pytest

from backend.core.config import get_settings
from backend.testing import e2e_server, fakes


def _free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def _databases(dsn: str) -> set[str]:
    async def go():
        conn = await asyncpg.connect(dsn)
        try:
            return {r["datname"] for r in await conn.fetch("SELECT datname FROM pg_database")}
        finally:
            await conn.close()

    return asyncio.run(go())


@pytest.mark.parametrize("ended_by", ["the stop file", "its lifetime cap"])
def test_it_serves_a_loaded_app_and_removes_its_database(monkeypatch, test_db_dsn, tmp_path, ended_by):
    monkeypatch.setenv("DATABASE_URL", test_db_dsn)
    monkeypatch.setenv("GEMINI_API_KEY", "placeholder")  # restored after serve() overwrites them
    monkeypatch.setenv("CORS_ORIGINS", "[]")
    port, stop_file, errors = _free_port(), tmp_path / "stop", []
    if ended_by == "its lifetime cap":
        monkeypatch.setattr(e2e_server, "MAX_LIFETIME_S", 3)

    def run():
        loop_factory = asyncio.SelectorEventLoop if sys.platform == "win32" else None
        try:
            asyncio.run(
                e2e_server.serve(port, "http://ui.test", stop_file, set_attr=monkeypatch.setattr),
                loop_factory=loop_factory,
            )
        except BaseException as exc:  # surfaced to the test thread
            errors.append(exc)

    before = _databases(test_db_dsn)
    server = threading.Thread(target=run)
    server.start()
    try:
        deadline = time.monotonic() + 90
        while True:
            assert server.is_alive() and time.monotonic() < deadline, errors or "server did not start"
            try:
                response = httpx.get(f"http://127.0.0.1:{port}/health", headers={"Origin": "http://ui.test"})
                break
            except httpx.HTTPError:
                time.sleep(0.2)
        assert response.json() == {"status": "ok"}
        assert response.headers["access-control-allow-origin"] == "http://ui.test"
        [own] = {name for name in _databases(test_db_dsn) - before if name.startswith("finagents_e2e_")}
    finally:
        if ended_by == "the stop file":
            stop_file.touch()
        server.join(60)
        get_settings.cache_clear()

    assert not errors and not server.is_alive()
    assert own not in _databases(test_db_dsn)


@pytest.mark.parametrize("platform", ["win32", "linux"])
def test_the_command_line_is_passed_to_the_server(monkeypatch, platform):
    seen = {}

    async def serve(port, origin, stop_file):
        seen.update(port=port, origin=origin, stop_file=stop_file)

    monkeypatch.setattr(e2e_server, "serve", serve)
    monkeypatch.setattr(sys, "platform", platform)
    argv = ["e2e_server", "--port", "1234", "--origin", "http://ui.test", "--stop-file", "stop"]
    monkeypatch.setattr(sys, "argv", argv)

    e2e_server.main()

    assert seen == {"port": 1234, "origin": "http://ui.test", "stop_file": Path("stop")}


def test_running_the_module_calls_main(monkeypatch, capsys):
    monkeypatch.setattr(sys, "argv", ["e2e_server", "--help"])
    monkeypatch.delitem(sys.modules, "backend.testing.e2e_server")
    with pytest.raises(SystemExit) as exit_info:
        runpy.run_module("backend.testing.e2e_server", run_name="__main__")
    assert exit_info.value.code == 0
    assert "--origin" in capsys.readouterr().out


def test_the_fakes_answer_like_the_services_they_replace():
    llm = fakes.FakeLLM(model="x")
    assert asyncio.run(llm.ainvoke("prompt")).content == fakes.THESIS
    assert llm.prompts == ["prompt"]
    assert fakes.price_series("ALPHAIND").equals(fakes.price_series("ALPHAIND"))
