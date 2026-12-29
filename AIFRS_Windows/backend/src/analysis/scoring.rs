//! Goal-aware screening: classify assets, gate them on the goal's hard limits, score
//! what remains and explain what was done. A port of `backend/analysis/scoring.py`.
//!
//! Percentile scoring is done within an asset class, so a liquid fund is never ranked
//! against a small-cap stock on raw return.

use crate::analysis::goals::{self, DEBT, EQUITY, GOLD, ResolvedGoal};
use crate::analysis::selection;
use crate::model::{AssetMetrics, GoalAssessment, Mix};
use crate::num;
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

pub const NO_LIMIT: f64 = 1000.0;

macro_rules! pattern {
    ($name:ident, $expression:expr) => {
        static $name: LazyLock<Regex> =
            LazyLock::new(|| Regex::new($expression).expect("the pattern compiles"));
    };
}

pattern!(GOLD_NAME, r"(?i)\b(gold|silver)\b");
pattern!(
    DEBT_NAME,
    r"(?i)\b(liquid|overnight|gilt|debt|bond|money market|treasury|floater|floating|duration|credit risk|banking (&|and) psu|corporate bond|ultra short|low duration|arbitrage|conservative hybrid|fixed maturity|target maturity|sdl|g-?sec|ibx|t-?bill)\b"
);
// Closed-ended and interval schemes cannot be bought or sold on demand.
pattern!(
    NOT_OPEN_ENDED,
    r"(?i)\b(interval|fixed maturity plan|fixed term|fmp|capital protection|series|\d+ days)\b"
);
pattern!(SOLUTION_NAME, r"(?i)\b(retirement|children)");
pattern!(TAX_SAVER_NAME, r"(?i)\b(elss|tax ?saver)\b");
pattern!(
    BLENDED_NAME,
    r"(?i)multi[\s-]*asset|dynamic asset allocation|balanced advantage|hybrid|equity savings|life cycle"
);
pattern!(GSEC_NAME, r"(?i)g-?sec");
pattern!(EQUITY_INDEX_NAME, r"(?i)cap|momentum");
// Exchange-traded sector and theme funds are known only by abbreviated NSE symbols;
// a broad-index symbol ("QUALITY30") must not match.
pattern!(
    THEMATIC_SYMBOL,
    r"BANK|BNK|PSU|CPSE|PVT|BFSI|FINIETF|INSUR|CAPM|CAPITAL|HEALTH|HOSPI|PHARMA|FMCG|CONS|ENERGY|OIL|POWER|METAL|INFRA|AUTO|EVINDIA|EVIETF|GROWWEV|REALTY|RLTY|REIT|DEFENCE|DEFNC|SBIDEFETF|CHEM|CEMNT|RAIL|TECH|INTERNET|GROWWNET|MNC|MANUF|MAKEINDIA|TOUR|SERVICE|IPO|^IT$|^IT(BEES|ETF|ADD|AXIS|BETA|IETF)$|SBIIT|NIFIT"
);

// NSE ETF symbols are the only name an ETF has here, and they are abbreviated.
const ETF_GOLD: [&str; 3] = ["GOLD", "SILV", "SLVR"];
const ETF_DEBT: [&str; 10] = [
    "LIQ",
    "GILT",
    "BOND",
    "BBETF",
    "CASHIETF",
    "OVERNIGHT",
    "GSEC",
    "GSC",
    "SDL",
    "TBILL",
];

const ELSS_LOCK_IN_YEARS: f64 = 3.0;
pub const FUND_RULE: &str = "Funds that cannot be bought today (closed-ended, interval) or that already mix asset classes (hybrid, multi-asset, retirement and children's funds) are left out, as are tax-saving funds when the goal is under 3 years";

/// The asset classes each instrument choice in the form can hold.
fn selectable(instrument: &str) -> &'static [&'static str] {
    match instrument {
        "Stocks" => &[EQUITY],
        "Mutual Funds/ETFs" => &[EQUITY, DEBT, GOLD],
        "Gold/Commodities" => &[GOLD],
        _ => &[],
    }
}

fn etf_symbol(ticker: &str) -> String {
    ticker.to_uppercase().replace(".NS", "")
}

