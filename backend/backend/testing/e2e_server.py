"""The real API over fake outside services and a throwaway database, for browser
tests: `python -m backend.testing.e2e_server --port 8765 --origin http://...
--stop-file path`.

It stops, and drops its database, once the stop file exists -- a signal that
behaves the same on Windows and Linux. (Waiting on stdin instead deadlocks
Windows when numpy loads.) It also stops by itself after MAX_LIFETIME_S, so an
abandoned run cannot linger.
"""
from __future__ import annotations

import argparse
import asyncio
import json
import os
import sys
import time
import uuid
from pathlib import Path
from typing import Callable
from urllib.parse import urlsplit, urlunsplit

import asyncpg
import uvicorn

DEFAULT_DSN = "postgresql://finagents:finagents@127.0.0.1:5432/finagents"
MAX_LIFETIME_S = 15 * 60


async def serve(
    port: int,
    origin: str,
    stop_file: Path,
    set_attr: Callable[[object, str, object], None] = setattr,
) -> None:
    parts = urlsplit(os.getenv("DATABASE_URL", DEFAULT_DSN))
    admin_dsn = urlunsplit(parts._replace(path="/postgres"))
    name = f"finagents_e2e_{uuid.uuid4().hex[:12]}"
    dsn = urlunsplit(parts._replace(path=f"/{name}"))

    admin = await asyncpg.connect(admin_dsn)
    try:
        await admin.execute(f'CREATE DATABASE "{name}"')
        os.environ.update(DATABASE_URL=dsn, GEMINI_API_KEY="fake-key", CORS_ORIGINS=json.dumps([origin]))

        # Imported only now: the app reads its settings as it is imported.
        from backend.api import main
        from backend.core.config import get_settings
        from backend.db.apply_migrations import apply_migrations
        from backend.db.connection import create_pool
        from backend.ingestion.run import run_ingestion
        from backend.testing import fakes

        get_settings.cache_clear()
        fakes.install(set_attr)
        set_attr(main, "ChatGoogleGenerativeAI", fakes.FakeLLM)

        # Load the funds before serving, so no request can arrive too early.
        await apply_migrations(dsn)
        pool = await create_pool(dsn, max_size=4)
        try:
            await run_ingestion(pool)
        finally:
            await pool.close()

        server = uvicorn.Server(
            uvicorn.Config(main.create_app(), host="127.0.0.1", port=port, log_level="warning")
        )

        async def watch_for_stop() -> None:
            deadline = time.monotonic() + MAX_LIFETIME_S
            while not stop_file.exists() and time.monotonic() < deadline:
                await asyncio.sleep(0.1)
            server.should_exit = True

        watcher = asyncio.create_task(watch_for_stop())
        try:
            await server.serve()
        finally:
            watcher.cancel()
    finally:
        await admin.execute(f'DROP DATABASE IF EXISTS "{name}" WITH (FORCE)')
        await admin.close()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, required=True)
    parser.add_argument("--origin", required=True, help="Where the UI under test is served from.")
    parser.add_argument("--stop-file", type=Path, required=True)
    args = parser.parse_args()

    loop_factory = asyncio.SelectorEventLoop if sys.platform == "win32" else None
    asyncio.run(serve(args.port, args.origin, args.stop_file), loop_factory=loop_factory)


if __name__ == "__main__":
    main()
