//! What equity funds hold, from the monthly portfolio files their fund houses
//! publish. Only the houses whose terms permit downloading for personal use are
//! ever contacted; every other fund's holdings are shown as unknown.

pub mod houses;
pub mod links;
pub mod opened;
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
/// How an exchange-traded fund is named, by its symbol: no file has that name.
const ETF: &str = " (ETF)";
/// Where schemes from opened files are kept.
const OPENED: &str = "opened";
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
    /// The newest month-end whose files have all been read and cover every
    /// scheme held before.
    fetched: Option<Date>,
    /// The files already downloaded, and those of them that could be read: none
    /// is fetched twice, and a corrected copy has another address.
    #[serde(default)]
    tried: Vec<String>,
    #[serde(default)]
    read: Vec<String>,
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

/// Words that name a plan or an option of a scheme, not the scheme.
const PLAN_WORDS: [&str; 19] = [
    "direct",
    "regular",
    "growth",
    "plan",
    "option",
    "idcw",
    "dividend",
    "payout",
    "reinvestment",
    "bonus",
    "cumulative",
    "daily",
    "weekly",
    "fortnightly",
    "monthly",
    "quarterly",
    "annual",
    "half",
    "yearly",
];
/// What a bracket says when it describes the scheme and does not name it.
const ASIDES: [&str; 4] = ["formerly", "erstwhile", "open ended", "open-ended"];