pub fn classify_asset(
    ticker: &str,
    name: &str,
    instrument_type: &str,
    category: Option<&str>,
) -> &'static str {
    if instrument_type == "Stocks" {
        return EQUITY;
    }
    if instrument_type == "Gold/Commodities" {
        return GOLD;
    }
    let cat = category.unwrap_or_default().to_lowercase();
    if ["gold", "silver", "commodit"]
        .iter()
        .any(|w| cat.contains(w))
    {
        return GOLD;
    }
    if cat == "income"
        || ["debt", "arbitrage", "conservative hybrid"]
            .iter()
            .any(|w| cat.contains(w))
    {
        return DEBT;
    }
    if ticker.contains(".NS") {
        let symbol = etf_symbol(ticker);
        if ETF_GOLD.iter().any(|w| symbol.contains(w)) {
            return GOLD;
        }
        if ETF_DEBT.iter().any(|w| symbol.contains(w)) {
            return DEBT;
        }
        return EQUITY;
    }
    if GOLD_NAME.is_match(name) && !name.to_lowercase().contains("mining") {
        return GOLD; // miners are shares, not metal
    }
    if DEBT_NAME.is_match(name) {
        return DEBT;
    }
    EQUITY
}

/// A sector or theme fund (AMFI "Sectoral/Thematic" categories) or ETF.
pub fn is_thematic_fund(ticker: &str, category: Option<&str>) -> bool {
    if ticker.contains(".NS") {
        return THEMATIC_SYMBOL.is_match(&etf_symbol(ticker));
    }
    let cat = category.unwrap_or_default().to_lowercase();
    cat.contains("sectoral") || cat.contains("thematic")
}

/// Whether a fund belongs in a goal portfolio at all. It must be buyable today, not
/// locked up beyond the goal, and hold one asset class.
pub fn is_investable_fund(name: &str, category: Option<&str>, horizon_years: f64) -> bool {
    let cat = category.unwrap_or_default().to_lowercase();
    if cat == "income" || cat.contains("fixed term") || NOT_OPEN_ENDED.is_match(name) {
        return false;
    }
    // Retirement and children's funds carry a lock-in and each plan sets its own mix.
    if ["solution", "life cycle", "children"]
        .iter()
        .any(|w| cat.starts_with(w))
        || SOLUTION_NAME.is_match(name)
    {
        return false;
    }
    if horizon_years < ELSS_LOCK_IN_YEARS && (cat.contains("elss") || TAX_SAVER_NAME.is_match(name))
    {
        return false;
    }
    let text = format!("{cat} {}", name.to_lowercase());
    if text.contains("arbitrage") || text.contains("conservative hybrid") {
        return true; // debt-like, classed as debt
    }
    if cat.contains("hybrid") || BLENDED_NAME.is_match(name) {
        return false;
    }
    !(GSEC_NAME.is_match(name) && EQUITY_INDEX_NAME.is_match(name))
}

fn selectable_classes(instruments: &[String]) -> BTreeSet<&'static str> {
    instruments
        .iter()
        .flat_map(|i| selectable(i))
        .copied()
        .collect()
}

/// The metric a score weight is about, and whether higher is better (+1) or worse (-1).
pub fn metric_direction(key: &str) -> f64 {
    if key == "vol_hist_pct" { -1.0 } else { 1.0 }
}

/// 0-100 weighted average of within-group percentile ranks, `None` where a row has no
/// ranked metric. A metric missing for a row is skipped and the other weights
/// renormalised for that row, rather than scoring the gap as zero.
pub fn score_rows(
    rows: &[BTreeMap<&str, f64>],
    groups: &[&str],
    weights: &BTreeMap<String, f64>,
) -> Vec<Option<f64>> {
    let mut totals = vec![(0.0, 0.0); rows.len()];
    let mut members: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, group) in groups.iter().enumerate() {
        members.entry(group).or_default().push(i);
    }
    for (key, &weight) in weights {
        if weight <= 0.0 {
            continue;
        }
        let direction = metric_direction(key);
        for indices in members.values() {
            let present: Vec<(usize, f64)> = indices
                .iter()
                .filter_map(|&i| {
                    let value = *rows[i].get(key.as_str())?;
                    (!value.is_nan()).then_some((i, value * direction))
                })
                .collect();
            let values: Vec<f64> = present.iter().map(|p| p.1).collect();
            for (rank, (i, _)) in num::average_ranks(&values).into_iter().zip(&present) {
                totals[*i].0 += rank / present.len() as f64 * weight;
                totals[*i].1 += weight;
            }
        }
    }
    totals
        .into_iter()
        .map(|(score, weight)| (weight > 0.0).then(|| 100.0 * score / weight))
        .collect()
}

