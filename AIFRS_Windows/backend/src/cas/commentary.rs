//! What an AI provider may be told about a portfolio, and nothing else.
//!
//! The request is built from the fields below and no others: the fund's name in
//! AMFI's list or the share's exchange symbol (never text read from the
//! statement), percentages and results. No personal detail, rupee amount,
//! number of units or transaction has a field to travel in.

use super::report::Report;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
struct Holding<'a> {
    name: String,
    asset_class: &'a str,
    share_of_portfolio_pct: f64,
    your_yearly_return_pct: Option<f64>,
    past_years: Option<f64>,
    past_yearly_pct: Option<f64>,
    benchmark: Option<&'a str>,
    benchmark_yearly_pct: Option<f64>,
}

#[derive(Serialize)]
struct Backtest<'a> {
    years: f64,
    yearly_return_pct: f64,
    volatility_pct: f64,
    largest_fall_pct: f64,
    benchmark: &'a str,
    benchmark_yearly_return_pct: Option<f64>,
}

#[derive(Serialize)]
struct Allowed<'a> {
    holdings: Vec<Holding<'a>>,
    asset_mix_pct: &'a BTreeMap<String, f64>,
    backtest_of_todays_mix: Option<Backtest<'a>>,
}

const INSTRUCTIONS: &str = "You describe an investor's portfolio from the figures below, in plain English, \
under these headings: What is held, How it has done, Points of risk. Use only these figures. Do not \
recommend buying, selling, holding or switching anything, give no price target, promise no return, and \
do not act as an adviser. Do not add a disclaimer; one is added for you.";

/// The exact text that would be sent.
pub fn request(report: &Report) -> String {
    let holdings = report
        .holdings
        .iter()
        .enumerate()
        .map(|(i, h)| Holding {
            name: h
                .public_name
                .clone()
                .unwrap_or_else(|| format!("Holding {}", i + 1)),
            asset_class: &h.asset_class,
            share_of_portfolio_pct: h.share_pct,
            your_yearly_return_pct: h.gain.yearly_return_pct.map(|v| crate::num::round(v, 2)),
            past_years: h.record.as_ref().map(|r| r.years),
            past_yearly_pct: h.record.as_ref().map(|r| r.yearly_pct),
            benchmark: h.record.as_ref().map(|r| r.benchmark.as_str()),
            benchmark_yearly_pct: h.record.as_ref().map(|r| r.benchmark_yearly_pct),
        })
        .collect();
    let allowed = Allowed {
        holdings,
        asset_mix_pct: &report.mix,
        backtest_of_todays_mix: report.backtest.as_ref().map(|b| Backtest {
            years: b.years,
            yearly_return_pct: b.portfolio.cagr_pct,
            volatility_pct: b.portfolio.volatility_pct,
            largest_fall_pct: b.portfolio.max_drawdown_pct,
            benchmark: &b.benchmark_label,
            benchmark_yearly_return_pct: b.benchmark.as_ref().map(|s| s.cagr_pct),
        }),
    };
    let figures = serde_json::to_string_pretty(&allowed).unwrap_or_default();
    format!("{INSTRUCTIONS}\n\n{figures}")
}
