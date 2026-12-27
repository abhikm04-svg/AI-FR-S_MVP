//! What equity funds hold, from the monthly portfolio files their fund houses
//! publish. Only the houses whose terms permit downloading for personal use are
//! ever contacted; every other fund's holdings are shown as unknown.

pub mod links;
pub mod overlap;
pub mod sheet;
pub mod xlsx;

use crate::db::Db;
use crate::market::STOCKS;
use crate::model::{Overlap, PortfolioPosition};
use crate::series::add_days;
use crate::sources::{Endpoints, SourceError, nse};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use sheet::Scheme;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

/// The app says who it is.
const USER_AGENT: &str = "AIFRS";
/// The largest page or workbook taken.
const MAX_DOWNLOAD: usize = 20_000_000;
/// A month's files are out by this day of the next month.
const PUBLISHED_BY: i8 = 11;
/// Between looks at a page while the expected month is missing, and after the
/// site has refused.
const LOOK_AGAIN_DAYS: i64 = 3;
const AFTER_REFUSAL_DAYS: i64 = 30;
/// Holdings older than this are pointed out.
const OLD_DAYS: i64 = 75;
const BETWEEN_FILES: Duration = Duration::from_secs(1);
/// All of one house's downloads together.
const HOUSE_TIMEOUT: Duration = Duration::from_secs(40);

const REFUSED: &str =
    "The fund house's site refused the download. It is not asked again for a month.";
const UNREACHABLE: &str = "The fund house's files could not be downloaded.";
const UNREADABLE: &str = "The fund house's page or files are no longer in a layout this app reads.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum House {
    Ppfas,
    Tata,
}

impl House {
    /// By the start of the scheme's name, as AMFI lists it.
    pub fn of(scheme: &str) -> Option<Self> {
        let name = scheme.to_lowercase();
        if name.starts_with("parag parikh ") {
            Some(Self::Ppfas)
        } else if name.starts_with("tata ") {
            Some(Self::Tata)
        } else {
            None
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Ppfas => "ppfas",
            Self::Tata => "tata",
        }
    }

    fn base(self, endpoints: &Endpoints) -> &str {
        match self {
            Self::Ppfas => &endpoints.ppfas,
            Self::Tata => &endpoints.tata,
        }
    }

    fn page(self) -> &'static str {
        match self {
            Self::Ppfas => "/downloads/portfolio-disclosure/",
            Self::Tata => "/schemes-related/portfolio",
        }
    }

    fn links(self, page: &str, today: Date) -> Option<(Date, Vec<String>)> {
        match self {
            Self::Ppfas => links::ppfas(page, today),
            Self::Tata => links::tata(page, today),
        }
    }

    /// Turns the file's share column into a fraction: PPFAS publishes one,
    /// Tata a percentage.
    pub fn scale(self) -> f64 {
        match self {
            Self::Ppfas => 1.0,
            Self::Tata => 0.01,
        }
    }
}

/// What is kept about one fund house.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// When its page was last looked at, and why that brought nothing.
    checked: Option<Date>,
    problem: Option<String>,
    /// The month-end of the newest files fetched: none is fetched twice.
    fetched: Option<Date>,
    schemes: Vec<Scheme>,
}

/// The month-end whose files should be out by `today`.
fn expected(today: Date) -> Date {
    let last_month_end = add_days(today.first_of_month(), -1);
    if today.day() >= PUBLISHED_BY {
        last_month_end
    } else {
        add_days(last_month_end.first_of_month(), -1)
    }
}

fn due(kept: &Kept, today: Date) -> bool {
    if kept.fetched.is_some_and(|f| f >= expected(today)) {
        return false;
    }
    let wait = if kept.problem.as_deref() == Some(REFUSED) {
        AFTER_REFUSAL_DAYS
    } else {
        LOOK_AGAIN_DAYS
    };
    kept.checked.is_none_or(|c| add_days(c, wait) <= today)
}

