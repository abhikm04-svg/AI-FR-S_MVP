# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

FinAgents India: a multi-agent workflow (Researcher → Analyst → Backtest Analyst → Business Analyst)
that screens Indian equities, ETFs, and mutual funds against the investor's goal, backtests the
resulting portfolio and produces an AI-generated investment thesis. Built as:

- `backend/` — Python/FastAPI backend, LangGraph orchestrating the agent pipeline, a local Postgres
  for data + persisted sessions.
- `UI/` — React (Vite + TypeScript) frontend.

This replaced an earlier pair of duplicated Streamlit apps (see `plan1.md` for the full rewrite
rationale and phased history — the original N+1 query bug that made a full data fetch take 10+ minutes
is what started it). `plan1.md` predates the move off Supabase; where the two disagree, this file wins.

## Commands

**The gate — a change is done only when this passes** (from `backend/`):
```bash
python -m backend.testing.gate                    # every stage; CI runs exactly this
python -m backend.testing.gate backend frontend   # or only some: backend, frontend, browser, docker
```
No test may fail or be skipped (`skip`, `xfail`, `todo`, `.only`, `-k` all turn it red), and coverage of
backend (line + branch) and frontend must stay at 100%, so new code needs tests. Outside services (NSE,
Yahoo, mfapi, Gemini) are replaced by the deterministic fakes in `backend/testing/fakes.py`; the gate
needs Docker, Edge or Chrome, and `npm install` to have been run in `UI/`.

**The live test** is a fifth stage that runs only when named, because it depends on other people's
servers and a working Gemini key:
```bash
python -m backend.testing.gate live
```
It builds the UI, starts the real API on free ports (`backend/testing/live_server.py`) and drives two
goals (a home in 2 years, retirement in 25) through a real browser against the real NSE, Yahoo, the fund
prices already in your local database (run `docker compose run --rm ingest` first) and Gemini
(`UI/e2e/live/live.test.ts`). It asserts what the fakes cannot: that the portfolios are sane on real
prices (no closed-ended funds, at most two satellites at ≤10%, no phantom drawdowns from unit changes,
the simulation under its long-run cap, out-of-sample result present) and that the thesis was written by
Gemini rather than the fallback — so a revoked key or retired model fails it. Everything the run
created is deleted from the database when the server stops (`live_server.forget_investor`); the fund
prices are never touched. Not part of CI or a plain `gate` run.

**Database** (from repo root) — needed by the backend and by the database tests:
```bash
docker compose up -d db      # Postgres 16 on 127.0.0.1:5432, user/password/db: finagents
```

**Backend** (from `backend/`):
```bash
pip install -r requirements.txt
python -m backend.api                 # dev server, http://localhost:8000 (Windows-safe entrypoint —
                                       #   see "Windows event loop" below; plain `uvicorn` CLI works
                                       #   fine on Linux/macOS)
python -m pytest                      # run tests (from backend/, not backend/backend/)
python -m backend.ingestion.run       # run the ingestion pipeline manually; --limit N, --dsn, --concurrency
```

**Frontend** (from `UI/`):
```bash
npm install
npm run dev      # http://localhost:5173
npm run build    # tsc --noEmit && vite build
npm test         # vitest run with coverage (100% required)
npm run e2e      # real UI + real API over fakes, in a real browser
```

**Everything, via Docker** (from repo root):
```bash
docker compose up --build        # db, backend :8000, frontend :3000
docker compose run --rm ingest   # load mutual fund data now instead of waiting for the background run
```
Requires `backend/.env` (see `backend/.env.example`) with `GEMINI_API_KEY` (and optionally `GEMINI_MODEL`,
default `gemini-2.5-flash` — Google retires models, and a "model was not found" note in a report means
it is time to pick a current one). **A `GEMINI_API_KEY` set in the shell environment beats the one in
`.env`**, so a stale one there silently wins. `DATABASE_URL` defaults to the local database. **Use `127.0.0.1`, not `localhost`, in DSNs** — on Windows `localhost` tries IPv6
first and every new connection waits ~2s for the fallback.

## Architecture

### Package layout

`backend/` (outer, has `requirements.txt`/`Dockerfile`) contains `backend/backend/` (the actual
importable package — `import backend.data.market_data`, etc.). Run commands from the outer `backend/`
directory. Tests live next to the files they test (`test_*.py`), no separate `tests/` tree.

