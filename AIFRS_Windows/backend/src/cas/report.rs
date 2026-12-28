//! How the holdings stand: each one, the whole portfolio backtested as it is
//! weighted today, and the holdings chosen for a goal. It describes; it never
//! says what to buy, sell or switch.

use super::portfolio::{self, Gain, Portfolio};
use super::read::{Holding, Security, security};
use crate::analysis::goals::{self, resolve_goal};
use crate::analysis::scoring::classify_asset;
use crate::analysis::selection;
use crate::backtest::benchmark::{self as bm, Benchmarks};
use crate::backtest::metrics::elapsed_years;
use crate::backtest::portfolio::{self as pf, PortfolioBuild};
use crate::backtest::simulation::{self, AfterInputs, GoalInputs};
use crate::backtest::tax::{self, Kind};
use crate::market::{FUNDS, GOLD, STOCKS};
use crate::model::{GoalOutcome, Mix, PortfolioStats, UserPrefs, YearReturn};
use crate::num;
use crate::rates;
use crate::series::{Series, add_days};
use jiff::civil::Date;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

/// A holding's record against its benchmark covers at most this many days.
const RECORD_DAYS: i64 = 5 * 365;

/// Where a holding's price history is found.
#[derive(Debug, Clone, Default)]
pub struct Priced {
    /// The AMFI scheme code or the exchange symbol; none when the ISIN is unknown.
    pub ticker: Option<String>,
    pub series: Option<Series>,
    /// The AMFI category, for funds.
    pub category: Option<String>,
    /// The fund's name in AMFI's list, or the share's exchange symbol.
    pub public_name: Option<String>,
}

/// What the report is made from. `prices` is keyed by ISIN.
pub struct Inputs<'a> {
    pub portfolio: &'a Portfolio,
    pub prices: &'a BTreeMap<String, Priced>,
    pub benchmarks: &'a Benchmarks,
    pub today: Date,
    /// The 10-year bond yield debt's assumed return starts from; `None` for the
    /// fixed assumption.
    pub ten_year_pct: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct Record {
    pub years: f64,
    pub yearly_pct: f64,
    pub benchmark: String,
    pub benchmark_yearly_pct: f64,
}

#[derive(Debug, Serialize)]
pub struct HoldingReport {
    pub isin: String,
    pub name: String,
    /// The name the price services use; the only one an AI provider may see.
    pub public_name: Option<String>,
    pub units: f64,
    pub asset_class: String,
    /// Today's value; none when neither a price nor the statement gives one.
    pub value: Option<f64>,
    pub value_date: Option<Date>,
    /// The value is from the statement, not from a later price.
    pub value_from_statement: bool,
    pub share_pct: f64,
    pub gain: Gain,
    pub record: Option<Record>,
    pub checks: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Excluded {
    pub name: String,
    pub share_pct: f64,
}

#[derive(Debug, Serialize)]
pub struct Backtest {
    pub start: String,
    pub end: String,
    pub years: f64,
    pub benchmark_label: String,
    pub portfolio: PortfolioStats,
    pub benchmark: Option<PortfolioStats>,
    pub calendar_years: Vec<YearReturn>,
    /// Holdings left out for want of history, with their share of the total.
    pub excluded: Vec<Excluded>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub as_of: Option<Date>,
    pub total_value: f64,
    pub holdings: Vec<HoldingReport>,
    /// Percent of value in each asset class.
    pub mix: Mix,
    pub backtest: Option<Backtest>,
    pub notes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct GoalReport {
    pub value: f64,
    pub mix: Mix,
    pub target_mix: Mix,
    pub goal_label: String,
    pub horizon_years: f64,
    pub goal_outcome: Option<GoalOutcome>,
    /// Chosen holdings left out of the simulation for want of history.
    pub excluded: Vec<Excluded>,
    pub notes: Vec<String>,
}

/// A holding with what is known about it today.
struct Current<'a> {
    holding: &'a Holding,
    priced: Option<&'a Priced>,
    asset_class: &'static str,
    instrument: &'static str,
    value: Option<f64>,
    value_date: Option<Date>,
    from_statement: bool,
}

fn current<'a>(inputs: &Inputs<'a>) -> Vec<Current<'a>> {
    inputs
        .portfolio
        .holdings
        .iter()
        .filter(|h| h.units > 0.0)
        .map(|h| {
            let priced = inputs.prices.get(&h.isin);
            let security = security(&h.isin);
            let share = matches!(security, Security::Share | Security::Trust);
            let ticker = priced.and_then(|p| p.ticker.as_deref()).unwrap_or(&h.isin);
            let category = priced.and_then(|p| p.category.as_deref());
            let kind = if share { STOCKS } else { FUNDS };
            let asset_class = match security {
                Security::CompanyDebt => goals::DEBT,
                // The made-up name says which government securities are gold.
                Security::Government if h.name.to_ascii_lowercase().contains("gold") => goals::GOLD,
                Security::Government => goals::DEBT,
                Security::Trust => goals::EQUITY,
                Security::Fund | Security::Share => {
                    // The listed name says what a fund is; a holding may have none.
                    let listed = priced.and_then(|p| p.public_name.as_deref());
                    classify_asset(ticker, listed.unwrap_or(&h.name), kind, category)
                }
            };
            let instrument = match (share, asset_class) {
                (true, _) => STOCKS,
                (false, goals::GOLD) => GOLD,
                _ => FUNDS,
            };
            let last = priced
                .and_then(|p| p.series.as_ref())
                .and_then(|s| Some((*s.dates.last()?, *s.values.last()?)));
            // A price older than the statement says less than the statement.
            let newer = last.filter(|(day, _)| h.price_date.is_none_or(|d| *day >= d));
            let (value, value_date, from_statement) = match newer {
                Some((day, price)) => (Some(price * h.units), Some(day), false),
                None => (h.value, h.price_date, true),
            };
            Current {
                holding: h,
                priced,
                asset_class,
                instrument,
                value,
                value_date,
                from_statement,
            }
        })
        .collect()
}

