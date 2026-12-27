//! How much of a portfolio's equity funds, and of its shares, is the same
//! companies.

use super::houses;
use super::sheet::{Scheme, Security as Held};
use crate::cas::read::{Security, security};
use crate::model::{LargeStock, Overlap, OverlapFund, OverlapPair, SharedStock};
use crate::num::round;
use std::collections::BTreeMap;

const SHARED_SHOWN: usize = 5;
const STOCKS_SHOWN: usize = 10;
/// An equity scheme whose shares add up to less than this was not read right.
const LEAST_EQUITY: f64 = 0.2;

/// An equity fund of the portfolio and the scheme found for it, or why none was.
pub struct Fund<'a> {
    pub name: &'a str,
    pub weight_pct: f64,
    pub scheme: Result<&'a Scheme, String>,
    pub old: bool,
    pub opened: bool,
    /// Opening a file cannot fill this fund in.
    pub no_file: bool,
}

/// A share held by itself.
pub struct Direct<'a> {
    pub symbol: &'a str,
    pub isin: Option<String>,
    pub weight_pct: f64,
}

/// Shares of Indian and foreign companies; not bonds, fund units or trusts.
fn is_share(held: &Held) -> bool {
    if held.isin.starts_with("IN") {
        security(&held.isin) == Security::Share
    } else {
        !held.not_a_share
    }
}

/// `ISIN: (name, fraction)` of a scheme's shares.
type Shares<'a> = BTreeMap<&'a str, (&'a str, f64)>;

fn shares(scheme: &Scheme) -> Option<Shares<'_>> {
    let held: Shares = scheme
        .securities
        .iter()
        .filter(|s| is_share(s))
        .map(|s| (s.isin.as_str(), (s.name.as_str(), s.weight)))
        .collect();
    (held.values().map(|h| h.1).sum::<f64>() >= LEAST_EQUITY).then_some(held)
}

/// Whether a scheme's holdings can stand for its fund.
pub fn comparable(scheme: &Scheme) -> bool {
    shares(scheme).is_some()
}

/// `None` when the portfolio has no equity fund to look into.
pub fn overlap(funds: &[Fund], direct: &[Direct], notes: Vec<String>) -> Option<Overlap> {
    if funds.is_empty() {
        return None;
    }
    let held: Vec<Result<Shares, String>> = funds
        .iter()
        .map(|f| {
            let scheme = f.scheme.as_ref().map_err(Clone::clone)?;
            shares(scheme).ok_or_else(|| {
                "The published portfolio lists too few shares to compare.".to_string()
            })
        })
        .collect();

    let described = funds
        .iter()
        .zip(&held)
        .map(|(f, h)| {
            let house = (h.is_err() && !f.no_file)
                .then(|| houses::of(f.name))
                .flatten();
            OverlapFund {
                name: f.name.to_string(),
                opened: h.is_ok() && f.opened,
                no_file: f.no_file,
                house: house.map(|x| x.name.into()),
                as_of: h
                    .as_ref()
                    .ok()
                    .and_then(|_| f.scheme.as_ref().ok().and_then(|s| s.as_of)),
                old: h.is_ok() && f.old,
                unknown_because: h.as_ref().err().cloned(),
            }
        })
        .collect();

    let mut pairs = Vec::new();
    for a in 0..funds.len() {
        for b in a + 1..funds.len() {
            let mut shared: Vec<(&str, f64)> = Vec::new();
            let both = held[a].as_ref().ok().zip(held[b].as_ref().ok());
            if let Some((first, second)) = both {
                shared.extend(first.iter().filter_map(|(isin, (name, weight))| {
                    let other = second.get(isin)?;
                    Some((*name, weight.min(other.1)))
                }));
            }
            shared.sort_by(|x, y| y.1.total_cmp(&x.1).then(x.0.cmp(y.0)));
            pairs.push(OverlapPair {
                first: funds[a].name.to_string(),
                second: funds[b].name.to_string(),
                overlap_pct: both
                    .map(|_| round(shared.iter().map(|s| s.1).sum::<f64>() * 100.0, 1)),
                largest_shared: shared
                    .iter()
                    .take(SHARED_SHOWN)
                    .map(|(name, weight)| SharedStock {
                        name: name.to_string(),
                        smaller_pct: round(weight * 100.0, 1),
                    })
                    .collect(),
            });
        }
    }

    // (name, through funds, directly), in percent of the whole portfolio.
    let mut stocks: BTreeMap<String, (String, f64, f64)> = BTreeMap::new();
    for (fund, shares) in funds.iter().zip(&held) {
        for (isin, (name, weight)) in shares.iter().flatten() {
            stocks
                .entry(isin.to_string())
                .or_insert_with(|| (name.to_string(), 0.0, 0.0))
                .1 += fund.weight_pct * weight;
        }
    }
    for share in direct {
        let key = share
            .isin
            .clone()
            .unwrap_or_else(|| share.symbol.to_string());
        stocks
            .entry(key)
            .or_insert_with(|| (share.symbol.to_string(), 0.0, 0.0))
            .2 += share.weight_pct;
    }
    let mut largest: Vec<(String, f64, f64)> = stocks.into_values().collect();
    largest.sort_by(|x, y| (y.1 + y.2).total_cmp(&(x.1 + x.2)).then(x.0.cmp(&y.0)));
    largest.truncate(STOCKS_SHOWN);

    let unknown: f64 = funds
        .iter()
        .zip(&held)
        .filter(|(_, h)| h.is_err())
        .map(|(f, _)| f.weight_pct)
        .sum();
    Some(Overlap {
        funds: described,
        pairs,
        largest_stocks: largest
            .into_iter()
            .map(|(name, through, directly)| LargeStock {
                name,
                portfolio_pct: round(through + directly, 2),
                through_funds_pct: round(through, 2),
                held_directly_pct: round(directly, 2),
            })
            .collect(),
        unknown_pct: round(unknown, 1),
        notes,
    })
}
