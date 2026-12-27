//! Interest and inflation rates: a dated table of official figures shipped with
//! the app, which the person can type newer values over. Nothing is downloaded,
//! and no rate is used to predict a share price.

use crate::analysis::goals;
use crate::backtest::metrics::SafeRate;
use crate::db::Db;
use crate::series::days_between;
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
const EASING_YEARS: f64 = 2.0;
const SETTING: &str = "rates";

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
    let rates = KINDS
        .iter()
        .map(|&kind| {
            let (value, as_of, source) = kind.shipped();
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
        // 8% then 6%: the square root of 1.08 × 1.06.
        assert_eq!(rates.inflation_pct(2.0), 7.0);
        // Then 4% for good.
        let ten = (1.08f64 * 1.06 * 1.04f64.powi(8)).powf(0.1);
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
