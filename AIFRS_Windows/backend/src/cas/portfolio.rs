//! The holdings kept between imports, and what each has earned.

use super::read::{Holding, Kind, Statement, Transaction, UNNAMED};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Portfolio {
    /// Last day the newest statement covers.
    pub as_of: Option<Date>,
    pub holdings: Vec<Holding>,
    /// The same for depository and for registrar statements alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub demat_as_of: Option<Date>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folio_as_of: Option<Date>,
}

/// The same transaction printed by two statements.
fn same(a: &Transaction, b: &Transaction) -> bool {
    a.date == b.date && a.kind == b.kind && a.amount == b.amount && a.units == b.units
}

/// Everything either list holds, each as many times as the list that has it
/// most: two equal instalments on one day stay two.
fn union(old: Vec<Transaction>, new: &[Transaction]) -> Vec<Transaction> {
    let mut unmatched = old;
    let mut out = new.to_vec();
    for t in new {
        if let Some(i) = unmatched.iter().position(|o| same(o, t)) {
            unmatched.swap_remove(i);
        }
    }
    out.extend(unmatched);
    out.sort_by_key(|t| t.date);
    out
}

/// Units a holding's history must have started from to end at its units.
fn opening(h: &Holding) -> f64 {
    let moved: f64 = h.transactions.iter().filter_map(|t| t.units).sum();
    let opening = h.units - moved;
    if opening.abs() < 0.01 { 0.0 } else { opening }
}

const DIFFER: &str = "A depository statement showed ";

/// Remembers what each kind of statement last showed for a fund, and says so
/// when they differ: a registrar does not count units held in demat form.
fn compare(h: &mut Holding) {
    h.checks.retain(|c| !c.starts_with(DIFFER));
    if let (Some(demat), Some(folio)) = (h.demat_units, h.folio_units)
        && (demat - folio).abs() > 0.01
    {
        h.checks.push(format!(
            "{DIFFER}{demat} units and a registrar statement {folio}; {} are counted. Check how \
             many you hold in all, because the depository statement may already include the folios.",
            h.units
        ));
    }
}

/// A newer statement replaces what statements of its own kind (registrar or
/// depository) said before. A fund that both kinds list is held once: its units
/// and value from the newer statement, its history from whichever has one.
pub fn merge(old: Portfolio, new: Statement) -> Portfolio {
    // An older statement imported later must not wind the portfolio back.
    let older = matches!((new.as_of, old.as_of), (Some(n), Some(o)) if n < o);
    let mut kept: Vec<Holding> = old.holdings;
    let mut holdings = Vec::new();
    let demat = new.source.is_demat();
    // Older than what this kind of statement has already said: it cannot bring
    // back what has since been sold.
    let same_kind = if demat {
        old.demat_as_of
    } else {
        old.folio_as_of
    };
    let superseded = matches!((new.as_of, same_kind), (Some(n), Some(o)) if n < o);
    for mut h in new.holdings {
        let units = h.units;
        if demat {
            h.demat_units = Some(units);
        } else {
            h.folio_units = Some(units);
        }
        if let Some(i) = kept.iter().position(|o| o.isin == h.isin) {
            let before = kept.swap_remove(i);
            let (seen_demat, seen_folio) = (before.demat_units, before.folio_units);
            let name = before.name.clone();
            let history = union(before.transactions.clone(), &h.transactions);
            // What the other kind of statement says about this fund is newer:
            // it stands, and only this kind's own figure is noted.
            let other = if demat { seen_folio } else { seen_demat };
            if superseded || (older && other.is_some()) {
                h = before;
            } else {
                h.typed_cost = h.typed_cost.or(before.typed_cost);
                h.cost = h
                    .cost
                    .or_else(|| (before.units == h.units).then_some(before.cost).flatten());
                if h.source.is_demat() && !before.source.is_demat() {
                    h.source = before.source;
                }
                if h.name.starts_with(UNNAMED) {
                    h.name = name;
                }
            }
            let mine = |kept: Option<f64>| {
                if superseded {
                    kept.or(Some(units))
                } else {
                    Some(units)
                }
            };
            if demat {
                (h.demat_units, h.folio_units) = (mine(seen_demat), seen_folio);
            } else {
                (h.demat_units, h.folio_units) = (seen_demat, mine(seen_folio));
            }
            h.transactions = history;
            if !h.transactions.is_empty() {
                h.opening_units = opening(&h);
            }
            compare(&mut h);
        } else if superseded {
            continue;
        }
        holdings.push(h);
    }
    // What a newer statement of a kind no longer lists has gone from that kind.
    holdings.extend(kept.into_iter().filter_map(|mut h| {
        let (mine, other) = if demat {
            (h.demat_units, h.folio_units)
        } else {
            (h.folio_units, h.demat_units)
        };
        if superseded || mine.is_none() {
            return Some(h);
        }
        // The other kind still shows some.
        h.units = other?;
        h.value = h.price.map(|price| price * h.units);
        h.cost = None;
        if demat {
            h.demat_units = None;
        } else {
            h.folio_units = None;
        }
        compare(&mut h);
        Some(h)
    }));
    holdings.sort_by(|a, b| a.name.cmp(&b.name).then(a.isin.cmp(&b.isin)));
    Portfolio {
        as_of: new.as_of.max(old.as_of),
        holdings,
        demat_as_of: old.demat_as_of.max(new.as_of.filter(|_| demat)),
        folio_as_of: old.folio_as_of.max(new.as_of.filter(|_| !demat)),
    }
}