/// A fund's name without its plan and option, for comparing two spellings.
fn plain_name(name: &str) -> String {
    let lower = name.to_lowercase().replace('&', " and ");
    let end = [
        " - ",
        "(",
        "direct plan",
        "regular plan",
        "-direct",
        "-regular",
    ]
    .iter()
    .filter_map(|mark| lower.find(mark))
    .min()
    .unwrap_or(lower.len());
    lower[..end]
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

enum Fetch {
    Refused,
    Failed,
}

async fn get(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, Fetch> {
    let mut response = client.get(url).send().await.map_err(|_| Fetch::Failed)?;
    match response.status().as_u16() {
        401 | 403 | 429 => return Err(Fetch::Refused),
        200..=299 => {}
        _ => return Err(Fetch::Failed),
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Fetch::Failed)? {
        if body.len() + chunk.len() > MAX_DOWNLOAD {
            return Err(Fetch::Failed);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub struct Holdings {
    db: Arc<Db>,
    endpoints: Endpoints,
    /// One download at a time, so that no file is fetched twice at once.
    gate: tokio::sync::Mutex<()>,
}

impl Holdings {
    pub fn new(db: Arc<Db>, endpoints: Endpoints) -> Self {
        Self {
            db,
            endpoints,
            gate: tokio::sync::Mutex::new(()),
        }
    }

    fn kept(&self, house: House) -> Kept {
        self.db
            .fund_holdings(house.id())
            .ok()
            .flatten()
            .and_then(|data| serde_json::from_str(&data).ok())
            .unwrap_or_default()
    }

    fn keep(&self, house: House, kept: &Kept) {
        let saved = serde_json::to_string(kept)
            .map_err(|e| e.to_string())
            .and_then(|data| {
                self.db
                    .keep_fund_holdings(house.id(), &data)
                    .map_err(|e| e.to_string())
            });
        if let Err(e) = saved {
            eprintln!("holdings: {e}");
        }
    }

    /// What is held for a house, first brought up to date if it is time to.
    async fn current(&self, house: House, today: Date) -> Kept {
        let _one_at_a_time = self.gate.lock().await;
        let mut kept = self.kept(house);
        if !due(&kept, today) {
            return kept;
        }
        // Recorded first: a run cut short does not ask again at once.
        kept.checked = Some(today);
        kept.problem = Some(UNREACHABLE.into());
        self.keep(house, &kept);
        let download = tokio::time::timeout(HOUSE_TIMEOUT, self.download(house, &kept, today));
        match download.await.unwrap_or(Err(UNREACHABLE)) {
            Ok(Some((date, schemes))) => {
                kept.fetched = Some(date);
                kept.problem = schemes.is_empty().then(|| UNREADABLE.into());
                if !schemes.is_empty() {
                    kept.schemes = schemes;
                }
            }
            Ok(None) => kept.problem = None,
            Err(problem) => kept.problem = Some(problem.into()),
        }
        self.keep(house, &kept);
        kept
    }

    /// The newer month's schemes, or nothing when there is no newer month.
    async fn download(
        &self,
        house: House,
        kept: &Kept,
        today: Date,
    ) -> Result<Option<(Date, Vec<Scheme>)>, &'static str> {
        let base = house.base(&self.endpoints).to_string();
        let host = url::Url::parse(&base)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string));
        // A redirect elsewhere is not followed: only this house is contacted.
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                if attempt.url().host_str() == host.as_deref() && attempt.previous().len() < 5 {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()
            .map_err(|_| UNREACHABLE)?;
        let why = |f: Fetch| match f {
            Fetch::Refused => REFUSED,
            Fetch::Failed => UNREACHABLE,
        };
        let page = get(&client, &format!("{base}{}", house.page()))
            .await
            .map_err(why)?;
        let page = String::from_utf8_lossy(&page);
        let (date, paths) = house.links(&page, today).ok_or(UNREADABLE)?;
        if kept.fetched.is_some_and(|f| f >= date) {
            return Ok(None);
        }
        let mut schemes = Vec::new();
        for (n, path) in paths.iter().enumerate() {
            if n > 0 {
                tokio::time::sleep(BETWEEN_FILES).await;
            }
            let bytes = get(&client, &format!("{base}{path}")).await.map_err(why)?;
            let scale = house.scale();
            let read = tokio::task::spawn_blocking(move || sheet::schemes(&bytes, scale)).await;
            if let Ok(Ok(found)) = read {
                schemes.extend(found.into_iter().map(|mut s| {
                    s.as_of = s.as_of.or(Some(date));
                    s
                }));
            }
        }
        Ok(Some((date, schemes)))
    }

    /// The overlap within an illustrative portfolio. Nothing is downloaded unless it has
    /// an equity fund of a house that may be asked.
    pub async fn overlap(&self, positions: &[PortfolioPosition], today: Date) -> Option<Overlap> {
        let funds: Vec<&PortfolioPosition> = positions
            .iter()
            .filter(|p| p.asset_class == "equity" && p.instrument_type != STOCKS)
            .collect();
        if funds.is_empty() {
            return None;
        }
        let mut houses: BTreeMap<&'static str, Kept> = BTreeMap::new();
        for house in [House::Ppfas, House::Tata] {
            if funds.iter().any(|f| House::of(&f.name) == Some(house)) {
                houses.insert(house.id(), self.current(house, today).await);
            }
        }
        let found: Vec<overlap::Fund> = funds
            .iter()
            .map(|p| {
                let scheme = match House::of(&p.name) {
                    None => Err("This fund house's files are not downloaded by the app.".into()),
                    Some(house) => {
                        let kept = &houses[house.id()];
                        let wanted = plain_name(&p.name);
                        kept.schemes
                            .iter()
                            .find(|s| plain_name(&s.name) == wanted)
                            .ok_or_else(|| {
                                kept.problem.clone().unwrap_or_else(|| {
                                    "The fund house's file has no scheme of this name.".into()
                                })
                            })
                    }
                };
                let old = scheme
                    .as_ref()
                    .is_ok_and(|s| s.as_of.is_none_or(|d| add_days(d, OLD_DAYS) < today));
                overlap::Fund {
                    name: &p.name,
                    weight_pct: p.weight_pct,
                    scheme,
                    old,
                }
            })
            .collect();

        let mut notes = Vec::new();
        let shares: Vec<&PortfolioPosition> = positions
            .iter()
            .filter(|p| p.instrument_type == STOCKS && p.asset_class == "equity")
            .collect();
        let mut isins: BTreeMap<String, String> = BTreeMap::new();
        if !shares.is_empty() && found.iter().any(|f| f.scheme.is_ok()) {
            match self.isins().await {
                Ok(all) => isins = all,
                Err(e) => notes.push(format!(
                    "Shares held directly are listed apart from the same companies in funds: {e}"
                )),
            }
        }
        let direct: Vec<overlap::Direct> = shares
            .iter()
            .map(|p| {
                let symbol = p.ticker.strip_suffix(".NS").unwrap_or(&p.ticker);
                overlap::Direct {
                    symbol,
                    isin: isins.get(symbol).cloned(),
                    weight_pct: p.weight_pct,
                }
            })
            .collect();
        overlap::overlap(&found, &direct, notes)
    }

    /// `symbol: ISIN`, from NSE's list.
    async fn isins(&self) -> Result<BTreeMap<String, String>, SourceError> {
        let nse = nse::Nse::new(self.endpoints.clone());
        let symbols = nse.symbols_by_isin().await?;
        Ok(symbols.into_iter().map(|(isin, s)| (s, isin)).collect())
    }
}

#[cfg(test)]
#[path = "../../tests/support/workbook.rs"]
mod invented;

#[cfg(test)]
mod tests;
