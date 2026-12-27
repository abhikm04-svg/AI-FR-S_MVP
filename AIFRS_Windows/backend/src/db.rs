//! The SQLite file that holds fund prices, past analyses and settings.

use crate::series::Series;
use crate::series::{day_number, from_day_number};
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// A scheme whose newest price is this far behind the newest price anywhere has
/// closed, merged or stopped reporting.
const STALE_NAV_DAYS: i64 = 10;
const MAX_DATA_AGE_HOURS: i64 = 24;
/// No new attempt this soon after one, even if every attempt fails.
const MIN_RETRY_HOURS: i64 = 6;

/// Days are stored as days since 1970 and times as seconds since 1970.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS mf_schemes (
    scheme_code   TEXT PRIMARY KEY,
    scheme_name   TEXT NOT NULL,
    category      TEXT,
    last_nav      REAL,
    last_nav_day  INTEGER
);
CREATE TABLE IF NOT EXISTS mf_nav_prices (
    scheme_code TEXT NOT NULL REFERENCES mf_schemes(scheme_code) ON DELETE CASCADE,
    day         INTEGER NOT NULL,
    nav         REAL NOT NULL CHECK (nav > 0),
    PRIMARY KEY (scheme_code, day)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS ingestion_runs (
    id          INTEGER PRIMARY KEY,
    started_at  INTEGER NOT NULL,
    finished_at INTEGER,
    status      TEXT NOT NULL CHECK (status IN ('running', 'completed', 'failed', 'interrupted')),
    total       INTEGER NOT NULL DEFAULT 0,
    succeeded   INTEGER NOT NULL DEFAULT 0,
    failed      INTEGER NOT NULL DEFAULT 0,
    error       TEXT
);
CREATE TABLE IF NOT EXISTS analysis_sessions (
    id            TEXT PRIMARY KEY,
    user_id       TEXT NOT NULL,
    goal          TEXT NOT NULL,
    user_prefs    TEXT NOT NULL,
    status        TEXT NOT NULL DEFAULT 'pending'
                  CHECK (status IN ('pending', 'running', 'completed', 'failed')),
    error_message TEXT,
    state         TEXT,
    created_at    TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS sessions_by_user ON analysis_sessions (user_id, created_at DESC);
CREATE TABLE IF NOT EXISTS settings (
    name  TEXT PRIMARY KEY,
    value BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS fund_holdings (
    house TEXT PRIMARY KEY,
    data  TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS plans (
    id          TEXT PRIMARY KEY,
    user_id     TEXT NOT NULL,
    name        TEXT NOT NULL,
    data        TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS plan_entries (
    id          INTEGER PRIMARY KEY,
    plan_id     TEXT NOT NULL REFERENCES plans(id) ON DELETE CASCADE,
    day         INTEGER NOT NULL,
    value       REAL NOT NULL CHECK (value >= 0),
    invested    REAL NOT NULL CHECK (invested >= 0)
);
CREATE UNIQUE INDEX IF NOT EXISTS one_running_ingestion
    ON ingestion_runs (status) WHERE status = 'running';
";

const INTERRUPTED: &str =
    "Run was interrupted because the app was closed. Please start a new analysis.";

#[derive(Debug)]
pub struct DbError(pub String);

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "database: {}", self.0)
    }
}

impl std::error::Error for DbError {}

impl From<rusqlite::Error> for DbError {
    fn from(error: rusqlite::Error) -> Self {
        Self(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, DbError>;

/// What is already stored for one scheme.
#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    pub code: String,
    pub first: Option<Date>,
    pub last: Option<Date>,
}

/// One scheme's new prices and latest facts.
#[derive(Clone, Debug)]
pub struct Update {
    pub code: String,
    pub category: Option<String>,
    pub latest: Option<(Date, f64)>,
    pub new: Vec<(Date, f64)>,
}

/// The latest attempt to fetch fund prices.
#[derive(Clone, Debug, serde::Serialize)]
pub struct IngestionRun {
    pub id: i64,
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    pub status: String,
    pub total: i64,
    pub succeeded: i64,
    pub failed: i64,
    pub error: Option<String>,
}

pub struct Db {
    connection: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        // SQLite sets itself up on the first connection of a process, and two
        // first connections at once race inside it.
        static OPENING: Mutex<()> = Mutex::new(());
        let _one_at_a_time = OPENING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Self::prepare(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(connection: Connection) -> Result<Self> {
        connection.busy_timeout(std::time::Duration::from_secs(10))?;
        // Answers with a row, so it cannot go through execute_batch.
        connection.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        connection.execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL;")?;
        connection.execute_batch(SCHEMA)?;
        // Only one backend uses the file, so a run still "running" was cut off
        // when the app closed.
        connection.execute(
            "UPDATE ingestion_runs SET status = 'interrupted' WHERE status = 'running'",
            [],
        )?;
        connection.execute(
            "UPDATE analysis_sessions SET status = 'failed', error_message = ?1
             WHERE status = 'running'",
            [INTERRUPTED],
        )?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Connection> {
        // A panic while holding the lock rolls its transaction back.
        self.connection
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn setting(&self, name: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .lock()
            .query_row("SELECT value FROM settings WHERE name = ?1", [name], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn delete_setting(&self, name: &str) -> Result<()> {
        self.lock()
            .execute("DELETE FROM settings WHERE name = ?1", [name])?;
        Ok(())
    }

    pub fn set_setting(&self, name: &str, value: &[u8]) -> Result<()> {
        self.lock().execute(
            "INSERT INTO settings (name, value) VALUES (?1, ?2)
             ON CONFLICT (name) DO UPDATE SET value = excluded.value",
            params![name, value],
        )?;
        Ok(())
    }

    /// Adds schemes and renames known ones.
    pub fn upsert_schemes(&self, schemes: &[(String, String)]) -> Result<()> {
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO mf_schemes (scheme_code, scheme_name) VALUES (?1, ?2)
                 ON CONFLICT (scheme_code) DO UPDATE SET scheme_name = excluded.scheme_name",
            )?;
            for (code, name) in schemes {
                insert.execute(params![code, name])?;
            }
        }
        Ok(tx.commit()?)
    }

    pub fn stored(&self) -> Result<Vec<Stored>> {
        let connection = self.lock();
        let mut query = connection.prepare(
            "SELECT s.scheme_code,
                    (SELECT min(day) FROM mf_nav_prices p WHERE p.scheme_code = s.scheme_code),
                    s.last_nav_day
             FROM mf_schemes s ORDER BY s.scheme_code",
        )?;
        let rows = query.query_map([], |row| {
            Ok(Stored {
                code: row.get(0)?,
                first: row.get::<_, Option<i64>>(1)?.map(from_day_number),
                last: row.get::<_, Option<i64>>(2)?.map(from_day_number),
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Writes a batch of fetched schemes in one transaction.
    pub fn apply(&self, updates: &[Update]) -> Result<()> {
        let mut connection = self.lock();
        let tx = connection.transaction()?;
        {
            let mut insert = tx.prepare(
                "INSERT OR IGNORE INTO mf_nav_prices (scheme_code, day, nav) VALUES (?1, ?2, ?3)",
            )?;
            let mut update = tx.prepare(
                "UPDATE mf_schemes SET last_nav = coalesce(?2, last_nav),
                        last_nav_day = coalesce(?3, last_nav_day),
                        category = coalesce(?4, category)
                 WHERE scheme_code = ?1",
            )?;
            for scheme in updates {
                for (date, nav) in &scheme.new {
                    insert.execute(params![scheme.code, day_number(*date), nav])?;
                }
                update.execute(params![
                    scheme.code,
                    scheme.latest.map(|l| l.1),
                    scheme.latest.map(|l| day_number(l.0)),
                    scheme.category
                ])?;
            }
        }
        Ok(tx.commit()?)
    }

    /// `{code: name}` of the Direct + Growth schemes still reporting.
    pub fn active_schemes(&self) -> Result<BTreeMap<String, String>> {
        self.pairs(&format!(
            "SELECT scheme_code, scheme_name FROM mf_schemes
             WHERE last_nav_day IS NULL
                OR last_nav_day >= (SELECT max(last_nav_day) FROM mf_schemes) - {STALE_NAV_DAYS}"
        ))
    }

    /// What is kept about a fund house's portfolios.
    pub fn fund_holdings(&self, house: &str) -> Result<Option<String>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT data FROM fund_holdings WHERE house = ?1",
                params![house],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn keep_fund_holdings(&self, house: &str, data: &str) -> Result<()> {
        self.lock().execute(
            "INSERT INTO fund_holdings (house, data) VALUES (?1, ?2)
             ON CONFLICT (house) DO UPDATE SET data = excluded.data",
            params![house, data],
        )?;
        Ok(())
    }

    /// `{code: AMFI category}` where one is known.
    pub fn categories(&self) -> Result<BTreeMap<String, String>> {
        self.pairs("SELECT scheme_code, category FROM mf_schemes WHERE category IS NOT NULL")
    }

    fn pairs(&self, sql: &str) -> Result<BTreeMap<String, String>> {
        let connection = self.lock();
        let mut query = connection.prepare(sql)?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Prices on or after `since` for each code that has any.
    pub fn nav_series(&self, codes: &[String], since: Date) -> Result<BTreeMap<String, Series>> {
        let connection = self.lock();
        let mut query = connection.prepare(
            "SELECT day, nav FROM mf_nav_prices WHERE scheme_code = ?1 AND day >= ?2 ORDER BY day",
        )?;
        let mut all = BTreeMap::new();
        for code in codes {
            let mut series = Series::default();
            let mut rows = query.query(params![code, day_number(since)])?;
            while let Some(row) = rows.next()? {
                series.dates.push(from_day_number(row.get(0)?));
                series.values.push(row.get(1)?);
            }
            if !series.is_empty() {
                all.insert(code.clone(), series);
            }
        }
        Ok(all)
    }

    /// Records the start of a run; `None` when one is already going.
    pub fn start_run(&self, now: Timestamp) -> Result<Option<i64>> {
        let connection = self.lock();
        let added = connection.execute(
            "INSERT OR IGNORE INTO ingestion_runs (started_at, status) VALUES (?1, 'running')",
            [now.as_second()],
        )?;
        Ok((added == 1).then(|| connection.last_insert_rowid()))
    }

    pub fn set_progress(
        &self,
        id: i64,
        total: usize,
        succeeded: usize,
        failed: usize,
    ) -> Result<()> {
        self.lock().execute(
            "UPDATE ingestion_runs SET total = ?2, succeeded = ?3, failed = ?4 WHERE id = ?1",
            params![id, total as i64, succeeded as i64, failed as i64],
        )?;
        Ok(())
    }

    pub fn end_run(&self, id: i64, now: Timestamp, error: Option<&str>) -> Result<()> {
        self.lock().execute(
            "UPDATE ingestion_runs SET finished_at = ?2, error = ?3,
                    status = CASE WHEN ?3 IS NULL THEN 'completed' ELSE 'failed' END
             WHERE id = ?1",
            params![id, now.as_second(), error],
        )?;
        Ok(())
    }

    pub fn latest_run(&self) -> Result<Option<IngestionRun>> {
        let time = |seconds: i64| Timestamp::from_second(seconds).unwrap_or_default();
        Ok(self
            .lock()
            .query_row(
                "SELECT id, started_at, finished_at, status, total, succeeded, failed, error
                 FROM ingestion_runs ORDER BY id DESC LIMIT 1",
                [],
                |row| {
                    Ok(IngestionRun {
                        id: row.get(0)?,
                        started_at: time(row.get(1)?),
                        finished_at: row.get::<_, Option<i64>>(2)?.map(time),
                        status: row.get(3)?,
                        total: row.get(4)?,
                        succeeded: row.get(5)?,
                        failed: row.get(6)?,
                        error: row.get(7)?,
                    })
                },
            )
            .optional()?)
    }

    /// True when no run in the last day fetched nearly the whole catalogue and
    /// none was attempted in the last hours. A run cut off by closing the app
    /// does not hold the next one back.
    pub fn needs_ingestion(&self, now: Timestamp) -> Result<bool> {
        let age = |hours: i64| now.as_second().saturating_sub(hours * 3600);
        let fresh: bool = self.lock().query_row(
            "SELECT EXISTS (
                SELECT 1 FROM ingestion_runs
                WHERE (status = 'completed' AND started_at > ?1 AND total > 0
                       AND total >= 0.9 * (SELECT count(*) FROM mf_schemes)
                       AND succeeded >= 0.9 * total)
                   OR (status <> 'interrupted' AND NOT (status = 'failed' AND total = 0)
                       AND started_at > ?2))",
            [age(MAX_DATA_AGE_HOURS), age(MIN_RETRY_HOURS)],
            |row| row.get(0),
        )?;
        Ok(!fresh)
    }
}
