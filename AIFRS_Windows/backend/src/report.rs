//! The report: the prompt for the AI provider, the plain report used without
//! one, and the disclaimer that code puts on both.

use crate::analysis::scoring::g;
use crate::backtest::simulation::rupees;
use crate::model::AfterInflation;
use crate::model::{
    AssetMetrics, BacktestSummary, GoalAssessment, GoalOutcome, PortfolioPosition, Rebalancing,
    Risk, UserPrefs,
};
use crate::rates::Rates;
use jiff::civil::Date;
use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::LazyLock;

/// The same file the installer, the app and the README show.
pub const DISCLAIMER: &str = include_str!("../../legal/DISCLAIMER.txt");
/// The same statements, for a report that no AI wrote.
pub const DISCLAIMER_NO_AI: &str = include_str!("../../legal/DISCLAIMER_NO_AI.txt");
pub const SHORT_NOTICE: &str = include_str!("../../legal/SHORT_NOTICE.txt");

const TOP_SCREENED_IN_PROMPT: usize = 5;
const DISCLAIMER_HEADING: &str = "# **Disclaimer**";

/// Everything a report is written from.
pub struct Facts<'a> {
    pub metrics: &'a [AssetMetrics],
    pub prefs: &'a UserPrefs,
    pub assessment: &'a GoalAssessment,
    pub portfolio: &'a [PortfolioPosition],
    pub backtest: &'a BacktestSummary,
    /// The rates it was made with and what inflation did over the backtest.
    pub rates: Option<&'a Rates>,
    pub after_inflation: Option<&'a AfterInflation>,
    pub date: Date,
}

fn profile_line(facts: &Facts) -> String {
    let risk = match &facts.prefs.risk {
        Risk::One(level) => level.clone(),
        Risk::Range(low, high) => format!("{low} to {high}"),
    };
    format!(
        "{risk} risk | Target: {}% a year | {} years | Goal: {}",
        facts.prefs.target_return,
        g(facts.assessment.horizon_years),
        facts.assessment.goal_label
    )
}

fn date_line(date: Date) -> String {
    format!("**Date:** {}", date.strftime("%-d %b %Y"))
}

/// Drops absent values, so the model is not told about them.
fn without_nulls(value: impl Serialize) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                map.retain(|_, v| !v.is_null());
                map.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(value).unwrap_or(Value::Null);
    strip(&mut value);
    value
}

pub fn fact_sheet(facts: &Facts) -> Value {
    let mut backtest = without_nulls(facts.backtest);
    // A rate that converted no amount is not worth telling the model about.
    if facts
        .backtest
        .goal_outcome
        .as_ref()
        .is_some_and(|o| !o.has_todays_figures())
        && let Some(outcome) = backtest
            .get_mut("goal_outcome")
            .and_then(|o| o.as_object_mut())
    {
        outcome.remove("inflation_pct");
    }
    if let Some(map) = backtest.as_object_mut() {
        map.remove("curve");
    }
    let top = &facts.metrics[..facts.metrics.len().min(TOP_SCREENED_IN_PROMPT)];
    let mut sheet = json!({
        "goal": {
            "type": facts.assessment.goal_label,
            "horizon_years": facts.assessment.horizon_years,
            "target_return": facts.prefs.target_return,
            "target_amount_inr": facts.prefs.target_amount,
            "capital_inr": facts.prefs.capital,
        },
        "target_asset_class_mix_pct": facts.assessment.target_mix,
        "limits_applied": facts.assessment.constraints,
        "warnings": facts.assessment.warnings,
        "illustrative_portfolio": without_nulls(facts.portfolio),
        "backtest": backtest,
        "highest_scoring_in_screen": without_nulls(top),
    });
    // Named only when given, so that other runs are described as before.
    for (name, value) in [
        ("monthly_investment_inr", facts.prefs.monthly_sip),
        ("yearly_step_up_pct", facts.prefs.step_up_pct),
    ] {
        if let Some(value) = value {
            sheet["goal"][name] = json!(value);
        }
    }
    let converted = facts.backtest.goal_outcome.as_ref();
    if let Some(rate) = facts.prefs.inflation_pct
        && converted.is_some_and(|o| o.has_todays_figures())
    {
        sheet["goal"]["assumed_inflation_pct"] = json!(rate);
        sheet["goal"]["target_amount_is_in"] = json!(if facts.prefs.target_in_todays_money {
            "today's rupees"
        } else {
            "the rupees of the day the horizon ends"
        });
    }
    // Rates are given only with their dates, so none can be passed off as today's.
    if let Some(rates) = facts.rates {
        sheet["rates"] = rates
            .rates
            .iter()
            .map(|r| {
                json!({"name": r.label, "value_pct": r.value_pct, "dated": r.as_of, "source": r.source})
            })
            .collect();
    }
    if let Some(real) = facts.after_inflation {
        sheet["backtest_after_inflation"] = json!(real);
    }
    drop_meaningless_ratios(&mut sheet);
    format_figures(&mut sheet);
    if facts
        .backtest
        .goal_outcome
        .as_ref()
        .is_some_and(GoalOutcome::needs_no_growth)
    {
        let outcome = &mut sheet["backtest"]["goal_outcome"];
        note_no_growth(outcome);
        if let Some(after) = outcome.get_mut("after_tax") {
            note_no_growth(after);
        }
    }
    sheet
}

