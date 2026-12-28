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

/// The large-company index a fund or ETF follows: Next 50, or one of those that move as
/// the Nifty 50 does. Prices alone do not show it: two ETFs on one index trade apart.
fn large_index(m: &AssetMetrics) -> Option<bool> {
    let traded = m.ticker.ends_with(".NS");
    let indexed = traded
        || m.category
            .as_deref()
            .is_some_and(|c| c.to_lowercase().contains("index"));
    if is_satellite(m) || !indexed || category(m).is_some() {
        return None;
    }
    let text = if traded { &m.ticker } else { &m.name }.to_lowercase();
    Some(
        ["next 50", "next50", "nxt50", "nn50", "junior"]
            .iter()
            .any(|next| text.contains(next)),
    )
}

/// Whether holding both would be much the same as holding one.
fn near_copies(a: &AssetMetrics, b: &AssetMetrics, prices: &Prices) -> bool {
    large_index(a).is_some_and(|index| large_index(b) == Some(index))
        || return_correlation(&prices[&a.ticker], &prices[&b.ticker])
            .is_some_and(|c| c > CORRELATION_LIMIT)
}

/// Excess in a smaller size costs more than in a larger one, so that what does not fit
/// goes up in size.
const SIZE_COST: [f64; 3] = [1.0, 1.25, 1.5];
/// A set this near the split, in points so weighed, meets it.
const MET: f64 = 1.0;
/// Candidates of one kind that are tried; more cannot change which sets are possible.
const OF_A_KIND: usize = 2;

/// One set of equity holdings and its weights.
struct Set {
    members: Vec<usize>,
    weights: Vec<f64>,
    /// What the limits leave no room for.
    left: f64,
    /// How far it is from the size split.
    off: f64,
}

struct Search<'a, 'b> {
    candidates: Vec<&'a AssetMetrics>,
    sizes: Vec<Size>,
    limits: Vec<f64>,
    prices: &'b Prices,
    share: f64,
    split: Size,
    has_core: bool,
}

impl Search<'_, '_> {
    fn off(&self, members: &[usize], weights: &[f64]) -> f64 {
        (0..3)
            .map(|size| {
                let got: f64 = members
                    .iter()
                    .zip(weights)
                    .map(|(&i, w)| w * self.sizes[i][size])
                    .sum();
                SIZE_COST[size] * (got - self.split[size] * self.share).abs()
            })
            .sum()
    }

    /// Weights for `members`: by inverse swing, then moved between holdings for as long
    /// as that brings them nearer the split.
    fn weigh(&self, members: &[usize]) -> Set {
        let limits: Vec<f64> = members.iter().map(|&i| self.limits[i]).collect();
        let pull: Vec<f64> = members
            .iter()
            .map(|&i| 1.0 / swing(self.candidates[i], VOLATILITY_FLOOR_PCT))
            .collect();
        let total = self.share.min(limits.iter().sum());
        let mut weights = share_out(total, &pull, &limits);
        let mut off = self.off(members, &weights);
        for step in [8.0, 4.0, 2.0, 1.0, 0.5, 0.25, 0.05, 0.01, 0.001] {
            let mut moved = true;
            while moved {
                moved = false;
                for from in 0..members.len() {
                    for to in 0..members.len() {
                        let d =
                            f64::min(step, weights[from] - SMALLEST).min(limits[to] - weights[to]);
                        if from == to || d <= 1e-9 {
                            continue;
                        }
                        weights[from] -= d;
                        weights[to] += d;
                        let now = self.off(members, &weights);
                        if now < off - 1e-9 {
                            (off, moved) = (now, true);
                        } else {
                            weights[from] += d;
                            weights[to] -= d;
                        }
                    }
                }
            }
        }
        Set {
            members: members.to_vec(),
            weights,
            left: self.share - total,
            off,
        }
    }

    fn may_join(&self, members: &[usize], i: usize, distinct: bool) -> bool {
        let m = self.candidates[i];
        let own = category(m);
        let satellites = members
            .iter()
            .filter(|&&j| is_satellite(self.candidates[j]))
            .count();
        !(is_satellite(m) && self.has_core && satellites >= SATELLITES)
            && members.iter().all(|&j| {
                let other = self.candidates[j];
                (own.is_none() || category(other) != own)
                    && !(distinct && near_copies(m, other, self.prices))
            })
    }

    /// Visits sets in the order of their ranks; true once one keeps every limit and
    /// meets the split, which is then the best-ranked that does.
    fn visit(&self, members: &mut Vec<usize>, distinct: bool, best: &mut Option<Set>) -> bool {
        let next = members.last().map_or(0, |&i| i + 1);
        for i in next..self.candidates.len() {
            if !self.may_join(members, i, distinct) {
                continue;
            }
            members.push(i);
            let set = self.weigh(members);
            let met = set.left < SMALLEST && set.off <= MET;
            let better = best.as_ref().is_none_or(|b| {
                set.left < b.left - 1e-9 || (set.left < b.left + 1e-9 && set.off < b.off - 1e-9)
            });
            if met || better {
                *best = Some(set);
            }
            if met || (members.len() < SLOTS && self.visit(members, distinct, best)) {
                members.pop();
                return true;
            }
            members.pop();
        }
        false
    }

    fn best(&self) -> Option<Set> {
        let mut best = None;
        self.visit(&mut Vec::new(), true, &mut best);
        // Near-copies are taken only where the limits need them.
        if best.as_ref().is_none_or(|b| b.left >= SMALLEST) {
            let mut any = None;
            self.visit(&mut Vec::new(), false, &mut any);
            if best
                .as_ref()
                .is_none_or(|b| any.as_ref().is_some_and(|a| a.left < b.left - 1e-9))
            {
                best = any;
            }
        }
        best
    }
}

