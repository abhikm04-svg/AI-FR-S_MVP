"""The gate: `python -m backend.testing.gate [stage ...]` from backend/.

A change is done only when every stage passes. A skipped test or an untested
line fails it just as a failing test does.

  backend   tests with no skips, 100% line and branch coverage
  frontend  type-check and build; tests with no skips, 100% coverage
  browser   the real UI and API, fake outside services, in a real browser
  docker    the containers build and start from an empty database

One stage runs only when named, because it depends on other people's servers:

  live      the real application against the real NSE, Yahoo, fund-price database
            and Gemini, in a real browser (needs the ingested fund prices and a
            working GEMINI_API_KEY and GEMINI_MODEL)
"""
from __future__ import annotations

import json
import os
import re
import shutil
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid
from pathlib import Path
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[3]
BACKEND = ROOT / "backend"
UI = ROOT / "UI"
DEFAULT_DSN = "postgresql://finagents:finagents@127.0.0.1:5432/finagents"

SMOKE_API = "http://127.0.0.1:18000"
SMOKE_WEB = "http://127.0.0.1:13000"
SMOKE_COMPOSE = [
    "docker", "compose", "-p", "finagents-smoke",
    "-f", str(ROOT / "docker-compose.yml"),
    "-f", str(Path(__file__).with_name("compose.smoke.yml")),
]
SMOKE_START_TIMEOUT_S = 120


class GateFailure(Exception):
    pass


def run(argv: list[str], cwd: Path, env: dict[str, str] | None = None) -> None:
    program = shutil.which(argv[0]) or argv[0]  # npm is npm.cmd on Windows
    print(f"\n$ {' '.join(argv)}", flush=True)
    code = subprocess.run([program, *argv[1:]], cwd=cwd, env={**os.environ, **(env or {})}).returncode
    if code != 0:
        raise GateFailure(f"`{' '.join(argv)}` exited with {code}")


def ensure_database() -> None:
    """Uses the Postgres already listening, else starts the compose one."""
    url = urlsplit(os.getenv("DATABASE_URL", DEFAULT_DSN))
    try:
        socket.create_connection((url.hostname, url.port or 5432), timeout=2).close()
    except OSError:
        run(["docker", "compose", "up", "-d", "--wait", "db"], ROOT)


def backend_stage() -> None:
    ensure_database()
    python = sys.executable
    run([python, "-m", "coverage", "erase"], BACKEND)
    run([python, "-m", "coverage", "run", "-m", "pytest", "-q", "-p", "backend.testing.noskip"], BACKEND)
    run([python, "-m", "coverage", "report"], BACKEND)


def frontend_stage() -> None:
    run(["npm", "run", "build"], UI)
    run(["npm", "test"], UI)


def browser_stage() -> None:
    ensure_database()
    run(["npm", "run", "e2e"], UI, {"PYTHON": sys.executable})


def live_stage() -> None:
    ensure_database()
    run(["npm", "run", "live"], UI, {"PYTHON": sys.executable})


def fetch(url: str, *, data: bytes | None = None, headers: dict[str, str] | None = None, method: str | None = None):
    """(status, headers, text) -- an HTTP error status is an answer, not an exception."""
    request = urllib.request.Request(url, data=data, headers=headers or {}, method=method)
    try:
        with urllib.request.urlopen(request, timeout=10) as response:
            return response.status, response.headers, response.read().decode()
    except urllib.error.HTTPError as error:
        return error.code, error.headers, error.read().decode()


def _expect(condition: bool, what: str) -> None:
    if not condition:
        raise GateFailure(f"container check failed: {what}")
    print(f"  ok  {what}")


def _wait_for_api() -> None:
    deadline = time.monotonic() + SMOKE_START_TIMEOUT_S
    while True:
        try:
            if fetch(f"{SMOKE_API}/health")[0] == 200:
                return
        except OSError:
            pass
        if time.monotonic() > deadline:
            raise GateFailure("the API container never became healthy")
        time.sleep(1)


def check_containers() -> None:
    _wait_for_api()
    _expect(json.loads(fetch(f"{SMOKE_API}/health")[2]) == {"status": "ok"}, "the API answers its health check")

    status, _, page = fetch(f"{SMOKE_WEB}/")
    _expect(status == 200 and 'id="root"' in page, "the web server serves the app")
    _expect(fetch(f"{SMOKE_WEB}/history")[2] == page, "a deep link serves the app too")

    bundles = re.findall(r'src="(/assets/[^"]+\.js)"', page)
    _expect(
        any(SMOKE_API in fetch(SMOKE_WEB + path)[2] for path in bundles),
        "the built app calls the API it was configured with",
    )

    preflight = {
        "Origin": SMOKE_WEB,
        "Access-Control-Request-Method": "POST",
        "Access-Control-Request-Headers": "content-type,x-user-id",
    }
    _, headers, _ = fetch(f"{SMOKE_API}/api/sessions", headers=preflight, method="OPTIONS")
    _expect(headers.get("access-control-allow-origin") == SMOKE_WEB, "the browser is allowed to call the API")

    # Creating and listing a session proves the migrations ran on the empty database.
    identity = {"X-User-Id": str(uuid.uuid4()), "Content-Type": "application/json"}
    profile = {
        "instruments": ["Stocks"],
        "risk": "Moderate",
        "target_return": "12",
        "goal_type": "retirement",
        "horizon_years": 20,
    }
    status, _, body = fetch(f"{SMOKE_API}/api/sessions", data=json.dumps(profile).encode(), headers=identity)
    _expect(status == 200, "a session can be created")
    listed = json.loads(fetch(f"{SMOKE_API}/api/sessions", headers=identity)[2])
    _expect([s["id"] for s in listed] == [json.loads(body)["id"]], "and is found again")


def docker_stage() -> None:
    down = [*SMOKE_COMPOSE, "down", "--volumes", "--remove-orphans"]
    run(down, ROOT)  # start from an empty volume
    try:
        run([*SMOKE_COMPOSE, "up", "--build", "--detach", "--wait"], ROOT)
        check_containers()
    except GateFailure:
        run([*SMOKE_COMPOSE, "logs", "--tail", "60"], ROOT)
        raise
    finally:
        run(down, ROOT)


STAGES = {
    "backend": backend_stage,
    "frontend": frontend_stage,
    "browser": browser_stage,
    "docker": docker_stage,
    "live": live_stage,
}
OPT_IN = {"live"}  # not part of a plain `gate` run


def main(argv: list[str] | None = None) -> int:
    names = (sys.argv[1:] if argv is None else argv) or [name for name in STAGES if name not in OPT_IN]
    unknown = [name for name in names if name not in STAGES]
    if unknown:
        print(f"Unknown stage(s): {', '.join(unknown)}. Choose from: {', '.join(STAGES)}", file=sys.stderr)
        return 2

    results: dict[str, str] = {}
    for name in names:
        print(f"\n===== {name} =====", flush=True)
        try:
            STAGES[name]()
            results[name] = "PASS"
        except (GateFailure, OSError) as failure:
            results[name] = f"FAIL: {failure}"

    print("\n===== gate =====")
    for name, result in results.items():
        print(f"  {name:<9} {result}")
    passed = all(result == "PASS" for result in results.values())
    print("GATE PASSED" if passed else "GATE FAILED")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
