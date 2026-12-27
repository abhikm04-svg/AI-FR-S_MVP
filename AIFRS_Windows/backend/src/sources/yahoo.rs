//! Yahoo Finance as yfinance used it: daily history from the chart service and
//! company facts from the quote services, with their cookie and "crumb".

use super::{Endpoints, SourceError, failed, get_text};
use crate::series::Series;
use crate::series::{add_days, date_at, day_number};
use jiff::civil::Date;
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::{Instant, timeout};

const HISTORY_DAYS: i64 = 3652;
const ATTEMPTS: u32 = 3;
const FUNDAMENTAL_MODULES: &str =
    "financialData,quoteType,defaultKeyStatistics,assetProfile,summaryDetail";

/// How long one company's facts may take in all, as the Python code allowed.
const FACTS_LIMIT: Duration = Duration::from_secs(20);
const SIGN_ON_LIMIT: Duration = Duration::from_secs(10);
/// How long a failed sign-on is not tried again.
const SIGN_ON_PAUSE: Duration = Duration::from_secs(60);

#[derive(Default)]
struct SignOn {
    crumb: Option<String>,
    failed: Option<(Instant, SourceError)>,
}

pub struct Yahoo {
    client: reqwest::Client,
    endpoints: Endpoints,
    sign_on: Mutex<SignOn>,
    pub facts_limit: Duration,
    pub sign_on_limit: Duration,
    pub sign_on_pause: Duration,
    /// The first wait after "too many requests"; doubles each time.
    pub backoff: Duration,
}

impl Yahoo {
    pub fn new(endpoints: Endpoints) -> Self {
        Self {
            client: super::client(),
            endpoints,
            sign_on: Mutex::default(),
            facts_limit: FACTS_LIMIT,
            sign_on_limit: SIGN_ON_LIMIT,
            sign_on_pause: SIGN_ON_PAUSE,
            backoff: Duration::from_secs(1),
        }
    }

    /// Ten years of daily closes, adjusted for splits and dividends. A symbol
    /// Yahoo does not know gives an empty series.
    pub async fn history(&self, symbol: &str, today: Date) -> Result<Series, SourceError> {
        let what = "Yahoo Finance price download";
        let seconds = |day: Date| day_number(day) * 86_400;
        let from = seconds(add_days(today, -HISTORY_DAYS));
        let to = seconds(add_days(today, 1));
        let url = with_symbol(&self.endpoints.yahoo_query2, "v8/finance/chart", symbol)?;
        let mut wait = self.backoff;
        for attempt in 1.. {
            let response = self
                .client
                .get(url.clone())
                .query(&[
                    ("period1", from.to_string()),
                    ("period2", to.to_string()),
                    ("interval", "1d".into()),
                    ("events", "div,splits,capitalGains".into()),
                    ("includePrePost", "false".into()),
                ])
                .send()
                .await
                .map_err(|e| failed(what, &e))?;
            let status = response.status().as_u16();
            match status {
                200..300 => {
                    let body: Value = response.json().await.map_err(|e| failed(what, &e))?;
                    return Ok(parse_chart(&body));
                }
                404 => return Ok(Series::default()),
                429 | 500.. if attempt < ATTEMPTS => {
                    tokio::time::sleep(wait).await;
                    wait *= 2;
                }
                _ => return Err(SourceError(format!("{what} failed: HTTP {status}"))),
            }
        }
        unreachable!("the loop returns")
    }

    /// The crumb, signing on if there is none. A failure is remembered for a
    /// while, so that the lookups waiting behind it do not each wait in turn.
    async fn crumb(&self) -> Result<String, SourceError> {
        let mut held = self.sign_on.lock().await;
        if let Some(crumb) = &held.crumb {
            return Ok(crumb.clone());
        }
        if let Some((at, error)) = &held.failed
            && at.elapsed() < self.sign_on_pause
        {
            return Err(error.clone());
        }
        let result = timeout(self.sign_on_limit, self.new_crumb())
            .await
            .unwrap_or_else(|_| Err(SourceError("Yahoo Finance sign-on timed out".into())));
        match &result {
            Ok(crumb) => held.crumb = Some(crumb.clone()),
            Err(error) => held.failed = Some((Instant::now(), error.clone())),
        }
        result
    }

    async fn new_crumb(&self) -> Result<String, SourceError> {
        // Answers with an error page but sets the cookie the crumb is tied to.
        let _ = self.client.get(&self.endpoints.yahoo_cookie).send().await;
        let url = format!("{}/v1/test/getcrumb", self.endpoints.yahoo_query1);
        let crumb = get_text(self.client.get(url), "Yahoo Finance sign-on").await?;
        if crumb.is_empty() || crumb.contains('<') || crumb.contains(' ') {
            return Err(SourceError("Yahoo Finance sign-on failed: no crumb".into()));
        }
        Ok(crumb)
    }

    /// A quote service's answer, fetching a fresh crumb once if it was refused.
    async fn quote(&self, url: reqwest::Url, query: &[(&str, &str)]) -> Result<Value, SourceError> {
        let what = "Yahoo Finance fundamentals";
        for attempt in 1.. {
            let crumb = self.crumb().await?;
            let response = self
                .client
                .get(url.clone())
                .query(query)
                .query(&[("formatted", "false"), ("crumb", crumb.as_str())])
                .send()
                .await
                .map_err(|e| failed(what, &e))?;
            let status = response.status().as_u16();
            match status {
                200..300 => return response.json().await.map_err(|e| failed(what, &e)),
                401 | 403 if attempt == 1 => self.sign_on.lock().await.crumb = None,
                _ => return Err(SourceError(format!("{what} failed: HTTP {status}"))),
            }
        }
        unreachable!("the loop returns")
    }