fn equity<'a>(
    candidates: &[&'a AssetMetrics],
    prices: &Prices,
    share: f64,
    split: Size,
    notes: &mut Vec<String>,
) -> Vec<Picked<'a>> {
    let has_core = candidates.iter().any(|m| !is_satellite(m));
    let limit = |m: &AssetMetrics| {
        if is_satellite(m) && has_core {
            SATELLITE_LIMIT
        } else if category(m).is_some() {
            CATEGORY_LIMIT
        } else {
            HOLDING_LIMIT
        }
    };
    let mut kinds: BTreeMap<(usize, Option<String>, Option<bool>, bool), usize> = BTreeMap::new();
    let tried: Vec<&AssetMetrics> = candidates
        .iter()
        .copied()
        .filter(|m| {
            let kind = (
                main_size(size_of(m)),
                category(m),
                large_index(m),
                is_satellite(m),
            );
            let count = kinds.entry(kind).or_default();
            *count += 1;
            *count <= OF_A_KIND
        })
        .collect();
    let search = Search {
        sizes: tried.iter().map(|m| size_of(m)).collect(),
        limits: tried.iter().map(|m| limit(m)).collect(),
        candidates: tried,
        prices,
        share,
        split,
        has_core,
    };
    let Some(set) = search.best() else {
        return Vec::new();
    };
    let mut held: Vec<Picked> = set
        .members
        .iter()
        .zip(&set.weights)
        .map(|(&i, &weight)| Picked {
            asset: search.candidates[i],
            weight,
        })
        .collect();

    for size in [2, 1] {
        let passed = candidates.iter().any(|m| main_size(size_of(m)) == size);
        let got: f64 = held.iter().map(|p| p.weight * size_of(p.asset)[size]).sum();
        if split[size] <= 0.0 {
            continue;
        }
        if !passed {
            notes.push(format!(
                "No {}-company holding passed, so that share went to larger companies.",
                SIZE_NAMES[size]
            ));
        } else if got < split[size] * share - 1.0 {
            notes.push(format!(
                "The {}-company share aimed at, {:.0}% of the portfolio, could not be met within the limits: {:.0}% is held.",
                SIZE_NAMES[size],
                split[size] * share,
                got
            ));
        }
    }

    if set.left > 1e-9 {
        // Nothing may take it within the limits: an index fund does, then another fund,
        // and a single company only when nothing else is held.
        let largest = held
            .iter_mut()
            .min_by_key(|p| {
                (
                    is_satellite(p.asset),
                    large_index(p.asset).is_none(),
                    main_size(size_of(p.asset)),
                )
            })
            .expect("a set has a member");
        largest.weight += set.left;
        if set.left >= SMALLEST {
            notes.push(format!(
                "Too few eligible equity holdings to keep every limit: {} takes {:.0}% more than the limits allow.",
                largest.asset.name, set.left
            ));
        }
    }
    held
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
    fn two_traded_funds_on_one_index_are_not_both_held_however_they_trade() {
        let funds = [
            asset("NIFTY1.NS", "equity", "", 14.0),
            asset("SBINIFTY50.NS", "equity", "", 14.0),
            asset("Nifty Next 50 Index", "equity", INDEX, 16.0),
            asset("Mid fund", "equity", MID_CAP, 18.0),
        ];
        let (held, _) = built(&funds, &[("equity", 60.0)], [0.80, 0.20, 0.0]);
        assert!(held.contains_key("NIFTY1.NS"), "{held:?}");
        assert!(!held.contains_key("SBINIFTY50.NS"), "{held:?}");
        assert!(held.contains_key("Nifty Next 50 Index"), "{held:?}");
    }

    #[test]
    fn what_does_not_fit_a_size_goes_up_in_size() {
        let mut funds = equity_funds();
        funds.insert(
            0,
            asset("Flexi", "equity", "Equity Scheme - Flexi Cap Fund", 15.0),
        );
        let (held, notes) = built(&funds, &[("equity", 75.0)], [0.60, 0.25, 0.15]);
        let got: [f64; 3] = std::array::from_fn(|size| {
            funds
                .iter()
                .filter_map(|m| Some(held.get(&m.name)? * size_of(m)[size]))
                .sum()
        });
        let aim = [45.0, 18.75, 11.25];
        assert!(
            got.iter().zip(aim).all(|(g, w)| (g - w).abs() <= 1.0),
            "{got:?} {held:?} {notes}"
        );
    }

    #[test]
    fn what_is_left_over_does_not_go_to_a_single_share_beside_a_fund() {
        let nifty = asset("Nifty 50 Index", "equity", INDEX, 14.0);
        let mid = asset("Mid fund", "equity", MID_CAP, 18.0);
        let [sa, sb] = ["SA", "SB"].map(|name| {
            let mut share = asset(name, "equity", "Large Cap", 25.0);
            share.instrument_type = "Stocks".into();
            share
        });
        for (funds, equity) in [
            (vec![sa.clone(), sb.clone(), nifty.clone()], 75.0),
            (vec![sa.clone(), sb, nifty.clone()], 60.0),
            (vec![sa, nifty, mid], 75.0),
        ] {
            let (held, notes) = built(&funds, &[("equity", equity)], [0.70, 0.20, 0.10]);
            assert!(held["SA"] <= SATELLITE_LIMIT + 1e-9, "{held:?}");
            assert!(held["Nifty 50 Index"] > HOLDING_LIMIT, "{held:?}");
            assert!(notes.contains("Nifty 50 Index takes"), "{notes}");
        }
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
