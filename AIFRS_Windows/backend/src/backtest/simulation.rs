//! Goal-outcome Monte Carlo: a stationary bootstrap of the portfolio's own monthly
//! returns, so volatility clustering and fat tails carry into the simulated futures.
//! A port of `backend/backtest/simulation.py`.

use crate::backtest::random::Pcg64;
use crate::backtest::tax::{self, Gains, Kind, Lot, Rules, Sale};
use crate::model::GoalOutcome;
use crate::model::{AfterCase, AfterTax, TaxChoice};
use crate::num;
use crate::series::Series;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;

pub const DEFAULT_PATHS: usize = 5000;
const MEAN_BLOCK_MONTHS: f64 = 6.0;
const MIN_MONTHLY_RETURNS: usize = 24;
pub(crate) const MAX_HORIZON_YEARS: f64 = 40.0;

pub fn seed_from(text: &str) -> u32 {
    let digest = Sha256::digest(text.as_bytes());
    u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]])
}

pub fn monthly_returns(curve: &Series) -> Vec<f64> {
    curve.month_ends().returns()
}

/// What monthly returns compound to over a year, in percent.
pub fn annual_return_pct(returns: &[f64]) -> f64 {
    let logs: Vec<f64> = returns.iter().map(|r| r.ln_1p()).collect();
    (12.0 * num::mean(&logs)).exp_m1() * 100.0
}

/// Shifts monthly returns down, never up, so they compound to no more than
/// `ceiling_pct` a year. The swings from month to month are kept.
pub fn cap_annual_return(returns: &[f64], ceiling_pct: f64) -> Vec<f64> {
    let logs: Vec<f64> = returns.iter().map(|r| r.ln_1p()).collect();
    let excess = num::mean(&logs) - (ceiling_pct / 100.0).ln_1p() / 12.0;
    if excess > 0.0 {
        logs.iter().map(|l| (l - excess).exp_m1()).collect()
    } else {
        returns.to_vec()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SimulationResult {
    pub paths: usize,
    pub p10_multiple: f64,
    pub p50_multiple: f64,
    pub p90_multiple: f64,
    pub probability_of_loss: f64,
    pub probability_of_target: Option<f64>,
}

/// What each simulated future made of the money.
struct Paths {
    /// What one rupee put in at the start became.
    lump: Vec<f64>,
    /// What instalments of one rupee a month, stepped up yearly, became.
    monthly: Vec<f64>,
}

pub fn months_of(years: f64) -> usize {
    ((years.min(MAX_HORIZON_YEARS) * 12.0).round_ties_even() as usize).max(1)
}

/// The instalment in a month (from 0), as a multiple of the first year's.
pub(crate) fn instalment(month: usize, step_up_pct: f64) -> f64 {
    let years = i32::try_from(month / 12).expect("horizons are short");
    (1.0 + step_up_pct / 100.0).powi(years)
}

/// Resamples blocks of months: `each` is given, month by month, which past month
/// every path relives.
fn walk(n: usize, months: usize, paths: usize, seed: u32, mut each: impl FnMut(usize, &[usize])) {
    let mut rng = Pcg64::new(seed);
    let restart_probability = 1.0 / MEAN_BLOCK_MONTHS;
    let n32 = u32::try_from(n).expect("monthly returns are few");

    let mut index: Vec<usize> = (0..paths)
        .map(|_| rng.integer_below(n32) as usize)
        .collect();
    let mut restarts = vec![false; paths];
    for month in 0..months {
        each(month, &index);
        // NumPy draws every restart flag first, then a fresh start for every path.
        for flag in &mut restarts {
            *flag = rng.random() < restart_probability;
        }
        for (i, &restart) in index.iter_mut().zip(&restarts) {
            let fresh = rng.integer_below(n32) as usize;
            *i = if restart { fresh } else { (*i + 1) % n };
        }
    }
}

/// The futures both figures are read from, so that the instalments ride the
/// same markets as the one-time investment. Instalments go in as each month starts.
fn draw(returns: &[f64], years: f64, step_up_pct: f64, paths: usize, seed: u32) -> Option<Paths> {
    let n = returns.len();
    if n < MIN_MONTHLY_RETURNS || years <= 0.0 {
        return None;
    }
    let mut lump = vec![1.0f64; paths];
    let mut monthly = vec![0.0f64; paths];
    walk(n, months_of(years), paths, seed, |month, index| {
        let paid = instalment(month, step_up_pct);
        for ((value, saved), &i) in lump.iter_mut().zip(&mut monthly).zip(index) {
            *value *= 1.0 + returns[i];
            *saved = (*saved + paid) * (1.0 + returns[i]);
        }
    });
    Some(Paths { lump, monthly })
}

/// The percentiles and chances of a set of final values. A loss is ending below
/// what was put in.
fn summarise(mut values: Vec<f64>, put_in: f64, target: Option<f64>) -> SimulationResult {
    let paths = values.len();
    let share = |test: &dyn Fn(f64) -> bool| {
        values.iter().filter(|v| test(**v)).count() as f64 / paths as f64
    };
    let probability_of_loss = share(&|v| v < put_in);
    let probability_of_target = target.map(|t| share(&|v| v >= t));
    values.sort_by(f64::total_cmp);
    SimulationResult {
        paths,
        p10_multiple: num::percentile_of_sorted(&values, 10.0) / put_in,
        p50_multiple: num::percentile_of_sorted(&values, 50.0) / put_in,
        p90_multiple: num::percentile_of_sorted(&values, 90.0) / put_in,
        probability_of_loss,
        probability_of_target,
    }
}

/// Monthly amounts already agreed and returns already in hand: what a saved plan
/// is measured with.
pub struct PlanPaths<'a> {
    pub history: &'a [f64],
    pub ceiling_pct: f64,
    pub monthly_sip: f64,
    pub step_up_pct: f64,
    pub seed_text: &'a str,
}

impl PlanPaths<'_> {
    fn returns(&self) -> Option<Vec<f64>> {
        (self.history.len() >= MIN_MONTHLY_RETURNS)
            .then(|| cap_annual_return(self.history, self.ceiling_pct))
    }

    /// Walks every future for `months`, starting `elapsed` months into the plan
    /// with `value` rupees, and shows the values after each month. `paid_in`
    /// says the first month's instalment is already part of `value`.
    fn follow(
        &self,
        value: f64,
        elapsed: usize,
        months: usize,
        paid_in: bool,
        mut each: impl FnMut(usize, &[f64]),
    ) -> Option<()> {
        let returns = self.returns()?;
        let mut values = vec![value; DEFAULT_PATHS];
        let seed = seed_from(self.seed_text);
        walk(
            returns.len(),
            months,
            DEFAULT_PATHS,
            seed,
            |month, index| {
                let paid = if paid_in && month == 0 {
                    0.0
                } else {
                    self.monthly_sip * instalment(elapsed + month, self.step_up_pct)
                };
                for (value, &i) in values.iter_mut().zip(index) {
                    *value = (*value + paid) * (1.0 + returns[i]);
                }
                each(month, &values);
            },
        );
        Some(())
    }

    /// The poor, typical and good value at the end of each month of a plan that
    /// starts with `capital`.
    pub fn ranges(&self, capital: f64, months: usize) -> Option<Vec<[f64; 3]>> {
        let mut ranges = Vec::with_capacity(months);
        self.follow(capital, 0, months, false, |_, values| {
            let mut sorted = values.to_vec();
            sorted.sort_by(f64::total_cmp);
            ranges.push(
                [10.0, 50.0, 90.0].map(|q| num::round(num::percentile_of_sorted(&sorted, q), 2)),
            );
        })?;
        Some(ranges)
    }

    /// The share of futures that end at `target` or more, from `value` rupees
    /// `elapsed` months in, with `months` still to go, the running one counted.
    /// The value includes this month's instalment, which is not added again.
    pub fn chance(&self, value: f64, elapsed: usize, months: usize, target: f64) -> Option<f64> {
        let mut reached = 0;
        self.follow(value, elapsed, months, true, |month, values| {
            if month + 1 == months {
                reached = values.iter().filter(|v| **v >= target).count();
            }
        })?;
        Some(num::round(reached as f64 / DEFAULT_PATHS as f64, 3))
    }
}

