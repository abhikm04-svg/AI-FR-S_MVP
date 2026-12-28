//! How this app's rules fill a portfolio: equity by company size with a limit on any one
//! fund category, debt spread across categories, and gold within its share. All weights
//! here are percentages of the whole portfolio. See PLAN.md, "fund selection".

use crate::analysis::goals::{DEBT, EQUITY, GOLD};
use crate::analysis::selection::{self, DEBT_SWING_FLOOR_PCT, Size};
use crate::backtest::portfolio::{Prices, return_correlation};
use crate::model::{AssetMetrics, Mix};
use std::collections::BTreeMap;

const SLOTS: usize = 4;
const HOLDING_LIMIT: f64 = 25.0;
const SATELLITE_LIMIT: f64 = 10.0;
const SATELLITES: usize = 2;
const CATEGORY_LIMIT: f64 = 20.0;
const CREDIT_LIMIT: f64 = 10.0;
/// Debt above this is not left with one fund.
const SPREAD_DEBT_ABOVE: f64 = 10.0;
/// No debt fund takes more than this part of the debt share.
const DEBT_FUND_PART: f64 = 0.6;
const CORRELATION_LIMIT: f64 = 0.9;
/// Less than this is not worth a holding.
const SMALLEST: f64 = 0.5;
const VOLATILITY_FLOOR_PCT: f64 = 0.5;
const SIZE_NAMES: [&str; 3] = ["large", "mid", "small"];

pub struct Picked<'a> {
    pub asset: &'a AssetMetrics,
    pub weight: f64,
}

fn is_satellite(m: &AssetMetrics) -> bool {
    m.thematic || m.instrument_type == "Stocks"
}

pub fn size_of(m: &AssetMetrics) -> Size {
    // A sector or theme is of no one size.
    if m.thematic && m.instrument_type != "Stocks" {
        return selection::ANY_SIZE;
    }
    selection::size_of(
        &m.ticker,
        &m.name,
        m.instrument_type == "Stocks",
        m.category.as_deref(),
    )
}

/// The size a holding is chosen for: its largest part, the larger company on a tie.
pub fn main_size(size: Size) -> usize {
    (0..3).fold(0, |best, i| if size[i] > size[best] { i } else { best })
}

/// The category `m` counts towards, if its share of the portfolio is limited.
pub fn category(m: &AssetMetrics) -> Option<String> {
    // A theme fund that is traded is limited as a satellite instead.
    if m.thematic && m.ticker.ends_with(".NS") {
        return None;
    }
    selection::capped_category(
        &m.ticker,
        &m.name,
        m.instrument_type == "Stocks",
        m.category.as_deref(),
    )
}

fn swing(m: &AssetMetrics, floor: f64) -> f64 {
    m.vol_hist_pct.unwrap_or(m.volatility_pct).max(floor)
}

fn moves_with<'a>(
    m: &AssetMetrics,
    held: impl Iterator<Item = &'a AssetMetrics>,
    prices: &Prices,
) -> bool {
    let mut held = held;
    held.any(|other| {
        return_correlation(&prices[&m.ticker], &prices[&other.ticker])
            .is_some_and(|c| c > CORRELATION_LIMIT)
    })
}

/// Splits `amount` in proportion to `pull`, holding each part to its limit and handing
/// the excess to those still below theirs. What fits nowhere is left out.
fn share_out(amount: f64, pull: &[f64], limits: &[f64]) -> Vec<f64> {
    let mut parts = vec![0.0; pull.len()];
    let mut left = amount;
    while left > 1e-9 {
        let open: Vec<usize> = (0..pull.len())
            .filter(|&i| parts[i] < limits[i] - 1e-9)
            .collect();
        let total: f64 = open.iter().map(|&i| pull[i]).sum();
        if open.is_empty() || total <= 0.0 {
            break;
        }
        let offered = left;
        for i in open {
            let take = (offered * pull[i] / total).min(limits[i] - parts[i]);
            parts[i] += take;
            left -= take;
        }
    }
    parts
}

struct Equity<'a, 'b> {
    held: Vec<Picked<'a>>,
    used: BTreeMap<String, f64>,
    has_core: bool,
    prices: &'b Prices,
}