fn total(all: &[Current]) -> f64 {
    all.iter().filter_map(|c| c.value).sum()
}

fn share(value: f64, total: f64) -> f64 {
    if total > 0.0 {
        num::round(value / total * 100.0, 2)
    } else {
        0.0
    }
}

fn mix_of(all: &[Current]) -> Mix {
    let total = total(all);
    let mut values = BTreeMap::new();
    for c in all {
        *values.entry(c.asset_class.to_string()).or_insert(0.0) += c.value.unwrap_or(0.0);
    }
    values
        .into_iter()
        .map(|(class, value)| (class, share(value, total)))
        .collect()
}

/// The yearly growth over the dates both series share, at most the last five years.
fn record(series: &Series, benchmarks: &Benchmarks, class: &str, today: Date) -> Option<Record> {
    let (leg, name) = match class {
        goals::GOLD => (benchmarks.gold.as_ref()?, "Gold ETF (GOLDBEES)"),
        goals::DEBT => (benchmarks.debt.as_ref()?, benchmarks.debt_name),
        _ => (benchmarks.equity.as_ref()?, benchmarks.equity_name),
    };
    let frame = bm::align_prices(&[series, leg]);
    let since = add_days(today, -RECORD_DAYS);
    let from = frame.dates.iter().position(|d| *d >= since)?;
    if frame.len() - from < bm::MIN_ALIGNED_OBSERVATIONS {
        return None;
    }
    let dates = &frame.dates[from..];
    let years = elapsed_years(&Series::from_points(
        dates.iter().map(|d| (*d, 1.0)).collect(),
    ));
    if years < 1.0 {
        return None;
    }
    let yearly = |column: &[f64]| {
        let growth = column[column.len() - 1] / column[from];
        num::round((growth.powf(1.0 / years) - 1.0) * 100.0, 2)
    };
    Some(Record {
        years: num::round(years, 1),
        yearly_pct: yearly(&frame.columns[0]),
        benchmark: name.to_string(),
        benchmark_yearly_pct: yearly(&frame.columns[1]),
    })
}

