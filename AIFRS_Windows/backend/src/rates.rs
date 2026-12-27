//! Interest and inflation rates: a dated table of official figures shipped with
//! the app, which the person can type newer values over. Only inflation is
//! downloaded, where the source's terms allow it, and no rate is used to predict
//! a share price.

use crate::analysis::goals;
use crate::backtest::metrics::SafeRate;
use crate::db::Db;
use crate::series::days_between;
use crate::sources::{Endpoints, mospi};
use jiff::civil::{Date, date};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A figure not dated within this many days is called old.
pub const OLD_DAYS: i64 = 75;
/// RBI's inflation target, the middle of a band of 2% to 6%, to March 2031
/// (Gazette notification of 25 March 2026).
pub const TARGET_PCT: f64 = 4.0;
pub const TARGET_UNTIL: &str = "31 March 2031";
/// Years over which expected debt returns move from today's yield to the
/// long-run assumption.
const YIELD_YEARS: f64 = 10.0;
/// Years over which inflation is assumed to reach the target.
const EASING_YEARS: f64 = 3.0;
const SETTING: &str = "rates";
/// What was last learnt about inflation.
const FETCHED: &str = "rates_cpi";
/// The day of a month by which the month before's inflation is out.
const PUBLISHED_BY: i8 = 13;
const LOOK_AGAIN_DAYS: i64 = 3;
const AFTER_REFUSAL_DAYS: i64 = 30;

/// Inflation as last downloaded, and how the last try went.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Fetched {
    checked: Option<Date>,
    refused: bool,
    failed: bool,
    /// `(month end, per cent)`.
    found: Option<(Date, f64)>,
}

fn fetched(db: &Db) -> Fetched {
    db.setting(FETCHED)
        .ok()
        .flatten()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// The month-end whose inflation should be out by `today`.
fn expected(today: Date) -> Date {
    let last = today.first_of_month().yesterday().unwrap_or(today);
    if today.day() >= PUBLISHED_BY {
        last
    } else {
        last.first_of_month().yesterday().unwrap_or(last)
    }
}

fn keep_fetched(db: &Db, held: &Fetched) {
    let bytes = serde_json::to_vec(held).expect("plain values");
    if let Err(error) = db.set_setting(FETCHED, &bytes) {
        eprintln!("rates: inflation was not kept: {error}");
    }
}

/// Takes the turn to ask, if it is time to: marked before asking, so that
/// calls made meanwhile do not ask too.
fn claim(db: &Db, today: Date) -> Option<Fetched> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
    let mut held = fetched(db);
    let newest = held
        .found
        .map_or(Kind::Inflation.shipped().1, |(day, _)| day)
        .max(Kind::Inflation.shipped().1);
    let wait = if held.refused {
        AFTER_REFUSAL_DAYS
    } else {
        LOOK_AGAIN_DAYS
    };
    if newest >= expected(today) || held.checked.is_some_and(|d| days_between(d, today) < wait) {
        return None;
    }
    held.checked = Some(today);
    keep_fetched(db, &held);
    Some(held)
}

/// Asks for newer inflation when a month should be out that is not held: at most
/// every few days, and not for a month after being turned away.
pub async fn refresh(db: &Db, endpoints: &Endpoints, today: Date) {
    let Some(mut held) = claim(db, today) else {
        return;
    };
    let answer = mospi::latest(endpoints).await;
    held.refused = answer == Err(mospi::Failure::Refused);
    held.failed = answer.is_err();
    if let Ok((day, value)) = answer {
        let (low, high) = Kind::Inflation.bounds();
        // An impossible figure, or one from the future, is not kept.
        if (low..=high).contains(&value) && day <= today {
            // An older month than the one held never replaces it.
            if held.found.is_none_or(|(had, _)| day >= had) {
                held.found = Some((day, value));
            }
        } else {
            held.failed = true;
        }
    }
    keep_fetched(db, &held);
}

/// One April-to-March year: `(year it starts in, 91-day Treasury bill yield %,
/// consumer price inflation %)`, from the Reserve Bank of India's Handbook of
/// Statistics. The yields are our own averages of its monthly market figures;
/// 2025-26 inflation is our own month-weighted figure across a change of base.
const YEARS: [(i16, f64, f64); 12] = [
    (2014, 8.35, 5.9),
    (2015, 7.27, 4.9),
    (2016, 6.34, 4.5),
    (2017, 6.17, 3.6),
    (2018, 6.51, 3.4),
    (2019, 5.34, 4.8),
    (2020, 3.20, 6.2),
    (2021, 3.40, 5.5),
    (2022, 5.74, 6.7),
    (2023, 6.76, 5.4),
    (2024, 6.55, 4.6),
    (2025, 5.38, 2.1),
];
/// April to June 2026: the yield only, as the year is not over.
const SINCE_APRIL_2026: f64 = 5.27;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Repo,
    TreasuryBill,
    TenYear,
    Inflation,
}

