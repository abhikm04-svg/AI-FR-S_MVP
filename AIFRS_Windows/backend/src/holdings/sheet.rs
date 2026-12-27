//! Finds the schemes and their securities in a fund house's workbook, by the
//! headings of its tables, however the file arrived.

use super::xlsx::{self, Rows};
use jiff::civil::Date;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Security {
    pub isin: String,
    pub name: String,
    /// Share of the scheme's net assets, as a fraction.
    pub weight: f64,
    /// Shown with a yield, or named as a fund or a bond: an ISIN from abroad
    /// does not say what it is.
    #[serde(default)]
    pub not_a_share: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scheme {
    pub name: String,
    pub as_of: Option<Date>,
    pub securities: Vec<Security>,
}

/// More than a whole scheme, with room for rounding: the figures are not what
/// they were taken for.
const MOST: f64 = 1.05;

static ISIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Z]{2}[0-9A-Z]{9}[0-9]$").expect("a fixed pattern"));
static NUMERIC_DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(\d{1,2})[-/.](\d{1,2})[-/.](\d{4}|\d{2})\b").expect("a fixed pattern")
});

pub const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// A day written as `30-11-26`, `November 30, 2026`, `30th November 2026` or
/// `30-Nov-2026`.
pub fn date_in(text: &str) -> Option<Date> {
    let make = |year: i16, month: usize, day: &str| {
        let year = if year < 100 { year + 2000 } else { year };
        Date::new(year, i8::try_from(month).ok()?, day.parse().ok()?).ok()
    };
    if let Some(c) = NUMERIC_DATE.captures(text) {
        return make(c[3].parse().ok()?, c[2].parse().ok()?, &c[1]);
    }
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let month = |w: &str| {
        MONTHS
            .iter()
            .position(|m| w.len() >= 3 && m.starts_with(w))
            .map(|i| i + 1)
    };
    let day = |w: &str| {
        let digits = w.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        (!digits.is_empty() && digits.len() <= 2).then(|| digits.to_string())
    };
    words.windows(3).find_map(|w| {
        let year: i16 = w[2].parse().ok().filter(|_| w[2].len() == 4)?;
        match (month(w[0]), day(w[1]), day(w[0]), month(w[1])) {
            (Some(m), Some(d), _, _) | (_, _, Some(d), Some(m)) => make(year, m, &d),
            _ => None,
        }
    })
}

/// Words that name something other than a company's share.
const NOT_SHARES: [&str; 6] = ["fund", "funds", "etf", "units", "bond", "treasury"];

fn named_otherwise(name: &str) -> bool {
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| NOT_SHARES.contains(&word))
}

fn number(cell: &str) -> Option<f64> {
    let digits: String = cell
        .chars()
        .filter(|c| !matches!(c, ',' | '%' | ' '))
        .collect();
    digits.parse().ok().filter(|n: &f64| n.is_finite())
}

/// Where the table starts, and its ISIN, name and share columns.
fn header(rows: &Rows) -> Option<(usize, usize, usize, usize)> {
    rows.iter().enumerate().find_map(|(at, row)| {
        let cells: Vec<String> = row
            .iter()
            .map(|c| {
                c.split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase()
            })
            .collect();
        let find = |wanted: &dyn Fn(&str) -> bool| cells.iter().position(|c| wanted(c));
        Some((
            at,
            find(&|c| c.starts_with("isin"))?,
            find(&|c| c.starts_with("name of"))?,
            find(&|c| c.contains("% to nav") || c.contains("% to net"))?,
        ))
    })
}

fn scheme(rows: &Rows, scale: f64) -> Option<Scheme> {
    let (at, isin, name, share) = header(rows)?;
    // Tata's first cell is a link back to its index sheet.
    let title = rows.first()?.iter().find(|c| {
        let c = c.trim();
        !c.is_empty() && !c.eq_ignore_ascii_case("index")
    })?;
    let title = title.split('(').next().unwrap_or_default().trim();
    let yields: Vec<usize> = rows[at]
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            let c = c.to_lowercase();
            c.contains("yield") || c.contains("ytm")
        })
        .map(|(n, _)| n)
        .collect();
    // Only the statement's own date: notes above the table carry others.
    let as_of = rows[..at]
        .iter()
        .flatten()
        .filter(|c| c.to_lowercase().contains(" as on "))
        .find_map(|c| date_in(c));
    let mut securities: Vec<Security> = Vec::new();
    for row in &rows[at + 1..] {
        let ends = row.iter().any(|c| {
            let c = c.to_lowercase();
            c.contains("grand total") || c.contains("portfolio total")
        });
        if ends {
            break;
        }
        let cell = |column: usize| row.get(column).map_or("", |c| c.trim());
        if !ISIN.is_match(cell(isin)) {
            continue;
        }
        let Some(weight) = number(cell(share)).filter(|w| *w > 0.0) else {
            continue;
        };
        let weight = weight * scale;
        let not_a_share = yields
            .iter()
            .any(|&column| number(cell(column)).is_some_and(|y| y > 0.0))
            || named_otherwise(cell(name));
        match securities.iter_mut().find(|s| s.isin == cell(isin)) {
            Some(same) => same.weight += weight,
            None => securities.push(Security {
                isin: cell(isin).to_string(),
                name: cell(name).to_string(),
                weight,
                not_a_share,
            }),
        }
    }
    let total: f64 = securities.iter().map(|s| s.weight).sum();
    (!title.is_empty() && total <= MOST).then(|| Scheme {
        name: title.to_string(),
        as_of,
        securities,
    })
}

/// Every scheme table in a workbook whose share column is multiplied by `scale`
/// to give a fraction.
pub fn schemes(bytes: &[u8], scale: f64) -> Result<Vec<Scheme>, String> {
    let found: Vec<Scheme> = xlsx::sheets(bytes)?
        .iter()
        .filter_map(|(_, rows)| scheme(rows, scale))
        .collect();
    if found.is_empty() {
        return Err("No scheme's holdings could be found in the file.".into());
    }
    Ok(found)
}