const NEEDS_NO_GROWTH: &str = "needs no growth: the target is no more than the money put in";

/// Below this many per cent of swings a year, a ratio of return to swings means nothing.
const RATIO_FLOOR_PCT: f64 = 1.0;

/// The model is not given a ratio that the screen itself shows as "n/a".
fn drop_meaningless_ratios(value: &mut Value) {
    match value {
        Value::Object(map) => {
            let below = |v: &Value| v.as_f64().is_some_and(|v| v < RATIO_FLOOR_PCT);
            let lately = map.get("volatility_pct").is_some_and(below);
            let history = map.get("vol_hist_pct").map_or(lately, below);
            for (name, still) in [
                ("sharpe_ratio", lately),
                ("sharpe_hist", history),
                ("sortino_ratio", history),
            ] {
                if still {
                    map.remove(name);
                }
            }
            map.values_mut().for_each(drop_meaningless_ratios);
        }
        Value::Array(items) => items.iter_mut().for_each(drop_meaningless_ratios),
        _ => {}
    }
}

/// A chance as a whole percentage, never "0%" for something that can happen.
fn percent_of(share: f64) -> String {
    let written = format!("{:.0}%", share * 100.0);
    if written == "0%" && share > 0.0 {
        "less than 1%".into()
    } else {
        written
    }
}

/// A target no larger than the money put in: certain ones need no growth, the
/// others keep their chance, as money can be lost.
fn chance_words(chance: &str) -> String {
    if chance == "100%" {
        NEEDS_NO_GROWTH.to_string()
    } else {
        format!("{chance}, although the target {NEEDS_NO_GROWTH}")
    }
}

fn note_no_growth(outcome: &mut Value) {
    if let Some(chance) = outcome.get_mut("probability_of_target")
        && let Some(written) = chance.as_str().map(chance_words)
    {
        *chance = json!(written);
    }
}

