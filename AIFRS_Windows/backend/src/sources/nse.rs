//! The NSE lists nselib downloaded: all equities, the NIFTY 500 and, from the
//! daily bhavcopy, the exchange-traded funds.

use super::{Endpoints, SourceError, failed, read_text};
use crate::series::add_days;
use jiff::civil::Date;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::Instant;

/// NSE defines the NIFTY 500 as these four together.
/// Each with the size of company it lists.
const NIFTY500_PARTS: [(&str, &str, &str); 4] = [
    ("new", "ind_nifty50list.csv", "Large Cap"),
    ("old", "ind_niftynext50list.csv", "Large Cap"),
    ("old", "ind_niftymidcap150list.csv", "Mid Cap"),
    ("old", "ind_niftysmallcap250list.csv", "Small Cap"),
];
const BHAVCOPY_DAYS: i64 = 5;

/// The home page only gives cookies, so it is not waited for long.
const HOME_LIMIT: Duration = Duration::from_secs(10);
/// How long a failed visit is not repeated, unless a download is refused.
const HOME_PAUSE: Duration = Duration::from_secs(300);

#[derive(Default)]
struct Cookies {
    had: bool,
    failed: Option<Instant>,
}

pub struct Nse {
    client: reqwest::Client,
    endpoints: Endpoints,
    cookies: Mutex<Cookies>,
    pub home_limit: Duration,
    pub home_pause: Duration,
}

impl Nse {
    pub fn new(endpoints: Endpoints) -> Self {
        Self {
            client: super::client(),
            endpoints,
            cookies: Mutex::default(),
            home_limit: HOME_LIMIT,
            home_pause: HOME_PAUSE,
        }
    }

    /// Visits the home page for its cookies, unless they are already had. Best
    /// effort, as the archives often answer without them.
    async fn visit(&self, again: bool) {
        let mut cookies = self.cookies.lock().await;
        let lately = cookies
            .failed
            .is_some_and(|at| at.elapsed() < self.home_pause);
        if again || !(cookies.had || lately) {
            let home = self
                .client
                .get(&self.endpoints.nse_home)
                .timeout(self.home_limit)
                .send()
                .await;
            cookies.had = home.is_ok_and(|r| r.status().is_success());
            cookies.failed = (!cookies.had).then(Instant::now);
        }
    }

    /// The rows of a CSV file, each by trimmed column name.
    async fn csv(
        &self,
        url: String,
        what: &str,
    ) -> Result<Vec<BTreeMap<String, String>>, SourceError> {
        let request = || {
            self.client
                .get(&url)
                .header("Referer", "https://www.nseindia.com/")
                .header("Accept", "text/csv,text/plain,*/*")
                .header("Accept-Language", "en-US,en;q=0.9")
                .send()
        };
        self.visit(false).await;
        let mut response = request().await.map_err(|e| failed(what, &e))?;
        if matches!(response.status().as_u16(), 401 | 403) {
            self.visit(true).await;
            response = request().await.map_err(|e| failed(what, &e))?;
        }
        parse_csv(&read_text(response, what).await?, what)
    }

    /// `{symbol: company name}` for every listed equity.
    pub async fn equities(&self) -> Result<BTreeMap<String, String>, SourceError> {
        let url = format!(
            "{}/content/equities/EQUITY_L.csv",
            self.endpoints.nse_archives
        );
        let rows = self.csv(url, "NSE equity list").await?;
        let names: BTreeMap<String, String> = rows
            .iter()
            .filter_map(|row| {
                let symbol = row.get("SYMBOL").filter(|s| !s.is_empty())?;
                let name = row.get("NAME OF COMPANY").map_or(symbol.as_str(), |n| n);
                Some((symbol.clone(), title_case(name)))
            })
            .collect();
        if names.is_empty() {
            return Err(SourceError("NSE equity list failed: it was empty".into()));
        }
        Ok(names)
    }

    /// `{ISIN: symbol}` for every listed equity.
    pub async fn symbols_by_isin(&self) -> Result<BTreeMap<String, String>, SourceError> {
        let url = format!(
            "{}/content/equities/EQUITY_L.csv",
            self.endpoints.nse_archives
        );
        let rows = self.csv(url, "NSE equity list").await?;
        Ok(rows
            .iter()
            .filter_map(|row| {
                let isin = row.get("ISIN NUMBER").filter(|s| !s.is_empty())?;
                let symbol = row.get("SYMBOL").filter(|s| !s.is_empty())?;
                Some((isin.clone(), symbol.clone()))
            })
            .collect())
    }