pub const KINDS: [Kind; 4] = [
    Kind::Repo,
    Kind::TreasuryBill,
    Kind::TenYear,
    Kind::Inflation,
];

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Repo => "RBI repo rate",
            Kind::TreasuryBill => "91-day Treasury bill yield",
            Kind::TenYear => "10-year government bond yield",
            Kind::Inflation => "Consumer price inflation, year on year",
        }
    }

    /// The values taken as possible, in per cent.
    fn bounds(self) -> (f64, f64) {
        match self {
            Kind::Inflation => (-5.0, 30.0),
            _ => (0.0, 25.0),
        }
    }

    /// The shipped figure: `(value, its date, where it is from)`.
    fn shipped(self) -> (f64, Date, &'static str) {
        match self {
            Kind::Repo => (6.0, date(2026, 12, 4), "Reserve Bank of India"),
            Kind::TreasuryBill => (
                6.11,
                date(2026, 12, 23),
                "Reserve Bank of India, auction cut-off",
            ),
            Kind::TenYear => (
                7.25,
                date(2026, 12, 23),
                "Reserve Bank of India, 6.94% GS 2036",
            ),
            Kind::Inflation => (
                6.17,
                date(2026, 11, 30),
                "MoSPI, November 2026, provisional",
            ),
        }
    }
}

/// A newer value the person typed, with the date it is for.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Typed {
    pub value_pct: f64,
    pub as_of: Date,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rate {
    pub kind: Kind,
    pub label: String,
    pub value_pct: f64,
    pub as_of: Date,
    pub source: String,
    pub typed: bool,
    pub old: bool,
    /// The last try to download a newer figure did not work.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not_updated: bool,
}

/// The rates one analysis is made with; kept with it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rates {
    pub rates: Vec<Rate>,
}

/// What is wrong with a typed value, if anything.
pub fn check(kind: Kind, typed: &Typed, today: Date) -> Result<(), String> {
    let (low, high) = kind.bounds();
    let cents = typed.value_pct * 100.0;
    if !(low..=high).contains(&typed.value_pct) || (cents - cents.round()).abs() > 1e-6 {
        return Err(format!(
            "{}: enter a value between {low} and {high} per cent, with at most two decimals.",
            kind.label()
        ));
    }
    if typed.as_of > today || typed.as_of < date(2000, 1, 1) {
        return Err(format!("{}: give the date the value is for.", kind.label()));
    }
    Ok(())
}

