//! A local stand-in for every outside data source, with deterministic answers
//! and switches that make a source fail.

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Datelike, NaiveDate, Weekday};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Fake {
    /// Path prefixes that answer with this status instead.
    pub failing: Mutex<Vec<(String, u16)>>,
    /// How often each path was asked for.
    pub hits: Mutex<BTreeMap<String, usize>>,
    /// The crumb that is accepted; changing it expires the one handed out.
    pub crumb: Mutex<String>,
}

impl Fake {
    pub fn fail(&self, prefix: &str, status: u16) {
        self.failing
            .lock()
            .unwrap()
            .push((prefix.to_string(), status));
    }

    pub fn hits(&self, prefix: &str) -> usize {
        let hits = self.hits.lock().unwrap();
        hits.iter()
            .filter(|(path, _)| path.starts_with(prefix))
            .map(|(_, n)| n)
            .sum()
    }

    /// Serves on a free loopback port and returns the base address.
    pub async fn serve(self: &Arc<Self>) -> String {
        *self.crumb.lock().unwrap() = "crumb-1".into();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new().fallback(answer).with_state(self.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        base
    }
}

pub const EQUITIES: [&str; 5] = ["INFY", "TCS", "RELIANCE", "M&M", "TINYCO"];
/// The NIFTY 500 parts, one symbol each.
const INDEX: [(&str, &str); 4] = [
    ("ind_nifty50list.csv", "INFY"),
    ("ind_niftynext50list.csv", "TCS"),
    ("ind_niftymidcap150list.csv", "RELIANCE"),
    ("ind_niftysmallcap250list.csv", "M&M"),
];

/// Schemes AMFI lists: code, name, plan, category.
pub const SCHEMES: [(&str, &str, &str, &str); 4] = [
    (
        "120716",
        "UTI Nifty 50 Index Fund",
        "Direct Plan",
        "Other Scheme - Index Funds",
    ),
    (
        "200001",
        "Alpha Liquid Fund",
        "Direct Plan",
        "Debt Scheme - Liquid Fund",
    ),
    (
        "200002",
        "Beta Flexi Cap Fund",
        "Direct Plan",
        "Equity Scheme - Flexi Cap Fund",
    ),
    (
        "300001",
        "Beta Flexi Cap Fund",
        "Regular Plan",
        "Equity Scheme - Flexi Cap Fund",
    ),
];

/// Weekdays up to and including `end`, oldest first.
pub fn weekdays(end: NaiveDate, count: usize) -> Vec<NaiveDate> {
    let mut days: Vec<NaiveDate> = std::iter::successors(Some(end), |d| d.pred_opt())
        .filter(|d| !matches!(d.weekday(), Weekday::Sat | Weekday::Sun))
        .take(count)
        .collect();
    days.reverse();
    days
}

/// A steady rise with a small wobble, different for each seed.
pub fn price(seed: u64, i: usize) -> f64 {
    let base = 100.0 + (seed % 50) as f64;
    base * (1.0 + 0.0004 * (1 + seed % 3) as f64).powi(i as i32)
        * (1.0 + 0.01 * ((i % 7) as f64 - 3.0) / 3.0)
}

fn seed(symbol: &str) -> u64 {
    symbol
        .bytes()
        .fold(7, |a, b| a.wrapping_mul(31).wrapping_add(u64::from(b)))
}

/// The last day with data.
pub fn last_day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 6, 30).unwrap()
}

fn text(body: String) -> Response {
    body.into_response()
}

fn json_body(value: serde_json::Value) -> Response {
    (
        [(header::CONTENT_TYPE, "application/json")],
        value.to_string(),
    )
        .into_response()
}

fn decode(path: &str) -> String {
    path.replace("%5E", "^").replace("%26", "&")
}

