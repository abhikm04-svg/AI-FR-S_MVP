"""run_ingestion and its CLI against a real database and a fake AMFI source."""
import asyncio
import runpy
import sys

import pytest

from backend.ingestion import nav_history, run
from backend.testing import fakes


@pytest.fixture(autouse=True)
def fake_sources(monkeypatch):
    fakes.install(monkeypatch.setattr)
    monkeypatch.setattr(nav_history._fetch_one_sync.retry, "sleep", lambda _: None)


def _failing(monkeypatch, how_many: int):
    """A source whose first `how_many` schemes always fail."""
    broken = set(list(fakes.SCHEMES)[:how_many])

    class Flaky(fakes.FakeMftool):
        def get_scheme_historical_nav(self, code):
            return None if code in broken else super().get_scheme_historical_nav(code)

    monkeypatch.setattr(run, "RobustMftool", Flaky)


async def _last_run(pool):
    async with pool.acquire() as conn:
        return await conn.fetchrow("SELECT * FROM ingestion_runs ORDER BY id DESC LIMIT 1")


async def test_a_limited_run_stores_only_those_schemes(db_pool):
    summary = await run.run_ingestion(db_pool, limit=2)

    assert (summary.total, summary.succeeded, summary.failed) == (2, 2, 0)
    assert summary.new_rows > 2000 and summary.failure_rate == 0.0


async def test_failed_schemes_are_counted_and_recorded(db_pool, monkeypatch):
    _failing(monkeypatch, 1)

    summary = await run.run_ingestion(db_pool)

    assert summary.failed == 1 and summary.failure_rate == pytest.approx(1 / len(fakes.SCHEMES))
    assert next(iter(fakes.SCHEMES)) in (await _last_run(db_pool))["failed_codes"]


async def test_a_second_run_writes_nothing_new(db_pool):
    await run.run_ingestion(db_pool)
    assert (await run.run_ingestion(db_pool)).new_rows == 0


async def test_a_crash_midway_marks_the_run_failed(db_pool, monkeypatch):
    async def disk_full(*_):
        raise OSError("disk full")

    monkeypatch.setattr(run, "write_deltas", disk_full)

    with pytest.raises(OSError):
        await run.run_ingestion(db_pool)
    assert (await _last_run(db_pool))["status"] == "failed"


async def test_a_crash_before_the_run_starts_records_nothing(db_pool, monkeypatch):
    async def no_catalog(*_):
        raise OSError("AMFI is down")

    monkeypatch.setattr(run, "sync_schemes", no_catalog)

    with pytest.raises(OSError):
        await run.run_ingestion(db_pool)
    assert await _last_run(db_pool) is None


def test_an_empty_summary_has_no_failures():
    assert run.IngestionSummary(run_id=1, total=0, succeeded=0, failed=0, new_rows=0).failure_rate == 0.0


def _main(monkeypatch, *args: str) -> int:
    monkeypatch.setattr(sys, "argv", ["run", *args])
    monkeypatch.setattr(run, "load_dotenv", lambda: None)
    with pytest.raises(SystemExit) as exit_info:
        run.main()
    return exit_info.value.code


@pytest.fixture
def cli_db(test_db_dsn, db_pool):
    """The CLI opens its own connections; db_pool empties the tables afterwards."""
    return test_db_dsn


@pytest.mark.parametrize("broken,code", [(0, 0), (8, 2)])
def test_the_cli_exit_code_says_whether_the_data_can_be_trusted(monkeypatch, cli_db, broken, code):
    _failing(monkeypatch, broken)
    assert _main(monkeypatch, "--dsn", cli_db, "--concurrency", "4") == code


def test_the_cli_needs_a_database_address(monkeypatch, capsys):
    monkeypatch.delenv("DATABASE_URL", raising=False)
    assert _main(monkeypatch) == 1
    assert "No DSN" in capsys.readouterr().err


def test_running_the_module_calls_the_cli(monkeypatch, capsys):
    monkeypatch.setattr(sys, "argv", ["run", "--help"])
    monkeypatch.delitem(sys.modules, "backend.ingestion.run")
    with pytest.raises(SystemExit) as exit_info:
        runpy.run_module("backend.ingestion.run", run_name="__main__")
    assert exit_info.value.code == 0
    assert "--limit" in capsys.readouterr().out