/// Rupee amounts and chances are written out as they are to be quoted, so that the model
/// does not write them its own way.
fn format_figures(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (name, item) in map.iter_mut() {
                match item.as_f64() {
                    // Smaller amounts are prices, where the paise matter.
                    Some(amount) if name.ends_with("_inr") && amount.abs() >= 1000.0 => {
                        *item = json!(rupees(amount));
                    }
                    Some(share) if name.starts_with("probability_") => {
                        *item = json!(percent_of(share));
                    }
                    _ => format_figures(item),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(format_figures),
        _ => {}
    }
}

pub fn prompt(facts: &Facts) -> String {
    format!(
        r#"You write plain-language summaries of the results of a screening and backtesting tool for the Indian market, for information and education.

**Fact Sheet (JSON) -- the goal, the limits applied, the illustrative portfolio and its backtest:**
{sheet}

**Task:**
Write a structured report following the EXACT format below. The app separately shows the portfolio table, the backtest charts and the highest-scoring instruments, so do NOT list individual holdings or rank them yourself -- explain what the numbers mean for this goal.

**Required Output Format:**

{date}
**Profile:** {profile}

---

# **Summary**
(Max 120 words: how the target mix relates to this goal and horizon, and what the backtest shows about it.)

# **How the Illustrative Portfolio Is Built**
(Max 120 words: how the asset classes fit together, and why the mix differs from a list of the highest past returns.)

# **What the Backtest Shows**
(Max 120 words: give after_tax and rebalancing figures beside those before tax and costs, as estimates resting on assumptions. Figures in today's rupees rest on the assumed inflation rate, so say it is an assumption. Monthly amounts in the fact sheet are simulation results only; never tell the person to start, raise or make any investment. Cover the illustrative portfolio against its benchmark, the worst fall, and the simulated chance of reaching the goal if one is given. The headline backtest holds today's picks over history they were chosen from, so it flatters them. If the fact sheet has an out_of_sample result (the whole rule re-run as it would have run each past year), give those figures against their benchmark and say how many years the rule beat it; treat that as the fairer guide. Quote an interest or inflation rate only with the date the fact sheet gives it, never forecast one, and never use one to predict share prices. If the fact sheet has backtest_after_inflation, give those figures beside the ones before inflation.)

# **Indian Market Context**
(Max 50 words: general factors such as inflation, RBI policy and sector growth. No forecasts.)

# **Risk Factors**
(Max 80 words: volatility, drawdown, and every item in the fact sheet's warnings and limitations that matters here.)

**Constraints:**
- **You are not an investment adviser or research analyst.** Never tell the reader to buy, sell, hold or invest in anything. Do not recommend, suggest or advise any action. Give no price targets, and promise or predict no returns.
- **Do not write a disclaimer.** The app adds its own.
- **Tone:** formal, factual and honest about limits.
- **Currency:** use the ₹ symbol.
- **Data:** use only numbers that appear in the fact sheet, quoted as given: copy each rupee amount and percentage exactly as written, with its ₹ sign and commas. Never invent, estimate or recompute figures. Describe the backtest as historical and the goal probability as a simulation, not a promise. If the fact sheet has warnings, reflect them.
"#,
        sheet = fact_sheet(facts),
        date = date_line(facts.date),
        profile = profile_line(facts),
    )
}

/// The figures restated without commentary. `notice` says why there is none.
pub fn plain(facts: &Facts, notice: &str) -> String {
    let assessment = facts.assessment;
    let backtest = facts.backtest;
    let stats = &backtest.portfolio;
    let mix: Vec<String> = assessment
        .target_mix
        .iter()
        .map(|(name, pct)| {
            let name = if name == crate::analysis::goals::CASH {
                "not invested"
            } else {
                name
            };
            format!("{}% {name}", g(*pct))
        })
        .collect();
    let mut lines = vec![
        date_line(facts.date),
        format!("**Profile:** {}", profile_line(facts)),
        String::new(),
        format!("> {notice}"),
        String::new(),
        "---".into(),
        String::new(),
        "# **Summary**".into(),
        format!(
            "For a {}-year {} goal the target mix is {}, with each holding limited to {}% volatility and a worst fall no deeper than {}%.",
            g(assessment.horizon_years),
            assessment.goal_label.to_lowercase(),
            mix.join(", "),
            g(assessment.effective_max_volatility_pct),
            g(assessment.max_drawdown_limit_pct.abs()),
        ),
        // The holdings themselves are in the table shown and saved above this report.
        String::new(),
    ];
    lines.push("# **What the Backtest Shows**".into());
    let benchmark = backtest.benchmark.as_ref().map_or(".".into(), |b| {
        format!(", which returned {}% a year.", g(b.cagr_pct))
    });
    lines.push(format!(
        "Over {} years ({} to {}) this portfolio returned {}% a year with {}% volatility and a worst fall of {}%. Benchmark: {}{benchmark}",
        g(backtest.years),
        backtest.start,
        backtest.end,
        g(stats.cagr_pct),
        g(stats.volatility_pct),
        g(stats.max_drawdown_pct.abs()),
        backtest.benchmark_label,
    ));
    if let Some(outcome) = &backtest.goal_outcome
        && let Some(probability) = outcome.probability_of_target
    {
        let mut chance = percent_of(probability);
        if outcome.needs_no_growth() {
            chance = chance_words(&chance);
        }
        lines.push(format!(
            "Simulated chance of reaching the goal ({}): {chance}.",
            outcome.target_description,
        ));
    }
    if let Some(outcome) = &backtest.goal_outcome {
        if let (Some(sip), Some(invested)) = (outcome.monthly_sip_inr, outcome.invested_inr) {
            let rising = outcome
                .step_up_pct
                .map_or(String::new(), |p| format!(", rising {}% a year", g(p)));
            lines.push(format!(
                "The simulation invests {} a month{rising}: {} put in over {} years.",
                rupees(sip),
                rupees(invested),
                g(outcome.horizon_years),
            ));
        }
        if let Some(rate) = outcome.inflation_pct {
            if let (Some(today), Some(then)) = (
                outcome.target_today_inr,
                outcome.target_inr.or(outcome.needed_for_inr),
            ) {
                lines.push(format!(
                    "At an assumed {}% inflation a year, {} in {} years is {} in today's rupees.",
                    g(rate),
                    rupees(then),
                    g(outcome.horizon_years),
                    rupees(today),
                ));
            }
            if let (Some(poor), Some(typical), Some(good)) = (
                outcome.p10_today_inr,
                outcome.p50_today_inr,
                outcome.p90_today_inr,
            ) {
                lines.push(format!(
                    "Poor, typical and good outcomes in today's rupees, at {}% inflation: {}, {} and {}.",
                    g(rate),
                    rupees(poor),
                    rupees(typical),
                    rupees(good),
                ));
            }
        }
        if let Some(after) = &outcome.after_tax {
            lines.push(format!(
                "Typical outcome after tax and costs: {} (before them {}; costs {}, tax {}). Poor: {} after. Good: {} after.",
                rupees(after.typical.after_inr),
                rupees(after.typical.before_inr),
                rupees(after.typical.costs_inr),
                rupees(after.typical.tax_inr),
                rupees(after.poor.after_inr),
                rupees(after.good.after_inr),
            ));
            if let Some(chance) = after.probability_of_target {
                let mut chance = percent_of(chance);
                if outcome.needs_no_growth() {
                    chance = chance_words(&chance);
                }
                lines.push(format!(
                    "Simulated chance of reaching the target after tax and costs: {chance}."
                ));
            }
        }
        if let (Some(target), Some(half), Some(likely)) = (
            outcome.needed_for_inr,
            outcome.needed_monthly_inr,
            outcome.needed_monthly_likely_inr,
        ) {
            let stepped = outcome.step_up_pct.map_or(String::new(), |p| {
                format!(", stepped up {}% every 12 months", g(p))
            });
            let pre_tax = if outcome.after_tax.is_some() {
                " The amounts are before tax and costs."
            } else {
                ""
            };
            lines.push(format!(
                "Monthly amount that reached {} in half of the simulations: {}; in eight of ten: {}. These are invested at the start of each month{stepped}. Another run draws new random futures, so its chance can differ by a point or two.{pre_tax}",
                rupees(target),
                rupees(half),
                rupees(likely),
            ));
        }
    }
    let mut assumed = Vec::new();
    if let Some(rebalancing) = &backtest.rebalancing {
        lines.extend(tax_lines(rebalancing, jiff::Zoned::now().date()));
        assumed.extend(rebalancing.assumptions.iter().map(|a| format!("- {a}")));
    }
    if let Some(oos) = &backtest.out_of_sample {
        let against = oos.benchmark.as_ref().map_or(".".into(), |b| {
            format!(
                " against {}% for the benchmark and beat the benchmark in {} of them.",
                g(b.cagr_pct),
                oos.periods_beating_benchmark
            )
        });
        lines.push(format!(
            "Re-running the whole rule as it would have run in each of {} past years, it returned {}% a year{against}",
            oos.periods,
            g(oos.portfolio.cagr_pct),
        ));
    }
    lines.push(String::new());
    lines.push("# **Risk Factors**".into());
    lines.extend(
        assessment
            .warnings
            .iter()
            .chain(&backtest.limitations)
            .map(|w| format!("- {w}")),
    );
    // Last, so that the sources do not stand between the figures.
    if !assumed.is_empty() {
        lines.push(String::new());
        lines.push("# **Tax Assumptions and Sources**".into());
        lines.extend(assumed);
    }
    signed(&lines.join("\n"), DISCLAIMER_NO_AI)
}

static ADVICE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)
        \b(?:we|i)\s+(?:strongly\s+)?(?:recommend|advise|suggest)\b
        | \b(?:you|investors?)\s+(?:should|must|ought\s+to|needs?\s+to|ha(?:ve|s)\s+to|(?:would|will|may|might)\s+(?:need|have|want)\s+to)\s+(?:(?:also|now|consider)\s+)?(?:buy|sell|hold|invest|allocat|purchas|exit|accumulat|start|begin|increas|rais|step|top)
        | \bconsider\s+(?:buying|selling|investing|starting|increasing|raising|stepping\s+up|topping\s+up)\b
        | \b(?:start|begin|increase|raise|step\s+up|top\s+up)\s+(?:(?:a|an|the|your|this)\s+)?(?:monthly\s+)?(?:sip\b|monthly\s+(?:investment|amount|contribution|instalment))
        | \b(?:strong\s+)?(?:buy|sell|hold)\s+(?:rating|call|recommendation)\b
        | \bstrong\s+(?:buy|sell)\b
        | \b(?:price\s+target|target\s+price)s?\b
        | \bguaranteed\s+(?:returns?|profits?|income|gains?)\b
        | \b(?:is|are)\s+recommended\b
        ",
    )
    .expect("a valid pattern")
});