pub fn simulate(
    returns: &[f64],
    years: f64,
    target_multiple: Option<f64>,
    paths: usize,
    seed: u32,
) -> Option<SimulationResult> {
    let drawn = draw(returns, years, 0.0, paths, seed)?;
    Some(summarise(drawn.lump, 1.0, target_multiple))
}

/// Up to the next whole rupee, so that investing the figure shown still reaches
/// the target; a whole figure blurred by rounding error stays itself.
fn whole_rupees(amount: f64) -> f64 {
    (amount - 1e-6).ceil().max(0.0)
}

/// The monthly amounts that reach `target` in half and in eight of ten of the
/// futures. A path's final value rises in a straight line with the instalment, so
/// each path has one smallest instalment that reaches it, and the percentiles of
/// those are the answers.
fn needed_monthly(drawn: &Paths, target: f64, capital: f64) -> (f64, f64) {
    let mut needed: Vec<f64> = drawn
        .lump
        .iter()
        .zip(&drawn.monthly)
        .map(|(lump, monthly)| ((target - capital * lump) / monthly).max(0.0))
        .collect();
    needed.sort_by(f64::total_cmp);
    (
        num::percentile_of_sorted(&needed, 50.0),
        num::percentile_of_sorted(&needed, 80.0),
    )
}

/// `₹12,34,567`: Indian grouping, where the Python backend groups in thousands.
pub fn rupees(amount: f64) -> String {
    let digits = format!("{amount:.0}");
    let (sign, digits) = match digits.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", digits.as_str()),
    };
    // The last three digits together, then pairs: 37,00,000.
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        let left = digits.len() - i;
        if i > 0 && (left == 3 || (left > 3 && left % 2 == 1)) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("₹{sign}{grouped}")
}

pub struct GoalInputs<'a> {
    pub horizon_years: f64,
    pub seed_text: &'a str,
    pub capital: Option<f64>,
    pub target_amount: Option<f64>,
    pub target_return_pct: Option<f64>,
    /// The most the portfolio is assumed to earn a year.
    pub return_ceiling_pct: Option<f64>,
    /// Invested every month of the horizon, on top of any capital.
    pub monthly_sip: Option<f64>,
    /// How much the monthly amount rises each year, in percent.
    pub step_up_pct: Option<f64>,
    /// The yearly inflation assumed, in percent.
    pub inflation_pct: Option<f64>,
    /// The target amount is in today's rupees, so it grows with inflation.
    pub target_in_todays_money: bool,
    /// Asks for outcomes after tax and costs.
    pub after_tax: Option<AfterInputs<'a>>,
}

/// What it takes to work outcomes out after tax and costs.
pub struct AfterInputs<'a> {
    pub choice: TaxChoice,
    pub rules: &'a Rules,
    pub holdings: Vec<Holding>,
}

/// One holding as the lot-by-lot replay of a future sees it.
#[derive(Clone, Copy)]
pub struct Holding {
    pub kind: Kind,
    /// Its share of the portfolio, on any scale.
    pub weight: f64,
    /// For a holding already owned: what it cost, as a share of its value
    /// today. The starting amount then buys nothing.
    pub held_at: Option<f64>,
    /// What it grew by in an average month of the tested years: only how this
    /// compares with the other holdings' matters.
    pub growth: f64,
}

/// Simulates the horizon. The target is the rupee amount named (which needs money
/// put in to mean anything), else the stated yearly return on the money put in.
pub fn goal_outcome(curve: &Series, inputs: &GoalInputs) -> Option<GoalOutcome> {
    goal_outcome_from(&monthly_returns(curve), inputs)
}

/// The same from monthly returns already in hand.
pub fn goal_outcome_from(history: &[f64], inputs: &GoalInputs) -> Option<GoalOutcome> {
    goal_outcome_moved(history, inputs, Move::default())
}

