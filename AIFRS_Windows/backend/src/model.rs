//! The data shapes of a run, with the field names the Python models use.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Percent by asset class ("equity", "debt", "gold").
pub type Mix = BTreeMap<String, f64>;

/// A candidate instrument before any metrics have been computed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AssetRef {
    pub ticker: String,
    pub name: String,
    pub instrument_type: String,
    /// AMFI scheme category for mutual funds; drives asset-class mapping.
    #[serde(default)]
    pub category: Option<String>,
}

fn not_available() -> String {
    "N/A".into()
}

fn equity() -> String {
    "equity".into()
}

/// Technical and fundamental metrics for one instrument.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AssetMetrics {
    pub ticker: String,
    pub name: String,
    pub last_price_inr: f64,
    pub return_1y_pct: f64,
    pub volatility_pct: f64,
    pub sharpe_ratio: f64,
    pub trend: String,
    pub instrument_type: String,

    #[serde(default = "not_available")]
    pub market_cap_cr: String,
    #[serde(default = "not_available")]
    pub pe_ratio: String,
    #[serde(default = "not_available")]
    pub pb_ratio: String,
    #[serde(default = "not_available")]
    pub debt_to_equity: String,
    #[serde(default = "not_available")]
    pub roe: String,
    #[serde(default = "not_available")]
    pub eps_ttm: String,
    #[serde(default = "not_available")]
    pub dividend_yield: String,
    #[serde(default = "not_available")]
    pub expense_ratio: String,

    #[serde(default = "equity")]
    pub asset_class: String,
    /// A sector or theme fund or ETF: concentrated by design.
    #[serde(default)]
    pub thematic: bool,
    /// AMFI's category of a fund, or the size of the index a share is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,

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

    /// 0-100 percentile blend within the asset class.
    pub goal_score: Option<f64>,

    pub benchmark: Option<String>,
    pub alpha_pct: Option<f64>,
    pub beta: Option<f64>,
    pub tracking_error_pct: Option<f64>,
    pub information_ratio: Option<f64>,
    pub up_capture: Option<f64>,
    pub down_capture: Option<f64>,
}

/// One risk level, or a range from a lower one to a higher one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Risk {
    One(String),
    Range(String, String),
}

/// What the person asked for.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserPrefs {
    pub instruments: Vec<String>,
    pub risk: Risk,
    pub target_return: String,
    pub horizon: String,
    pub goal: String,
    #[serde(default)]
    pub capital: Option<f64>,
    #[serde(default)]
    pub goal_type: Option<String>,
    #[serde(default)]
    pub horizon_years: Option<f64>,
    #[serde(default)]
    pub target_amount: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_sip: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_up_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inflation_pct: Option<f64>,
    /// The target amount is in today's rupees rather than the rupees of the day.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub target_in_todays_money: bool,
    /// Asks for results after tax and costs as well.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax: Option<TaxChoice>,
    /// Selects the funds by the web app's rules, for comparing the two. Never saved.
    #[serde(skip)]
    pub web_rules: bool,
}

/// The person's choices and the assumed costs. Percentages.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct TaxChoice {
    pub slab_pct: f64,
    /// False while the highest slab is assumed.
    #[serde(default)]
    pub slab_chosen: bool,
    #[serde(default)]
    pub surcharge_pct: f64,
    pub exit_load_pct: f64,
    pub trading_cost_pct: f64,
}

/// One simulated outcome before and after. `before - costs - tax = after`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AfterCase {
    pub before_inr: f64,
    pub costs_inr: f64,
    pub tax_inr: f64,
    pub after_inr: f64,
    pub after_today_inr: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AfterTax {
    pub poor: AfterCase,
    pub typical: AfterCase,
    pub good: AfterCase,
    pub probability_of_target: Option<f64>,
    pub probability_of_loss: f64,
}

/// The backtest's yearly return with and without what rebalancing costs.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Rebalancing {
    pub before_cagr_pct: f64,
    pub after_costs_cagr_pct: f64,
    pub after_tax_cagr_pct: f64,
    pub rules_year: String,
    /// The last day the rules are known to apply.
    pub rules_valid_to: String,
    /// Every rate and assumption behind both after-tax figures, with sources.
    pub assumptions: Vec<String>,
}

/// How the goal shaped the screen: shown to the person and fed to the report.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GoalAssessment {
    pub goal_type: String,
    pub goal_label: String,
    pub horizon_years: f64,
    pub ideal_mix: Mix,
    /// After moving the share of classes with no eligible asset.
    pub target_mix: Mix,
    /// Gold's share of the goal's mix, where gold was given more than that so
    /// that equity stays within its limit with no debt to hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gold_share_exceeded_pct: Option<f64>,
    pub effective_max_volatility_pct: f64,
    pub goal_volatility_cap_pct: f64,
    pub user_volatility_cap_pct: f64,
    pub max_drawdown_limit_pct: f64,
    pub min_history_years: f64,
    pub score_weights: BTreeMap<String, f64>,
    pub candidates_considered: usize,
    pub candidates_eligible: usize,
    pub constraints: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PortfolioPosition {
    pub ticker: String,
    pub name: String,
    pub instrument_type: String,
    pub asset_class: String,
    pub weight_pct: f64,
    pub goal_score: Option<f64>,
    pub amount_inr: Option<f64>,
    /// This holding's share of the first year's monthly amount.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sip_inr: Option<f64>,
}