```
backend/backend/
  core/
    config.py             # pydantic-settings: DATABASE_URL, GEMINI_API_KEY, GEMINI_MODEL, CORS_ORIGINS
    log_setup.py          # logging with a session/thread correlation id
  db/
    connection.py         # asyncpg pool factory
    migrations/           # plain SQL, applied by apply_migrations.py on API startup (no ORM)
  data/
    market_data.py        # stocks/ETFs via yfinance+nselib; MF price history via the batched
                          #   repository read (NOT a live per-scheme call); TTL price caches
    mftool_client.py      # RobustMftool -- defensive AMFI scheme-code parsing
    models.py             # Pydantic models held in graph state
  analysis/
    goals.py              # goal profiles: allocation glidepath, risk limits, score weights
    scoring.py            # asset classes, goal limits, goal score
  backtest/               # pure pandas/numpy: metrics, benchmark, portfolio, simulation, walkforward, oos
  repository/             # nav_prices.py (THE batched NAV read), schemes.py, sessions.py
  ingestion/              # delta-sync pipeline and its in-process scheduler (see below)
  agents/
    state.py              # AgentState TypedDict -- deliberately excludes raw price series
    graph.py              # StateGraph: researcher -> analyst -> backtester -> reporter -> END
    nodes/                # plain functions; reporter is the only node that calls Gemini
  api/
    main.py               # app factory + lifespan (migrations, DB pool, checkpointer, graph, scheduler)
    __main__.py           # dev server entrypoint -- see "Windows event loop" below
    deps.py               # X-User-Id validation, run and stream limits
    routes/sessions.py    # create/run/stream/detail/history endpoints
```

`UI/src/`: `routes/` (ProfileSetup, AnalysisRun, Results, History), `components/` (charts, tables,
progress cards, results sections), `hooks/` (`useSessions`, `useAnalysisStream`), `lib/` (`apiClient`,
`agents`, `agentStates`, `format`, `theme`). Anonymous per-browser UUID identity (`localStorage`,
`X-User-Id` header) — no login.

### The agent pipeline (LangGraph)

Linear `researcher → analyst → backtester → reporter → END`; the analyst and the backtester each have
a conditional edge to END with `status="error"` and a user-safe message. Only the **reporter** node
calls an LLM (`ChatGoogleGenerativeAI`) — the other three are deterministic data/math, deliberately
plain functions rather than agentic LLM loops. Every number in the report comes from them.

- **researcher**: builds the candidate universe, fetches ten years of prices, and reduces them to
  metrics *within the same node call* — raw price series never go into graph state, since the Postgres
  checkpointer blobs the entire state at every checkpoint. The backtester reads them from a per-session
  TTL cache in `market_data` (a miss refetches). It drops funds that can't sit in a goal portfolio
  (`scoring.is_investable_fund`: closed-ended/interval, hybrid or multi-asset, retirement/children's,
  tax-savers shorter than their lock-in) before any price is fetched, and treats a "fund" that barely
  moves as debt. Sector/theme funds are flagged (`scoring.is_thematic_fund`, by AMFI category or NSE ETF
  symbol) so the portfolio can cap them. Classification rules are tested against real AMFI category and
  scheme names and real ETF symbols.
- **analyst**: applies the goal's limits (`analysis/goals.py`) together with the user's risk slab
  (`nodes/analyst.py:RISK_SLABS`) — the goal can only tighten the user's band, never loosen it — ranks
  by goal score *within each asset class*, and fetches fundamentals for the shortlist only. Goals longer
  than `goals.LONG_HORIZON_YEARS` need five years of history, shorter ones three.
