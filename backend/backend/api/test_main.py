import asyncio
import runpy
import sys

import pytest
import uvicorn

from backend.core.config import get_settings


@pytest.fixture
def settings_env(monkeypatch):
    monkeypatch.setenv("DATABASE_URL", "postgresql://u:p@127.0.0.1:1/none")
    monkeypatch.setenv("GEMINI_API_KEY", "fake-key")
    get_settings.cache_clear()
    yield
    get_settings.cache_clear()


def _execute(monkeypatch, module: str, **kwargs):
    """Runs a module's top level afresh without replacing the imported one."""
    monkeypatch.delitem(sys.modules, module, raising=False)
    return runpy.run_module(module, **kwargs)


@pytest.mark.parametrize("platform,expected", [("win32", 1), ("linux", 0)])
def test_only_windows_needs_a_different_event_loop(monkeypatch, settings_env, platform, expected):
    chosen = []
    monkeypatch.setattr(sys, "platform", platform)
    monkeypatch.setattr(asyncio, "WindowsSelectorEventLoopPolicy", lambda: "selector", raising=False)
    monkeypatch.setattr(asyncio, "set_event_loop_policy", chosen.append)

    namespace = _execute(monkeypatch, "backend.api.main")

    assert chosen == ["selector"] * expected
    assert namespace["app"].title == "FinAgents India API"


@pytest.mark.parametrize("platform", ["win32", "linux"])
def test_the_dev_server_serves_the_app_on_port_8000(monkeypatch, platform):
    served = []

    class FakeServer:
        def __init__(self, config):
            self.config = config

        async def serve(self):
            served.append((self.config.app, self.config.host, self.config.port))

    monkeypatch.setattr(sys, "platform", platform)
    monkeypatch.setattr(uvicorn, "Server", FakeServer)

    _execute(monkeypatch, "backend.api.__main__", run_name="__main__")

    assert served == [("backend.api.main:app", "127.0.0.1", 8000)]


def test_importing_the_dev_server_module_starts_nothing(monkeypatch):
    monkeypatch.setattr(uvicorn, "Server", None)  # would fail if it were used
    assert "_serve" in _execute(monkeypatch, "backend.api.__main__")