impl<'a> Equity<'a, '_> {
    /// The most `m` may still take.
    fn room(&self, m: &AssetMetrics) -> f64 {
        let mut room = HOLDING_LIMIT;
        if is_satellite(m) && self.has_core {
            room = SATELLITE_LIMIT;
        }
        let has: f64 = self
            .held
            .iter()
            .filter(|p| p.asset.ticker == m.ticker)
            .map(|p| p.weight)
            .sum();
        room -= has;
        if let Some(category) = category(m) {
            room = room.min(CATEGORY_LIMIT - self.used.get(&category).copied().unwrap_or(0.0));
        }
        room.max(0.0)
    }

    fn may_add(&self, m: &AssetMetrics) -> bool {
        let satellites = self.held.iter().filter(|p| is_satellite(p.asset)).count();
        self.held.iter().all(|p| p.asset.ticker != m.ticker)
            && !(is_satellite(m) && self.has_core && satellites >= SATELLITES)
            && self.room(m) >= SMALLEST
    }

    fn add(&mut self, asset: &'a AssetMetrics, weight: f64) {
        if let Some(category) = category(asset) {
            *self.used.entry(category).or_default() += weight;
        }
        match self
            .held
            .iter_mut()
            .find(|p| p.asset.ticker == asset.ticker)
        {
            Some(p) => p.weight += weight,
            None => self.held.push(Picked { asset, weight }),
        }
    }

    /// Up to `count` new holdings from `candidates`, best first; near-copies of what is
    /// held are taken only when nothing distinct is left.
    fn choose(&self, candidates: &[&'a AssetMetrics], count: usize) -> Vec<&'a AssetMetrics> {
        let mut chosen: Vec<&AssetMetrics> = Vec::new();
        let mut categories: Vec<String> = Vec::new();
        let mut satellites = self.held.iter().filter(|p| is_satellite(p.asset)).count();
        for distinct in [true, false] {
            for &m in candidates {
                let own = category(m);
                if chosen.len() >= count
                    || !self.may_add(m)
                    || chosen.iter().any(|c| c.ticker == m.ticker)
                    || (is_satellite(m) && self.has_core && satellites >= SATELLITES)
                    || own.as_ref().is_some_and(|c| categories.contains(c))
                    || (distinct
                        && moves_with(
                            m,
                            self.held
                                .iter()
                                .map(|p| p.asset)
                                .chain(chosen.iter().copied()),
                            self.prices,
                        ))
                {
                    continue;
                }
                satellites += usize::from(is_satellite(m));
                categories.extend(own);
                chosen.push(m);
            }
        }
        chosen
    }

    /// Where `chosen` cannot hold `needed` and no holding is left to add, swaps the
    /// lowest-ranked limited ones for later candidates that may hold more.
    fn make_room(
        &self,
        chosen: &mut [&'a AssetMetrics],
        candidates: &[&'a AssetMetrics],
        needed: f64,
    ) {
        while chosen.iter().map(|m| self.room(m)).sum::<f64>() < needed - 1e-9 {
            let swap = (0..chosen.len()).rev().find_map(|i| {
                let room = self.room(chosen[i]);
                let fits = |m: &&&AssetMetrics| {
                    let own = category(m);
                    self.room(m) > room
                        && self.may_add(m)
                        && chosen.iter().all(|c| c.ticker != m.ticker)
                        && (own.is_none()
                            || chosen
                                .iter()
                                .enumerate()
                                .all(|(j, c)| j == i || category(c) != own))
                };
                let distinct = |m: &&&AssetMetrics| {
                    let others = self.held.iter().map(|p| p.asset);
                    let kept = chosen.iter().enumerate().filter(|(j, _)| *j != i);
                    !moves_with(m, others.chain(kept.map(|(_, c)| *c)), self.prices)
                };
                candidates
                    .iter()
                    .filter(fits)
                    .find(distinct)
                    .or_else(|| candidates.iter().find(fits))
                    .map(|&m| (i, m))
            });
            let Some((i, m)) = swap else {
                break;
            };
            chosen[i] = m;
        }
    }
}

fn equity<'a>(
    candidates: &[&'a AssetMetrics],
    prices: &Prices,
    share: f64,
    split: Size,
    notes: &mut Vec<String>,
) -> Vec<Picked<'a>> {
    let mut state = Equity {
        held: Vec::new(),
        used: BTreeMap::new(),
        has_core: candidates.iter().any(|m| !is_satellite(m)),
        prices,
    };
    let mut need = split.map(|part| part * share);
    let of_size: Vec<Vec<&AssetMetrics>> = (0..3)
        .map(|size| {
            candidates
                .iter()
                .copied()
                .filter(|m| main_size(size_of(m)) == size)
                .collect()
        })
        .collect();

    for size in 0..3 {
        let placed: f64 = state.held.iter().map(|p| p.weight).sum();
        let wanted = need[size].min(share - placed);
        if wanted < SMALLEST || of_size[size].is_empty() {
            continue;
        }
        // A holding is kept back for each smaller size still to be filled.
        let kept = (size + 1..3)
            .filter(|&s| need[s] >= SMALLEST && !of_size[s].is_empty())
            .count();
        let free = SLOTS.saturating_sub(state.held.len() + kept);
        let count = ((wanted / HOLDING_LIMIT).ceil() as usize).min(free);
        let mut chosen = state.choose(&of_size[size], count);
        // Limits may leave room for more holdings than the amount alone suggests.
        while chosen.len() < free.min(of_size[size].len())
            && chosen.iter().map(|m| state.room(m)).sum::<f64>() < wanted
        {
            let more = state.choose(&of_size[size], chosen.len() + 1);
            if more.len() == chosen.len() {
                break;
            }
            chosen = more;
        }
        // What the smaller sizes, a holding each, cannot take will fall to this one.
        let smaller: f64 = (size + 1..3)
            .filter(|&s| need[s] >= SMALLEST)
            .filter_map(|s| of_size[s].iter().map(|m| state.room(m)).reduce(f64::max))
            .sum();
        let left_over = share - placed - smaller;
        state.make_room(&mut chosen, &of_size[size], wanted.max(left_over));
        let wanted = wanted.max(left_over.min(chosen.iter().map(|m| state.room(m)).sum()));
        let pull: Vec<f64> = chosen
            .iter()
            .map(|m| 1.0 / swing(m, VOLATILITY_FLOOR_PCT))
            .collect();
        let limits: Vec<f64> = chosen.iter().map(|m| state.room(m)).collect();
        for (m, weight) in chosen.iter().zip(share_out(wanted, &pull, &limits)) {
            let weight = weight.min(state.room(m));
            state.add(m, weight);
            for (left, part) in need.iter_mut().zip(size_of(m)) {
                *left = (*left - weight * part).max(0.0);
            }
        }
    }
    for size in [2, 1] {
        if split[size] > 0.0 && of_size[size].is_empty() {
            notes.push(format!(
                "No {}-company holding passed, so that share went to larger companies.",
                SIZE_NAMES[size]
            ));
        }
    }

    // What is still unplaced goes to larger companies first.
    let mut left = share - state.held.iter().map(|p| p.weight).sum::<f64>();
    let by_size: Vec<&AssetMetrics> = of_size.iter().flatten().copied().collect();
    let held_by_size: Vec<&AssetMetrics> = by_size
        .iter()
        .copied()
        .filter(|m| state.held.iter().any(|p| p.asset.ticker == m.ticker))
        .collect();
    for m in held_by_size {
        let take = left.min(state.room(m));
        if take > 1e-9 {
            state.add(m, take);
            left -= take;
        }
    }
    while left >= SMALLEST && state.held.len() < SLOTS {
        let Some(&m) = state.choose(&by_size, 1).first() else {
            break;
        };
        let take = left.min(state.room(m));
        state.add(m, take);
        left -= take;
    }
    if left > 1e-9 {
        // Nothing may take it within the limits, so the largest companies do.
        let first = by_size
            .iter()
            .find(|m| state.held.iter().any(|p| p.asset.ticker == m.ticker))
            .or_else(|| by_size.first());
        if let Some(&m) = first {
            state.add(m, left);
            if left >= SMALLEST {
                notes.push(format!(
                    "Too few eligible equity holdings to keep every limit: {} takes {:.0}% more than the limits allow.",
                    m.name, left
                ));
            }
        }
    }
    for size in [2, 1] {
        let got: f64 = state
            .held
            .iter()
            .map(|p| p.weight * size_of(p.asset)[size])
            .sum();
        if !of_size[size].is_empty() && got < split[size] * share - 1.0 {
            notes.push(format!(
                "The {}-company share aimed at, {:.0}% of the portfolio, could not be met within the limits: {:.0}% is held.",
                SIZE_NAMES[size],
                split[size] * share,
                got
            ));
        }
    }
    state.held
}

fn is_credit(m: &AssetMetrics) -> bool {
    selection::is_credit_risk(&m.name, m.category.as_deref())
}

/// The kind of debt fund; a traded one is known by its symbol, in AMFI's words.
pub fn debt_category(m: &AssetMetrics) -> String {
    if let Some(own) = m.category.as_deref() {
        let own = own.to_lowercase();
        return own
            .rsplit(" - ")
            .next()
            .unwrap_or_default()
            .trim()
            .to_string();
    }
    let symbol = m.ticker.to_uppercase();
    let has = |word: &str| symbol.contains(word);
    if has("LIQUID") {
        "liquid fund"
    } else if has("OVERNIGHT") || has("1D") {
        "overnight fund"
    } else if has("GILT") || has("GSEC") || has("SDL") {
        "gilt fund"
    } else {
        "other debt"
    }
    .into()
}

fn debt<'a>(
    candidates: &[&'a AssetMetrics],
    share: f64,
    notes: &mut Vec<String>,
) -> Vec<Picked<'a>> {
    let spread = share > SPREAD_DEBT_ABOVE;
    let limit = |m: &AssetMetrics| {
        let most = if spread {
            (DEBT_FUND_PART * share).min(HOLDING_LIMIT)
        } else {
            HOLDING_LIMIT
        };
        if is_credit(m) {
            most.min(CREDIT_LIMIT)
        } else {
            most
        }
    };
    // Credit risk is never chosen first, so it is never the only debt fund.
    let safe: Vec<&AssetMetrics> = candidates
        .iter()
        .copied()
        .filter(|m| !is_credit(m))
        .collect();
    let risky = candidates.iter().copied().filter(|m| is_credit(m)).take(1);
    // With nothing else, it is not held at all.
    if safe.is_empty() {
        return Vec::new();
    }
    let in_order: Vec<&AssetMetrics> = safe.iter().copied().chain(risky).collect();

    let wanted = if spread {
        ((share / limit_of_spread(share)).ceil() as usize).clamp(2, SLOTS)
    } else {
        1
    };
    let mut chosen: Vec<&AssetMetrics> = Vec::new();
    let mut categories: Vec<String> = Vec::new();
    for &m in &in_order {
        let room: f64 = chosen.iter().map(|c| limit(c)).sum();
        if (chosen.len() >= wanted && room >= share - 1e-9)
            || chosen.len() >= SLOTS
            || categories.contains(&debt_category(m))
        {
            continue;
        }
        categories.push(debt_category(m));
        chosen.push(m);
    }
    let pull: Vec<f64> = chosen
        .iter()
        .map(|m| 1.0 / swing(m, DEBT_SWING_FLOOR_PCT))
        .collect();
    let limits: Vec<f64> = chosen.iter().map(|m| limit(m)).collect();
    let mut parts = share_out(share, &pull, &limits);
    let left = share - parts.iter().sum::<f64>();
    if left > 1e-9 {
        // The calmest that is not credit risk takes more; no other rule bends.
        let calmest = (0..chosen.len()).min_by(|&a, &b| {
            (is_credit(chosen[a]), swing(chosen[a], 0.0))
                .partial_cmp(&(is_credit(chosen[b]), swing(chosen[b], 0.0)))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if let Some(i) = calmest {
            parts[i] += left;
            notes.push(format!(
                "Too few eligible debt funds to spread the debt share: {} takes more than its limit.",
                chosen[i].name
            ));
        }
    }
    chosen
        .into_iter()
        .zip(parts)
        .map(|(asset, weight)| Picked { asset, weight })
        .collect()
}

/// The most any one debt fund takes when the share is spread.
fn limit_of_spread(share: f64) -> f64 {
    (DEBT_FUND_PART * share).min(HOLDING_LIMIT)
}

fn gold<'a>(candidates: &[&'a AssetMetrics], share: f64) -> Vec<Picked<'a>> {
    let count = ((share / HOLDING_LIMIT).ceil() as usize)
        .clamp(1, SLOTS)
        .min(candidates.len());
    let chosen = &candidates[..count];
    let pull: Vec<f64> = chosen
        .iter()
        .map(|m| 1.0 / swing(m, VOLATILITY_FLOOR_PCT))
        .collect();
    let limit = HOLDING_LIMIT.max(share / count as f64);
    let parts = share_out(share, &pull, &vec![limit; count]);
    chosen
        .iter()
        .zip(parts)
        .map(|(&asset, weight)| Picked { asset, weight })
        .collect()
}

