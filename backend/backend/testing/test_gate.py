"""The gate is tested with stand-in commands and servers; the gate run itself is
what exercises the real ones."""
import io
import json
import runpy
import socket
import sys
import urllib.error
from email.message import Message

import pytest

from backend.testing import gate


@pytest.fixture
def commands(monkeypatch):
    """Records what would be run instead of running it."""
    ran = []
    monkeypatch.setattr(gate, "run", lambda argv, cwd, env=None: ran.append((argv, cwd, env)))
    monkeypatch.setattr(gate, "ensure_database", lambda: ran.append((["database"], None, None)))
    return ran


def _lines(commands) -> list[str]:
    return [" ".join(argv) for argv, _, _ in commands]


def test_a_command_that_fails_fails_the_gate(tmp_path):
    gate.run([sys.executable, "-c", "import os; assert os.environ['GATE_X'] == '1'"], tmp_path, {"GATE_X": "1"})
    with pytest.raises(gate.GateFailure, match="exited with 3"):
        gate.run([sys.executable, "-c", "raise SystemExit(3)"], tmp_path)


def test_the_backend_stage_rejects_skips_and_requires_coverage(commands):
    gate.backend_stage()
    lines = _lines(commands)
    assert lines[0] == "database"
    assert any("pytest" in line and "-p backend.testing.noskip" in line for line in lines)
    assert lines[-1].endswith("coverage report")


def test_the_frontend_and_browser_stages(commands):
    gate.frontend_stage()
    gate.browser_stage()
    assert _lines(commands) == ["npm run build", "npm test", "database", "npm run e2e"]
    assert commands[-1][2] == {"PYTHON": sys.executable}


def test_the_live_stage_runs_the_real_services_test(commands):
    gate.live_stage()
    assert _lines(commands) == ["database", "npm run live"]
    assert commands[-1][2] == {"PYTHON": sys.executable}


def test_the_live_stage_runs_only_when_it_is_named(monkeypatch):
    ran = []
    monkeypatch.setattr(gate, "STAGES", {"a": lambda: ran.append("a"), "live": lambda: ran.append("live")})

    assert gate.main([]) == 0
    assert ran == ["a"]
    assert gate.main(["live"]) == 0
    assert ran == ["a", "live"]
    assert "live" in gate.OPT_IN


def test_a_listening_database_is_used_as_is(monkeypatch):
    ran = []
    monkeypatch.setattr(gate, "run", lambda *a: ran.append(a))
    with socket.socket() as server:
        server.bind(("127.0.0.1", 0))
        server.listen()
        monkeypatch.setenv("DATABASE_URL", f"postgresql://u:p@127.0.0.1:{server.getsockname()[1]}/d")
        gate.ensure_database()
    assert ran == []


def test_without_a_database_the_compose_one_is_started(monkeypatch):
    ran = []
    monkeypatch.setattr(gate, "run", lambda argv, cwd: ran.append(argv))

    def refused(*_, **__):
        raise ConnectionRefusedError

    monkeypatch.setattr(gate.socket, "create_connection", refused)
    gate.ensure_database()
    assert ran == [["docker", "compose", "up", "-d", "--wait", "db"]]


class Response(io.BytesIO):
    status = 200
    headers = {"x": "y"}


def test_fetch_returns_error_statuses_as_answers(monkeypatch):
    monkeypatch.setattr(gate.urllib.request, "urlopen", lambda request, timeout: Response(b"hello"))
    assert gate.fetch("http://x/") == (200, {"x": "y"}, "hello")

    def not_found(request, timeout):
        raise urllib.error.HTTPError("http://x/", 404, "no", Message(), io.BytesIO(b"gone"))

    monkeypatch.setattr(gate.urllib.request, "urlopen", not_found)
    status, _, body = gate.fetch("http://x/")
    assert (status, body) == (404, "gone")