    /// The company facts shown beside a stock, by the names the app uses.
    pub async fn fundamentals(
        &self,
        symbol: &str,
    ) -> Result<BTreeMap<&'static str, String>, SourceError> {
        timeout(self.facts_limit, self.look_up(symbol))
            .await
            .unwrap_or_else(|_| Err(SourceError("Yahoo Finance fundamentals timed out".into())))
    }

    async fn look_up(&self, symbol: &str) -> Result<BTreeMap<&'static str, String>, SourceError> {
        let summary_url = with_symbol(
            &self.endpoints.yahoo_query2,
            "v10/finance/quoteSummary",
            symbol,
        )?;
        let summary = self
            .quote(summary_url, &[("modules", FUNDAMENTAL_MODULES)])
            .await?;
        let quote_url = with_symbol(&self.endpoints.yahoo_query1, "v7/finance", "quote")?;
        // Only fills gaps, so it may fail.
        let quote = self
            .quote(quote_url, &[("symbols", symbol)])
            .await
            .unwrap_or(Value::Null);
        Ok(shape_fundamentals(&summary, &quote))
    }
}

/// `{base}/{path}/{symbol}`, with the symbol escaped ("M&M.NS", "^NSEI").
fn with_symbol(base: &str, path: &str, symbol: &str) -> Result<reqwest::Url, SourceError> {
    let bad = || SourceError("Yahoo Finance address is not valid".into());
    let mut url = reqwest::Url::parse(base).map_err(|_| bad())?;
    url.path_segments_mut()
        .map_err(|()| bad())?
        .extend(path.split('/'))
        .push(symbol);
    Ok(url)
}

/// Dates are the exchange's own; days without a price are left out.
fn parse_chart(body: &Value) -> Series {
    let result = &body["chart"]["result"][0];
    let offset = result["meta"]["gmtoffset"].as_i64().unwrap_or(0);
    let indicators = &result["indicators"];
    let closes = indicators["adjclose"][0]["adjclose"]
        .as_array()
        .or_else(|| indicators["quote"][0]["close"].as_array());
    let (Some(times), Some(closes)) = (result["timestamp"].as_array(), closes) else {
        return Series::default();
    };
    let points = times
        .iter()
        .zip(closes)
        .filter_map(|(time, close)| {
            let day = date_at(time.as_i64()?.checked_add(offset)?)?;
            Some((day, close.as_f64().filter(|v| v.is_finite())?))
        })
        .collect();
    Series::from_points(points)
}

/// `1234567` as `1,234,567`.
fn grouped(value: f64) -> String {
    let digits = format!("{:.0}", value.abs());
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if value < 0.0 { format!("-{out}") } else { out }
}

/// Fractions (return on equity, dividend yield) come from the summary service;
/// the quote service gives the yield in percent, so it is not used for it.
fn shape_fundamentals(summary: &Value, quote: &Value) -> BTreeMap<&'static str, String> {
    let modules = &summary["quoteSummary"]["result"][0];
    let quoted = &quote["quoteResponse"]["result"][0];
    let in_modules = |key: &str| {
        modules.as_object().and_then(|m| {
            m.values().find_map(|module| {
                let value = &module[key];
                value.as_f64().or_else(|| value["raw"].as_f64())
            })
        })
    };
    let number = |key: &str| in_modules(key).or_else(|| quoted[key].as_f64());
    let show = |value: Option<f64>| value.map_or("N/A".into(), |v| format!("{v:.2}"));
    let percent = |value: Option<f64>| value.map_or("N/A".into(), |v| format!("{:.2}%", v * 100.0));
    BTreeMap::from([
        (
            "market_cap_cr",
            number("marketCap").map_or("N/A".into(), grouped),
        ),
        ("pe_ratio", show(number("trailingPE"))),
        ("pb_ratio", show(number("priceToBook"))),
        ("debt_to_equity", show(number("debtToEquity"))),
        ("roe", percent(number("returnOnEquity"))),
        (
            "eps_ttm",
            show(number("trailingEps").or_else(|| quoted["epsTrailingTwelveMonths"].as_f64())),
        ),
        ("dividend_yield", percent(in_modules("dividendYield"))),
        ("expense_ratio", show(number("annualReportExpenseRatio"))),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    #[test]
    fn numbers_are_grouped_in_threes() {
        assert_eq!(grouped(0.0), "0");
        assert_eq!(grouped(999.4), "999");
        assert_eq!(grouped(1234567.0), "1,234,567");
        assert_eq!(grouped(-1000.0), "-1,000");
    }

    #[test]
    fn a_chart_without_prices_is_an_empty_series() {
        assert!(parse_chart(&json!({"chart": {"result": null}})).is_empty());
    }

    #[test]
    fn missing_facts_are_marked_not_available() {
        let facts = shape_fundamentals(&Value::Null, &Value::Null);
        assert!(facts.values().all(|v| v == "N/A"));
    }

    proptest! {
        #[test]
        fn any_numbers_in_a_reply_are_taken(time in any::<i64>(), offset in any::<i64>(), value in any::<f64>(), word in any::<String>()) {
            let chart = json!({"chart": {"result": [{"meta": {"gmtoffset": offset}, "timestamp": [time, word],
                "indicators": {"quote": [{"close": [value, word]}]}}]}});
            let _ = parse_chart(&chart);
            let _ = parse_chart(&json!(word));
            let facts = json!({"quoteSummary": {"result": [{"m": {"marketCap": value, "returnOnEquity": {"raw": word}}}]}});
            let _ = shape_fundamentals(&facts, &json!({"quoteResponse": {"result": [{"trailingPE": value}]}}));
            let _ = grouped(value);
        }
    }
}
