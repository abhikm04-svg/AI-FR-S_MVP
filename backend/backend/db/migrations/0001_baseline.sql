-- Full schema for a fresh local Postgres. Replaces the original 0001-0006 chain,
-- which depended on an `mf_schemes` table created ad hoc outside any migration
-- and on a legacy `mf_nav_history` blob table that no longer exists anywhere.
-- LangGraph's checkpoint tables are created separately by AsyncPostgresSaver.setup().

CREATE TABLE IF NOT EXISTS mf_schemes (
    scheme_code      TEXT PRIMARY KEY,
    scheme_name      TEXT NOT NULL,
    is_direct_growth BOOLEAN NOT NULL DEFAULT TRUE,
    scheme_category  TEXT,
    last_nav         NUMERIC(12,4),
    last_nav_date    DATE,
    last_synced_at   TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_mf_schemes_direct_growth ON mf_schemes (is_direct_growth);
CREATE INDEX IF NOT EXISTS idx_mf_schemes_last_nav_date ON mf_schemes (last_nav_date);

-- Row-per-day NAV history. The PK's leading scheme_code column serves the
-- batched read (WHERE scheme_code = ANY($1) AND nav_date >= $2); nav_date gets
-- its own index for date-bounded scans across all schemes.
CREATE TABLE IF NOT EXISTS mf_nav_prices (
    scheme_code TEXT NOT NULL REFERENCES mf_schemes(scheme_code) ON DELETE CASCADE,
    nav_date    DATE NOT NULL,
    nav         NUMERIC(12,4) NOT NULL CHECK (nav > 0),
    PRIMARY KEY (scheme_code, nav_date)
);

CREATE INDEX IF NOT EXISTS idx_mf_nav_prices_nav_date ON mf_nav_prices (nav_date);

CREATE TABLE IF NOT EXISTS analysis_sessions (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    thread_id     TEXT NOT NULL UNIQUE,
    user_id       TEXT NOT NULL,
    goal          TEXT,
    user_prefs    JSONB NOT NULL,
    status        TEXT NOT NULL DEFAULT 'pending'
                  CHECK (status IN ('pending', 'running', 'completed', 'failed')),
    error_message TEXT,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_analysis_sessions_user
    ON analysis_sessions (user_id, created_at DESC);

CREATE TABLE IF NOT EXISTS ingestion_runs (
    id            BIGSERIAL PRIMARY KEY,
    started_at    TIMESTAMPTZ NOT NULL,
    finished_at   TIMESTAMPTZ,
    status        TEXT NOT NULL DEFAULT 'running'
                  CHECK (status IN ('running', 'completed', 'failed')),
    total_schemes INT,
    succeeded     INT,
    failed        INT,
    failed_codes  JSONB NOT NULL DEFAULT '[]'::jsonb
);

-- At most one in-flight ingestion run at a time.
CREATE UNIQUE INDEX IF NOT EXISTS idx_ingestion_runs_single_running
    ON ingestion_runs ((TRUE)) WHERE status = 'running';

CREATE INDEX IF NOT EXISTS idx_ingestion_runs_started_at ON ingestion_runs (started_at DESC);
