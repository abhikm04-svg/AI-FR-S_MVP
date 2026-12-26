//! NAV history per scheme from api.mfapi.in, kept inside its rate limit.

use super::{Endpoints, SourceError, get_text};
use jiff::civil::Date;
use serde_json::Value;
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::Instant;

/// The service allows 300 requests a minute for each address and refuses more.
pub const REQUESTS_PER_MINUTE: u32 = 270;
const ATTEMPTS: u32 = 3;

/// A scheme's published history.
#[derive(Debug, Default, PartialEq)]
pub struct History {
    pub category: Option<String>,
    /// As published, newest first; unreadable entries are left out.
    pub navs: Vec<(Date, f64)>,
}

pub struct MfApi {
    client: reqwest::Client,
    base: String,
    interval: Duration,
    next_slot: Mutex<Instant>,
    /// The wait before the second attempt; doubles for the third.
    pub backoff: Duration,
}

impl MfApi {
    pub fn new(endpoints: &Endpoints, requests_per_minute: u32) -> Self {
        Self {
            client: super::client(),
            base: endpoints.mfapi.clone(),
            interval: Duration::from_secs(60) / requests_per_minute.max(1),
            next_slot: Mutex::new(Instant::now()),
            backoff: Duration::from_secs(1),
        }
    }

    /// The least time between two requests.
    pub fn interval(&self) -> Duration {
        self.interval
    }

    /// Waits for this request's turn.
    async fn pace(&self) {
        let slot = {
            let mut next = self.next_slot.lock().await;
            let slot = (*next).max(Instant::now());
            *next = slot + self.interval;
            slot
        };
        tokio::time::sleep_until(slot).await;
    }

    pub async fn history(&self, code: &str) -> Result<History, SourceError> {
        let what = "Mutual fund price download";
        let mut wait = self.backoff;
        let mut attempt = 1;
        loop {
            self.pace().await;
            let url = format!("{}/mf/{code}", self.base);
            let result = get_text(self.client.get(url), what).await.and_then(|body| {
                parse(&body)
                    .ok_or_else(|| SourceError(format!("{what} failed: no data for {code}")))
            });
            match result {
                Err(_) if attempt < ATTEMPTS => {
                    tokio::time::sleep(wait).await;
                    wait *= 2;
                    attempt += 1;
                }
                done => return done,
            }
        }
    }
}

fn parse(body: &str) -> Option<History> {
    let value: Value = serde_json::from_str(body).ok()?;
    // No entries at all is a failure to be tried again, not an empty history.
    let entries = value["data"].as_array().filter(|e| !e.is_empty())?;
    let navs = entries
        .iter()
        .filter_map(|entry| {
            let day = Date::strptime("%d-%m-%Y", entry["date"].as_str()?).ok()?;
            let nav = match &entry["nav"] {
                Value::String(text) => text.trim().parse().ok()?,
                other => other.as_f64()?,
            };
            (f64::is_finite(nav) && nav > 0.0).then_some((day, nav))
        })
        .collect();
    let category = value["meta"]["scheme_category"]
        .as_str()
        .or_else(|| value["scheme_category"].as_str())
        .filter(|c| !c.is_empty())
        .map(str::to_string);
    Some(History { category, navs })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn unreadable_entries_are_skipped() {
        let body = r#"{"meta":{"scheme_category":"Equity"},"data":[
            {"date":"02-01-2026","nav":"10.5"},{"date":"x","nav":"1"},
            {"date":"03-01-2026","nav":"0"},{"date":"04-01-2026","nav":11}]}"#;
        let history = parse(body).unwrap();
        assert_eq!(history.category.as_deref(), Some("Equity"));
        assert_eq!(
            history.navs.iter().map(|n| n.1).collect::<Vec<_>>(),
            vec![10.5, 11.0]
        );
        assert_eq!(parse("{}"), None);
        assert_eq!(parse(r#"{"meta":{},"data":[]}"#), None);
    }

    proptest! {
        #[test]
        fn any_reply_is_taken(body in any::<String>(), date in "[0-9a-z -]{0,14}", nav in "[0-9.eE+-]{0,30}|NaN|inf") {
            let _ = parse(&body);
            let shaped = serde_json::json!({"data": [{"date": date, "nav": nav}], "meta": {"scheme_category": nav}});
            let _ = parse(&shaped.to_string());
        }
    }
}