/// What an equity fund's published portfolio says about it, or why it does not.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverlapFund {
    /// The holdings come from a file the person opened.
    #[serde(default)]
    pub opened: bool,
    /// Opening a file cannot fill this fund in.
    #[serde(default)]
    pub no_file: bool,
    /// For a fund whose holdings are unknown: its house, whose page the person
    /// can open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub house: Option<String>,
    pub name: String,
    pub as_of: Option<jiff::civil::Date>,
    /// The holdings are more than two month-ends old.
    pub old: bool,
    pub unknown_because: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SharedStock {
    pub name: String,
    pub smaller_pct: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverlapPair {
    pub first: String,
    pub second: String,
    /// Absent when either fund's holdings are unknown: never taken as none.
    pub overlap_pct: Option<f64>,
    pub largest_shared: Vec<SharedStock>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LargeStock {
    pub name: String,
    pub portfolio_pct: f64,
    pub through_funds_pct: f64,
    pub held_directly_pct: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Overlap {
    pub funds: Vec<OverlapFund>,
    pub pairs: Vec<OverlapPair>,
    pub largest_stocks: Vec<LargeStock>,
    /// The share of the portfolio in equity funds whose holdings are unknown.
    pub unknown_pct: f64,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PortfolioStats {
    pub total_return_pct: f64,
    pub cagr_pct: f64,
    pub volatility_pct: f64,
    pub sharpe_ratio: f64,
    pub sortino_ratio: f64,
    pub calmar_ratio: f64,
    pub max_drawdown_pct: f64,
    pub max_drawdown_days: i64,
    pub var_95_pct: f64,
    pub cvar_95_pct: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RelativeStats {
    pub alpha_pct: f64,
    pub beta: f64,
    pub tracking_error_pct: f64,
    pub information_ratio: f64,
    pub up_capture: Option<f64>,
    pub down_capture: Option<f64>,
    pub correlation: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CurvePoint {
    pub date: String,
    pub portfolio: f64,
    pub benchmark: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct YearReturn {
    pub year: i32,
    pub portfolio_pct: f64,
    pub benchmark_pct: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GoalOutcome {
    pub horizon_years: f64,
    pub target_description: String,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_sip_inr: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_up_pct: Option<f64>,
    /// The capital and every instalment together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invested_inr: Option<f64>,
    /// The target the two monthly amounts below are worked back from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needed_for_inr: Option<f64>,
    /// A month, in the first year, that reached it in half of the simulations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needed_monthly_inr: Option<f64>,
    /// And in eight of ten of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needed_monthly_likely_inr: Option<f64>,
    /// The inflation assumed for every "today" figure below.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inflation_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub target_in_todays_money: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_today_inr: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p10_today_inr: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p50_today_inr: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p90_today_inr: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_tax: Option<AfterTax>,
}

impl GoalOutcome {
    /// The target is no more than the money put in, so a chance of reaching it says nothing.
    pub fn needs_no_growth(&self) -> bool {
        matches!(
            (self.target_inr, self.invested_inr.or(self.start_value_inr)),
            (Some(target), Some(put_in)) if target <= put_in
        )
    }

    /// Whether any amount has been restated in today's rupees.
    pub fn has_todays_figures(&self) -> bool {
        self.target_today_inr.or(self.p50_today_inr).is_some()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuleResult {
    pub label: String,
    pub mean_excess_return_pct: f64,
    pub hit_rate_pct: f64,
    pub rank_correlation: f64,
    pub drawdown_edge_pct: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScreenValidation {
    pub periods: usize,
    pub assets_per_period: usize,
    pub goal_rule: RuleResult,
    pub sharpe_rule: RuleResult,
    pub top_group_size: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OutOfSampleResult {
    pub periods: usize,
    pub start: String,
    pub end: String,
    pub years: f64,
    pub portfolio: PortfolioStats,
    pub benchmark: Option<PortfolioStats>,
    pub periods_beating_benchmark: usize,
    /// Each year's return, oldest first, for comparing sets of rules. Not stored.
    #[serde(skip)]
    pub yearly_pct: Vec<f64>,
    /// What was held each year, with each weight as a fraction.
    #[serde(skip)]
    pub yearly_holdings: Vec<Vec<(String, f64)>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BacktestSummary {
    pub start: String,
    pub end: String,
    pub years: f64,
    pub rebalance: String,
    pub benchmark_label: String,
    pub portfolio: PortfolioStats,
    pub benchmark: Option<PortfolioStats>,
    pub relative: Option<RelativeStats>,
    pub calendar_years: Vec<YearReturn>,
    pub curve: Vec<CurvePoint>,
    pub goal_outcome: Option<GoalOutcome>,
    pub screen_validation: Option<ScreenValidation>,
    pub out_of_sample: Option<OutOfSampleResult>,
    pub portfolio_notes: Vec<String>,
    pub limitations: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebalancing: Option<Rebalancing>,
}

/// Past returns with the rise in prices over the same years taken out.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AfterInflation {
    /// Yearly consumer price inflation over the backtest.
    pub inflation_pct: f64,
    pub portfolio_pct: f64,
    pub benchmark_pct: Option<f64>,
}

/// The goal with one thing moved.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Scenario {
    /// "rates" or "inflation".
    pub about: String,
    pub change_points: f64,
    pub probability_of_target: Option<f64>,
    pub p50_inr: Option<f64>,
    pub p50_today_inr: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Scenarios {
    pub list: Vec<Scenario>,
    pub notes: Vec<String>,
}