/// A change made to the futures of a run, leaving the goal as it was.
#[derive(Clone, Copy, Debug, Default)]
pub struct Move {
    /// Percent the money held now changes in price at once. Instalments are
    /// bought afterwards, so they are not touched.
    pub price_pct: f64,
    /// Percentage points a year added to what the holdings earn from then on.
    pub extra_yearly_pct: f64,
}

pub fn goal_outcome_moved(
    history: &[f64],
    inputs: &GoalInputs,
    moved: Move,
) -> Option<GoalOutcome> {
    let capital = inputs.capital.filter(|c| *c > 0.0);
    let sip = inputs.monthly_sip.filter(|s| *s > 0.0);
    let step_up = inputs.step_up_pct.unwrap_or(0.0).max(0.0);
    let horizon = inputs.horizon_years.min(MAX_HORIZON_YEARS);
    let inflation = inputs.inflation_pct.filter(|p| *p >= 0.0);
    // What a rupee of today's buys for, at the end of the horizon.
    let prices = inflation.map(|p| (1.0 + p / 100.0).powf(horizon));
    let typed = inputs.target_amount.filter(|t| *t != 0.0);
    let target_amount = typed.map(|t| match prices {
        Some(factor) if inputs.target_in_todays_money => num::round(t * factor, 2),
        _ => t,
    });
    let return_target = inputs.target_return_pct.filter(|p| *p > 0.0);
    let months = months_of(horizon);
    // Everything put in: the capital now and every instalment.
    let put_in = sip.map(|s| {
        capital.unwrap_or(0.0) + s * (0..months).map(|m| instalment(m, step_up)).sum::<f64>()
    });

    let mut target = None;
    let mut description = "No target to test: showing the range of outcomes only".to_string();
    if let Some(amount) = target_amount
        && let Some(money) = put_in.or(capital)
    {
        target = Some(amount);
        description = match (sip, capital) {
            (None, _) => format!("Reach {} from {}", rupees(amount), rupees(money)),
            (Some(s), None) => format!("Reach {} with {} a month", rupees(amount), rupees(s)),
            (Some(s), Some(c)) => format!(
                "Reach {} from {} and {} a month",
                rupees(amount),
                rupees(c),
                rupees(s)
            ),
        };
    } else if let Some(pct) = return_target {
        let grown = |years: f64| (1.0 + pct / 100.0).powf(years);
        // Each instalment grows for the months it is invested.
        target = Some(match sip {
            None => capital.unwrap_or(1.0) * grown(horizon),
            Some(s) => {
                capital.unwrap_or(0.0) * grown(months as f64 / 12.0)
                    + (0..months)
                        .map(|m| s * instalment(m, step_up) * grown((months - m) as f64 / 12.0))
                        .sum::<f64>()
            }
        });
        description = format!(
            "Earn {}% a year for {} years",
            crate::analysis::scoring::g(pct),
            crate::analysis::scoring::g(horizon)
        );
    }

    let returns = match inputs.return_ceiling_pct {
        Some(ceiling) if !history.is_empty() => cap_annual_return(history, ceiling),
        _ => history.to_vec(),
    };
    let extra = (1.0 + moved.extra_yearly_pct / 100.0).powf(1.0 / 12.0);
    let returns: Vec<f64> = if moved.extra_yearly_pct == 0.0 {
        returns
    } else {
        returns.iter().map(|r| (1.0 + r) * extra - 1.0).collect()
    };
    let mut drawn = draw(
        &returns,
        inputs.horizon_years,
        step_up,
        DEFAULT_PATHS,
        seed_from(inputs.seed_text),
    )?;
    for value in &mut drawn.lump {
        *value *= 1.0 + moved.price_pct / 100.0;
    }
    let needed = target_amount.map(|t| needed_monthly(&drawn, t, capital.unwrap_or(0.0)));
    // With neither capital nor instalments the figures are multiples of one rupee.
    let money = put_in.or(capital);
    let result = match sip {
        Some(s) => {
            let values = drawn
                .lump
                .iter()
                .zip(&drawn.monthly)
                .map(|(lump, monthly)| capital.unwrap_or(0.0) * lump + s * monthly)
                .collect();
            summarise(values, money.unwrap_or(1.0), target)
        }
        None => summarise(
            drawn.lump.clone(),
            1.0,
            // Kept as a multiple, so a run without instalments reads as it always has.
            target.map(|t| match (target_amount, capital) {
                (Some(_), Some(c)) => t / c,
                _ => (1.0 + return_target.unwrap_or(0.0) / 100.0).powf(horizon),
            }),
        ),
    };

    let inr = |multiple: f64| money.map(|m| num::round(m * multiple, 2));
    let target_inr = money.and(target).map(|t| num::round(t, 2));
    let finite = |v: f64| v.is_finite().then(|| num::round(v, 2));
    // Amounts at the end of the horizon, as what they would buy today.
    let today = |amount: Option<f64>| {
        amount
            .zip(prices)
            .and_then(|(a, factor)| finite(a / factor))
    };
    let p10_inr = inr(result.p10_multiple);
    let p50_inr = inr(result.p50_multiple);
    let p90_inr = inr(result.p90_multiple);
    let after_tax = inputs.after_tax.as_ref().zip(money).map(|(after, money)| {
        let case = Withdrawal {
            after,
            capital: capital.unwrap_or(0.0),
            sip: sip.unwrap_or(0.0),
            step_up,
            months,
            seed: seed_from(inputs.seed_text),
            money,
        };
        case.outcomes(&returns, &drawn, target, prices)
    });
    Some(GoalOutcome {
        after_tax,
        inflation_pct: inflation,
        target_in_todays_money: inputs.target_in_todays_money && prices.is_some(),
        target_today_inr: today(target_inr.or(target_amount)),
        p10_today_inr: today(p10_inr),
        p50_today_inr: today(p50_inr),
        p90_today_inr: today(p90_inr),
        history_return_pct: Some(num::round(annual_return_pct(history), 2)),
        assumed_return_pct: Some(num::round(annual_return_pct(&returns), 2)),
        horizon_years: num::round(horizon, 2),
        target_description: description,
        probability_of_target: result.probability_of_target.map(|p| num::round(p, 3)),
        probability_of_loss: num::round(result.probability_of_loss, 3),
        p10_multiple: num::round(result.p10_multiple, 3),
        p50_multiple: num::round(result.p50_multiple, 3),
        p90_multiple: num::round(result.p90_multiple, 3),
        paths: result.paths,
        start_value_inr: capital.map(|c| num::round(c, 2)),
        p10_inr,
        p50_inr,
        p90_inr,
        target_inr,
        monthly_sip_inr: sip,
        step_up_pct: (step_up > 0.0).then_some(step_up),
        invested_inr: put_in.and_then(finite),
        needed_for_inr: target_amount,
        needed_monthly_inr: needed.and_then(|n| finite(whole_rupees(n.0))),
        needed_monthly_likely_inr: needed.and_then(|n| finite(whole_rupees(n.1))),
    })
}