/// The values of the metrics the scorer ranks on; absent ones are left out.
pub fn metric_row(m: &AssetMetrics) -> BTreeMap<&'static str, f64> {
    [
        ("cagr_pct", m.cagr_pct),
        ("sharpe_hist", m.sharpe_hist),
        ("sortino_ratio", m.sortino_ratio),
        ("calmar_ratio", m.calmar_ratio),
        ("max_drawdown_pct", m.max_drawdown_pct),
        ("vol_hist_pct", m.vol_hist_pct),
        ("rolling_1y_positive_pct", m.rolling_1y_positive_pct),
        ("worst_rolling_1y_pct", m.worst_rolling_1y_pct),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some((key, value?)))
    .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Rejection {
    History,
    Volatility,
    Drawdown,
}

fn finite(m: &AssetMetrics) -> bool {
    let required = [
        m.last_price_inr,
        m.return_1y_pct,
        m.volatility_pct,
        m.sharpe_ratio,
    ];
    let optional = [
        m.history_years,
        m.cagr_pct,
        m.sharpe_hist,
        m.sortino_ratio,
        m.calmar_ratio,
        m.max_drawdown_pct,
        m.vol_hist_pct,
        m.var_95_pct,
        m.rolling_1y_positive_pct,
        m.worst_rolling_1y_pct,
    ];
    required
        .into_iter()
        .chain(optional.into_iter().flatten())
        .all(f64::is_finite)
}

fn gate(m: &AssetMetrics, min_history: f64, vol_cap: f64, dd_limit: f64) -> Option<Rejection> {
    // A figure that could not be worked out means there was too little to work on.
    if m.history_years.is_none_or(|y| y < min_history) || !finite(m) {
        return Some(Rejection::History);
    }
    if m.volatility_pct.max(m.vol_hist_pct.unwrap_or(0.0)) > vol_cap {
        return Some(Rejection::Volatility);
    }
    if m.max_drawdown_pct.is_some_and(|d| d < dd_limit) {
        return Some(Rejection::Drawdown);
    }
    None
}

/// Moves the weight of classes with nothing to hold onto the classes that have
/// something, in proportion to their ideal weights.
pub fn adjust_mix(ideal: &Mix, available: &BTreeSet<&str>) -> Mix {
    let weight = |class: &str| ideal.get(class).copied().unwrap_or(0.0);
    let missing: f64 = ideal
        .iter()
        .filter(|(c, w)| **w > 0.0 && !available.contains(c.as_str()))
        .map(|(_, w)| w)
        .sum();
    if available.is_empty() {
        return Mix::new();
    }
    if missing == 0.0 {
        return ideal
            .iter()
            .filter(|(c, w)| available.contains(c.as_str()) && **w > 0.0)
            .map(|(c, w)| (c.clone(), *w))
            .collect();
    }
    let mut base: Vec<(&str, f64)> = available.iter().map(|c| (*c, weight(c))).collect();
    let mut base_total: f64 = base.iter().map(|b| b.1).sum();
    if base_total <= 0.0 {
        base.iter_mut().for_each(|b| b.1 = 1.0);
        base_total = available.len() as f64;
    }
    base.into_iter()
        .filter_map(|(class, share)| {
            let new = weight(class) + missing * share / base_total;
            (new > 0.0).then(|| (class.to_string(), num::round(new, 2)))
        })
        .collect()
}

