"""CLI entrypoint + reusable runner for the ingestion pipeline.

Local usage (from the outer backend/ directory):
    python -m backend.ingestion.run
    python -m backend.ingestion.run --dsn "postgresql://..." --limit 20

The API also calls run_ingestion() in the background when data is stale (see
ingestion/scheduler.py), so the DB stays fresh without an external cron.
"""
from __future__ import annotations

import argparse
import asyncio
import logging
import os
import sys
import time
from dataclasses import dataclass
from typing import Optional

import asyncpg
from dotenv import load_dotenv

from backend.data.mftool_client import RobustMftool
from backend.db.apply_migrations import apply_migrations
from backend.db.connection import create_pool
from backend.ingestion.failures import build_failed_codes, fail_run, finish_run, start_run
from backend.ingestion.nav_history import (
    DEFAULT_CONCURRENCY,
    REQUESTS_PER_MINUTE,
    fetch_and_compute_deltas,
    fetch_first_nav_dates,
    fetch_last_nav_dates,
    write_deltas,
)
from backend.ingestion.schemes import sync_schemes

log = logging.getLogger(__name__)

# More than this fraction of schemes failing means the data is not trustworthy;
# the CLI exits non-zero so schedulers/CI surface it.
MAX_FAILURE_RATE = 0.10


@dataclass
class IngestionSummary:
    run_id: int
    total: int
    succeeded: int
    failed: int
    new_rows: int

    @property
    def failure_rate(self) -> float:
        return self.failed / self.total if self.total else 0.0


async def run_ingestion(
    pool: asyncpg.Pool, limit: Optional[int] = None, concurrency: int = DEFAULT_CONCURRENCY
) -> IngestionSummary:
    mf = RobustMftool()
    mf.disable_cache()  # each scheme is fetched once; caching every full history wastes memory
    run_id = None
    try:
        log.info("ingestion: syncing scheme catalog")
        scheme_count = await sync_schemes(pool, mf)
        log.info("ingestion: %d Direct+Growth schemes in mf_schemes", scheme_count)

        last_nav_dates = await fetch_last_nav_dates(pool)
        first_nav_dates = await fetch_first_nav_dates(pool)
        scheme_codes = list(last_nav_dates.keys())
        if limit:
            scheme_codes = scheme_codes[:limit]

        run_id = await start_run(pool, total_schemes=len(scheme_codes))
        log.info(
            "ingestion: run #%d started -- %d schemes, concurrency=%d, about %.0f min at the source's rate limit",
            run_id, len(scheme_codes), concurrency, len(scheme_codes) / REQUESTS_PER_MINUTE,
        )

        t0 = time.perf_counter()
        results = await fetch_and_compute_deltas(
            mf, scheme_codes, last_nav_dates, concurrency=concurrency, first_nav_dates=first_nav_dates
        )
        elapsed = time.perf_counter() - t0

        errors = [(r.scheme_code, r.error) for r in results if r.error]
        succeeded = len(results) - len(errors)
        total_new_rows = sum(len(r.delta_rows) for r in results)

        await write_deltas(pool, results)
        await finish_run(
            pool,
            run_id,
            succeeded=succeeded,
            failed=len(errors),
            failed_codes=build_failed_codes(errors),
        )

        log.info(
            "ingestion: run #%d done in %.1fs -- %d succeeded, %d failed, %d new NAV rows",
            run_id, elapsed, succeeded, len(errors), total_new_rows,
        )
        if errors:
            shown = ", ".join(code for code, _ in errors[:10])
            log.warning("ingestion: failed schemes (first 10): %s", shown)
        return IngestionSummary(
            run_id=run_id,
            total=len(scheme_codes),
            succeeded=succeeded,
            failed=len(errors),
            new_rows=total_new_rows,
        )
    except Exception as exc:
        if run_id is not None:
            await fail_run(pool, run_id, str(exc))
        raise


async def _cli(dsn: str, limit: Optional[int], concurrency: int) -> int:
    await apply_migrations(dsn)
    pool = await create_pool(dsn)
    try:
        summary = await run_ingestion(pool, limit, concurrency)
    finally:
        await pool.close()
    if summary.failure_rate > MAX_FAILURE_RATE:
        log.error(
            "ingestion: failure rate %.1f%% exceeds %.0f%% -- see ingestion_runs #%d",
            summary.failure_rate * 100, MAX_FAILURE_RATE * 100, summary.run_id,
        )
        return 2
    return 0


def main() -> None:
    load_dotenv()
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(name)s %(message)s")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dsn", default=os.getenv("DATABASE_URL"))
    parser.add_argument(
        "--limit", type=int, default=None, help="Only sync the first N schemes (for testing)."
    )
    parser.add_argument("--concurrency", type=int, default=DEFAULT_CONCURRENCY)
    args = parser.parse_args()

    if not args.dsn:
        print("No DSN provided. Pass --dsn or set DATABASE_URL.", file=sys.stderr)
        sys.exit(1)

    sys.exit(asyncio.run(_cli(args.dsn, args.limit, args.concurrency)))


if __name__ == "__main__":
    main()
