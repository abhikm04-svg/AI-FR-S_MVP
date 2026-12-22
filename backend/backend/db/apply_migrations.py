"""
Applies the SQL files in migrations/ against a Postgres database, in filename
order, skipping any already recorded in schema_migrations. Each migration runs
in its own transaction. A Postgres advisory lock serializes concurrent callers
(e.g. the API and the ingestion container starting together).

The API applies pending migrations itself on startup (api/main.py lifespan), so
running this by hand is only needed for the ingestion CLI against a fresh DB or
for a dry run.

Usage (from the outer backend/ directory):
    python -m backend.db.apply_migrations --dsn "postgresql://..."
    # or: DATABASE_URL="postgresql://..." python -m backend.db.apply_migrations
    python -m backend.db.apply_migrations --dry-run
"""
from __future__ import annotations

import argparse
import asyncio
import os
import sys
from pathlib import Path

import asyncpg

MIGRATIONS_DIR = Path(__file__).parent / "migrations"
_ADVISORY_LOCK_KEY = 7_201_900_001

CREATE_TRACKING_TABLE = """
CREATE TABLE IF NOT EXISTS schema_migrations (
    filename   TEXT PRIMARY KEY,
    applied_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
"""


def pending_migrations(already_applied: set[str]) -> list[Path]:
    all_files = sorted(MIGRATIONS_DIR.glob("*.sql"))
    return [f for f in all_files if f.name not in already_applied]


async def apply_pending(conn: asyncpg.Connection, dry_run: bool = False) -> list[str]:
    """Applies every unrecorded migration; returns the filenames applied (or
    that would be applied, for a dry run)."""
    await conn.execute("SELECT pg_advisory_lock($1)", _ADVISORY_LOCK_KEY)
    try:
        await conn.execute(CREATE_TRACKING_TABLE)
        rows = await conn.fetch("SELECT filename FROM schema_migrations")
        to_run = pending_migrations({r["filename"] for r in rows})

        applied: list[str] = []
        for path in to_run:
            if not dry_run:
                async with conn.transaction():
                    await conn.execute(path.read_text(encoding="utf-8"))
                    await conn.execute(
                        "INSERT INTO schema_migrations (filename) VALUES ($1)", path.name
                    )
            applied.append(path.name)
        return applied
    finally:
        await conn.execute("SELECT pg_advisory_unlock($1)", _ADVISORY_LOCK_KEY)


async def apply_migrations(dsn: str, dry_run: bool = False) -> list[str]:
    conn = await asyncpg.connect(dsn)
    try:
        return await apply_pending(conn, dry_run=dry_run)
    finally:
        await conn.close()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--dsn",
        default=os.getenv("DATABASE_URL"),
        help="Postgres connection string. Defaults to $DATABASE_URL.",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="List pending migration files without executing anything.",
    )
    args = parser.parse_args()

    if not args.dsn:
        print("No DSN provided. Pass --dsn or set DATABASE_URL.", file=sys.stderr)
        sys.exit(1)

    applied = asyncio.run(apply_migrations(args.dsn, args.dry_run))
    if not applied:
        print("Nothing to apply -- all migrations already recorded.")
    for name in applied:
        print(f"{'Would apply' if args.dry_run else 'Applied'} {name}")


if __name__ == "__main__":
    main()