/// Fills the target mix. `eligible` is best first; classes with nothing to hold are
/// left to the caller to report.
pub fn fill<'a>(
    eligible: &'a [AssetMetrics],
    prices: &Prices,
    target_mix: &Mix,
    split: Size,
) -> (Vec<Picked<'a>>, Vec<String>) {
    let mut notes = Vec::new();
    let mut held = Vec::new();
    for class in [EQUITY, DEBT, GOLD] {
        let share = target_mix.get(class).copied().unwrap_or(0.0);
        let candidates: Vec<&AssetMetrics> = eligible
            .iter()
            .filter(|m| m.asset_class == class && prices.contains_key(&m.ticker))
            .collect();
        if share <= 0.0 || candidates.is_empty() {
            continue;
        }
        held.extend(match class {
            EQUITY => equity(&candidates, prices, share, split, &mut notes),
            DEBT => debt(&candidates, share, &mut notes),
            _ => gold(&candidates, share),
        });
    }
    (held, notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::Series;
    use jiff::civil::date;

    fn asset(ticker: &str, class: &str, category: &str, swing: f64) -> AssetMetrics {
        serde_json::from_value(serde_json::json!({
            "ticker": ticker, "name": ticker, "instrument_type": "Mutual Funds/ETFs",
            "asset_class": class, "category": category, "volatility_pct": swing,
            "sharpe_ratio": 1.0, "return_1y_pct": 10.0, "last_price_inr": 10.0, "trend": "Bullish"
        }))
        .unwrap()
    }

    /// Prices with nothing in common, so that nothing is a near-copy.
    fn unrelated(assets: &[AssetMetrics]) -> Prices {
        assets
            .iter()
            .map(|a| {
                (
                    a.ticker.clone(),
                    Series::from_points(vec![(date(2026, 1, 1), 10.0)]),
                )
            })
            .collect()
    }

    fn weights(held: &[Picked]) -> BTreeMap<String, f64> {
        held.iter()
            .map(|p| (p.asset.ticker.clone(), (p.weight * 100.0).round() / 100.0))
            .collect()
    }

    fn built(
        assets: &[AssetMetrics],
        mix: &[(&str, f64)],
        split: Size,
    ) -> (BTreeMap<String, f64>, String) {
        let mix: Mix = mix.iter().map(|(c, w)| ((*c).to_string(), *w)).collect();
        let (held, notes) = fill(assets, &unrelated(assets), &mix, split);
        let total: f64 = held.iter().map(|p| p.weight).sum();
        let wanted: f64 = mix.values().sum();
        assert!(
            (total - wanted).abs() < 1e-6,
            "{total} of {wanted}: {notes:?}"
        );
        (weights(&held), notes.join(" "))
    }

    const INDEX: &str = "Other Scheme - Index Funds";
    const MID_CAP: &str = "Equity Scheme - Mid Cap Fund";
    const SMALL_CAP: &str = "Equity Scheme - Small Cap Fund";
    const LARGE_CAP: &str = "Equity Scheme - Large Cap Fund";

    fn equity_funds() -> Vec<AssetMetrics> {
        vec![
            asset("Nifty 50 index", "equity", INDEX, 14.0),
            asset("Nifty Next 50 index", "equity", INDEX, 16.0),
            asset("Big fund", "equity", LARGE_CAP, 15.0),
            asset("Mid fund", "equity", MID_CAP, 18.0),
            asset("Small fund", "equity", SMALL_CAP, 20.0),
        ]
    }

    #[test]
    fn equity_is_split_by_company_size() {
        let (held, notes) = built(&equity_funds(), &[("equity", 75.0)], [0.60, 0.25, 0.15]);
        assert_eq!(held["Mid fund"], 18.75);
        assert_eq!(held["Small fund"], 11.25);
        let large: f64 = held["Nifty 50 index"] + held["Nifty Next 50 index"];
        assert!((large - 45.0).abs() < 0.02, "{held:?}");
        assert!(held.values().all(|w| *w <= 25.0), "{held:?}");
        assert!(notes.is_empty(), "{notes}");
    }

    #[test]
    fn no_category_passes_a_fifth_and_the_excess_goes_up_a_size() {
        let (held, _) = built(&equity_funds(), &[("equity", 85.0)], [0.50, 0.25, 0.25]);
        assert_eq!(held["Mid fund"], 20.0);
        assert_eq!(held["Small fund"], 20.0);
        assert_eq!(held["Nifty 50 index"] + held["Nifty Next 50 index"], 45.0);
    }

    #[test]
    fn a_missing_size_goes_to_larger_companies_and_is_said() {
        let funds = &equity_funds()[..4];
        let (held, notes) = built(funds, &[("equity", 75.0)], [0.60, 0.25, 0.15]);
        assert!(!held.contains_key("Small fund"));
        assert!(notes.contains("No small-company holding passed"), "{notes}");
    }

    #[test]
    fn what_is_passed_on_never_takes_a_holding_past_its_own_limit() {
        // No mid or small index or fund: their share goes up, to holdings already there.
        let share = |name: &str| {
            let mut stock = asset(name, "equity", "Large Cap", 25.0);
            stock.instrument_type = "Stocks".into();
            stock
        };
        let funds = [
            share("Share A"),
            share("Share B"),
            asset("Nifty 50 index", "equity", INDEX, 14.0),
            asset("Big fund", "equity", LARGE_CAP, 15.0),
        ];
        let (held, notes) = built(&funds, &[("equity", 60.0)], [0.70, 0.20, 0.10]);
        assert!(
            held["Share A"] <= 10.0 && held["Share B"] <= 10.0,
            "{held:?}"
        );
        assert!(held["Big fund"] <= 20.0, "{held:?}");
        assert!(held["Nifty 50 index"] <= 25.0, "{held:?}");
        assert!(!notes.contains("more than the limits allow"), "{notes}");
    }

    #[test]
    fn shares_and_limited_funds_ranked_first_do_not_crowd_out_what_keeps_the_limits() {
        let share = |name: &str| {
            let mut stock = asset(name, "equity", "Large Cap", 25.0);
            stock.instrument_type = "Stocks".into();
            stock
        };
        let flexi = |name: &str| {
            let category = format!("Equity Scheme - {name} Fund");
            asset(name, "equity", &category, 15.0)
        };
        let cases = [
            (vec![share("SA"), share("SB")], 75.0, [0.60, 0.25, 0.15]),
            (vec![share("SA"), share("SB")], 85.0, [0.50, 0.25, 0.25]),
            (vec![share("SA")], 85.0, [0.50, 0.25, 0.25]),
            (
                vec![flexi("Flexi Cap"), flexi("Value")],
                85.0,
                [0.50, 0.25, 0.25],
            ),
            (vec![share("SA"), share("SB")], 60.0, [0.70, 0.20, 0.10]),
            (vec![share("SA"), share("SB")], 90.0, [0.50, 0.25, 0.25]),
        ];
        for (first, equity_share, split) in cases {
            let mut funds = first;
            funds.extend(equity_funds());
            let (held, notes) = built(&funds, &[("equity", equity_share)], split);
            assert!(
                !notes.contains("Too few"),
                "{equity_share} {held:?} {notes}"
            );
            for (name, weight) in &held {
                let most = match name.as_str() {
                    "SA" | "SB" => 10.0,
                    "Nifty 50 index" | "Nifty Next 50 index" => 25.0,
                    _ => 20.0,
                };
                assert!(*weight <= most + 0.01, "{equity_share} {name} {held:?}");
            }
            let large: f64 = held
                .iter()
                .filter(|(name, _)| !name.starts_with("Mid") && !name.starts_with("Small"))
                .map(|(_, w)| w)
                .sum();
            assert!(
                large >= split[0] * equity_share - 0.1,
                "{equity_share} {held:?}"
            );
        }
    }

    #[test]
    fn the_split_differs_between_goals_when_shares_are_ranked_first() {
        let share = |name: &str, size: &str| {
            let mut stock = asset(name, "equity", size, 25.0);
            stock.instrument_type = "Stocks".into();
            stock
        };
        let mut funds = vec![
            share("Large share", "Large Cap"),
            share("Mid share", "Mid Cap"),
            share("Small share", "Small Cap"),
        ];
        funds.extend(equity_funds());
        let by_size = |split: Size| {
            let mix: Mix = [("equity".to_string(), 75.0)].into();
            let (held, notes) = fill(&funds, &unrelated(&funds), &mix, split);
            let got: [f64; 3] = std::array::from_fn(|size| {
                held.iter().map(|p| p.weight * size_of(p.asset)[size]).sum()
            });
            assert!(!notes.join(" ").contains("Too few"), "{notes:?}");
            (got, weights(&held))
        };
        // Retirement in 25 years and wealth over 10, at Moderate.
        let near =
            |got: [f64; 3], want: [f64; 3]| got.iter().zip(want).all(|(g, w)| (g - w).abs() <= 2.5);
        let (long, held_long) = by_size([0.60, 0.25, 0.15]);
        let (ten, held_ten) = by_size([0.70, 0.20, 0.10]);
        assert!(near(long, [45.0, 18.75, 11.25]), "{long:?} {held_long:?}");
        assert!(near(ten, [52.5, 15.0, 7.5]), "{ten:?} {held_ten:?}");
        assert_ne!(held_long, held_ten);
    }

    #[test]
    fn a_split_that_only_shares_could_fill_is_said_not_to_be_met() {
        let mut mid = asset("Mid share", "equity", "Mid Cap", 25.0);
        mid.instrument_type = "Stocks".into();
        let mut funds = equity_funds();
        funds.retain(|m| m.name != "Mid fund");
        funds.push(mid);
        let (held, notes) = built(&funds, &[("equity", 75.0)], [0.60, 0.25, 0.15]);
        assert_eq!(held["Mid share"], 10.0);
        assert!(
            notes.contains("mid-company share aimed at, 19% of the portfolio, could not be met"),
            "{notes}"
        );
    }

    #[test]
    fn what_no_limit_allows_is_taken_by_the_largest_and_said() {
        let funds = [asset("Mid fund", "equity", MID_CAP, 18.0)];
        let (held, notes) = built(&funds, &[("equity", 75.0)], [0.60, 0.25, 0.15]);
        assert_eq!(held["Mid fund"], 75.0);
        assert!(notes.contains("more than the limits allow"), "{notes}");
    }

    #[test]
    fn single_stocks_and_themes_are_held_small_and_at_most_two() {
        let mut funds = equity_funds();
        funds.truncate(2);
        for name in ["Theme A", "Theme B", "Theme C"] {
            let mut theme = asset(name, "equity", "Equity Scheme - Sectoral/ Thematic", 22.0);
            theme.thematic = true;
            funds.insert(0, theme);
        }
        let (held, _) = built(&funds, &[("equity", 60.0)], selection::LARGE);
        let themes: Vec<f64> = held
            .iter()
            .filter(|(k, _)| k.starts_with("Theme"))
            .map(|(_, w)| *w)
            .collect();
        assert!(
            themes.len() <= 2 && themes.iter().all(|w| *w <= 10.0),
            "{held:?}"
        );
    }

    const LIQUID: &str = "Debt Scheme - Liquid Fund";
    const GILT: &str = "Debt Scheme - Gilt Fund";
    const CREDIT: &str = "Debt Scheme - Credit Risk Fund";

    #[test]
    fn debt_does_not_rest_on_one_fund() {
        let funds = [
            asset("Liquid A", "debt", LIQUID, 0.2),
            asset("Liquid B", "debt", LIQUID, 0.2),
            asset("Gilt", "debt", GILT, 4.0),
        ];
        let (held, notes) = built(&funds, &[("debt", 15.0)], selection::LARGE);
        assert_eq!(held.len(), 2, "{held:?}");
        assert!(!held.contains_key("Liquid B"));
        // The floor keeps a liquid fund from taking the whole share; 60% is the most.
        assert_eq!((held["Liquid A"], held["Gilt"]), (9.0, 6.0));
        assert!(notes.is_empty(), "{notes}");
        let (one, _) = built(&funds, &[("debt", 10.0)], selection::LARGE);
        assert_eq!(one.len(), 1);
    }

    #[test]
    fn credit_risk_is_a_tenth_at_most_and_never_alone() {
        let funds = [
            asset("Credit", "debt", CREDIT, 2.0),
            asset("Liquid", "debt", LIQUID, 0.2),
            asset("Gilt", "debt", GILT, 4.0),
        ];
        let (held, _) = built(&funds, &[("debt", 80.0)], selection::LARGE);
        assert!(held["Credit"] <= 10.0, "{held:?}");
        assert!(held.len() == 3, "{held:?}");
    }

    #[test]
    fn credit_risk_is_never_the_only_debt_fund() {
        let funds = [asset("Credit", "debt", CREDIT, 2.0)];
        let mix: Mix = [("debt".to_string(), 40.0)].into();
        let (held, _) = fill(&funds, &unrelated(&funds), &mix, selection::LARGE);
        assert!(held.is_empty());
    }

    #[test]
    fn traded_debt_funds_of_one_kind_are_one_category() {
        let mut funds = vec![
            asset("LIQUIDBEES.NS", "debt", "", 0.2),
            asset("LIQUIDCASE.NS", "debt", "", 0.2),
            asset("Gilt", "debt", GILT, 4.0),
        ];
        funds[0].category = None;
        funds[1].category = None;
        let (held, _) = built(&funds, &[("debt", 15.0)], selection::LARGE);
        assert!(
            held.contains_key("Gilt") && !held.contains_key("LIQUIDCASE.NS"),
            "{held:?}"
        );
    }

    #[test]
    fn two_funds_on_one_index_are_not_both_held() {
        let funds = [
            asset("Nifty A", "equity", INDEX, 14.0),
            asset("Nifty B", "equity", INDEX, 14.0),
            asset("Nifty Next 50 index", "equity", INDEX, 16.0),
            asset("Mid fund", "equity", MID_CAP, 18.0),
        ];
        let series = |step: usize| {
            Series::from_points(
                std::iter::successors(Some(date(2025, 1, 1)), |d| d.tomorrow().ok())
                    .take(200)
                    .enumerate()
                    .map(|(i, day)| (day, 100.0 + ((i * step) % 17) as f64))
                    .collect(),
            )
        };
        let prices: Prices = [
            ("Nifty A", 3),
            ("Nifty B", 3),
            ("Nifty Next 50 index", 5),
            ("Mid fund", 7),
        ]
        .into_iter()
        .map(|(name, step)| (name.to_string(), series(step)))
        .collect();
        let mix: Mix = [("equity".to_string(), 60.0)].into();
        let (held, _) = fill(&funds, &prices, &mix, [0.8, 0.2, 0.0]);
        let held = weights(&held);
        assert!(!held.contains_key("Nifty B"), "{held:?}");
        assert!(held.contains_key("Nifty Next 50 index"), "{held:?}");
    }

    #[test]
    fn too_few_debt_funds_give_the_calmest_more_and_say_so() {
        let funds = [asset("Liquid", "debt", LIQUID, 0.2)];
        let (held, notes) = built(&funds, &[("debt", 60.0)], selection::LARGE);
        assert_eq!(held["Liquid"], 60.0);
        assert!(
            notes.contains("Liquid takes more than its limit"),
            "{notes}"
        );
    }

    #[test]
    fn gold_keeps_to_its_share() {
        let funds = [
            asset("Gold A", "gold", "", 15.0),
            asset("Gold B", "gold", "", 15.0),
        ];
        let (held, _) = built(&funds, &[("gold", 10.0)], selection::LARGE);
        assert_eq!(held, BTreeMap::from([("Gold A".to_string(), 10.0)]));
    }
}
