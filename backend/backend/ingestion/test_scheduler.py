"""The loop that replaces the cron job: ingest when stale, and never die."""
import asyncio
import logging

import pytest

from backend.ingestion import scheduler
from backend.ingestion.failures import IngestionAlreadyRunning


def _loop(monkeypatch, stale: list, outcomes: list):
    """Runs the loop for one check per entry of `stale`, then cancels it."""
    runs = []

    async def needs_ingestion(pool):
        return stale.pop(0)

    async def run_ingestion(pool):
        runs.append(pool)
        outcome = outcomes.pop(0)
        if outcome:
            raise outcome

    async def sleep(seconds):
        assert seconds == scheduler.CHECK_INTERVAL_SECONDS
        if not stale:
            raise asyncio.CancelledError

    monkeypatch.setattr(scheduler, "needs_ingestion", needs_ingestion)
    monkeypatch.setattr(scheduler, "run_ingestion", run_ingestion)
    monkeypatch.setattr(scheduler.asyncio, "sleep", sleep)
    with pytest.raises(asyncio.CancelledError):
        asyncio.run(scheduler.ingestion_loop("pool"))
    return runs


def test_it_ingests_only_when_the_data_is_stale(monkeypatch):
    assert _loop(monkeypatch, [False, True, False], [None]) == ["pool"]


def test_a_failed_or_duplicate_run_does_not_stop_the_loop(monkeypatch, caplog):
    outcomes = [IngestionAlreadyRunning(), RuntimeError("AMFI is down"), None]
    with caplog.at_level(logging.ERROR, logger=scheduler.log.name):
        runs = _loop(monkeypatch, [True, True, True], outcomes)
    assert len(runs) == 3
    assert [r.message for r in caplog.records] == ["ingestion: background run failed"]


def test_shutdown_during_a_run_is_not_swallowed(monkeypatch):
    assert len(_loop(monkeypatch, [True, True], [asyncio.CancelledError()])) == 1
