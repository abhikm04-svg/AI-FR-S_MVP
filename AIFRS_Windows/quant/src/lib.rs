//! The deterministic half of AIFRS: goal profiles, screening, portfolio construction and
//! backtesting. A port of the Python backend's `analysis/`, `backtest/` and the maths in
//! `agents/nodes/`, checked against fixtures that the Python code itself wrote.
//!
//! No I/O and no clock: every function depends only on its arguments.

pub mod asset;
pub mod backtester;
pub mod benchmark;
pub mod dates;
pub mod goals;
pub mod metrics;
pub mod models;
pub mod oos;
pub mod portfolio;
pub mod pyfmt;
pub mod rng;
pub mod scoring;
pub mod screen;
pub mod series;
pub mod simulation;
pub mod stats;
pub mod walkforward;

use indexmap::IndexMap;

/// Price histories by ticker. Insertion order is the candidate order, which settles ties.
pub type Prices = IndexMap<String, series::Series>;