fn typed(db: &Db) -> BTreeMap<Kind, Typed> {
    // What cannot be read is left out: the shipped figure then stands.
    db.setting(SETTING)
        .ok()
        .flatten()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Replaces or, with `None`, forgets what was typed for each kind given.
pub fn keep(db: &Db, changes: &[(Kind, Option<Typed>)]) -> crate::db::Result<()> {
    let mut held = typed(db);
    for (kind, change) in changes {
        match change {
            Some(value) => held.insert(*kind, *value),
            None => held.remove(kind),
        };
    }
    // A map of names to numbers and dates always has a JSON form.
    let bytes = serde_json::to_vec(&held).expect("plain values");
    db.set_setting(SETTING, &bytes)
}

/// The rates as they stand: a typed value counts when it is not older than the
/// shipped one, so an update of the app brings newer figures through.
pub fn current(db: &Db, today: Date) -> Rates {
    let held = typed(db);
    let cpi = fetched(db);
    let rates = KINDS
        .iter()
        .map(|&kind| {
            let (mut value, mut as_of, mut source) = kind.shipped();
            if let (Kind::Inflation, Some((day, found))) = (kind, cpi.found)
                && day > as_of
            {
                (value, as_of, source) = (found, day, "MoSPI, downloaded");
            }
            let own = held.get(&kind).filter(|t| t.as_of >= as_of);
            let (value_pct, as_of, source) = own.map_or((value, as_of, source), |t| {
                (t.value_pct, t.as_of, "Typed by you")
            });
            Rate {
                kind,
                label: kind.label().into(),
                value_pct,
                as_of,
                source: source.into(),
                typed: own.is_some(),
                old: days_between(as_of, today) > OLD_DAYS,
                // Said only while a month that should be out is still missing.
                not_updated: kind == Kind::Inflation
                    && own.is_none()
                    && cpi.failed
                    && as_of < expected(today),
            }
        })
        .collect();
    Rates { rates }
}

fn two_places(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

impl Rates {
    pub fn value(&self, kind: Kind) -> f64 {
        let held = self.rates.iter().find(|r| r.kind == kind);
        held.map_or_else(|| kind.shipped().0, |r| r.value_pct)
    }

    /// The most debt is assumed to earn a year over `years`: today's 10-year
    /// yield for money needed now, moving to the long-run assumption.
    pub fn debt_return_pct(&self, years: f64) -> f64 {
        debt_return_pct(self.value(Kind::TenYear), years)
    }

    /// The single yearly inflation that raises prices over `years` as much as a
    /// path from the latest figure to the target does.
    pub fn inflation_pct(&self, years: f64) -> f64 {
        let latest = self.value(Kind::Inflation);
        if years <= 0.0 {
            return two_places(latest);
        }
        let (mut prices, mut gone) = (1.0, 0.0);
        while gone < years {
            let part = (years - gone).min(1.0);
            let way = (gone / EASING_YEARS).min(1.0);
            let rate = latest + (TARGET_PCT - latest) * way;
            prices *= (1.0 + rate / 100.0).powf(part);
            gone += part;
        }
        two_places((prices.powf(1.0 / years) - 1.0) * 100.0)
    }
}

/// The most debt is assumed to earn a year over `years`, given the 10-year yield.
pub fn debt_return_pct(ten_year_pct: f64, years: f64) -> f64 {
    let way = (years / YIELD_YEARS).clamp(0.0, 1.0);
    two_places(ten_year_pct + (goals::LONG_RUN_DEBT_PCT - ten_year_pct) * way)
}

/// The most an asset class is assumed to earn a year over `years`. Without a
/// yield, as for analyses made before rates were kept, the fixed assumption.
pub fn expected_pct(asset_class: &str, ten_year_pct: Option<f64>, years: f64) -> f64 {
    match ten_year_pct {
        Some(yield_pct) if asset_class == goals::DEBT => debt_return_pct(yield_pct, years),
        _ => goals::long_run_return_pct(asset_class),
    }
}

/// `return_pct` a year with `inflation_pct` a year of rising prices taken out.
pub fn after_inflation_pct(return_pct: f64, inflation_pct: f64) -> f64 {
    two_places(((1.0 + return_pct / 100.0) / (1.0 + inflation_pct / 100.0) - 1.0) * 100.0)
}

/// The safe return of each past year.
pub fn safe_rate() -> SafeRate {
    let mut steps: Vec<(Date, f64)> = YEARS
        .iter()
        .map(|&(year, bill, _)| (date(year, 4, 1), bill / 100.0))
        .collect();
    steps.push((date(2026, 4, 1), SINCE_APRIL_2026 / 100.0));
    SafeRate::new(steps)
}

/// The yearly inflation, per cent, between two dates, from the yearly figures.
/// Years after the last take `latest_pct`; none is known before April 2014.
pub fn inflation_between(from: Date, to: Date, latest_pct: f64) -> Option<f64> {
    if from < date(YEARS[0].0, 4, 1) || to <= from {
        return None;
    }
    let mut log_prices = 0.0;
    let mut day = from;
    while day < to {
        let start = day.year() - i16::from(day.month() < 4);
        let end = date(start + 1, 4, 1).min(to);
        let rate = YEARS
            .iter()
            .find(|y| y.0 == start)
            .map_or(latest_pct, |y| y.2);
        let days_in_year = days_between(date(start, 4, 1), date(start + 1, 4, 1)) as f64;
        log_prices += (1.0 + rate / 100.0).ln() * days_between(day, end) as f64 / days_in_year;
        day = end;
    }
    let years = days_between(from, to) as f64 / 365.25;
    Some(two_places(((log_prices / years).exp() - 1.0) * 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(value_pct: f64, kind: Kind) -> Rates {
        let db = Db::in_memory().unwrap();
        let typed = Typed {
            value_pct,
            as_of: date(2026, 12, 27),
        };
        keep(&db, &[(kind, Some(typed))]).unwrap();
        current(&db, date(2026, 12, 27))
    }

    #[test]
    fn debt_moves_from_todays_yield_to_the_long_run_assumption() {
        let rates = with(8.5, Kind::TenYear);
        assert_eq!(rates.debt_return_pct(0.0), 8.5);
        assert_eq!(rates.debt_return_pct(5.0), 7.5);
        assert_eq!(rates.debt_return_pct(10.0), 6.5);
        assert_eq!(rates.debt_return_pct(30.0), 6.5);
    }

    #[test]
    fn inflation_eases_from_the_latest_figure_to_the_target() {
        let rates = with(8.0, Kind::Inflation);
        assert_eq!(rates.inflation_pct(1.0), 8.0);
        // Equal steps down: 8, 6.67, 5.33 and then 4% for good.
        let two = (1.08f64 * (1.0 + (8.0 - 4.0 / 3.0) / 100.0)).sqrt();
        assert_eq!(rates.inflation_pct(2.0), two_places((two - 1.0) * 100.0));
        let steps = 1.08f64 * (1.0 + (8.0 - 4.0 / 3.0) / 100.0) * (1.0 + (8.0 - 8.0 / 3.0) / 100.0);
        let ten = (steps * 1.04f64.powi(7)).powf(0.1);
        assert_eq!(rates.inflation_pct(10.0), two_places((ten - 1.0) * 100.0));
    }

    #[test]
    fn a_typed_value_stands_until_the_app_ships_a_newer_one() {
        let db = Db::in_memory().unwrap();
        let today = date(2027, 1, 10);
        let early = Typed {
            value_pct: 5.0,
            as_of: date(2026, 10, 1),
        };
        keep(&db, &[(Kind::Repo, Some(early))]).unwrap();
        let repo = |db: &Db| current(db, today).rates.remove(0);
        assert_eq!((repo(&db).value_pct, repo(&db).typed), (6.0, false));
        let late = Typed {
            value_pct: 6.25,
            as_of: date(2027, 1, 5),
        };
        keep(&db, &[(Kind::Repo, Some(late))]).unwrap();
        assert_eq!((repo(&db).value_pct, repo(&db).typed), (6.25, true));
        keep(&db, &[(Kind::Repo, None)]).unwrap();
        assert!(!repo(&db).typed);
        db.set_setting(SETTING, b"damaged").unwrap();
        assert_eq!(repo(&db).value_pct, 6.0);
    }

    #[test]
    fn figures_grow_old_and_impossible_ones_are_refused() {
        let db = Db::in_memory().unwrap();
        assert!(
            current(&db, date(2026, 12, 27))
                .rates
                .iter()
                .all(|r| !r.old)
        );
        assert!(current(&db, date(2027, 6, 1)).rates.iter().all(|r| r.old));
        let today = date(2026, 12, 27);
        let typed = |value_pct, as_of| Typed { value_pct, as_of };
        assert!(check(Kind::Repo, &typed(6.25, today), today).is_ok());
        assert!(check(Kind::Inflation, &typed(-1.5, today), today).is_ok());
        for value in [-0.5, 26.0, 6.125, f64::NAN, f64::INFINITY] {
            assert!(
                check(Kind::Repo, &typed(value, today), today).is_err(),
                "{value}"
            );
        }
        for day in [date(2026, 12, 28), date(1999, 1, 1)] {
            assert!(check(Kind::Repo, &typed(6.0, day), today).is_err(), "{day}");
        }
    }

    /// A stand-in for the ministry that answers every request the same way.
    async fn service(status: u16, inflation: &str) -> Endpoints {
        let reply = format!(
            r#"{{"data":[{{"base_year":"2024","year":"2027","month":"January","state":"All India","sector":"Combined","division":"CPI (General)","inflation":"{inflation}"}}]}}"#
        );
        let answer = move || {
            let reply = reply.clone();
            async move { (axum::http::StatusCode::from_u16(status).unwrap(), reply) }
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let router = axum::Router::new().fallback(answer);
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Endpoints::all_at(&base)
    }

    #[tokio::test]
    async fn newer_inflation_is_downloaded_and_failures_keep_the_last_figure() {
        let db = Db::in_memory().unwrap();
        let inflation = |today| current(&db, today).rates.remove(3);
        // Nothing newer than the shipped figure is due yet: nothing is asked.
        let nowhere = Endpoints::all_at("http://127.0.0.1:1");
        refresh(&db, &nowhere, date(2026, 12, 27)).await;
        assert!(!inflation(date(2026, 12, 27)).not_updated);

        let today = date(2027, 2, 20);
        refresh(&db, &nowhere, today).await;
        assert!(inflation(today).not_updated);
        assert_eq!(inflation(today).value_pct, 6.17);
        let good = service(200, "5.50").await;
        // Not asked again the same day.
        refresh(&db, &good, today).await;
        assert_eq!(inflation(today).value_pct, 6.17);
        let later = date(2027, 2, 24);
        refresh(&db, &good, later).await;
        let found = inflation(later);
        assert_eq!((found.value_pct, found.as_of), (5.5, date(2027, 1, 31)));
        assert!(!found.not_updated && found.source.contains("MoSPI"));
    }

    #[tokio::test]
    async fn a_refusal_waits_a_month_and_an_impossible_figure_is_not_kept() {
        let db = Db::in_memory().unwrap();
        let today = date(2027, 2, 20);
        refresh(&db, &service(403, "5.00").await, today).await;
        let good = service(200, "5.00").await;
        refresh(&db, &good, date(2027, 3, 1)).await;
        assert_eq!(fetched(&db).found, None);
        refresh(&db, &good, date(2027, 3, 25)).await;
        assert!(fetched(&db).found.is_some());

        let db = Db::in_memory().unwrap();
        refresh(&db, &service(200, "99").await, today).await;
        assert!(fetched(&db).found.is_none() && fetched(&db).failed);
    }

    #[tokio::test]
    async fn calls_made_together_ask_once() {
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = asked.clone();
        let answer = move || {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async move {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "")
            }
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let router = axum::Router::new().fallback(answer);
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let endpoints = Endpoints::all_at(&base);
        let db = Db::in_memory().unwrap();
        let today = date(2027, 2, 20);
        tokio::join!(
            refresh(&db, &endpoints, today),
            refresh(&db, &endpoints, today),
            refresh(&db, &endpoints, today)
        );
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn an_older_month_is_not_taken_and_a_failure_ends_with_its_cause() {
        let db = Db::in_memory().unwrap();
        let held = Fetched {
            found: Some((date(2027, 2, 28), 5.0)),
            ..Fetched::default()
        };
        keep_fetched(&db, &held);
        // The stand-in answers with January 2027, a month before the one held.
        refresh(&db, &service(200, "4.00").await, date(2027, 4, 20)).await;
        assert_eq!(fetched(&db).found, held.found);

        let db = Db::in_memory().unwrap();
        let failed = Fetched {
            failed: true,
            ..Fetched::default()
        };
        keep_fetched(&db, &failed);
        // The shipped month is the newest that should be out.
        let shipped = current(&db, date(2026, 12, 27)).rates.remove(3);
        assert!(!shipped.not_updated);
        assert!(current(&db, date(2027, 2, 20)).rates.remove(3).not_updated);
    }

    #[test]
    fn the_month_due_follows_the_day_it_is_published() {
        assert_eq!(expected(date(2027, 1, 12)), date(2026, 11, 30));
        assert_eq!(expected(date(2027, 1, 13)), date(2026, 12, 31));
    }

    #[test]
    fn past_years_use_their_own_rates() {
        let safe = safe_rate();
        assert!((safe.at(date(2021, 3, 31)) - 0.0320).abs() < 1e-12);
        assert!((safe.at(date(2021, 4, 1)) - 0.0340).abs() < 1e-12);
        assert!((safe.at(date(2012, 1, 1)) - 0.0835).abs() < 1e-12);
        assert!((safe.at(date(2027, 1, 1)) - 0.0527).abs() < 1e-12);
        // One whole year at its own rate.
        let found = inflation_between(date(2022, 4, 1), date(2023, 4, 1), 6.0).unwrap();
        assert!((found - 6.7).abs() <= 0.01, "{found}");
        // Half at 6.7%, half at 5.4%.
        let half = inflation_between(date(2022, 10, 1), date(2023, 10, 1), 6.0).unwrap();
        assert!((half - 6.05).abs() <= 0.02, "{half}");
        assert_eq!(
            inflation_between(date(2013, 1, 1), date(2020, 1, 1), 6.0),
            None
        );
        assert_eq!(
            inflation_between(date(2020, 1, 1), date(2020, 1, 1), 6.0),
            None
        );
    }
}
