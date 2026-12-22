import pytest

from backend.ingestion.failures import (
    MIN_RETRY_HOURS,
    IngestionAlreadyRunning,
    fail_run,
    finish_run,
    needs_ingestion,
    start_run,
)
from backend.ingestion.nav_history import write_deltas


async def _completed_run(pool, total: int, succeeded: int) -> None:
    async with pool.acquire() as conn:
        await conn.executemany(
            "INSERT INTO mf_schemes (scheme_code, scheme_name) VALUES ($1, $1) ON CONFLICT DO NOTHING",
            [(str(i),) for i in range(total)],
        )
    run_id = await start_run(pool, total_schemes=total)
    await finish_run(pool, run_id, succeeded=succeeded, failed=total - succeeded, failed_codes=[])
    async with pool.acquire() as conn:
        # Old enough that the retry back-off no longer applies, recent enough to count as fresh.
        await conn.execute(
            "UPDATE ingestion_runs SET started_at = now() - make_interval(hours => $1) WHERE id = $2",
            MIN_RETRY_HOURS + 1,
            run_id,
        )


@pytest.mark.parametrize("succeeded, stale", [(10, False), (9, False), (6, True)])
async def test_a_run_that_mostly_failed_does_not_make_the_data_fresh(db_pool, succeeded, stale):
    await _completed_run(db_pool, total=10, succeeded=succeeded)
    assert await needs_ingestion(db_pool) is stale


async def test_only_one_run_can_be_in_progress(db_pool):
    await start_run(db_pool)
    with pytest.raises(IngestionAlreadyRunning):
        await start_run(db_pool)


async def test_a_crashed_run_records_why(db_pool):
    run_id = await start_run(db_pool)
    await fail_run(db_pool, run_id, "database went away")
    async with db_pool.acquire() as conn:
        row = await conn.fetchrow("SELECT status, failed_codes FROM ingestion_runs WHERE id = $1", run_id)
    assert row["status"] == "failed" and "database went away" in row["failed_codes"]


async def test_writing_an_empty_sync_changes_nothing(db_pool):
    await write_deltas(db_pool, [])
    async with db_pool.acquire() as conn:
        assert await conn.fetchval("SELECT count(*) FROM mf_nav_prices") == 0