/// The holdings with history, weighted by today's value, and those without.
fn weigh(all: &[Current], whole: f64) -> (Vec<(usize, Series)>, Vec<Excluded>) {
    let mut used: Vec<(usize, Series)> = Vec::new();
    let mut excluded = Vec::new();
    for (i, c) in all.iter().enumerate() {
        let history = c
            .priced
            .and_then(|p| p.series.as_ref())
            .filter(|s| s.len() > bm::MIN_ALIGNED_OBSERVATIONS && elapsed_years(s) >= 1.0);
        match history {
            Some(series) if c.value.is_some_and(|v| v > 0.0) => used.push((i, series.clone())),
            _ => excluded.push(Excluded {
                name: c.holding.name.clone(),
                share_pct: share(c.value.unwrap_or(0.0), whole),
            }),
        }
    }
    (used, excluded)
}

fn build(all: &[Current], used: &[(usize, Series)]) -> (PortfolioBuild, HashMap<String, Series>) {
    let worth: f64 = used.iter().filter_map(|(i, _)| all[*i].value).sum();
    let mut prices = HashMap::new();
    let weights = used
        .iter()
        .map(|(i, series)| {
            let isin = all[*i].holding.isin.clone();
            prices.insert(isin.clone(), series.clone());
            (isin, all[*i].value.unwrap_or(0.0) / worth)
        })
        .collect();
    let build = PortfolioBuild {
        positions: Vec::new(),
        weights,
        notes: Vec::new(),
    };
    (build, prices)
}

const TOO_SHORT: &str =
    "The holdings with price history do not share enough dates to be tested together.";

/// Every holding, the mix, and the backtest of the portfolio as weighted today.
pub fn report(inputs: &Inputs) -> Report {
    let all = current(inputs);
    let whole = total(&all);
    let holdings = all
        .iter()
        .map(|c| {
            let h = c.holding;
            let mut gain = portfolio::gain(h, c.value.unwrap_or(0.0), inputs.today);
            if c.value.is_none() {
                (gain.gain, gain.yearly_return_pct) = (None, None);
            }
            HoldingReport {
                isin: h.isin.clone(),
                name: h.name.clone(),
                public_name: c.priced.and_then(|p| p.public_name.clone()),
                units: h.units,
                asset_class: c.asset_class.to_string(),
                value: c.value.map(|v| num::round(v, 2)),
                value_date: c.value_date,
                value_from_statement: c.from_statement,
                share_pct: share(c.value.unwrap_or(0.0), whole),
                gain,
                record: c
                    .priced
                    .and_then(|p| p.series.as_ref())
                    .and_then(|s| record(s, inputs.benchmarks, c.asset_class, inputs.today)),
                checks: h.checks.clone(),
            }
        })
        .collect();

    let mix = mix_of(&all);
    let (used, excluded) = weigh(&all, whole);
    let mut notes = Vec::new();
    let closed = inputs.portfolio.holdings.len() - all.len();
    if closed > 0 {
        notes.push(format!(
            "{closed} holding(s) with no units left, sold or switched out, are not shown."
        ));
    }
    let mut backtest = None;
    if !used.is_empty() {
        let (built, prices) = build(&all, &used);
        match pf::backtest_portfolio(&built, &prices, &mix, inputs.benchmarks) {
            Some(b) => {
                backtest = Some(Backtest {
                    start: b.start,
                    end: b.end,
                    years: b.years,
                    benchmark_label: b.benchmark_label,
                    portfolio: b.portfolio,
                    benchmark: b.benchmark,
                    calendar_years: b.calendar_years,
                    excluded,
                });
                notes.push(
                    "The backtest holds today's mix, rebalanced every year, over past prices. It \
                     is not what you earned: your purchases were made at other times."
                        .into(),
                );
            }
            None => notes.push(TOO_SHORT.into()),
        }
    }
    Report {
        as_of: inputs.portfolio.as_of,
        total_value: num::round(whole, 2),
        holdings,
        mix,
        backtest,
        notes,
    }
}