/// Where the cost of a holding came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CostFrom {
    Statement,
    Typed,
    Transactions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gain {
    pub cost: Option<f64>,
    pub cost_from: Option<CostFrom>,
    pub gain: Option<f64>,
    /// A year's return on the money, allowing for when it went in and came out.
    pub yearly_return_pct: Option<f64>,
    /// Why there is no yearly return.
    pub why_no_yearly_return: Option<String>,
}

/// Money from the investor's side: negative when paid, positive when received.
fn flows(h: &Holding) -> Vec<(Date, f64)> {
    h.transactions
        .iter()
        .filter_map(|t| {
            let amount = t.amount?;
            match t.kind {
                Kind::DividendReinvested | Kind::Bonus => None,
                Kind::DividendPaid => Some((t.date, amount.abs())),
                Kind::Charge => Some((t.date, -amount.abs())),
                _ => Some((t.date, -amount)),
            }
        })
        .collect()
}

/// The yearly rate at which the money paid grows into the money received.
pub fn xirr(flows: &[(Date, f64)]) -> Option<f64> {
    let first = flows.iter().map(|f| f.0).min()?;
    let worth = |rate: f64| -> f64 {
        flows
            .iter()
            .map(|(day, amount)| {
                let years = f64::from((*day - first).get_days()) / 365.0;
                amount * (1.0 + rate).powf(-years)
            })
            .sum()
    };
    let (mut low, mut high) = (-0.9999, 100.0);
    let at_low = worth(low);
    if !(at_low.is_finite() && worth(high).is_finite()) || at_low * worth(high) > 0.0 {
        return None;
    }
    for _ in 0..200 {
        let middle = f64::midpoint(low, high);
        if worth(middle) * at_low > 0.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    Some(f64::midpoint(low, high))
}

/// What the units still held cost, the oldest sold first, or `None` when a
/// purchase does not say what was paid.
fn cost_of_what_is_left(h: &Holding) -> Option<f64> {
    // (units, what they cost)
    let mut lots: VecDeque<(f64, f64)> = VecDeque::new();
    let mut bought_last = false;
    for t in &h.transactions {
        let Some(units) = t.units else {
            // Stamp duty belongs to the purchase it follows.
            if t.kind == Kind::Charge
                && bought_last
                && let (Some(lot), Some(amount)) = (lots.back_mut(), t.amount)
            {
                lot.1 += amount.abs();
            }
            continue;
        };
        bought_last = units > 0.0;
        if units > 0.0 {
            let paid = if t.kind == Kind::Bonus {
                0.0
            } else {
                t.amount?.abs()
            };
            lots.push_back((units, paid));
            continue;
        }
        // A reversal takes back the latest purchase; a sale the oldest.
        let reversed = t.kind == Kind::Reversal;
        let mut left = -units;
        while left > 1e-9 {
            let lot = if reversed {
                lots.pop_back()
            } else {
                lots.pop_front()
            };
            let Some((held, paid)) = lot else { break };
            let taken = left.min(held);
            left -= taken;
            if held - taken > 1e-9 {
                let rest = (held - taken, paid * (held - taken) / held);
                if reversed {
                    lots.push_back(rest);
                } else {
                    lots.push_front(rest);
                }
            }
        }
    }
    Some(lots.iter().map(|l| l.1).sum())
}

/// Gains on a holding worth `value` on `today`.
pub fn gain(h: &Holding, value: f64, today: Date) -> Gain {
    let typed = h.typed_cost;
    let complete = !h.transactions.is_empty() && h.opening_units == 0.0 && h.checks.is_empty();
    let (cost, cost_from) = if let Some(c) = typed {
        (Some(c), Some(CostFrom::Typed))
    } else if let Some(c) = h.cost {
        (Some(c), Some(CostFrom::Statement))
    } else if complete && let Some(c) = cost_of_what_is_left(h) {
        (Some(c), Some(CostFrom::Transactions))
    } else {
        (None, None)
    };
    let (yearly, why) = if !complete {
        (
            None,
            Some("The statement does not hold the whole purchase history."),
        )
    } else {
        let mut all = flows(h);
        all.push((today, value));
        let start = all.iter().map(|f| f.0).min().unwrap_or(today);
        if (today - start).get_days() < 365 {
            (
                None,
                Some("Held for under a year, too short for a yearly figure."),
            )
        } else {
            match xirr(&all) {
                Some(rate) => (Some(rate * 100.0), None),
                None => (None, Some("The payments do not allow a yearly figure.")),
            }
        }
    };
    Gain {
        cost,
        cost_from,
        gain: cost.map(|c| value - c),
        yearly_return_pct: yearly,
        why_no_yearly_return: why.map(str::to_string),
    }
}