/// Python's `f"{x:g}"` for the values that appear in limits and messages.
pub fn g(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let exponent = x.abs().log10().floor() as i32;
    if !(-4..6).contains(&exponent) {
        let text = format!("{x:.5e}");
        let (mantissa, power) = text.split_once('e').expect("exponent form");
        let power: i32 = power.parse().expect("an exponent");
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        return format!(
            "{mantissa}e{}{:02}",
            if power < 0 { '-' } else { '+' },
            power.abs()
        );
    }
    let decimals = (5 - exponent).max(0) as usize;
    let text = format!("{x:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

pub struct ScreenResult {
    /// Best first.
    pub eligible: Vec<AssetMetrics>,
    pub assessment: GoalAssessment,
}

pub fn screen_for_goal(
    metrics: &[AssetMetrics],
    resolved: ResolvedGoal,
    user_cap_pct: f64,
    instruments: &[String],
    risk: Option<&str>,
) -> ScreenResult {
    let ResolvedGoal {
        profile,
        horizon_years: years,
    } = resolved;
    let goal_cap = profile.volatility_cap_pct(years);
    // The goal may only tighten the stated risk band.
    let vol_cap = user_cap_pct.min(goal_cap);
    let dd_limit = profile.drawdown_limit_pct(years);
    let min_history = profile.min_history_years(years);
    let weights = profile.score_weights(years);
    let mut ideal = profile.ideal_mix(years);
    let equity_limit = risk.map(|risk| selection::equity_limit_pct(years, risk));
    if let Some(limit) = equity_limit {
        selection::limit_equity(&mut ideal, limit);
    }

    let mut rejected = [0usize; 3];
    let mut left_out: BTreeMap<&str, usize> = BTreeMap::new();
    let mut eligible: Vec<AssetMetrics> = Vec::new();
    for m in metrics {
        if let Some(why) = risk.and_then(|risk| not_held(m, years, risk)) {
            *left_out.entry(why).or_default() += 1;
            continue;
        }
        // Gold is judged by gold's own swings over its history.
        let (limit, m_judged) = if risk.is_some() && m.asset_class == GOLD {
            let mut judged = m.clone();
            judged.volatility_pct = m.vol_hist_pct.unwrap_or(m.volatility_pct);
            (selection::GOLD_SWING_LIMIT_PCT, judged)
        } else {
            (vol_cap, m.clone())
        };
        match gate(&m_judged, min_history, limit, dd_limit) {
            Some(reason) => rejected[reason as usize] += 1,
            None => eligible.push(m.clone()),
        }
    }

    let credit = |m: &AssetMetrics| {
        m.asset_class == DEBT && selection::is_credit_risk(&m.name, m.category.as_deref())
    };
    if risk.is_some() && eligible.iter().all(|m| m.asset_class != DEBT || credit(m)) {
        let before = eligible.len();
        eligible.retain(|m| !credit(m));
        if before > eligible.len() {
            left_out.insert(
                "credit risk funds, as no other debt fund passed",
                before - eligible.len(),
            );
        }
    }

    let mut rows: Vec<_> = eligible.iter().map(metric_row).collect();
    let groups: Vec<&str> = eligible.iter().map(|m| m.asset_class.as_str()).collect();
    let scores = if risk.is_some() {
        score_with_safety(&mut rows, &groups, &weights)
    } else {
        score_rows(&rows, &groups, &weights)
    };
    for (m, score) in eligible.iter_mut().zip(scores) {
        m.goal_score = score.map(|s| num::round(s, 1));
    }
    eligible.sort_by(|a, b| {
        b.goal_score
            .unwrap_or(0.0)
            .total_cmp(&a.goal_score.unwrap_or(0.0))
    });

    let available: BTreeSet<&str> = eligible.iter().map(|m| m.asset_class.as_str()).collect();
    let mut target_mix = adjust_mix(&ideal, &available);
    // Gold never takes more than its share of the goal's mix from a class with nothing
    // to hold, unless gold is all there is.
    let gold_share = ideal.get(GOLD).copied().unwrap_or(0.0);
    let gold_held = target_mix.get(GOLD).copied().unwrap_or(0.0);
    let elsewhere = [DEBT, EQUITY]
        .into_iter()
        .find(|class| available.contains(class));
    if risk.is_some()
        && gold_held > gold_share
        && let Some(class) = elsewhere
    {
        target_mix.insert(GOLD.into(), gold_share);
        *target_mix.entry(class.into()).or_insert(0.0) += gold_held - gold_share;
        target_mix.retain(|_, weight| *weight > 0.0);
    }
    // A class with nothing to hold must not push equity past its limit: debt takes the
    // excess, or gold where there is no debt, though that is more gold than its share.
    let mut gold_over = None;
    if let Some(limit) = equity_limit {
        let excess = target_mix.get(EQUITY).copied().unwrap_or(0.0) - limit;
        if available.contains(DEBT) {
            selection::limit_equity(&mut target_mix, limit);
        } else if available.contains(GOLD) && excess > 0.0 {
            target_mix.insert(EQUITY.into(), limit);
            let gold = target_mix.entry(GOLD.into()).or_insert(0.0);
            *gold += excess;
            if *gold > gold_share + 0.01 {
                gold_over = Some(*gold);
            }
        }
        target_mix.retain(|_, weight| *weight > 0.0);
    }

    let mut constraints = vec![
        if vol_cap < NO_LIMIT {
            format!("Volatility limit {}% per holding", g(vol_cap))
        } else {
            "No volatility limit".to_string()
        },
        format!("Maximum drawdown no worse than {}%", g(dd_limit)),
        format!("At least {} year(s) of price history", g(min_history)),
    ];
    if risk.is_some() {
        constraints[0].push_str(" (gold aside)");
    }
    if instruments.iter().any(|i| i == "Mutual Funds/ETFs") {
        constraints.push(FUND_RULE.to_string());
    }
    let [history, volatility, drawdown] = rejected;
    if history > 0 {
        constraints.push(format!("Excluded {history} assets with too little history"));
    }
    if volatility > 0 {
        constraints.push(format!(
            "Excluded {volatility} assets above the volatility limit"
        ));
    }
    if let Some(limit) = equity_limit {
        constraints.push(format!("Equity at most {}% of the portfolio", g(limit)));
    }
    if let Some(risk) = risk {
        constraints.push(format!(
            "Selected at the {risk} level: a range counts as its higher level. No shares are held for money needed within a year, and no sector or theme funds under five years"
        ));
        if target_mix.contains_key(EQUITY) {
            let [large, mid, small] = selection::size_split(years, risk).map(|p| g(p * 100.0));
            constraints.push(format!(
                "Equity aimed at {large}% large, {mid}% mid and {small}% small companies, and at most 20% of the portfolio in any one kind of equity fund (large-company index funds aside)"
            ));
            constraints.push(
                "A multi-cap fund counts as 50% large, 25% mid and 25% small. Flexi-cap, focused, tax saver and similar funds count as 70/20/10: an assumption, as their holdings are not read, and their real split may be quite different. It is also the split aimed at for Moderate over 5 to 10 years, so any such funds look like an exact fit there".into(),
            );
            constraints.push(
                "How holdings are picked was changed after test results on past prices had been seen, so those results are not a fresh test of it".into(),
            );
        }
        constraints.push(format!(
            "Gold is judged by its swing over its whole history, at most {}%",
            g(selection::GOLD_SWING_LIMIT_PCT)
        ));
        constraints.push(
            "These limits are the app's own judgement, not advice or a finding from data".into(),
        );
    }
    for (why, count) in left_out {
        constraints.push(format!("Left out {count} {why}"));
    }
    if drawdown > 0 {
        constraints.push(format!(
            "Excluded {drawdown} assets with deeper drawdowns than the limit"
        ));
    }

    // What the warnings say about the person's band, the goal's cap and missing classes.
    let mut warnings = Vec::new();
    let horizon = format!("{}-year", g(years));
    let goal_label = profile.label.to_lowercase();
    if goal_cap < user_cap_pct {
        let allowed = if user_cap_pct >= NO_LIMIT {
            "no volatility limit".to_string()
        } else {
            format!("up to {}% volatility", g(user_cap_pct))
        };
        warnings.push(format!(
            "Your risk band allows {allowed}, but a {horizon} {goal_label} goal limits each holding to {}%, so the goal tightened your risk band.",
            g(goal_cap)
        ));
    } else if user_cap_pct < goal_cap
        && ideal.get(EQUITY).copied().unwrap_or(0.0) >= 50.0
        && user_cap_pct < 15.0
    {
        warnings.push(format!(
            "Your risk band (up to {}% volatility) excludes most equity, which a {horizon} {goal_label} goal normally relies on for growth; expect lower returns than this goal usually targets.",
            g(user_cap_pct)
        ));
    }
    if let Some(limit) = equity_limit
        && target_mix.get(EQUITY).copied().unwrap_or(0.0) > limit + 0.01
    {
        warnings.push(format!(
            "Nothing but equity could be held, so the {}% limit on equity for your risk level is not kept.",
            g(limit)
        ));
    }
    if let Some(gold) = gold_over {
        warnings.push(format!(
            "With no debt to hold, gold takes {}% of the portfolio, more than its {}% share of this goal's mix, so that equity stays within the limit for your risk level.",
            g(num::round(gold, 2)),
            g(gold_share)
        ));
    }
    if risk.is_some()
        && let Some(gold) = eligible.iter().find(|m| m.asset_class == GOLD)
        && let Some(history) = gold.vol_hist_pct
        && gold.volatility_pct > history * 1.25
    {
        warnings.push(format!(
            "Gold swung about {}% over the past year against {}% over {} years.",
            g(num::round(gold.volatility_pct, 0)),
            g(num::round(history, 0)),
            g(num::round(gold.history_years.unwrap_or(0.0), 0))
        ));
    }
    let can_hold = selectable_classes(instruments);
    for class in [EQUITY, DEBT, GOLD] {
        let weight = ideal.get(class).copied().unwrap_or(0.0);
        if weight < 10.0 || available.contains(class) {
            continue;
        }
        warnings.push(if can_hold.contains(class) {
            format!(
                "No {class} asset passed this goal's limits, so its {}% share was moved to the other asset classes.",
                g(weight)
            )
        } else {
            format!(
                "Your selected instruments cannot hold {class}, which is {}% of the target mix for a {horizon} {goal_label} goal. Add Mutual Funds/ETFs (or Gold/Commodities) to cover it.",
                g(weight)
            )
        });
    }

    let assessment = GoalAssessment {
        gold_share_exceeded_pct: gold_over.map(|_| gold_share),
        goal_type: profile.key.into(),
        goal_label: profile.label.into(),
        horizon_years: years,
        ideal_mix: ideal,
        target_mix,
        effective_max_volatility_pct: vol_cap,
        goal_volatility_cap_pct: goal_cap,
        user_volatility_cap_pct: user_cap_pct,
        max_drawdown_limit_pct: dd_limit,
        min_history_years: min_history,
        score_weights: weights,
        candidates_considered: metrics.len(),
        candidates_eligible: eligible.len(),
        constraints,
        warnings,
    };
    ScreenResult {
        eligible,
        assessment,
    }
}

/// `score_rows` by this app's rules: debt is scored for safety, and a debt fund that
/// hardly moves gets no ratios over its swing, which would otherwise decide its score.
pub fn score_with_safety(
    rows: &mut [BTreeMap<&str, f64>],
    groups: &[&str],
    weights: &BTreeMap<String, f64>,
) -> Vec<Option<f64>> {
    for (row, group) in rows.iter_mut().zip(groups) {
        let swing = row
            .get("vol_hist_pct")
            .or_else(|| row.get("volatility_pct"));
        if *group == DEBT && swing.is_some_and(|s| *s < selection::DEBT_SWING_FLOOR_PCT) {
            for ratio in ["sharpe_hist", "sortino_ratio", "calmar_ratio"] {
                row.remove(ratio);
            }
        }
    }
    let mut scores = score_rows(rows, groups, weights);
    let safety = score_rows(rows, groups, &goals::defensive_weights());
    for ((score, safe), group) in scores.iter_mut().zip(safety).zip(groups) {
        if *group == DEBT {
            *score = safe;
        }
    }
    scores
}

/// What of an asset decides whether it is ever held.
pub struct Traits<'a> {
    pub class: &'a str,
    pub ticker: &'a str,
    pub name: &'a str,
    pub category: Option<&'a str>,
    pub thematic: bool,
}

/// Why a holding is not considered at all at this horizon and risk level.
pub fn never_held(kind: &Traits, years: f64, risk: &str) -> Option<&'static str> {
    match kind.class {
        EQUITY if years <= selection::NO_EQUITY_YEARS => {
            Some("shares and equity funds, not held for a year or less")
        }
        EQUITY if kind.thematic && years < selection::NO_THEMES_YEARS => {
            Some("sector or theme funds, not held under 5 years")
        }
        GOLD if selection::is_silver(kind.ticker, kind.name, kind.category) => {
            Some("silver funds, as silver is not gold")
        }
        DEBT if !selection::is_aggressive(risk)
            && selection::is_credit_risk(kind.name, kind.category) =>
        {
            Some("credit risk funds, held only at Aggressive or above")
        }
        _ => None,
    }
}