/// A fund's name without its plan and option, for comparing two spellings. Only
/// those words are taken off the end: everything else tells schemes apart.
fn plain_name(name: &str) -> String {
    let lower = name
        .to_lowercase()
        .replace('&', " and ")
        .replace("income distribution cum capital withdrawal", "idcw");
    let mut kept = String::new();
    for (i, part) in lower.split('(').enumerate() {
        match part.split_once(')') {
            Some((inside, after)) if i > 0 && ASIDES.iter().any(|a| inside.contains(a)) => {
                kept += after;
            }
            _ => {
                kept.push(' ');
                kept += part;
            }
        }
    }
    let mut words: Vec<&str> = kept
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    while words.last().is_some_and(|w| PLAN_WORDS.contains(w)) {
        words.pop();
    }
    words.concat()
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
        let download = tokio::time::timeout(HOUSE_TIMEOUT, self.download(house, &mut kept, today));
        kept.problem = download
            .await
            .unwrap_or(Err(UNREACHABLE))
            .err()
            .map(str::to_string);
        self.keep(house, &kept);
        kept
    }

    /// Takes into `kept` whatever the latest month's files add to it.
    async fn download(
        &self,
        house: House,
        kept: &mut Kept,
        today: Date,
    ) -> Result<(), &'static str> {
        let base = house.base(&self.endpoints).to_string();
        let home = url::Url::parse(&base).map_err(|_| UNREACHABLE)?.origin();
        // A redirect elsewhere is not followed: only this house is contacted.
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                if attempt.url().origin() == home && attempt.previous().len() < 5 {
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
            return Ok(());
        }
        kept.tried.retain(|p| paths.contains(p));
        kept.read.retain(|p| paths.contains(p));
        // A scheme long absent has closed, merged or been renamed.
        kept.schemes
            .retain(|s| s.as_of.is_some_and(|d| add_days(d, OLD_DAYS) >= date));
        let previous = add_days(date.first_of_month(), -1);
        let held: Vec<String> = kept
            .schemes
            .iter()
            .filter(|s| s.as_of.is_some_and(|d| d >= previous))
            .map(|s| plain_name(&s.name))
            .collect();
        for path in &paths {
            if kept.tried.contains(path) {
                continue;
            }
            tokio::time::sleep(BETWEEN_FILES).await;
            let bytes = get(&client, &format!("{base}{path}")).await.map_err(why)?;
            let scale = house.scale();
            let read = tokio::task::spawn_blocking(move || sheet::schemes(&bytes, scale)).await;
            kept.tried.push(path.clone());
            if let Ok(Ok(found)) = read {
                kept.read.push(path.clone());
                // A scheme not in these files keeps its earlier holdings, which
                // are shown with their own date.
                for mut scheme in found {
                    scheme.as_of = scheme.as_of.or(Some(date));
                    let name = plain_name(&scheme.name);
                    kept.schemes.retain(|s| plain_name(&s.name) != name);
                    kept.schemes.push(scheme);
                }
            }
            self.keep(house, kept);
        }
        if paths.iter().any(|p| !kept.read.contains(p)) {
            return Err(UNREADABLE);
        }
        // Tata's one workbook is its whole month. PPFAS's files can follow one
        // another, but a scheme gone for a month is not waited for.
        let covered = house == House::Tata
            || held.iter().all(|name| {
                kept.schemes
                    .iter()
                    .any(|s| plain_name(&s.name) == *name && s.as_of.is_some_and(|d| d >= date))
            });
        // A month only partly out is looked at again.
        if covered {
            kept.fetched = Some(date);
        }
        Ok(())
    }

    /// The schemes from files the person opened.
    pub fn opened(&self) -> Vec<Scheme> {
        self.db
            .fund_holdings(OPENED)
            .ok()
            .flatten()
            .and_then(|data| serde_json::from_str(&data).ok())
            .unwrap_or_default()
    }

    /// Keeps the schemes of an opened file. One already held with a newer date
    /// stays; their names are returned.
    pub fn keep_opened(&self, schemes: Vec<Scheme>) -> crate::db::Result<Vec<String>> {
        let kept_newer = self.older_than_held(&schemes);
        let mut held = self.opened();
        for scheme in schemes {
            if kept_newer.contains(&scheme.name) {
                continue;
            }
            let name = plain_name(&scheme.name);
            held.retain(|s| plain_name(&s.name) != name);
            held.push(scheme);
        }
        self.save_opened(&held)?;
        Ok(kept_newer)
    }

    fn save_opened(&self, held: &[Scheme]) -> crate::db::Result<()> {
        // Names, dates and numbers always have a JSON form.
        let data = serde_json::to_string(held).expect("plain values");
        self.db.keep_fund_holdings(OPENED, &data)
    }

    /// Whether one of `schemes` is the fund of this name.
    pub fn names(schemes: &[Scheme], fund: &str) -> bool {
        schemes.iter().any(|s| Self::same(&s.name, fund))
    }

    /// Whether two spellings are one scheme.
    pub fn same(one: &str, other: &str) -> bool {
        plain_name(one) == plain_name(other)
    }

    /// Forgets the opened scheme of this name; false if none was held.
    pub fn remove_opened(&self, name: &str) -> crate::db::Result<bool> {
        let mut held = self.opened();
        let before = held.len();
        held.retain(|s| plain_name(&s.name) != plain_name(name));
        self.save_opened(&held)?;
        Ok(held.len() < before)
    }

    /// The names among `schemes` that an older file than the one held brings.
    pub fn older_than_held(&self, schemes: &[Scheme]) -> Vec<String> {
        let held = self.opened();
        let older = |scheme: &&Scheme| {
            let name = plain_name(&scheme.name);
            held.iter()
                .any(|s| plain_name(&s.name) == name && s.as_of > scheme.as_of)
        };
        schemes
            .iter()
            .filter(older)
            .map(|s| s.name.clone())
            .collect()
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
        let own = self.opened();
        let found: Vec<overlap::Fund> = funds
            .iter()
            .map(|p| {
                let wanted = plain_name(&p.name);
                let downloaded = match House::of(&p.name) {
                    _ if p.name.ends_with(ETF) => {
                        Err("Holdings of exchange-traded funds cannot be added yet.".into())
                    }
                    None => Err("The app does not download this fund house's files.".into()),
                    Some(house) => {
                        let kept = &houses[house.id()];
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
                // The person's own file counts unless the download is newer.
                let own = own.iter().find(|s| plain_name(&s.name) == wanted);
                let (scheme, opened) = match (own, downloaded) {
                    (Some(own), Ok(theirs)) if theirs.as_of > own.as_of => (Ok(theirs), false),
                    (Some(own), _) => (Ok(own), true),
                    (None, theirs) => (theirs, false),
                };
                let old = scheme
                    .as_ref()
                    .is_ok_and(|s| s.as_of.is_none_or(|d| add_days(d, OLD_DAYS) < today));
                overlap::Fund {
                    no_file: p.name.ends_with(ETF),
                    name: &p.name,
                    weight_pct: p.weight_pct,
                    scheme,
                    old,
                    opened,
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
