"""In-process replacement for the old GitHub Actions cron (which can't reach a
local database): while the API is up, re-ingest whenever data is stale."""
from __future__ import annotations

import asyncio
import logging

import asyncpg

from backend.ingestion.failures import IngestionAlreadyRunning, needs_ingestion
from backend.ingestion.run import run_ingestion

log = logging.getLogger(__name__)

CHECK_INTERVAL_SECONDS = 3600


async def ingestion_loop(pool: asyncpg.Pool) -> None:
    while True:
        try:
            if await needs_ingestion(pool):
                log.info("ingestion: data is stale, starting background run")
                await run_ingestion(pool)
        except IngestionAlreadyRunning:
            pass
        except asyncio.CancelledError:
            raise
        except Exception:
            log.exception("ingestion: background run failed")
        await asyncio.sleep(CHECK_INTERVAL_SECONDS)
