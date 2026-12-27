//! Keeps the fund prices current: AMFI's catalogue, then each scheme's history,
//! writing only what is not already stored.

use crate::db::{Db, DbError, Stored, Update};
use crate::series::add_days;
use crate::sources::mfapi::{History, MfApi};
use crate::sources::{Endpoints, SourceError, amfi};
use jiff::Timestamp;
use jiff::civil::Date;
use std::sync::Arc;
use std::time::Duration;
use tokio::task::JoinSet;

/// Ten years: enough to span several market regimes.
pub const FULL_HISTORY_DAYS: i64 = 3650;
const CONCURRENCY: usize = 10;
/// Schemes written together, so closing the app loses little.
const WRITE_BATCH: usize = 100;
const CHECK_INTERVAL: Duration = Duration::from_secs(3600);

#[derive(Debug)]
pub enum IngestError {
    AlreadyRunning,
    Source(SourceError),
    Database(DbError),
}

impl std::fmt::Display for IngestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyRunning => f.write_str("Fund prices are already being fetched"),
            Self::Source(e) => e.fmt(f),
            Self::Database(e) => e.fmt(f),
        }
    }
}

impl From<SourceError> for IngestError {
    fn from(e: SourceError) -> Self {
        Self::Source(e)
    }
}

impl From<DbError> for IngestError {
    fn from(e: DbError) -> Self {
        Self::Database(e)
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub new_rows: usize,
}

pub struct Ingestion {
    pub db: Arc<Db>,
    pub endpoints: Endpoints,
    pub mfapi: Arc<MfApi>,
}

/// Which published prices are not stored yet: those newer than the newest held,
/// and any inside the window older than the oldest held.
fn delta(stored: &Stored, history: &History, today: Date) -> Update {
    let cutoff = add_days(today, -FULL_HISTORY_DAYS);
    let is_new = |date: Date| match stored.last {
        None => date >= cutoff,
        Some(last) => {
            date > last
                || stored
                    .first
                    .is_some_and(|first| date >= cutoff && date < first)
        }
    };
    Update {
        code: stored.code.clone(),
        category: history.category.clone(),
        latest: history.navs.iter().copied().max_by_key(|n| n.0),
        new: history
            .navs
            .iter()
            .copied()
            .filter(|n| is_new(n.0))
            .collect(),
    }
}

impl Ingestion {
    pub fn new(db: Arc<Db>, endpoints: Endpoints, requests_per_minute: u32) -> Self {
        let mfapi = Arc::new(MfApi::new(&endpoints, requests_per_minute));
        Self {
            db,
            endpoints,
            mfapi,
        }
    }

    pub async fn run(&self, now: Timestamp) -> Result<Summary, IngestError> {
        let id = self.db.start_run(now)?.ok_or(IngestError::AlreadyRunning)?;
        let result = self
            .fetch(id, now.to_zoned(jiff::tz::TimeZone::UTC).date())
            .await;
        let error = result.as_ref().err().map(ToString::to_string);
        self.db
            .end_run(id, Timestamp::now().max(now), error.as_deref())?;
        result
    }

    async fn fetch(&self, id: i64, today: Date) -> Result<Summary, IngestError> {
        let client = crate::sources::client();
        let catalog = amfi::catalog(&client, &self.endpoints).await?;
        let listed = catalog.len();
        let wanted: Vec<_> = catalog
            .into_iter()
            .filter(|(_, name)| name.contains("Direct") && name.contains("Growth"))
            .collect();
        if wanted.is_empty() {
            return Err(SourceError(format!(
                "AMFI scheme catalogue failed: none of its {listed} schemes is Direct and Growth"
            ))
            .into());
        }
        self.db.upsert_schemes(&wanted)?;

        let schemes = self.db.stored()?;
        let mut summary = Summary {
            total: schemes.len(),
            ..Summary::default()
        };
        self.db.set_progress(id, summary.total, 0, 0)?;

        let mut waiting = schemes.into_iter();
        let mut running = JoinSet::new();
        let mut batch = Vec::new();
        loop {
            while running.len() < CONCURRENCY {
                let Some(stored) = waiting.next() else { break };
                let mfapi = self.mfapi.clone();
                running.spawn(async move {
                    let history = mfapi.history(&stored.code).await;
                    history.map(|h| delta(&stored, &h, today))
                });
            }
            let Some(done) = running.join_next().await else {
                break;
            };
            match done.map_err(|e| SourceError(format!("price download stopped: {e}")))? {
                Ok(update) => {
                    summary.succeeded += 1;
                    summary.new_rows += update.new.len();
                    batch.push(update);
                }
                Err(_) => summary.failed += 1,
            }
            if batch.len() >= WRITE_BATCH || running.is_empty() {
                self.db.apply(&batch)?;
                batch.clear();
                self.db
                    .set_progress(id, summary.total, summary.succeeded, summary.failed)?;
            }
        }
        self.db.apply(&batch)?;
        self.db
            .set_progress(id, summary.total, summary.succeeded, summary.failed)?;
        Ok(summary)
    }

    /// Runs when the data is stale, and looks again every hour, for as long as
    /// the backend does.
    pub async fn keep_current(&self) {
        loop {
            match self.db.needs_ingestion(Timestamp::now()) {
                Ok(true) => match self.run(Timestamp::now()).await {
                    Ok(summary) => eprintln!(
                        "ingestion: {} succeeded, {} failed, {} new prices",
                        summary.succeeded, summary.failed, summary.new_rows
                    ),
                    Err(error) => eprintln!("ingestion: {error}"),
                },
                Ok(false) => {}
                Err(error) => eprintln!("ingestion: {error}"),
            }
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i16, m: i8, d: i8) -> Date {
        Date::new(y, m, d).unwrap()
    }

    fn history(dates: &[Date]) -> History {
        History {
            category: None,
            navs: dates.iter().map(|d| (*d, 1.0)).collect(),
        }
    }

    #[test]
    fn a_new_scheme_gets_the_window_and_a_known_one_only_what_is_missing() {
        let today = day(2026, 1, 1);
        let published = history(&[
            day(2025, 12, 1),
            day(2025, 6, 1),
            day(2020, 1, 1),
            day(2000, 1, 1),
        ]);
        let new = Stored {
            code: "1".into(),
            first: None,
            last: None,
        };
        assert_eq!(delta(&new, &published, today).new.len(), 3);

        let known = Stored {
            code: "1".into(),
            first: Some(day(2025, 6, 1)),
            last: Some(day(2025, 6, 1)),
        };
        let update = delta(&known, &published, today);
        let dates: Vec<_> = update.new.iter().map(|n| n.0).collect();
        assert_eq!(dates, vec![day(2025, 12, 1), day(2020, 1, 1)]);
        assert_eq!(update.latest, Some((day(2025, 12, 1), 1.0)));
    }
}
