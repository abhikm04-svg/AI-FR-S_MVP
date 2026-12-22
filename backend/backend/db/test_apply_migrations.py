import asyncio
import runpy
import sys

import asyncpg
import pytest

from backend.db import apply_migrations as migrations

PROBE = "9999_gate_probe.sql"


def _execute(dsn: str, sql: str):
    async def go():
        conn = await asyncpg.connect(dsn)
        try:
            return await conn.fetchval(sql)
        finally:
            await conn.close()

    return asyncio.run(go())


@pytest.fixture
def pending(test_db_dsn, tmp_path, monkeypatch):
    """One migration the throwaway database has not seen yet."""
    (tmp_path / PROBE).write_text("CREATE TABLE gate_probe (id int);", encoding="utf-8")
    monkeypatch.setattr(migrations, "MIGRATIONS_DIR", tmp_path)
    yield test_db_dsn
    _execute(test_db_dsn, "DROP TABLE IF EXISTS gate_probe")
    _execute(test_db_dsn, f"DELETE FROM schema_migrations WHERE filename = '{PROBE}'")


def _main(monkeypatch, *args: str) -> None:
    monkeypatch.setattr(sys, "argv", ["apply_migrations", *args])
    migrations.main()


def _exists(dsn: str) -> bool:
    return _execute(dsn, "SELECT to_regclass('gate_probe') IS NOT NULL")


def test_dry_run_then_apply_then_nothing_left(pending, monkeypatch, capsys):
    _main(monkeypatch, "--dsn", pending, "--dry-run")
    assert f"Would apply {PROBE}" in capsys.readouterr().out and not _exists(pending)

    _main(monkeypatch, "--dsn", pending)
    assert f"Applied {PROBE}" in capsys.readouterr().out and _exists(pending)

    _main(monkeypatch, "--dsn", pending)
    assert "Nothing to apply" in capsys.readouterr().out


def test_a_failing_migration_leaves_nothing_behind(pending, tmp_path):
    (tmp_path / PROBE).write_text("CREATE TABLE gate_probe (id int); SELECT 1 / 0;", encoding="utf-8")

    with pytest.raises(asyncpg.DivisionByZeroError):
        asyncio.run(migrations.apply_migrations(pending))

    assert not _exists(pending)
    assert _execute(pending, f"SELECT count(*) FROM schema_migrations WHERE filename = '{PROBE}'") == 0


def test_it_needs_a_database_address(monkeypatch, capsys):
    monkeypatch.delenv("DATABASE_URL", raising=False)
    with pytest.raises(SystemExit) as exit_info:
        _main(monkeypatch)
    assert exit_info.value.code == 1
    assert "No DSN" in capsys.readouterr().err


def test_running_the_module_calls_the_cli(monkeypatch, capsys):
    monkeypatch.setattr(sys, "argv", ["apply_migrations", "--help"])
    monkeypatch.delitem(sys.modules, "backend.db.apply_migrations")
    with pytest.raises(SystemExit) as exit_info:
        runpy.run_module("backend.db.apply_migrations", run_name="__main__")
    assert exit_info.value.code == 0
    assert "--dry-run" in capsys.readouterr().out