fn not_held(m: &AssetMetrics, years: f64, risk: &str) -> Option<&'static str> {
    let kind = Traits {
        class: &m.asset_class,
        ticker: &m.ticker,
        name: &m.name,
        category: m.category.as_deref(),
        thematic: m.thematic,
    };
    never_held(&kind, years, risk)
}

pub fn no_match_message(a: &GoalAssessment) -> String {
    format!(
        "No assets met the limits for a {}-year {} goal (volatility up to {}%, drawdown no worse than {}%, at least {} year(s) of history). Try adding Mutual Funds/ETFs to the instruments, loosening the risk band, or lengthening the horizon.",
        g(a.horizon_years),
        a.goal_label.to_lowercase(),
        g(a.effective_max_volatility_pct),
        g(a.max_drawdown_limit_pct),
        g(a.min_history_years)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_as_python_prints_them() {
        for (value, text) in [
            (0.0, "0"),
            (10.0, "10"),
            (1000.0, "1000"),
            (2.5, "2.5"),
            (-12.0, "-12"),
            (0.5, "0.5"),
            (100_000.0, "100000"),
            (1_000_000.0, "1e+06"),
            (0.00001, "1e-05"),
            (12.345_678, "12.3457"),
        ] {
            assert_eq!(g(value), text);
        }
    }

    #[test]
    fn missing_classes_hand_their_share_on() {
        let ideal = Mix::from([("equity".into(), 0.0), ("debt".into(), 100.0)]);
        assert!(adjust_mix(&ideal, &BTreeSet::new()).is_empty());
        let moved = adjust_mix(&ideal, &BTreeSet::from(["equity", "gold"]));
        assert_eq!(
            moved,
            Mix::from([("equity".into(), 50.0), ("gold".into(), 50.0)])
        );
    }

    #[test]
    fn a_figure_that_could_not_be_worked_out_fails_the_screen() {
        let metrics = |volatility_pct: f64, sortino: f64| AssetMetrics {
            volatility_pct,
            sortino_ratio: Some(sortino),
            history_years: Some(6.0),
            ..serde_json::from_str(
                r#"{"ticker":"A","name":"A","last_price_inr":1.0,"return_1y_pct":1.0,
                    "volatility_pct":1.0,"sharpe_ratio":1.0,"trend":"Up",
                    "instrument_type":"Stocks"}"#,
            )
            .unwrap()
        };
        assert!(gate(&metrics(10.0, 1.0), 3.0, 30.0, -50.0).is_none());
        for bad in [metrics(f64::NAN, 1.0), metrics(10.0, f64::INFINITY)] {
            assert!(matches!(
                gate(&bad, 3.0, 30.0, -50.0),
                Some(Rejection::History)
            ));
        }
    }

    #[test]
    fn a_debt_fund_that_hardly_moves_is_not_scored_by_its_ratios() {
        let row = |swing: f64, sharpe: f64| {
            BTreeMap::from([("vol_hist_pct", swing), ("sharpe_hist", sharpe)])
        };
        let weights = BTreeMap::from([("sharpe_hist".to_string(), 1.0)]);
        let mut rows = [row(0.2, 9.0), row(3.0, 1.0), row(15.0, 2.0), row(16.0, 1.0)];
        score_with_safety(&mut rows, &[DEBT, DEBT, EQUITY, EQUITY], &weights);
        assert!(!rows[0].contains_key("sharpe_hist"));
        assert!(rows[1].contains_key("sharpe_hist") && rows[2].contains_key("sharpe_hist"));
    }

    #[test]
    fn a_theme_is_never_held_under_five_years_and_is_from_five() {
        let theme = Traits {
            class: EQUITY,
            ticker: "1",
            name: "ABC Pharma Fund",
            category: Some("Equity Scheme - Sectoral/ Thematic"),
            thematic: true,
        };
        assert!(never_held(&theme, 4.0, "Aggressive").is_some());
        assert!(never_held(&theme, 5.0, "Moderate").is_none());
    }
}
