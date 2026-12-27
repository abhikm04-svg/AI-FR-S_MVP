//! The imported portfolio on this PC: encrypted for this Windows user, or kept
//! only in memory where that cannot be done. The statement file, its password
//! and unread lines are never stored.

use super::portfolio::Portfolio;
use super::read::Holding;
use crate::db::{Db, DbError};
use crate::settings::Settings;
use std::collections::HashMap;
use std::sync::Mutex;

const MAX_HOLDINGS: usize = 1000;
const MAX_NAME: usize = 200;
const MAX_AMOUNT: f64 = 1e13;

#[derive(Default)]
pub struct Store {
    /// Portfolios that could not be encrypted for disk; gone when the app closes.
    unsaved: Mutex<HashMap<String, Portfolio>>,
}

fn key(user: &str) -> String {
    format!("portfolio:{user}")
}

/// What is wrong with holdings sent by the app, if anything.
pub fn problem(holdings: &[Holding]) -> Option<&'static str> {
    let amount = |v: f64| v.is_finite() && (0.0..=MAX_AMOUNT).contains(&v);
    if holdings.len() > MAX_HOLDINGS {
        return Some("A portfolio can hold at most 1,000 funds and shares.");
    }
    let mut seen = std::collections::HashSet::new();
    for h in holdings {
        let isin = h.isin.len() == 12
            && h.isin.starts_with("IN")
            && h.isin
                .bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase());
        if !isin {
            return Some("An ISIN is 12 letters and digits and begins with IN.");
        }
        if !seen.insert(h.isin.as_str()) {
            return Some("The same ISIN is listed twice.");
        }
        if h.name.trim().is_empty() || h.name.chars().count() > MAX_NAME {
            return Some("Each holding needs a name of up to 200 characters.");
        }
        let optional = [h.price, h.value, h.cost, h.typed_cost];
        if !amount(h.units) || !optional.iter().flatten().all(|v| amount(*v)) {
            return Some("Units and amounts must be zero or more.");
        }
    }
    None
}

impl Store {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Portfolio>> {
        self.unsaved.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The portfolio, and whether it goes when the app closes.
    pub fn load(
        &self,
        db: &Db,
        settings: &Settings,
        user: &str,
    ) -> Result<(Portfolio, bool), DbError> {
        if let Some(p) = self.lock().get(user) {
            return Ok((p.clone(), true));
        }
        let Some(sealed) = db.setting(&key(user))? else {
            return Ok((Portfolio::default(), false));
        };
        settings
            .unseal(&sealed)
            .and_then(|plain| serde_json::from_slice(&plain).ok())
            .map(|p| (p, false))
            .ok_or_else(|| DbError("the stored portfolio cannot be read".into()))
    }

    /// Stores it; says whether it is only held until the app closes.
    pub fn save(
        &self,
        db: &Db,
        settings: &Settings,
        user: &str,
        portfolio: &Portfolio,
    ) -> Result<bool, DbError> {
        let plain = serde_json::to_vec(portfolio).map_err(|e| DbError(e.to_string()))?;
        match settings.seal(&plain) {
            Some(sealed) => {
                db.set_setting(&key(user), &sealed)?;
                self.lock().remove(user);
                Ok(false)
            }
            None => {
                self.lock().insert(user.to_string(), portfolio.clone());
                Ok(true)
            }
        }
    }

    pub fn delete(&self, db: &Db, user: &str) -> Result<(), DbError> {
        self.lock().remove(user);
        db.delete_setting(&key(user))
    }
}