def _containers(**broken):
    """A stand-in for the running containers; `broken` overrides one answer."""
    page = '<div id="root"></div><script src="/assets/app.js"></script>'
    sessions = []

    def fetch(url, *, data=None, headers=None, method=None):
        path = url.removeprefix(gate.SMOKE_API).removeprefix(gate.SMOKE_WEB)
        web = url.startswith(gate.SMOKE_WEB)
        if path == "/health":
            return 200, {}, broken.get("health", json.dumps({"status": "ok"}))
        if web:
            if path.endswith(".js"):
                return 200, {}, broken.get("bundle", f'const api="{gate.SMOKE_API}"')
            return 200, {}, broken.get("deep_link", page) if path == "/history" else broken.get("page", page)
        if method == "OPTIONS":
            return 200, {"access-control-allow-origin": broken.get("origin", gate.SMOKE_WEB)}, ""
        if data:
            sessions.append({"id": "s1"})
            return broken.get("create", 200), {}, json.dumps(sessions[-1])
        return 200, {}, json.dumps(broken.get("listed", sessions))

    return fetch


def test_working_containers_pass_every_check(monkeypatch, capsys):
    monkeypatch.setattr(gate, "fetch", _containers())
    gate.check_containers()
    assert capsys.readouterr().out.count("  ok  ") == 7


@pytest.mark.parametrize(
    "broken",
    [
        {"health": '{"status": "starting"}'},
        {"page": "nginx welcome"},
        {"deep_link": "404 Not Found"},
        {"bundle": 'const api="http://localhost:8000"'},
        {"origin": None},
        {"create": 500},
        {"listed": []},
    ],
    ids=lambda broken: next(iter(broken)),
)
def test_each_broken_behaviour_is_caught(monkeypatch, broken):
    monkeypatch.setattr(gate, "fetch", _containers(**broken))
    with pytest.raises(gate.GateFailure, match="container check failed"):
        gate.check_containers()


def test_it_waits_for_the_api_and_gives_up_eventually(monkeypatch):
    answers = iter([OSError("refused"), (503, {}, ""), (200, {}, "")])

    def fetch(url):
        answer = next(answers)
        if isinstance(answer, Exception):
            raise answer
        return answer

    monkeypatch.setattr(gate, "fetch", fetch)
    monkeypatch.setattr(gate.time, "sleep", lambda _: None)
    gate._wait_for_api()

    monkeypatch.setattr(gate, "fetch", lambda url: (503, {}, ""))
    monkeypatch.setattr(gate, "SMOKE_START_TIMEOUT_S", -1)
    with pytest.raises(gate.GateFailure, match="never became healthy"):
        gate._wait_for_api()


def test_the_container_stage_starts_clean_and_always_cleans_up(commands, monkeypatch):
    monkeypatch.setattr(gate, "check_containers", lambda: None)
    gate.docker_stage()
    lines = _lines(commands)
    assert [line.split()[-1] for line in lines] == ["--remove-orphans", "--wait", "--remove-orphans"]
    assert all("-p finagents-smoke" in line for line in lines)


def test_a_failing_container_stage_shows_the_logs_first(commands, monkeypatch):
    def broken():
        raise gate.GateFailure("broken")

    monkeypatch.setattr(gate, "check_containers", broken)
    with pytest.raises(gate.GateFailure):
        gate.docker_stage()
    lines = _lines(commands)
    assert " logs " in lines[-2] and " down " in lines[-1]


def test_every_stage_runs_and_one_failure_fails_the_gate(monkeypatch, capsys):
    ran = []

    def fails():
        ran.append("a")
        raise gate.GateFailure("tests failed")

    monkeypatch.setattr(gate, "STAGES", {"a": fails, "b": lambda: ran.append("b")})

    assert gate.main([]) == 1
    assert ran == ["a", "b"]
    assert "GATE FAILED" in capsys.readouterr().out

    assert gate.main(["b"]) == 0
    assert "GATE PASSED" in capsys.readouterr().out


def test_an_unknown_stage_is_refused(monkeypatch, capsys):
    monkeypatch.setattr(sys, "argv", ["gate", "lint"])
    assert gate.main() == 2
    assert "Unknown stage(s): lint" in capsys.readouterr().err


def test_running_the_module_calls_main(monkeypatch):
    monkeypatch.setattr(sys, "argv", ["gate", "no-such-stage"])
    monkeypatch.delitem(sys.modules, "backend.testing.gate")
    with pytest.raises(SystemExit) as exit_info:
        runpy.run_module("backend.testing.gate", run_name="__main__")
    assert exit_info.value.code == 2