struct Withdrawal<'a> {
    after: &'a AfterInputs<'a>,
    capital: f64,
    sip: f64,
    step_up: f64,
    months: usize,
    seed: u32,
    /// Everything put in.
    money: f64,
}

/// Follows one future lot by lot: buying, rebalancing every 12 months and selling
/// everything at the end, the oldest units first.
struct Ledger {
    lots: Vec<VecDeque<Lot<usize>>>,
    prices: Vec<f64>,
    values: Vec<f64>,
    /// The units in each holding's lots, kept so as not to add the lots up.
    units: Vec<f64>,
    /// Every lot's units are this many times what it says: paying charges and
    /// tax from all holdings alike then touches no lot.
    scale: f64,
}

impl Ledger {
    fn new(holdings: usize) -> Self {
        Self {
            lots: (0..holdings).map(|_| VecDeque::new()).collect(),
            prices: vec![1.0; holdings],
            values: vec![0.0; holdings],
            units: vec![0.0; holdings],
            scale: 1.0,
        }
    }

    fn empty(&mut self) {
        self.lots.iter_mut().for_each(VecDeque::clear);
        self.prices.fill(1.0);
        self.units.fill(0.0);
        self.scale = 1.0;
    }

    /// Records `units` of holding `i` bought in `month` for `cost` each.
    fn add(&mut self, i: usize, month: usize, units: f64, cost: f64) {
        let units = units / self.scale;
        self.units[i] += units;
        self.lots[i].push_back(Lot {
            bought: month,
            units,
            cost,
        });
    }

    /// Values every holding and returns the total.
    fn value(&mut self) -> f64 {
        for ((value, units), price) in self.values.iter_mut().zip(&self.units).zip(&self.prices) {
            *value = units * self.scale * price;
        }
        self.values.iter().sum()
    }
}

