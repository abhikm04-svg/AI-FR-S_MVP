# Database

The app uses a local Postgres 16. `docker compose up -d db` starts it on
`127.0.0.1:5432` with user, password and database all `finagents` (development
defaults; change them before exposing the database to anything but your own
machine). Data lives in the `pgdata` Docker volume.

Use `127.0.0.1` rather than `localhost` in `DATABASE_URL` on Windows: `localhost`
tries IPv6 first and every new connection waits about 2 seconds for the fallback.

## Migrations

Plain SQL files in `migrations/`, applied in filename order and recorded in
`schema_migrations`. The API applies pending migrations on startup, so you only
need to run them by hand for the ingestion CLI against a fresh database, or for
a dry run. From the outer `backend/` directory:

```bash
python -m backend.db.apply_migrations --dry-run
python -m backend.db.apply_migrations            # reads DATABASE_URL, or pass --dsn
```

To change the schema, add `migrations/0002_....sql`. Do not edit a file that has
already been applied anywhere: it will not run again.

## Tables

| Table | Contents |
|---|---|
| `mf_schemes` | Direct + Growth mutual fund schemes, with the latest NAV and sync time |
| `mf_nav_prices` | One row per scheme per day; read in a single batched query |
| `analysis_sessions` | One row per analysis run, scoped to the anonymous user id |
| `ingestion_runs` | One row per ingestion run, including failed scheme codes |

LangGraph creates its own checkpoint tables (`AsyncPostgresSaver.setup()`).

## Loading data

A fresh database has no mutual fund data. The API starts an ingestion run in the
background when the last successful one is more than 24 hours old. To run it
yourself:

```bash
python -m backend.ingestion.run            # from backend/; --limit N for a quick sample
docker compose run --rm ingest             # or in Docker
```

A full run takes about six minutes: the NAV source allows 300 requests a minute,
so requests are paced below that. The command exits non-zero if more than 10% of
schemes fail, and such a run does not count as fresh data.

## Tests

The database tests create a throwaway database on the server in `DATABASE_URL`,
apply the migrations to it and drop it afterwards. They fail when Postgres is not
reachable (`docker compose up -d db`); nothing is skipped. See the gate in the root
`CLAUDE.md`.

## Resetting

`docker compose down -v` deletes the volume, including all past analyses.
