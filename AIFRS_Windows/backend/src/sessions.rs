//! Past analyses and what each one produced.

use crate::db::{Db, Result};
use crate::model::{AssetMetrics, BacktestSummary, GoalAssessment, PortfolioPosition, UserPrefs};
use jiff::Timestamp;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// What a run has produced so far.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RunState {
    /// researching, analyzing, backtesting, reporting, done or error.
    pub node_status: String,
    pub analyzed_metrics: Vec<AssetMetrics>,
    pub final_thesis: String,
    pub goal_assessment: Option<GoalAssessment>,
    pub portfolio: Vec<PortfolioPosition>,
    pub backtest: Option<BacktestSummary>,
    /// What "what if?" is answered from; absent in analyses made before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what_if: Option<crate::pipeline::whatif::Saved>,
    /// What the portfolio's equity funds hold in common; absent in analyses
    /// made before it and in ones without an equity fund.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlap: Option<crate::model::Overlap>,
    /// The interest and inflation rates it was made with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rates: Option<crate::rates::Rates>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_inflation: Option<crate::model::AfterInflation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenarios: Option<crate::model::Scenarios>,
    /// Who wrote the report: the provider and model, or empty for the built-in one.
    pub report_source: String,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub id: String,
    pub goal: String,
    pub prefs: String,
    pub status: String,
    pub error_message: Option<String>,
    pub created_at: String,
    pub state: Option<RunState>,
}

const UNREADABLE: &str = "The saved result of this analysis could not be read. Run it again.";
const COLUMNS: &str = "id, goal, user_prefs, status, error_message, created_at, state";

fn read(row: &rusqlite::Row) -> rusqlite::Result<Session> {
    let state: Option<String> = row.get(6)?;
    let mut session = Session {
        id: row.get(0)?,
        goal: row.get(1)?,
        prefs: row.get(2)?,
        status: row.get(3)?,
        error_message: row.get(4)?,
        created_at: row.get(5)?,
        state: None,
    };
    match state.map(|s| serde_json::from_str(&s)) {
        Some(Ok(state)) => session.state = Some(state),
        Some(Err(error)) => {
            eprintln!("session {}: {error}", session.id);
            session.status = "failed".into();
            session.error_message = Some(UNREADABLE.into());
        }
        None => {}
    }
    Ok(session)
}

impl Db {
    pub fn create_session(&self, id: &str, user: &str, prefs: &UserPrefs) -> Result<()> {
        let json = serde_json::to_string(prefs).unwrap_or_default();
        self.lock().execute(
            "INSERT INTO analysis_sessions (id, user_id, goal, user_prefs, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                id,
                user,
                prefs.goal,
                json,
                format!("{:.9}", Timestamp::now())
            ],
        )?;
        Ok(())
    }

    /// Another user's session reads as absent.
    pub fn session(&self, id: &str, user: &str) -> Result<Option<Session>> {
        let sql = format!("SELECT {COLUMNS} FROM analysis_sessions WHERE id = ?1 AND user_id = ?2");
        Ok(self.lock().query_row(&sql, [id, user], read).optional()?)
    }

    /// Newest first.
    pub fn sessions(&self, user: &str) -> Result<Vec<Session>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM analysis_sessions WHERE user_id = ?1
             ORDER BY created_at DESC, rowid DESC"
        );
        let connection = self.lock();
        let mut query = connection.prepare(&sql)?;
        let rows = query.query_map([user], read)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn count_running(&self, user: &str) -> Result<usize> {
        let count: i64 = self.lock().query_row(
            "SELECT count(*) FROM analysis_sessions WHERE user_id = ?1 AND status = 'running'",
            [user],
            |r| r.get(0),
        )?;
        Ok(count as usize)
    }

    /// Moves a pending session to running; false if it was not pending.
    pub fn claim_run(&self, id: &str) -> Result<bool> {
        Ok(self.lock().execute(
            "UPDATE analysis_sessions SET status = 'running', error_message = NULL
             WHERE id = ?1 AND status = 'pending'",
            [id],
        )? == 1)
    }

    pub fn save_state(&self, id: &str, state: &RunState) -> Result<()> {
        let json = serde_json::to_string(state).unwrap_or_default();
        self.lock().execute(
            "UPDATE analysis_sessions SET state = ?2 WHERE id = ?1",
            params![id, json],
        )?;
        Ok(())
    }

    /// Completed, or failed with a message for the person.
    pub fn end_session(&self, id: &str, error: Option<&str>) -> Result<()> {
        self.lock().execute(
            "UPDATE analysis_sessions SET error_message = ?2,
                    status = CASE WHEN ?2 IS NULL THEN 'completed' ELSE 'failed' END
             WHERE id = ?1",
            params![id, error],
        )?;
        Ok(())
    }
}