/// The only ways of denying a phrase that are accepted, each ending right before
/// it, so a "no" or "not" about something else excuses nothing. A list such as
/// "a buy, sell or" may come between. Anything doubtful counts as advice: the
/// cost is only the plain report.
static DENIAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)
        (?:
            (?:\bnot|n['’]t|\bneither)\s+(?:a|an|any)
          | \b(?:is|are)\s+not
          | \bno
          | \bwithout(?:\s+any)?
          | \bnothing\s+(?:here|in\s+this\s+(?:report|summary|overview))\s+is\s+(?:a|an)
          | (?:\bnot|n['’]t|\bnever|\bcannot
              |\bno\s+(?:strategy|investment|fund|mix|portfolio|product|security|instrument
                        |report|summary|overview)(?:\s+here)?)
            \s+(?:offers?|gives?|promises?|provides?|contains?|makes?|includes?|issues?)
            (?:\s+(?:a|an|any))?
        )
        \s+
        (?:
            (?:strong\s+)?(?:buy|sell|hold|price\s+targets?|target\s+prices?)
            (?:\s+(?:rating|call|recommendation)s?)?
            (?:\s*[,/]\s*(?:(?:or|nor)\s+)?|\s+(?:or|nor)\s+)
            (?:(?:a|an)\s+)?
        )*
        $
        ",
    )
    .expect("a valid pattern")
});

