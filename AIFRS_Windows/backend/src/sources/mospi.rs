//! The latest consumer price inflation from the Ministry of Statistics' own
//! service, which its terms of use allow to be fetched and reused with the
//! source named. The address is the one its web portal uses and is not
//! documented, so any other shape of reply counts as a failure.

use crate::sources::Endpoints;
use jiff::civil::{Date, date};
use serde_json::Value;
use std::time::Duration;

/// How the app names itself to the ministry's service.
const USER_AGENT: &str = "AIFRS";
const TIMEOUT: Duration = Duration::from_secs(8);
const MAX_REPLY: usize = 200_000;
/// All India, rural and urban together, general index.
const QUERY: &str = "base_year=2024&level=Group&series=Current&state_code=1&sector_code=3&division_code=0&page=1&limit=24";

/// Why nothing was learnt.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// The service turned the app away: it is left alone for longer.
    Refused,
    Other,
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn month_end(year: i16, month: i8) -> Date {
    date(year, month, 1).last_of_month()
}

/// The newest month's inflation in a reply, as `(month end, per cent)`.
fn latest_in(reply: &str) -> Option<(Date, f64)> {
    let reply: Value = serde_json::from_str(reply).ok()?;
    let rows = reply.get("data")?.as_array()?;
    let found = rows.iter().filter_map(|row| {
        let is = |name: &str, wanted: &str| row.get(name)?.as_str().map(|v| v == wanted);
        // A wrong code gives other rows, so each is checked.
        if !(is("state", "All India")?
            && is("sector", "Combined")?
            && is("division", "CPI (General)")?
            && is("base_year", "2024")?)
        {
            return None;
        }
        let text = |name: &str| row.get(name)?.as_str();
        let year: i16 = text("year")?.parse().ok()?;
        let month = MONTHS.iter().position(|m| Some(*m) == text("month"))?;
        let inflation: f64 = text("inflation")?.parse().ok()?;
        (2000..3000)
            .contains(&year)
            .then(|| (month_end(year, month as i8 + 1), inflation))
    });
    found.max_by_key(|(day, _)| *day)
}

pub async fn latest(endpoints: &Endpoints) -> Result<(Date, f64), Failure> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("static client settings");
    let address = format!("{}/api/cpi/getCPIData?{QUERY}", endpoints.mospi);
    let mut response = client
        .get(address)
        .send()
        .await
        .map_err(|_| Failure::Other)?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 | 429 => return Err(Failure::Refused),
        _ => return Err(Failure::Other),
    }
    let mut body = Vec::new();
    while let Some(part) = response.chunk().await.map_err(|_| Failure::Other)? {
        body.extend_from_slice(&part);
        if body.len() > MAX_REPLY {
            return Err(Failure::Other);
        }
    }
    latest_in(&String::from_utf8_lossy(&body)).ok_or(Failure::Other)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(state: &str, month: &str, inflation: &str) -> String {
        format!(
            r#"{{"base_year":"2024","year":"2026","month":"{month}","state":"{state}","sector":"Combined","division":"CPI (General)","inflation":"{inflation}"}}"#
        )
    }

    #[test]
    fn the_newest_all_india_month_is_taken_whatever_the_order() {
        let rows = [
            row("All India", "October", "6.09"),
            row("All India", "November", "6.17"),
            row("Goa", "December", "9.99"),
            row("All India", "September", "5.54"),
        ];
        let reply = format!(r#"{{"data":[{}]}}"#, rows.join(","));
        assert_eq!(latest_in(&reply), Some((date(2026, 11, 30), 6.17)));
    }

    #[test]
    fn any_other_shape_is_nothing() {
        for reply in [
            "",
            "<html>",
            "{}",
            r#"{"data":[],"msg":"No Data Found"}"#,
            r#"{"data":[{"inflation":6.17}]}"#,
            &format!(r#"{{"data":[{}]}}"#, row("All India", "Nov", "6.17")),
            &format!(r#"{{"data":[{}]}}"#, row("All India", "November", "n/a")),
        ] {
            assert_eq!(latest_in(reply), None, "{reply}");
        }
    }
}