impl Withdrawal<'_> {
    /// What is left of one future whose months returned `changes`, after charges
    /// and, with `taxed`, tax. Each month the holdings together return what the
    /// portfolio did, shared among them as their tested returns compare.
    fn finish(&self, ledger: &mut Ledger, changes: impl Iterator<Item = f64>, taxed: bool) -> f64 {
        let AfterInputs {
            choice,
            rules,
            holdings,
        } = self.after;
        let total: f64 = holdings.iter().map(|h| h.weight).sum();
        let buy = |ledger: &mut Ledger, amount: f64, month: usize| {
            for (i, holding) in holdings.iter().enumerate() {
                let paid = amount * holding.weight / total;
                let units = paid * (1.0 - holding.kind.buy_cost(rules, choice)) / ledger.prices[i];
                ledger.add(i, month, units, paid / units);
            }
        };
        ledger.empty();
        if self.capital > 0.0 {
            for (i, holding) in holdings.iter().enumerate() {
                let amount = self.capital * holding.weight / total;
                match holding.held_at {
                    Some(cost) => ledger.add(i, 0, amount, cost),
                    None => {
                        let units = amount * (1.0 - holding.kind.buy_cost(rules, choice));
                        ledger.add(i, 0, units, amount / units);
                    }
                }
            }
        }
        for (month, change) in changes.enumerate() {
            if month > 0 && month % 12 == 0 {
                self.rebalance(ledger, month, taxed);
            }
            if self.sip > 0.0 {
                buy(ledger, self.sip * instalment(month, self.step_up), month);
            }
            let worth = ledger.value();
            let grown: f64 = ledger
                .values
                .iter()
                .zip(holdings)
                .map(|(value, holding)| value * holding.growth)
                .sum();
            for (price, holding) in ledger.prices.iter_mut().zip(holdings) {
                *price *= (1.0 + change) * holding.growth * worth / grown;
            }
        }
        ledger.value();
        let end = self.months;
        let mut gains = Gains::default();
        let mut charges = 0.0;
        let worth: f64 = ledger.values.iter().sum();
        for (i, holding) in holdings.iter().enumerate() {
            let sale = Sale {
                kind: holding.kind,
                rules,
                choice,
                price: ledger.prices[i],
            };
            charges += sale.take(
                &mut ledger.lots[i],
                ledger.units[i],
                |bought, months| held_over(end - bought, months),
                &mut gains,
            );
        }
        let scale = ledger.scale;
        worth - charges * scale - self.tax(gains.times(scale), taxed)
    }

    fn tax(&self, gains: Gains, taxed: bool) -> f64 {
        if !taxed {
            return 0.0;
        }
        let rules = self.after.rules;
        tax::tax_on(gains, rules, &self.after.choice, rules.equity_exemption_inr)
    }

    /// Resets the holdings to their weights, paying what that costs from them.
    fn rebalance(&self, ledger: &mut Ledger, month: usize, taxed: bool) {
        let AfterInputs {
            choice,
            rules,
            holdings,
        } = self.after;
        let total: f64 = holdings.iter().map(|h| h.weight).sum();
        let worth = ledger.value();
        let scale = ledger.scale;
        let mut gains = Gains::default();
        let mut charges = 0.0;
        for (i, holding) in holdings.iter().enumerate() {
            let price = ledger.prices[i];
            let change = worth * holding.weight / total - ledger.values[i];
            if change > 0.0 {
                charges += change * holding.kind.buy_cost(rules, choice);
                ledger.add(i, month, change / price, price);
                continue;
            }
            let sale = Sale {
                kind: holding.kind,
                rules,
                choice,
                price,
            };
            let units = -change / price / scale;
            ledger.units[i] -= units;
            charges += scale
                * sale.take(
                    &mut ledger.lots[i],
                    units,
                    |bought, months| held_over(month - bought, months),
                    &mut gains,
                );
        }
        ledger.scale *= 1.0 - (charges + self.tax(gains.times(scale), taxed)) / worth;
    }

    /// Every future after costs, and after costs and tax. Each stands alone, so
    /// they are shared among the processor's threads.
    fn replay(&self, returns: &[f64], relived: &[usize]) -> (Vec<f64>, Vec<f64>) {
        let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        let per_thread = (relived.len() / self.months).div_ceil(threads) * self.months;
        let run = |part: &[usize]| {
            let mut ledger = Ledger::new(self.after.holdings.len());
            part.chunks_exact(self.months)
                .map(|months| {
                    let changes = || months.iter().map(|&i| returns[i]);
                    (
                        self.finish(&mut ledger, changes(), false),
                        self.finish(&mut ledger, changes(), true),
                    )
                })
                .collect::<Vec<_>>()
        };
        let parts: Vec<Vec<(f64, f64)>> = std::thread::scope(|scope| {
            let running: Vec<_> = relived
                .chunks(per_thread)
                .map(|part| scope.spawn(move || run(part)))
                .collect();
            running
                .into_iter()
                .map(|thread| thread.join().expect("the replay does not panic"))
                .collect()
        });
        parts.into_iter().flatten().unzip()
    }

    fn outcomes(
        &self,
        returns: &[f64],
        before: &Paths,
        target: Option<f64>,
        prices: Option<f64>,
    ) -> AfterTax {
        let paths = before.lump.len();
        // The same months as the figures before tax, path by path.
        let mut relived = vec![0; paths * self.months];
        walk(
            returns.len(),
            self.months,
            paths,
            self.seed,
            |month, index| {
                for (path, &i) in index.iter().enumerate() {
                    relived[path * self.months + month] = i;
                }
            },
        );
        let (costed, taxed) = self.replay(returns, &relived);
        let before: Vec<f64> = before
            .lump
            .iter()
            .zip(&before.monthly)
            .map(|(lump, monthly)| self.capital * lump + self.sip * monthly)
            .collect();
        let share = |test: &dyn Fn(f64) -> bool| {
            num::round(
                taxed.iter().filter(|v| test(**v)).count() as f64 / taxed.len() as f64,
                3,
            )
        };
        let probability_of_target = target.map(|t| share(&|v| v >= t));
        let probability_of_loss = share(&|v| v < self.money);
        let sorted = |mut values: Vec<f64>| {
            values.sort_by(f64::total_cmp);
            values
        };
        let (before, costed, taxed) = (sorted(before), sorted(costed), sorted(taxed));
        let case = |percentile: f64| {
            let at = |v: &[f64]| num::round(num::percentile_of_sorted(v, percentile), 2);
            let (b, c, a) = (at(&before), at(&costed), at(&taxed));
            AfterCase {
                before_inr: b,
                costs_inr: num::round(b - c, 2),
                tax_inr: num::round(c - a, 2),
                after_inr: a,
                after_today_inr: prices.map(|factor| num::round(a / factor, 2)),
            }
        };
        AfterTax {
            poor: case(10.0),
            typical: case(50.0),
            good: case(90.0),
            probability_of_target,
            probability_of_loss,
        }
    }
}