/// Whether the phrase at `start` is being denied, as in "gives no price targets".
/// A phrase with its own subject ("we recommend") is never taken as denied.
fn denied(text: &str, start: usize, phrase: &str) -> bool {
    let first = phrase.split_whitespace().next().unwrap_or_default();
    if ["we", "i", "you", "investor", "investors"]
        .iter()
        .any(|subject| first.eq_ignore_ascii_case(subject))
    {
        return false;
    }
    // "Is this not a strong buy?" denies nothing.
    let asked = text[start..]
        .find(['.', '!', '?', '\n'])
        .is_some_and(|end| text[start + end..].starts_with('?'));
    !asked && DENIAL.is_match(&text[..start])
}

/// The first words in `text` that read as advice, a price target or a promise.
pub fn advice_wording(text: &str) -> Option<&str> {
    ADVICE
        .find_iter(text)
        .find(|found| !denied(text, found.start(), found.as_str()))
        .map(|found| found.as_str())
}

/// The text without any disclaimer section of its own.
pub fn without_disclaimer(text: &str) -> String {
    let mut kept = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        let heading = trimmed.starts_with('#') || trimmed.starts_with("**");
        if heading {
            let title = trimmed.trim_matches(['#', '*', ' ', ':']).to_lowercase();
            inside = title.starts_with("disclaimer");
        }
        if !inside {
            kept.push(line);
        }
    }
    kept.join("\n")
}

/// Removes any disclaimer the text carries and appends ours.
pub fn with_disclaimer(text: &str) -> String {
    signed(text, DISCLAIMER)
}

fn signed(text: &str, disclaimer: &str) -> String {
    let body = without_disclaimer(text);
    let body = body.trim_end().trim_end_matches("---").trim_end();
    format!(
        "{body}\n\n---\n\n{DISCLAIMER_HEADING}\n{}\n",
        disclaimer.trim()
    )
}