/// The chosen holdings against the goal described by `prefs`, starting from
/// what they are worth today.
pub fn goal(inputs: &Inputs, chosen: &[String], prefs: &UserPrefs) -> Result<GoalReport, String> {
    let mut all = current(inputs);
    all.retain(|c| chosen.contains(&c.holding.isin));
    let value = total(&all);
    if value <= 0.0 {
        return Err("Choose at least one holding that has a value.".into());
    }
    let resolved = resolve_goal(prefs);
    let years = resolved.horizon_years;
    let (used, excluded) = weigh(&all, value);
    if used.is_empty() {
        return Err("None of the chosen holdings has a year of price history to work from.".into());
    }
    let (built, prices) = build(&all, &used);
    let mix = mix_of(&all);
    let backtest =
        pf::backtest_portfolio(&built, &prices, &mix, inputs.benchmarks).ok_or(TOO_SHORT)?;

    let long_run_pct: f64 = used
        .iter()
        .zip(&built.weights)
        .map(|((i, _), (_, weight))| {
            weight * rates::expected_pct(all[*i].asset_class, inputs.ten_year_pct, years)
        })
        .sum();
    let after_tax = prefs.tax.map(|choice| {
        let series: Vec<&Series> = built.weights.iter().map(|(t, _)| &prices[t]).collect();
        let weights: Vec<f64> = built.weights.iter().map(|w| w.1).collect();
        let frame = bm::align_prices(&series);
        let months = 12.0 * elapsed_years(&bm::rebalanced_curve(&frame, &weights));
        let holdings = used
            .iter()
            .zip(&built.weights)
            .zip(&frame.columns)
            .map(|(((i, _), (isin, weight)), column)| {
                let c = &all[*i];
                let ticker = c.priced.and_then(|p| p.ticker.as_deref()).unwrap_or(isin);
                let paid = c.value.and_then(|v| {
                    let cost = portfolio::gain(c.holding, v, inputs.today).cost?;
                    (v > 0.0).then(|| cost / v)
                });
                simulation::Holding {
                    // Already owned: nothing to buy, and a cost of its own.
                    held_at: Some(paid.unwrap_or(1.0)),
                    kind: Kind::of(c.asset_class, c.instrument, ticker),
                    weight: *weight,
                    growth: (column[column.len() - 1] / column[0]).powf(1.0 / months),
                }
            })
            .collect();
        AfterInputs {
            choice,
            rules: &tax::RULES,
            holdings,
        }
    });
    let seed: Vec<&str> = built.weights.iter().map(|w| w.0.as_str()).collect();
    let seed = seed.join(",");
    let goal_outcome = simulation::goal_outcome(
        &backtest.curve_series,
        &GoalInputs {
            horizon_years: years,
            seed_text: &seed,
            // The holdings are the starting amount, whatever the form says.
            capital: Some(value),
            target_amount: prefs.target_amount,
            target_return_pct: goals::target_return_pct(&prefs.target_return),
            return_ceiling_pct: Some(long_run_pct),
            monthly_sip: prefs.monthly_sip,
            step_up_pct: prefs.step_up_pct,
            inflation_pct: prefs.inflation_pct,
            target_in_todays_money: prefs.target_in_todays_money,
            after_tax,
        },
    );
    let mut notes = vec![
        "The chances are drawn from how these holdings, in today's mix, moved in the past. They \
         are hypothetical."
            .to_string(),
    ];
    if prefs.tax.is_some() {
        notes.push(
            "Tax includes the gain already made on holdings whose cost is known. They are treated \
             as held from today for the long-term and exit-load rules."
                .into(),
        );
        let unknown: Vec<&str> = used
            .iter()
            .map(|(i, _)| &all[*i])
            .filter(|c| {
                c.value
                    .is_none_or(|v| portfolio::gain(c.holding, v, inputs.today).cost.is_none())
            })
            .map(|c| c.holding.name.as_str())
            .collect();
        if !unknown.is_empty() {
            notes.push(format!(
                "No cost is known for {}, so any gain already made on them is not taxed. Type what \
                 you paid to include it.",
                unknown.join(", ")
            ));
        }
    }
    if !excluded.is_empty() {
        notes.push(
            "Holdings without enough history count towards the starting value and are assumed to \
             grow like the others."
                .into(),
        );
    }
    Ok(GoalReport {
        value: num::round(value, 2),
        mix,
        target_mix: {
            let mut mix = resolved.profile.ideal_mix(years);
            if let Some(risk) = selection::risk_level(prefs) {
                selection::limit_equity(&mut mix, selection::equity_limit_pct(years, risk));
            }
            mix
        },
        goal_label: resolved.profile.label.to_string(),
        horizon_years: years,
        goal_outcome,
        excluded,
        notes,
    })
}