/// Whether something held for `held` months has been held for more than `months`.
fn held_over(held: usize, months: i32) -> bool {
    usize::try_from(months).is_ok_and(|months| held > months)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::add_days;
    use jiff::civil::date;

    /// 25 month ends, each 1% above the last, so every simulated month returns 1%.
    fn steady() -> Series {
        let mut day = date(2023, 1, 31);
        let mut points = Vec::new();
        for i in 0..40 {
            points.push((day, 100.0 * 1.01f64.powi(i)));
            day = add_days(day, 1).last_of_month();
        }
        Series::from_points(points)
    }

    fn inputs(
        capital: Option<f64>,
        sip: Option<f64>,
        step_up: f64,
        target: f64,
    ) -> GoalInputs<'static> {
        GoalInputs {
            horizon_years: 2.0,
            seed_text: "worked example",
            capital,
            target_amount: Some(target),
            target_return_pct: None,
            return_ceiling_pct: None,
            monthly_sip: sip,
            step_up_pct: Some(step_up),
            inflation_pct: None,
            target_in_todays_money: false,
            after_tax: None,
        }
    }

    /// Instalments paid as each month starts: the annuity-due formula.
    fn annuity_due(r: f64, months: i32) -> f64 {
        (1.0 + r) * ((1.0 + r).powi(months) - 1.0) / r
    }

    fn near(value: Option<f64>, expected: f64) {
        let value = value.expect("a figure");
        assert!((value - expected).abs() < 0.02, "{value} is not {expected}");
    }

    #[test]
    fn rupees_are_grouped_the_indian_way() {
        for (amount, said) in [
            (0.0, "₹0"),
            (999.0, "₹999"),
            (17500.0, "₹17,500"),
            (300000.0, "₹3,00,000"),
            (37000000.0, "₹3,70,00,000"),
            (-125000.4, "₹-1,25,000"),
        ] {
            assert_eq!(rupees(amount), said);
        }
    }

    #[test]
    fn a_level_instalment_grows_as_the_annuity_formula_says() {
        let out = goal_outcome(&steady(), &inputs(None, Some(10_000.0), 0.0, 500_000.0)).unwrap();
        let expected = 10_000.0 * annuity_due(0.01, 24);
        near(out.p50_inr, expected);
        near(out.p10_inr, expected);
        near(out.invested_inr, 240_000.0);
        near(
            Some(out.p50_multiple * 240_000.0),
            (out.p50_multiple * 240_000.0).round(),
        );
        assert_eq!(out.probability_of_loss, 0.0);
        assert_eq!(out.probability_of_target, Some(0.0));
        assert_eq!(
            out.target_description,
            "Reach ₹5,00,000 with ₹10,000 a month"
        );
        // Worked back: the instalment whose annuity is the target.
        near(
            out.needed_monthly_inr,
            (500_000.0 / annuity_due(0.01, 24)).ceil(),
        );
        near(
            out.needed_monthly_likely_inr,
            (500_000.0 / annuity_due(0.01, 24)).ceil(),
        );
    }

    #[test]
    fn a_step_up_raises_each_years_instalment() {
        let out = goal_outcome(
            &steady(),
            &inputs(Some(50_000.0), Some(1000.0), 10.0, 100_000.0),
        )
        .unwrap();
        // Year one grows for a further twelve months after it ends.
        let year = annuity_due(0.01, 12);
        let saved = 1000.0 * year * 1.01f64.powi(12) + 1100.0 * year;
        near(out.p50_inr, 50_000.0 * 1.01f64.powi(24) + saved);
        near(out.invested_inr, 50_000.0 + 12.0 * 1000.0 + 12.0 * 1100.0);
        assert_eq!(out.step_up_pct, Some(10.0));
        assert_eq!(out.probability_of_target, Some(0.0));
        near(
            out.needed_monthly_inr,
            ((100_000.0 - 50_000.0 * 1.01f64.powi(24)) / (saved / 1000.0)).ceil(),
        );
    }

    #[test]
    fn enough_capital_needs_no_instalment_and_no_money_needs_one() {
        let rich =
            goal_outcome(&steady(), &inputs(Some(1_000_000.0), None, 0.0, 500_000.0)).unwrap();
        assert_eq!(rich.needed_monthly_inr, Some(0.0));
        assert_eq!(rich.monthly_sip_inr, None);
        assert_eq!(rich.invested_inr, None);
        // Only a target: nothing to test it against, but it can be worked back.
        let bare = goal_outcome(&steady(), &inputs(None, None, 0.0, 500_000.0)).unwrap();
        assert_eq!(bare.probability_of_target, None);
        near(
            bare.needed_monthly_inr,
            (500_000.0 / annuity_due(0.01, 24)).ceil(),
        );
    }

    #[test]
    fn a_return_target_applies_to_each_instalment_while_it_is_invested() {
        let mut wanted = inputs(None, Some(1000.0), 0.0, 1.0);
        wanted.target_amount = None;
        // The portfolio earns 1% a month, about 12.68% a year.
        wanted.target_return_pct = Some(12.0);
        let out = goal_outcome(&steady(), &wanted).unwrap();
        assert_eq!(out.probability_of_target, Some(1.0));
        let monthly = 1.12f64.powf(1.0 / 12.0) - 1.0;
        near(out.target_inr, 1000.0 * annuity_due(monthly, 24));
        assert_eq!(out.needed_monthly_inr, None);
        wanted.target_return_pct = Some(13.0);
        assert_eq!(
            goal_outcome(&steady(), &wanted)
                .unwrap()
                .probability_of_target,
            Some(0.0)
        );
    }

    #[test]
    fn with_no_return_the_money_is_only_what_was_put_in() {
        let flat = Series::from_points(steady().dates.iter().map(|d| (*d, 100.0)).collect());
        let out = goal_outcome(&flat, &inputs(None, Some(1000.0), 0.0, 24_000.0)).unwrap();
        near(out.p50_inr, 24_000.0);
        assert_eq!(out.probability_of_loss, 0.0);
        assert_eq!(out.probability_of_target, Some(1.0));
        near(out.needed_monthly_inr, 1000.0);
    }

    #[test]
    fn the_longest_horizon_is_forty_years() {
        let mut long = inputs(None, Some(1000.0), 10.0, 1.0);
        long.horizon_years = 50.0;
        let out = goal_outcome(&steady(), &long).unwrap();
        assert_eq!(out.horizon_years, 40.0);
        let invested: f64 = (0..40).map(|y| 12_000.0 * 1.1f64.powi(y)).sum();
        assert!((out.invested_inr.unwrap() / invested - 1.0).abs() < 1e-9);
        assert!(out.p50_inr.unwrap().is_finite() && out.needed_monthly_inr == Some(1.0));
    }

    #[test]
    fn investing_the_amount_shown_gives_the_chance_shown() {
        // Months that swing, so the futures differ from one another.
        let mut day = date(2021, 1, 31);
        let mut value = 100.0;
        let mut points = Vec::new();
        for i in 0..60 {
            points.push((day, value));
            value *= 1.0 + 0.04 * f64::from(i * 7 % 11 - 5) / 5.0 + 0.005;
            day = add_days(day, 1).last_of_month();
        }
        let curve = Series::from_points(points);
        let asked = goal_outcome(&curve, &inputs(Some(10_000.0), None, 5.0, 300_000.0)).unwrap();
        for (amount, chance) in [
            (asked.needed_monthly_inr, 0.5),
            (asked.needed_monthly_likely_inr, 0.8),
        ] {
            let mut inputs = inputs(Some(10_000.0), amount, 5.0, 300_000.0);
            let again = goal_outcome(&curve, &inputs);
            let reached = again.unwrap().probability_of_target.unwrap();
            assert!(reached >= chance && reached < chance + 0.01, "{reached}");
            // Another run draws other futures: close, not identical.
            for seed_text in ["second run", "third run", "fourth run"] {
                inputs.seed_text = seed_text;
                let other = goal_outcome(&curve, &inputs).unwrap();
                let reached = other.probability_of_target.unwrap();
                assert!((reached - chance).abs() < 0.03, "{reached} for {chance}");
            }
        }
    }

    #[test]
    fn a_target_in_todays_rupees_grows_with_inflation() {
        let mut asked = inputs(None, Some(10_000.0), 0.0, 100_000.0);
        asked.inflation_pct = Some(6.0);
        asked.target_in_todays_money = true;
        let out = goal_outcome(&steady(), &asked).unwrap();
        // Two years at 6%: 100,000 x 1.06 x 1.06.
        near(out.target_inr, 112_360.0);
        near(out.needed_for_inr, 112_360.0);
        near(out.target_today_inr, 100_000.0);
        near(
            out.needed_monthly_inr,
            (112_360.0 / annuity_due(0.01, 24)).ceil(),
        );
        near(out.p50_today_inr, out.p50_inr.unwrap() / 1.1236);
        assert!(out.target_in_todays_money);
        assert!(out.target_description.starts_with("Reach ₹1,12,360"));
    }

    #[test]
    fn a_target_in_future_rupees_is_only_restated_in_todays() {
        let mut asked = inputs(Some(50_000.0), None, 0.0, 112_360.0);
        asked.inflation_pct = Some(6.0);
        let out = goal_outcome(&steady(), &asked).unwrap();
        near(out.target_inr, 112_360.0);
        near(out.target_today_inr, 100_000.0);
        near(out.p10_today_inr, out.p10_inr.unwrap() / 1.1236);
        near(out.p90_today_inr, out.p90_inr.unwrap() / 1.1236);
        assert!(!out.target_in_todays_money);
    }

    #[test]
    fn no_inflation_changes_nothing_and_part_years_count() {
        let plain = inputs(Some(50_000.0), Some(1000.0), 5.0, 100_000.0);
        let before = goal_outcome(&steady(), &plain).unwrap();
        assert_eq!(before.inflation_pct, None);
        assert_eq!(before.p50_today_inr, None);
        assert_eq!(before.target_today_inr, None);

        let mut zero = inputs(Some(50_000.0), Some(1000.0), 5.0, 100_000.0);
        zero.inflation_pct = Some(0.0);
        zero.target_in_todays_money = true;
        let out = goal_outcome(&steady(), &zero).unwrap();
        assert_eq!(out.target_inr, before.target_inr);
        assert_eq!(out.p50_inr, before.p50_inr);
        assert_eq!(out.p50_today_inr, before.p50_inr);
        assert_eq!(out.probability_of_target, before.probability_of_target);
        assert_eq!(out.needed_monthly_inr, before.needed_monthly_inr);

        let mut part = inputs(Some(50_000.0), None, 0.0, 100_000.0);
        part.horizon_years = 2.5;
        part.inflation_pct = Some(4.0);
        part.target_in_todays_money = true;
        let out = goal_outcome(&steady(), &part).unwrap();
        near(out.target_inr, 100_000.0 * 1.04f64.powf(2.5));
    }

    #[test]
    fn the_chance_is_worked_out_for_the_inflated_target() {
        // ₹10,000 a month grows to about ₹272,000 and ₹200,000 to about ₹254,000:
        // each reaches the figure typed, and not that figure after 6% a year.
        for (capital, sip, typed) in [
            (None, Some(10_000.0), 250_000.0),
            (Some(200_000.0), None, 240_000.0),
        ] {
            let mut asked = inputs(capital, sip, 0.0, typed);
            asked.inflation_pct = Some(6.0);
            let future = goal_outcome(&steady(), &asked).unwrap();
            assert_eq!(future.probability_of_target, Some(1.0));
            asked.target_in_todays_money = true;
            let todays = goal_outcome(&steady(), &asked).unwrap();
            assert_eq!(todays.probability_of_target, Some(0.0));
        }
    }

    fn after(
        holdings: Vec<(Kind, f64)>,
        rules: &'static Rules,
        slab: f64,
    ) -> Option<AfterInputs<'static>> {
        Some(AfterInputs {
            choice: TaxChoice {
                slab_pct: slab,
                slab_chosen: true,
                surcharge_pct: 0.0,
                exit_load_pct: 0.0,
                trading_cost_pct: 0.0,
            },
            rules,
            holdings: holdings
                .into_iter()
                .map(|(kind, weight)| Holding {
                    held_at: None,
                    kind,
                    weight,
                    growth: 1.0,
                })
                .collect(),
        })
    }

    const FREE: Rules = Rules {
        equity_short_pct: 0.0,
        long_pct: 0.0,
        cess_pct: 0.0,
        share_stt_pct: 0.0,
        equity_unit_sale_stt_pct: 0.0,
        fund_stamp_pct: 0.0,
        exchange_stamp_pct: 0.0,
        ..tax::RULES
    };

    #[test]
    fn with_every_rate_at_zero_after_equals_before() {
        let mut asked = inputs(Some(100_000.0), Some(5000.0), 10.0, 300_000.0);
        asked.after_tax = after(vec![(Kind::Share, 1.0)], &FREE, 0.0);
        let out = goal_outcome(&steady(), &asked).unwrap();
        let taxed = out.after_tax.unwrap();
        for (case, before) in [
            (&taxed.poor, out.p10_inr),
            (&taxed.typical, out.p50_inr),
            (&taxed.good, out.p90_inr),
        ] {
            near(before, case.before_inr);
            near(before, case.after_inr);
            assert_eq!((case.costs_inr, case.tax_inr), (0.0, 0.0));
        }
        assert_eq!(taxed.probability_of_target, out.probability_of_target);
    }

    #[test]
    fn the_final_sale_is_taxed_on_each_instalments_age() {
        // Two years, 1% every month, ₹10,000 a month into shares.
        let mut asked = inputs(None, Some(10_000.0), 0.0, 250_000.0);
        asked.after_tax = after(vec![(Kind::Share, 1.0)], &tax::RULES, 30.0);
        let out = goal_outcome(&steady(), &asked).unwrap();
        let taxed = out.after_tax.unwrap();
        // Bought with 0.115% of charges (STT 0.1% and stamp 0.015%).
        let kept = 1.0 - 0.001_15;
        let value = 10_000.0 * annuity_due(0.01, 24) * kept;
        // The last 12 instalments are short-term.
        let recent = 10_000.0 * annuity_due(0.01, 12) * kept;
        let short = recent - 120_000.0;
        let long = value - 240_000.0 - short;
        assert!(long < 125_000.0);
        let tax_due = short * 0.20 * 1.04;
        let charges = value * 0.001;
        near(
            Some(taxed.typical.after_inr),
            num::round(value - charges - tax_due, 2),
        );
        near(Some(taxed.typical.tax_inr), num::round(tax_due, 2));
        let total = taxed.typical.after_inr + taxed.typical.tax_inr + taxed.typical.costs_inr;
        near(Some(total), taxed.typical.before_inr);
        assert_eq!(out.probability_of_target, Some(1.0));
        assert_eq!(taxed.probability_of_target, Some(1.0));
    }

    #[test]
    fn debt_is_taxed_at_the_slab() {
        let mut asked = inputs(Some(100_000.0), None, 0.0, 120_000.0);
        asked.after_tax = after(vec![(Kind::DebtFund, 1.0)], &tax::RULES, 30.0);
        asked.inflation_pct = Some(4.0);
        let out = goal_outcome(&steady(), &asked).unwrap();
        let case = out.after_tax.as_ref().unwrap().typical.clone();
        let value = 100_000.0 * (1.0 - 0.000_05) * 1.01f64.powi(24);
        let after_tax = value - (value - 100_000.0) * 0.30 * 1.04;
        near(Some(case.after_inr), num::round(after_tax, 2));
        near(case.after_today_inr, num::round(after_tax / 1.0816, 2));
        // Before tax the target was reached; after it, it is not.
        assert_eq!(out.probability_of_target, Some(1.0));
        assert_eq!(out.after_tax.unwrap().probability_of_target, Some(0.0));
    }

    #[test]
    fn a_loss_at_the_end_is_not_taxed_and_no_money_means_no_figures() {
        let falling = Series::from_points(
            steady()
                .dates
                .iter()
                .enumerate()
                .map(|(i, d)| (*d, 100.0 * 0.99f64.powi(i32::try_from(i).unwrap())))
                .collect(),
        );
        let mut asked = inputs(Some(100_000.0), None, 0.0, 120_000.0);
        asked.after_tax = after(vec![(Kind::Share, 1.0)], &tax::RULES, 30.0);
        let case = goal_outcome(&falling, &asked)
            .unwrap()
            .after_tax
            .unwrap()
            .typical;
        assert_eq!(case.tax_inr, 0.0);
        assert!(case.costs_inr > 0.0);

        asked.capital = None;
        assert_eq!(goal_outcome(&falling, &asked).unwrap().after_tax, None);
    }

    /// One future replayed lot by lot, with tax.
    fn replayed(after: &AfterInputs, capital: f64, sip: f64, returns: &[f64]) -> f64 {
        let withdrawal = Withdrawal {
            after,
            capital,
            sip,
            step_up: 0.0,
            months: returns.len(),
            seed: 0,
            money: 0.0,
        };
        let mut ledger = Ledger::new(after.holdings.len());
        withdrawal.finish(&mut ledger, returns.iter().copied(), true)
    }

    #[test]
    fn a_mix_is_taxed_once_on_each_holdings_own_gain() {
        const NO_CHARGES: Rules = Rules {
            equity_unit_sale_stt_pct: 0.0,
            fund_stamp_pct: 0.0,
            ..tax::RULES
        };
        // 60% in an equity fund that doubles each year, 40% in a flat debt fund.
        let g = 2.0f64.powf(1.0 / 12.0);
        let mut mix = after(
            vec![(Kind::EquityFund, 0.6), (Kind::DebtFund, 0.4)],
            &NO_CHARGES,
            30.0,
        )
        .unwrap();
        mix.holdings[0].growth = g;
        // The portfolio's own monthly returns, as the holdings drift.
        let mut returns = Vec::new();
        for (mut equity, debt) in [(60.0, 40.0), (96.0, 64.0)] {
            for _ in 0..12 {
                returns.push((equity * g + debt) / (equity + debt) - 1.0);
                equity *= g;
            }
        }
        // Year 1: 1,60,000. Selling 24,000 of equity bought a year ago exactly
        // realises 12,000 short-term: 20% and cess.
        let kept = 1.0 - 12_000.0 * 0.20 * 1.04 / 160_000.0;
        // Year 2: the 48,000 left of the first purchase is worth 1,92,000 and the
        // debt fund has gained nothing, so only equity's long-term gain is taxed.
        let gain = 144_000.0 * kept;
        let expected = 256_000.0 * kept - (gain - 125_000.0) * 0.125 * 1.04;
        let got = replayed(&mix, 100_000.0, 0.0, &returns);
        assert!((got - expected).abs() < 1e-6, "{got} is not {expected}");
    }

    #[test]
    fn the_final_sale_ages_gold_funds_over_two_years_and_loads_young_units() {
        const NO_STAMP: Rules = Rules {
            fund_stamp_pct: 0.0,
            ..tax::RULES
        };
        // Flat prices for 29 months, then everything doubles in the last one.
        let mut returns = vec![0.0; 29];
        returns.push(1.0);
        let gold = after(vec![(Kind::GoldFund, 1.0)], &NO_STAMP, 30.0).unwrap();
        // 30 instalments of 1,000: the 24 no more than 24 months old are taxed at
        // the slab, the 6 older ones at 12.5%.
        let expected = 60_000.0 - (24_000.0 * 0.30 + 6_000.0 * 0.125) * 1.04;
        let got = replayed(&gold, 0.0, 1000.0, &returns);
        assert!((got - expected).abs() < 1e-6, "{got} is not {expected}");

        // An equity fund's last 12 instalments pay a 1% exit load.
        let mut fund = after(vec![(Kind::EquityFund, 1.0)], &FREE, 0.0).unwrap();
        fund.choice.exit_load_pct = 1.0;
        let got = replayed(&fund, 0.0, 1000.0, &returns);
        let expected = 60_000.0 - 12.0 * 2000.0 * 0.01;
        assert!((got - expected).abs() < 1e-6, "{got} is not {expected}");
    }
}