/// What rebalancing cost, the assumptions behind every after-tax figure, and a
/// notice once `today` is past the tax year they are from.
fn tax_lines(rebalancing: &Rebalancing, today: jiff::civil::Date) -> Vec<String> {
    let small = if rebalancing.before_cagr_pct == rebalancing.after_tax_cagr_pct {
        " The difference is less than 0.01 points a year."
    } else {
        ""
    };
    let mut lines = vec![format!(
        "Yearly rebalancing: {}% a year before tax and costs, {}% after the costs of rebalancing, {}% after those and the tax on rebalancing.{small} This is not the return after tax: tax on selling at the end is not in it.",
        g(rebalancing.before_cagr_pct),
        g(rebalancing.after_costs_cagr_pct),
        g(rebalancing.after_tax_cagr_pct),
    )];
    if rebalancing
        .rules_valid_to
        .parse()
        .is_ok_and(|end: jiff::civil::Date| today > end)
    {
        lines.push(format!(
            "The tax rules used are for tax year {} and may be out of date.",
            rebalancing.rules_year
        ));
    }
    lines
}

#[cfg(test)]
mod tax_line_tests {
    use super::*;

    #[test]
    fn rules_from_a_past_year_are_pointed_out() {
        let rebalancing = Rebalancing {
            before_cagr_pct: 10.0,
            after_costs_cagr_pct: 9.9,
            after_tax_cagr_pct: 9.5,
            rules_year: "2026-27".into(),
            rules_valid_to: "2027-03-31".into(),
            assumptions: vec!["One.".into()],
        };
        let said = |day| tax_lines(&rebalancing, day).join("\n");
        assert!(!said(jiff::civil::date(2027, 3, 31)).contains("out of date"));
        assert!(said(jiff::civil::date(2027, 4, 1)).contains("out of date"));
        assert!(said(jiff::civil::date(2027, 4, 1)).ends_with("may be out of date."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_reach_the_model_already_written_out() {
        let mut sheet = json!({
            "goal": {"capital_inr": 1000000.0, "horizon_years": 25.0},
            "backtest": {"goal_outcome": {"probability_of_target": 1.0, "p50_inr": 5967165.51}},
            "illustrative_portfolio": [{"last_price_inr": 98.75}],
        });
        format_figures(&mut sheet);
        assert_eq!(sheet["goal"]["capital_inr"], "₹10,00,000");
        assert_eq!(sheet["goal"]["horizon_years"], 25.0);
        assert_eq!(sheet["backtest"]["goal_outcome"]["p50_inr"], "₹59,67,166");
        assert_eq!(
            sheet["backtest"]["goal_outcome"]["probability_of_target"],
            "100%"
        );
        assert_eq!(sheet["illustrative_portfolio"][0]["last_price_inr"], 98.75);
    }

    #[test]
    fn a_still_funds_ratios_are_not_sent() {
        let mut rows = json!([{"volatility_pct": 0.0, "vol_hist_pct": 0.2, "sharpe_ratio": 3487.2, "sharpe_hist": 900.0, "sortino_ratio": 5000.0}]);
        drop_meaningless_ratios(&mut rows);
        assert_eq!(rows, json!([{"volatility_pct": 0.0, "vol_hist_pct": 0.2}]));
        // The whole portfolio's figures too.
        let mut whole = json!({"portfolio": {"volatility_pct": 0.2, "sharpe_ratio": 30.0, "sortino_ratio": 40.0}, "benchmark": {"volatility_pct": 12.0, "sharpe_ratio": 0.5}});
        drop_meaningless_ratios(&mut whole);
        assert_eq!(
            whole,
            json!({"portfolio": {"volatility_pct": 0.2}, "benchmark": {"volatility_pct": 12.0, "sharpe_ratio": 0.5}})
        );
    }

    #[test]
    fn a_small_chance_is_not_shown_as_none() {
        assert_eq!(percent_of(0.004), "less than 1%");
        assert_eq!(percent_of(0.0), "0%");
        assert_eq!(percent_of(0.62), "62%");
    }

    #[test]
    fn a_chance_below_certain_keeps_its_number() {
        assert_eq!(chance_words("100%"), NEEDS_NO_GROWTH);
        assert!(chance_words("75%").starts_with("75%, "));
    }

    #[test]
    fn both_disclaimers_make_the_same_statements() {
        let rest =
            |text: &str| text[text.find("It is not investment advice").unwrap()..].to_string();
        assert_eq!(rest(DISCLAIMER), rest(DISCLAIMER_NO_AI));
        assert!(DISCLAIMER.starts_with("This is an AI-generated overview"));
        assert!(!DISCLAIMER_NO_AI.contains("AI-generated"));
    }

    #[test]
    fn a_disclaimer_is_appended_and_a_models_own_one_replaced() {
        let report =
            with_disclaimer("# **Summary**\nFine.\n\n---\n# **Disclaimer**\n\"Trust me.\"");
        assert!(!report.contains("Trust me"));
        assert_eq!(report.matches(DISCLAIMER_HEADING).count(), 1);
        assert!(report.contains(DISCLAIMER.trim()));
        assert_eq!(with_disclaimer(&report), report);
        let inline = with_disclaimer("Text\n**Disclaimer:** nothing here\nmore\n# Risks\nx");
        assert!(inline.contains("# Risks") && !inline.contains("nothing here"));
        assert!(with_disclaimer("").contains(DISCLAIMER.trim()));
    }

    #[test]
    fn advice_wording_is_recognised() {
        for text in [
            "We recommend this fund.",
            "Investors should buy now",
            "You should consider investing more",
            "A strong buy",
            "Our 12-month price target is higher",
            "This offers guaranteed returns",
            "A SIP is recommended",
            "You should increase your SIP to ₹17,500.",
            "You should start a SIP of ₹17,500 a month.",
            "To reach the goal, increase your monthly SIP to ₹17,500.",
            "Consider raising the monthly investment to ₹17,500.",
            "You need to invest ₹17,500 a month to reach ₹50 lakh.",
            "You would have to step up the amount.",
            "Start a SIP today.",
        ] {
            assert!(advice_wording(text).is_some(), "{text}");
        }
        for text in [
            "The illustrative portfolio held 60% equity.",
            "Past performance does not guarantee future results.",
            "Annual rebalancing would sell part of the winners.",
            "₹17,500 a month reached the target in 8 of 10 simulations.",
            "The step-up raises the monthly investment once a year.",
            "A monthly investment of ₹10,000, rising 10% a year, was simulated.",
        ] {
            assert_eq!(advice_wording(text), None, "{text}");
        }
    }

    #[test]
    fn the_disclaimer_says_what_it_must() {
        for required in [
            "information and education only",
            "not investment advice",
            "buy, sell or hold",
            "not registered with SEBI",
            "past performance does not guarantee",
            "market risks",
            "SEBI-registered investment adviser",
        ] {
            assert!(DISCLAIMER.contains(required), "{required}");
        }
        for claim in ["compliant", "approved", "exempt"] {
            assert!(!DISCLAIMER.contains(claim), "{claim}");
        }
        assert!(SHORT_NOTICE.contains("Not investment advice"));
    }

    #[test]
    fn denying_advice_is_not_advice() {
        for text in [
            "This summary is not a buy, sell or hold recommendation.",
            "It gives no price targets.",
            "No strategy here offers guaranteed returns.",
            "Nothing here is a strong buy or a target price",
            "This isn't a buy call.",
            "We do not offer guaranteed returns.",
            "This is neither a buy call nor a sell call.",
            "These are not guaranteed returns.",
        ] {
            assert_eq!(advice_wording(text), None, "{text}");
        }
        for text in [
            "Without doubt, a strong buy",
            "Not only a strong buy",
            "No fees. Our price target is higher",
            "This is not investment advice, but it is a strong buy",
            "No question: we recommend this fund",
            "With no lock-in, this fund is a strong buy.",
            "You cannot go wrong with the guaranteed returns of this mix.",
            "This fund is not risky and gives guaranteed returns.",
            "The mix is not aggressive, and staying invested is recommended.",
            "No other mix here offers such guaranteed returns.",
            "This is not merely a strong buy.",
            "This is not just a strong buy.",
            "Is this not a strong buy?",
            "It gives no price targets. Guaranteed returns await.",
        ] {
            assert!(advice_wording(text).is_some(), "{text}");
        }
    }
}
