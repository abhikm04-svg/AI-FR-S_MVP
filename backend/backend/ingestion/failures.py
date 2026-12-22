"""ingestion_runs bookkeeping -- failures are recorded in Postgres, not just
printed to a log that nobody tails.
"""
from __future__ import annotations

import json
from datetime import datetime, timezone
from typing import Optional

import asyncpg

# A 'running' row older than this is a crashed process, not a live run.
STALE_RUN_HOURS = 6
# Don't re-attempt ingestion more often than this, even if every attempt fails.
MIN_RETRY_HOURS = 6
MAX_DATA_AGE_HOURS = 24


class IngestionAlreadyRunning(RuntimeError):
    pass


async def start_run(pool: asyncpg.Pool, total_schemes: Optional[int] = None) -> int:
    async with pool.acquire() as conn:
        await conn.execute(
            """
            UPDATE ingestion_runs
            SET status = 'failed', finished_at = now(),
                failed_codes = failed_codes || '[{"error": "run abandoned (process crashed)"}]'::jsonb
            WHERE status = 'running' AND started_at < now() - make_interval(hours => $1)
            """,
            STALE_RUN_HOURS,
        )
        try:
            row = await conn.fetchrow(
                """
                INSERT INTO ingestion_runs (started_at, status, total_schemes)
                VALUES (now(), 'running', $1)
                RETURNING id
                """,
                total_schemes,
            )
        except asyncpg.UniqueViolationError as exc:
            raise IngestionAlreadyRunning("Another ingestion run is already in progress") from exc
    return row["id"]


async def needs_ingestion(pool: asyncpg.Pool) -> bool:
    """True when no completed run that fetched (nearly) the whole catalog exists
    within MAX_DATA_AGE_HOURS -- so neither a `--limit` test run nor a mostly
    failed one makes the data look fresh -- and nothing has been attempted
    within MIN_RETRY_HOURS."""
    async with pool.acquire() as conn:
        return await conn.fetchval(
            """
            SELECT NOT EXISTS (
                SELECT 1 FROM ingestion_runs
                WHERE (status = 'completed'
                       AND started_at > now() - make_interval(hours => $1)
                       AND total_schemes > 0
                       AND total_schemes >= 0.9 * (SELECT count(*) FROM mf_schemes)
                       AND succeeded >= 0.9 * total_schemes)
                   OR (started_at > now() - make_interval(hours => $2))
            )
            """,
            MAX_DATA_AGE_HOURS,
            MIN_RETRY_HOURS,
        )


def build_failed_codes(errors: list[tuple[str, str]]) -> list[dict]:
    now = datetime.now(timezone.utc).isoformat()
    return [{"code": code, "error": error, "at": now} for code, error in errors]


async def finish_run(
    pool: asyncpg.Pool,
    run_id: int,
    succeeded: int,
    failed: int,
    failed_codes: list[dict],
) -> None:
    async with pool.acquire() as conn:
        await conn.execute(
            """
            UPDATE ingestion_runs
            SET finished_at = now(),
                status = 'completed',
                succeeded = $2,
                failed = $3,
                failed_codes = $4::jsonb
            WHERE id = $1
            """,
            run_id,
            succeeded,
            failed,
            json.dumps(failed_codes),
        )


async def fail_run(pool: asyncpg.Pool, run_id: int, error_message: str) -> None:
    """The run itself crashed (e.g. lost DB connection), as opposed to
    individual scheme fetch failures, which go through finish_run's
    failed_codes instead."""
    async with pool.acquire() as conn:
        await conn.execute(
            """
            UPDATE ingestion_runs
            SET finished_at = now(),
                status = 'failed',
                failed_codes = failed_codes || $2::jsonb
            WHERE id = $1
            """,
            run_id,
            json.dumps([{"error": error_message}]),
        )