async fn answer(State(fake): State<Arc<Fake>>, request: Request) -> Response {
    let path = decode(request.uri().path());
    let query = request.uri().query().unwrap_or_default().to_string();
    *fake.hits.lock().unwrap().entry(path.clone()).or_default() += 1;
    let failing = fake.failing.lock().unwrap().clone();
    if let Some((_, status)) = failing.iter().find(|(p, _)| path.starts_with(p)) {
        return StatusCode::from_u16(*status).unwrap().into_response();
    }
    let last = path.rsplit('/').next().unwrap_or_default();

    if path == "/nse-home" {
        return text(String::new());
    }
    if last == "EQUITY_L.csv" {
        let mut csv = "SYMBOL,NAME OF COMPANY, SERIES\n".to_string();
        for symbol in EQUITIES {
            csv += &format!("{symbol},{symbol} LIMITED,EQ\n");
        }
        return text(csv);
    }
    if let Some((_, symbol)) = INDEX.iter().find(|(file, _)| *file == last) {
        return text(format!(
            "Company Name,Industry,Symbol\nA Limited,Things,{symbol}\n"
        ));
    }
    if let Some(day) = last.strip_prefix("sec_bhavdata_full_") {
        // Nothing for the weekend or for the days after the data ends.
        let day = NaiveDate::parse_from_str(day.trim_end_matches(".csv"), "%d%m%Y").unwrap();
        if day > last_day() || matches!(day.weekday(), Weekday::Sat | Weekday::Sun) {
            return StatusCode::NOT_FOUND.into_response();
        }
        return text(
            "SYMBOL, SERIES, DATE1\nINFY, EQ, x\nGOLDBEES, EQ, x\nNIFTYBEES, EQ, x\n\
             SILVERBEES, EQ, x\nSOMEBOND, GB, x\n"
                .into(),
        );
    }
    if path == "/yahoo-cookie" {
        return (
            StatusCode::NOT_FOUND,
            [(header::SET_COOKIE, "A3=yes; Path=/")],
        )
            .into_response();
    }
    let has_cookie = request
        .headers()
        .get(header::COOKIE)
        .is_some_and(|c| c.to_str().unwrap_or_default().contains("A3=yes"));
    let crumb = fake.crumb.lock().unwrap().clone();
    if path.ends_with("/v1/test/getcrumb") {
        return if has_cookie {
            text(crumb)
        } else {
            StatusCode::UNAUTHORIZED.into_response()
        };
    }
    if path.contains("/v8/finance/chart/") {
        if last.starts_with("GONE") {
            return StatusCode::NOT_FOUND.into_response();
        }
        let days = weekdays(last_day(), 1500);
        let times: Vec<i64> = days
            .iter()
            .map(|d| d.and_hms_opt(3, 45, 0).unwrap().and_utc().timestamp())
            .collect();
        assert_eq!(
            DateTime::from_timestamp(times[0] + 19800, 0)
                .unwrap()
                .date_naive(),
            days[0]
        );
        let closes: Vec<f64> = (0..days.len()).map(|i| price(seed(last), i)).collect();
        return json_body(json!({"chart": {"result": [{
            "meta": {"gmtoffset": 19800},
            "timestamp": times,
            "indicators": {"adjclose": [{"adjclose": closes}]},
        }]}}));
    }
    if path.contains("/quoteSummary/") || path.ends_with("/v7/finance/quote") {
        if !(has_cookie && query.contains(&format!("crumb={crumb}"))) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        return json_body(if path.contains("/quoteSummary/") {
            json!({"quoteSummary": {"result": [{
                "summaryDetail": {"trailingPE": 25.0, "dividendYield": 0.0123, "marketCap": 1234567},
                "financialData": {"returnOnEquity": {"raw": 0.2}, "debtToEquity": 40.5},
                "defaultKeyStatistics": {"priceToBook": 3.5},
            }]}})
        } else {
            json!({"quoteResponse": {"result": [{"epsTrailingTwelveMonths": 61.2, "dividendYield": 1.23}]}})
        });
    }
    if last == "NAVAll.txt" {
        let mut body =
            "Scheme Code;ISIN;ISIN;Scheme Name;Net Asset Value;Date;Plan;Option\n".to_string();
        for (code, name, plan, _) in SCHEMES {
            body += &format!("{code};a;b;{name};10;30-Jun-2026;{plan};Growth Option\n");
        }
        return text(body);
    }
    if path.starts_with("/mfapi/mf/") {
        let Some((_, _, _, category)) = SCHEMES.iter().find(|s| s.0 == last) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let days = weekdays(last_day(), 1500);
        let data: Vec<_> = days
            .iter()
            .enumerate()
            .rev()
            .map(|(i, d)| {
                json!({"date": d.format("%d-%m-%Y").to_string(),
                       "nav": format!("{:.4}", price(seed(last), i))})
            })
            .collect();
        return json_body(json!({"meta": {"scheme_category": category}, "data": data}));
    }
    StatusCode::NOT_FOUND.into_response()
}
