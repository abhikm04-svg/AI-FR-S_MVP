//! The data shapes shared by the pipeline, field for field the Python backend's JSON.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetClass {
    #[default]
    Equity,
    Debt,
    Gold,
}

impl AssetClass {
    pub fn name(self) -> &'static str {
        match self {
            Self::Equity => "equity",
            Self::Debt => "debt",
            Self::Gold => "gold",
        }
    }
}

/// Percent per asset class, in equity, debt, gold order.
pub type Mix = IndexMap<AssetClass, f64>;

pub const STOCKS: &str = "Stocks";
pub const FUNDS: &str = "Mutual Funds/ETFs";
pub const COMMODITIES: &str = "Gold/Commodities";

/// A candidate instrument before any metrics have been computed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssetRef {
    pub ticker: String,
    pub name: String,
    pub instrument_type: String,
    /// AMFI scheme category for mutual funds.
    pub category: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssetMetrics {
    pub ticker: String,
    pub name: String,
    pub last_price_inr: f64,
    pub return_1y_pct: f64,
    pub volatility_pct: f64,
    pub sharpe_ratio: f64,
    pub trend: String,
    pub instrument_type: String,
    #[serde(flatten)]
    pub fundamentals: Fundamentals,
    #[serde(default)]
    pub asset_class: AssetClass,
    /// A sector or theme fund: concentrated by design, so a portfolio holds only a few.
    #[serde(default)]
    pub thematic: bool,
    #[serde(flatten)]
    pub history: History,
    /// 0-100 percentile blend within the asset class.
    pub goal_score: Option<f64>,
    #[serde(flatten)]
    pub versus: VersusBenchmark,
}

/// Company or fund figures as display text; "N/A" where the source has none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fundamentals {
    pub market_cap_cr: String,
    pub pe_ratio: String,
    pub pb_ratio: String,
    pub debt_to_equity: String,
    pub roe: String,
    pub eps_ttm: String,
    pub dividend_yield: String,
    pub expense_ratio: String,
}

impl Default for Fundamentals {
    fn default() -> Self {
        let [a, b, c, d, e, f, g, h] = std::array::from_fn(|_| "N/A".to_string());
        Self {
            market_cap_cr: a,
            pe_ratio: b,
            pb_ratio: c,
            debt_to_equity: d,
            roe: e,
            eps_ttm: f,
            dividend_yield: g,
            expense_ratio: h,
        }
    }
}

/// Risk and return over the whole price history; empty when it is too short to measure.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct History {
    pub history_years: Option<f64>,
    pub cagr_pct: Option<f64>,
    pub sharpe_hist: Option<f64>,
    pub sortino_ratio: Option<f64>,
    pub calmar_ratio: Option<f64>,
    pub max_drawdown_pct: Option<f64>,
    pub vol_hist_pct: Option<f64>,
    pub var_95_pct: Option<f64>,
    pub rolling_1y_positive_pct: Option<f64>,
    pub worst_rolling_1y_pct: Option<f64>,
}

/// A holding against the index for its asset class.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VersusBenchmark {
    pub benchmark: Option<String>,
    pub alpha_pct: Option<f64>,
    pub beta: Option<f64>,
    pub tracking_error_pct: Option<f64>,
    pub information_ratio: Option<f64>,
    pub up_capture: Option<f64>,
    pub down_capture: Option<f64>,
}

/// One risk band, or the two ends of a range of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Risk {
    One(String),
    Range(String, String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserPrefs {
    pub instruments: Vec<String>,
    pub risk: Risk,
    pub target_return: String,
    pub horizon: String,
    pub goal: String,
    pub capital: Option<f64>,
    pub goal_type: Option<String>,
    pub horizon_years: Option<f64>,
    pub target_amount: Option<f64>,
}

/// How the goal shaped the screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoalAssessment {
    pub goal_type: String,
    pub goal_label: String,
    pub horizon_years: f64,
    pub ideal_mix: Mix,
    /// After moving the share of classes that have nothing to hold.
    pub target_mix: Mix,
    pub effective_max_volatility_pct: f64,
    pub goal_volatility_cap_pct: f64,
    pub user_volatility_cap_pct: f64,
    pub max_drawdown_limit_pct: f64,
    pub min_history_years: f64,
    pub score_weights: BTreeMap<String, f64>,
    #[serde(default)]
    pub candidates_considered: usize,
    #[serde(default)]
    pub candidates_eligible: usize,
    #[serde(default)]
    pub constraints: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortfolioPosition {
    pub ticker: String,
    pub name: String,
    pub instrument_type: String,
    pub asset_class: AssetClass,
    pub weight_pct: f64,
    pub goal_score: Option<f64>,
    pub amount_inr: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortfolioStats {
    pub total_return_pct: f64,
    pub cagr_pct: f64,
    pub volatility_pct: f64,
    pub sharpe_ratio: f64,
    pub sortino_ratio: f64,
    pub calmar_ratio: f64,
    pub max_drawdown_pct: f64,
    pub max_drawdown_days: i32,
    pub var_95_pct: f64,
    pub cvar_95_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RelativeStats {
    pub alpha_pct: f64,
    pub beta: f64,
    pub tracking_error_pct: f64,
    pub information_ratio: f64,
    pub up_capture: Option<f64>,
    pub down_capture: Option<f64>,
    pub correlation: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurvePoint {
    pub date: String,
    pub portfolio: f64,
    pub benchmark: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YearReturn {
    pub year: i32,
    pub portfolio_pct: f64,
    pub benchmark_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoalOutcome {
    pub horizon_years: f64,
    pub target_description: String,
    /// 0-1; none when there is no target to test.
    pub probability_of_target: Option<f64>,
    pub probability_of_loss: f64,
    pub p10_multiple: f64,
    pub p50_multiple: f64,
    pub p90_multiple: f64,
    pub start_value_inr: Option<f64>,
    pub p10_inr: Option<f64>,
    pub p50_inr: Option<f64>,
    pub p90_inr: Option<f64>,
    pub target_inr: Option<f64>,
    pub paths: usize,
    pub history_return_pct: Option<f64>,
    pub assumed_return_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleResult {
    pub label: String,
    pub mean_excess_return_pct: f64,
    pub hit_rate_pct: f64,
    pub rank_correlation: f64,
    /// Percentage points by which the top group's worst fall was shallower than average.
    pub drawdown_edge_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScreenValidation {
    pub periods: usize,
    pub assets_per_period: usize,
    pub goal_rule: RuleResult,
    pub sharpe_rule: RuleResult,
    pub top_group_size: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutOfSampleResult {
    pub periods: usize,
    pub start: String,
    pub end: String,
    pub years: f64,
    pub portfolio: PortfolioStats,
    pub benchmark: Option<PortfolioStats>,
    #[serde(default)]
    pub periods_beating_benchmark: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BacktestSummary {
    pub start: String,
    pub end: String,
    pub years: f64,
    pub rebalance: String,
    pub benchmark_label: String,
    pub portfolio: PortfolioStats,
    pub benchmark: Option<PortfolioStats>,
    pub relative: Option<RelativeStats>,
    #[serde(default)]
    pub calendar_years: Vec<YearReturn>,
    #[serde(default)]
    pub curve: Vec<CurvePoint>,
    pub goal_outcome: Option<GoalOutcome>,
    pub screen_validation: Option<ScreenValidation>,
    pub out_of_sample: Option<OutOfSampleResult>,
    #[serde(default)]
    pub portfolio_notes: Vec<String>,
    #[serde(default)]
    pub limitations: Vec<String>,
}