    /// The NIFTY 500 symbols. All four parts or nothing: a partial list would
    /// quietly screen a different market.
    pub async fn nifty500(&self) -> Result<Vec<(String, &'static str)>, SourceError> {
        let mut symbols = Vec::new();
        for (archive, file, size) in NIFTY500_PARTS {
            let base = if archive == "new" {
                &self.endpoints.nse_new_archives
            } else {
                &self.endpoints.nse_archives
            };
            let url = format!("{base}/content/indices/{file}");
            let rows = self.csv(url, "NIFTY 500 list").await?;
            let before = symbols.len();
            symbols.extend(
                rows.iter()
                    .filter_map(|row| row.get("Symbol").filter(|s| !s.is_empty()).cloned())
                    .map(|symbol| (symbol, size)),
            );
            if symbols.len() == before {
                return Err(SourceError(
                    "NIFTY 500 list failed: a part was empty".into(),
                ));
            }
        }
        Ok(symbols)
    }

    /// The exchange-traded funds: traded in series EQ on the latest of the last
    /// five days with a bhavcopy, and not a listed equity.
    pub async fn etfs(
        &self,
        equities: &BTreeMap<String, String>,
        today: Date,
    ) -> Result<BTreeSet<String>, SourceError> {
        let mut last_error = SourceError("NSE ETF list failed: no trading day found".into());
        for back in 0..BHAVCOPY_DAYS {
            let day = add_days(today, -back);
            let url = format!(
                "{}/products/content/sec_bhavdata_full_{}.csv",
                self.endpoints.nse_new_archives,
                day.strftime("%d%m%Y")
            );
            match self.csv(url, "NSE ETF list").await {
                Ok(rows) => {
                    let etfs: BTreeSet<String> = rows
                        .iter()
                        .filter(|row| row.get("SERIES").is_some_and(|s| s == "EQ"))
                        .filter_map(|row| row.get("SYMBOL"))
                        .filter(|symbol| !equities.contains_key(*symbol))
                        .cloned()
                        .collect();
                    if !etfs.is_empty() {
                        return Ok(etfs);
                    }
                }
                Err(error) => last_error = error,
            }
        }
        Err(last_error)
    }
}

fn parse_csv(text: &str, what: &str) -> Result<Vec<BTreeMap<String, String>>, SourceError> {
    let unreadable = |_| SourceError(format!("{what} failed: not a readable CSV file"));
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let headers = reader.headers().map_err(unreadable)?.clone();
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record.map_err(unreadable)?;
        rows.push(
            headers
                .iter()
                .zip(record.iter())
                .map(|(h, v)| (h.to_string(), v.to_string()))
                .collect(),
        );
    }
    Ok(rows)
}

/// Python's `str.title()`, which the company names went through.
fn title_case(text: &str) -> String {
    let mut after_letter = false;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if after_letter {
            out.extend(c.to_lowercase());
        } else {
            out.extend(c.to_uppercase());
        }
        after_letter = c.is_alphabetic();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn names_are_cased_as_python_does() {
        assert_eq!(
            title_case("DR. REDDY'S LABORATORIES LIMITED"),
            "Dr. Reddy'S Laboratories Limited"
        );
        assert_eq!(title_case("3M INDIA"), "3M India");
    }

    #[test]
    fn csv_columns_and_values_are_trimmed() {
        let rows = parse_csv("\u{feff}SYMBOL, SERIES\nINFY, EQ\n", "x").unwrap();
        assert_eq!(rows[0]["SERIES"], "EQ");
        assert_eq!(rows[0]["SYMBOL"], "INFY");
    }

    proptest! {
        #[test]
        fn any_csv_and_any_name_are_taken(bytes in prop::collection::vec(any::<u8>(), 0..300), name in any::<String>()) {
            let _ = parse_csv(&String::from_utf8_lossy(&bytes), "test");
            let _ = title_case(&name);
        }
    }
}
