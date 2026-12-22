"""The real API for the live test: real NSE, Yahoo and AMFI data from the local
database, and real Gemini. `python -m backend.testing.live_server --port 8765
--origin http://... --stop-file path --user-id UUID`.

Unlike e2e_server it uses the database in DATABASE_URL as it is -- the ten years
of fund prices take minutes to load, so a throwaway copy is not an option. What
it takes care of instead is leaving no trace: when it stops (the stop file
exists, or MAX_LIFETIME_S has passed) it deletes everything `--user-id` created
and nothing else.
"""
from __future__ import annotations

import argparse
import asyncio
import json
import os
import sys
import time
from pathlib import Path

import asyncpg
import uvicorn

MAX_LIFETIME_S = 30 * 60
CHECKPOINT_TABLES = ("checkpoint_writes", "checkpoint_blobs", "checkpoints")


async def forget_investor(dsn: str, user_id: str) -> int:
    """Deletes the investor's sessions and their saved graph state; returns how
    many sessions that was. The graph state is keyed by each session's thread."""
    conn = await asyncpg.connect(dsn)
    try:
        async with conn.transaction():
            threads = [
                row["thread_id"]
                for row in await conn.fetch("SELECT thread_id FROM analysis_sessions WHERE user_id = $1", user_id)
            ]
            for table in CHECKPOINT_TABLES:
                await conn.execute(f"DELETE FROM {table} WHERE thread_id = ANY($1::text[])", threads)
            deleted = await conn.execute("DELETE FROM analysis_sessions WHERE user_id = $1", user_id)
        return int(deleted.split()[-1])
    finally:
        await conn.close()


async def serve(port: int, origin: str, stop_file: Path, user_id: str) -> None:
    os.environ["CORS_ORIGINS"] = json.dumps([origin])

    # Imported only now: the app reads its settings as it is imported.
    from backend.api import main as api
    from backend.core.config import get_settings

    get_settings.cache_clear()
    dsn = get_settings().database_url
    server = uvicorn.Server(uvicorn.Config(api.create_app(), host="127.0.0.1", port=port, log_level="warning"))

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
        print(f"removed {await forget_investor(dsn, user_id)} session(s) of the live test", flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, required=True)
    parser.add_argument("--origin", required=True, help="Where the UI under test is served from.")
    parser.add_argument("--stop-file", type=Path, required=True)
    parser.add_argument("--user-id", required=True, help="The investor whose sessions are removed on exit.")
    args = parser.parse_args()

    loop_factory = asyncio.SelectorEventLoop if sys.platform == "win32" else None
    asyncio.run(serve(args.port, args.origin, args.stop_file, args.user_id), loop_factory=loop_factory)


if __name__ == "__main__":
    main()