- **backtester**: builds the portfolio from the goal's allocation (at most two "satellites" -- single stocks
  or sector/theme funds -- each capped at 10%, SEBI's own per-issuer limit for equity funds), backtests it against a policy benchmark, runs a Monte Carlo goal outcome, a
  walk-forward check of the screening rule (returns *and* the following year's worst fall) and an
  **out-of-sample** run of the whole recommendation rule (`backtest/oos.py`: at each past year-end the
  analyst's gates, score, shortlist and portfolio construction are re-run on only the history known then
  and held for a year, then chained). The simulation's average return is capped (never raised) at
  `goals.LONG_RUN_RETURN_PCT` for the portfolio's mix, so a short bull window isn't compounded over
  decades. Benchmarks (`backtest/benchmark.py:Benchmarks`): equity is the Nifty 50 *total return*, taken
  from the NAV of UTI Nifty 50 Index Fund Direct (scheme 120716, in our own database; NSE has no free TRI
  feed), falling back to the `^NSEI` price index; gold is GOLDBEES; debt is the median daily return of
  the open-ended debt funds in the universe, falling back to a flat 6% accrual. The limitations list the
  node writes is built from what was actually used.
- **reporter**: builds the structured prompt (`agents/prompts.py`) and asks Gemini for the thesis.

Sessions are persisted via `langgraph.checkpoint.postgres.aio.AsyncPostgresSaver` (checkpointer =
source of truth for full graph state) plus `analysis_sessions` (the query-friendly index for listing
past runs — the checkpoint tables alone can't do that query). **Any new Pydantic model held in graph
state must be added to `_ALLOWED_MSGPACK_MODULES` in `api/main.py`.** Chart-worthy price history for
the results page is re-fetched on demand (`GET /api/sessions/{id}/price-history`), not persisted.

The stream reports `node_status` while a run is in progress and `failed_step` / `error_message` once
it has failed. Sessions are scoped to `X-User-Id` (another user's session is a 404); the stream route
also accepts `?user_id=` because `EventSource` cannot send headers.

### Data sourcing

- **Stocks/ETFs**: `yfinance`, ticker format `<SYMBOL>.NS`. Universe discovered dynamically via
  `nselib.capital_market` (equity list, bhavcopy for ETF diffing, and the NIFTY 500 as its four parts:
  NIFTY 50, Next 50, Midcap 150 and Smallcap 250 -- nselib has no single call for it) — not cached in
  Postgres (deferred). If the NIFTY 500 can't be loaded no stocks are screened and the run says so; the
  fakes in `testing/fakes.py` are checked against the installed nselib, because a fake offering a call the
  real library lacks once hid a silent fallback to 500 alphabetically-first micro-caps.
- **Unit changes**: AMFI NAVs and some Yahoo ETF prices carry splits, consolidations and face-value
  changes as one-day jumps (UTI Liquid -90%, overnight funds x99, GOLDBEES -99% then x130).
  `metrics.adjust_unit_changes` rescales the history before any jump of 5x or more that sits within 3% of a
  whole-number ratio, and runs wherever a series is built (`market_data`).
- **Mutual funds**: numeric scheme codes. Price history comes from `mf_nav_prices` (a normalized,
  row-per-day table) via a single batched query, not a live `mftool` call per scheme — this is the fix
  for the original N+1 bug. `mftool`/AMFI has no bulk or "since date" endpoint, so ingestion still
  fetches each scheme's full history individually, but only *writes* rows newer than what's already
  stored, plus any rows older than the earliest it holds that fall inside the ten-year window (so
  raising `FULL_HISTORY_DAYS` backfills on the next run).

### Ingestion pipeline (`backend/backend/ingestion/`)

While the API is running, `scheduler.py` checks hourly and ingests when the last successful run is more
than 24 hours old. Delta-sync design: reads each scheme's `last_nav_date` up front, fetches full history
per scheme (unavoidable — no bulk source endpoint), writes only new rows in a small number of batched
statements, and tracks failures in `ingestion_runs`. It keeps ten years of history
(`nav_history.FULL_HISTORY_DAYS`); a few dozen schemes with no data at the source fail every run, which is
normal. **`api.mfapi.in` allows 300 requests a minute per
IP** and `mftool` turns the resulting 429s into empty results, so requests are paced
(`nav_history.REQUESTS_PER_MINUTE`); a full run takes about six minutes. See
`backend/backend/db/README.md` for migrations and database tests.

### Windows event loop

Two separate fixes exist for the same underlying issue (psycopg's async mode, which the LangGraph
Postgres checkpointer depends on, can't run on Windows' default ProactorEventLoop):
- `api/main.py` sets the event loop policy at import time — works for direct script/ASGI-transport
  invocation (e.g. `asyncio.run(...)`-based scripts), but **not** for the `uvicorn` CLI, which forces
  `ProactorEventLoop` internally regardless of the ambient policy.
- `api/__main__.py` (`python -m backend.api`) bypasses `uvicorn.run()`'s own loop selection entirely —
  use this for local dev on Windows. Not needed inside Docker (Linux containers don't have this issue;
  the Dockerfile uses plain `uvicorn` directly).

## Working instructions

### 1. Think Before Coding

**Don't assume. Don't hide confusion. Surface tradeoffs.**

Before implementing:
- State your assumptions explicitly. If uncertain, ask.
- If multiple interpretations exist, present them - don't pick silently.
- If a simpler approach exists, say so. Push back when warranted.
- If something is unclear, stop. Name what's confusing. Ask.

### 2. Simplicity First

**Minimum code that solves the problem. Nothing speculative.**

- No features beyond what was asked.
- No abstractions for single-use code.
- No "flexibility" or "configurability" that wasn't requested.
- No error handling for impossible scenarios.
- If you write 200 lines and it could be 50, rewrite it.

Ask yourself: "Would a senior engineer say this is overcomplicated?" If yes, simplify.

### 3. Surgical Changes

**Touch only what you must. Clean up only your own mess.**

When editing existing code:
- Don't "improve" adjacent code, comments, or formatting.
- Don't refactor things that aren't broken.
- Match existing style, even if you'd do it differently.
- If you notice unrelated dead code, mention it - don't delete it.

When your changes create orphans:
- Remove imports/variables/functions that YOUR changes made unused.
- Don't remove pre-existing dead code unless asked.

The test: Every changed line should trace directly to the user's request.

### 4. Goal-Driven Execution

**Define success criteria. Loop until verified.**

Transform tasks into verifiable goals:
- "Add validation" → "Write tests for invalid inputs, then make them pass"
- "Fix the bug" → "Write a test that reproduces it, then make it pass"
- "Refactor X" → "Ensure tests pass before and after"

For multi-step tasks, state a brief plan:
```
1. [Step] → verify: [check]
2. [Step] → verify: [check]
3. [Step] → verify: [check]
```

Strong success criteria let you loop independently. Weak criteria ("make it work") require constant
clarification.

**Tradeoff:** These guidelines bias toward caution over speed. For trivial tasks, use judgment.
