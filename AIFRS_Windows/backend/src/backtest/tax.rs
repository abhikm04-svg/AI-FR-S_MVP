//! Tax and costs on yearly rebalancing and on withdrawing at the end.
//!
//! Every rate is in one dated table ([`RULES`]). They are a simplification for an
//! ordinary resident individual, not tax advice: losses are not carried to later
//! years, and each holding is taxed by the kind the screen put it in.

use crate::model::TaxChoice;
use crate::num;
use crate::series::{Frame, add_months};
use jiff::civil::{Date, date};
use std::collections::VecDeque;

/// The rates in force for one tax year. Percentages.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub year: &'static str,
    pub valid_to: Date,
    pub equity_short_pct: f64,
    pub long_pct: f64,
    /// Long-term equity gains exempt each year, in rupees.
    pub equity_exemption_inr: f64,
    pub cess_pct: f64,
    /// The most surcharge charged on the specially rated gains.
    pub surcharge_cap_pct: f64,
    /// Held longer than this, a gain is long-term.
    pub listed_long_months: i32,
    pub gold_fund_long_months: i32,
    pub share_stt_pct: f64,
    pub equity_unit_sale_stt_pct: f64,
    pub fund_stamp_pct: f64,
    pub exchange_stamp_pct: f64,
}

/// Tax year 2026-27, read on 27 December 2026: the rates on gains, the exemption, the holding
/// periods, cess and the surcharge limit in the memoranda to the Finance Bills; the rest
/// through web search results.
pub const RULES: Rules = Rules {
    year: "2026-27",
    valid_to: date(2027, 3, 31),
    equity_short_pct: 20.0,
    long_pct: 12.5,
    equity_exemption_inr: 125_000.0,
    cess_pct: 4.0,
    surcharge_cap_pct: 15.0,
    listed_long_months: 12,
    gold_fund_long_months: 24,
    share_stt_pct: 0.1,
    equity_unit_sale_stt_pct: 0.001,
    fund_stamp_pct: 0.005,
    exchange_stamp_pct: 0.015,
};

/// The memoranda to the Finance Bills explain what each Bill proposed; they are not the Acts
/// as passed. Each is named with its year, as the first address names none.
const MEMO_2026: (&str, &str) = (
    "the memorandum to the Finance Bill, 2026",
    "https://www.indiabudget.gov.in/doc/memo.pdf",
);
const MEMO_2024: (&str, &str) = (
    "the memorandum to the Finance (No. 2) Bill, 2024",
    "https://www.indiabudget.gov.in/budget2024-25/doc/memo.pdf",
);

/// The months within which an exit load is assumed to apply.
const EXIT_LOAD_MONTHS: i32 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Share,
    EquityEtf,
    EquityFund,
    DebtEtf,
    DebtFund,
    GoldEtf,
    GoldFund,
    /// Money not invested: nothing to pay or to gain.
    Cash,
}

impl Kind {
    /// Anything traded on the exchange carries a `.NS` ticker; other funds a number.
    pub fn of(asset_class: &str, instrument_type: &str, ticker: &str) -> Self {
        let listed = ticker.ends_with(".NS");
        match asset_class {
            "debt" if listed => Self::DebtEtf,
            "debt" => Self::DebtFund,
            "gold" if listed => Self::GoldEtf,
            "gold" => Self::GoldFund,
            "cash" => Self::Cash,
            _ if instrument_type == "Stocks" => Self::Share,
            _ if listed => Self::EquityEtf,
            _ => Self::EquityFund,
        }
    }

    fn listed(self) -> bool {
        matches!(
            self,
            Self::Share | Self::EquityEtf | Self::DebtEtf | Self::GoldEtf
        )
    }

    /// Months after which a gain is long-term; debt never is.
    pub fn long_after(self, rules: &Rules) -> Option<i32> {
        match self {
            Self::DebtEtf | Self::DebtFund => None,
            Self::GoldFund => Some(rules.gold_fund_long_months),
            _ => Some(rules.listed_long_months),
        }
    }

    /// The share of a purchase lost to charges.
    pub fn buy_cost(self, rules: &Rules, choice: &TaxChoice) -> f64 {
        if self == Self::Cash {
            return 0.0;
        }
        let stamp = if self.listed() {
            rules.exchange_stamp_pct + choice.trading_cost_pct
        } else {
            rules.fund_stamp_pct
        };
        let stt = if self == Self::Share {
            rules.share_stt_pct
        } else {
            0.0
        };
        (stamp + stt) / 100.0
    }

    /// The share of a sale lost to charges, apart from any exit load.
    pub fn sell_cost(self, rules: &Rules, choice: &TaxChoice) -> f64 {
        let stt = match self {
            Self::Share => rules.share_stt_pct,
            Self::EquityEtf | Self::EquityFund => rules.equity_unit_sale_stt_pct,
            _ => 0.0,
        };
        let trading = if self.listed() {
            choice.trading_cost_pct
        } else {
            0.0
        };
        (stt + trading) / 100.0
    }

    /// The exit load on a sale within a year of buying.
    pub fn exit_load(self, choice: &TaxChoice) -> f64 {
        if self == Self::Cash {
            return 0.0;
        }
        if self == Self::EquityFund {
            choice.exit_load_pct / 100.0
        } else {
            0.0
        }
    }
}

/// Gains (negative: losses) by the way they are taxed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Gains {
    pub equity_short: f64,
    pub equity_long: f64,
    /// Taxed at the person's slab rate.
    pub slab: f64,
    /// Long-term gains with no yearly exemption (gold).
    pub other_long: f64,
}

impl Gains {
    /// Every gain and loss multiplied by `factor`.
    pub fn times(self, factor: f64) -> Self {
        Self {
            equity_short: self.equity_short * factor,
            equity_long: self.equity_long * factor,
            slab: self.slab * factor,
            other_long: self.other_long * factor,
        }
    }

    /// Adds a gain on a holding of this kind, held long enough or not.
    pub fn add(&mut self, kind: Kind, long: bool, gain: f64) {
        let bucket = match (kind, long) {
            (Kind::Share | Kind::EquityEtf | Kind::EquityFund, true) => &mut self.equity_long,
            (Kind::Share | Kind::EquityEtf | Kind::EquityFund, false) => &mut self.equity_short,
            (Kind::GoldEtf | Kind::GoldFund, true) => &mut self.other_long,
            _ => &mut self.slab,
        };
        *bucket += gain;
    }
}

/// Uses `loss` (positive) against each gain in turn.
fn offset(loss: &mut f64, gains: &mut [&mut f64]) {
    for gain in gains {
        let used = loss.min(**gain).max(0.0);
        **gain -= used;
        *loss -= used;
    }
}

/// One year's tax. A short-term loss may be set against any gain, a long-term loss
/// only against long-term gains; the exemption is `exemption` of equity gains.
pub fn tax_on(gains: Gains, rules: &Rules, choice: &TaxChoice, exemption: f64) -> f64 {
    let mut slab = gains.slab.max(0.0);
    let mut equity_short = gains.equity_short.max(0.0);
    let mut equity_long = gains.equity_long.max(0.0);
    let mut other_long = gains.other_long.max(0.0);
    let mut long_loss = (-gains.equity_long).max(0.0) + (-gains.other_long).max(0.0);
    offset(&mut long_loss, &mut [&mut other_long, &mut equity_long]);
    let mut short_loss = (-gains.slab).max(0.0) + (-gains.equity_short).max(0.0);
    offset(
        &mut short_loss,
        &mut [
            &mut slab,
            &mut equity_short,
            &mut other_long,
            &mut equity_long,
        ],
    );
    let taxable_long = (equity_long - exemption).max(0.0);

    let cess = 1.0 + rules.cess_pct / 100.0;
    let with = |surcharge: f64| (1.0 + surcharge / 100.0) * cess / 100.0;
    let capped = choice.surcharge_pct.min(rules.surcharge_cap_pct);
    slab * choice.slab_pct * with(choice.surcharge_pct)
        + (equity_short * rules.equity_short_pct + (taxable_long + other_long) * rules.long_pct)
            * with(capped)
}

/// Units bought together: when (a date, or a month number) and at what price each.
pub struct Lot<T> {
    pub bought: T,
    pub units: f64,
    pub cost: f64,
}

/// What one lot of sales is made at.
#[derive(Clone, Copy)]
pub struct Sale<'a> {
    pub kind: Kind,
    pub rules: &'a Rules,
    pub choice: &'a TaxChoice,
    pub price: f64,
}

impl Sale<'_> {
    /// Sells up to `units`, the oldest first, adding what was gained to `gains` and
    /// returning the charges. `held_over(bought, months)` says whether a lot has
    /// been held for more than that many months.
    pub fn take<T: Copy>(
        self,
        lots: &mut VecDeque<Lot<T>>,
        units: f64,
        held_over: impl Fn(T, i32) -> bool,
        gains: &mut Gains,
    ) -> f64 {
        let Self {
            kind,
            rules,
            choice,
            price,
        } = self;
        let mut charges = units * price * kind.sell_cost(rules, choice);
        let mut left = units;
        while left > 0.0
            && let Some(mut lot) = lots.pop_front()
        {
            let sold = left.min(lot.units);
            let long = kind
                .long_after(rules)
                .is_some_and(|months| held_over(lot.bought, months));
            gains.add(kind, long, sold * (price - lot.cost));
            if !held_over(lot.bought, EXIT_LOAD_MONTHS) {
                charges += sold * price * kind.exit_load(choice);
            }
            left -= sold;
            lot.units -= sold;
            if lot.units > 0.0 {
                lots.push_front(lot);
            }
        }
        charges
    }
}

/// What 100 became, holding `weights` and resetting to them every year, once the
/// charges of each reset, and with `taxed` the tax on what it sold, are paid from
/// the holdings. Lots are sold first in, first out. `capital` sizes the yearly
/// exemption; without it none is given.
pub fn rebalanced_value(
    frame: &Frame,
    weights: &[f64],
    kinds: &[Kind],
    rules: &Rules,
    choice: &TaxChoice,
    capital: Option<f64>,
    taxed: bool,
) -> f64 {
    let total: f64 = weights.iter().sum();
    let price = |i: usize, row: usize| frame.columns[i][row];
    let mut lots: Vec<VecDeque<Lot<Date>>> = (0..weights.len())
        .map(|i| {
            VecDeque::from([Lot {
                bought: frame.dates[0],
                units: 100.0 * weights[i] / total / price(i, 0),
                cost: price(i, 0),
            }])
        })
        .collect();
    let exemption = capital
        .filter(|c| *c > 0.0)
        .map_or(0.0, |c| rules.equity_exemption_inr * 100.0 / c);
    let held = |lots: &VecDeque<Lot<Date>>| lots.iter().map(|l| l.units).sum::<f64>();

    for k in 1.. {
        let next = add_months(frame.dates[0], 12 * k);
        let row = frame.dates.partition_point(|d| *d < next);
        if row + 1 >= frame.len() {
            break;
        }
        let today = frame.dates[row];
        let values: Vec<f64> = (0..lots.len())
            .map(|i| held(&lots[i]) * price(i, row))
            .collect();
        let worth: f64 = values.iter().sum();
        let mut gains = Gains::default();
        let mut charges = 0.0;
        for (i, lots) in lots.iter_mut().enumerate() {
            let now = price(i, row);
            let kind = kinds[i];
            let change = worth * weights[i] / total - values[i];
            if change > 0.0 {
                charges += change * kind.buy_cost(rules, choice);
                lots.push_back(Lot {
                    bought: today,
                    units: change / now,
                    cost: now,
                });
                continue;
            }
            let sale = Sale {
                kind,
                rules,
                choice,
                price: now,
            };
            charges += sale.take(
                lots,
                -change / now,
                |bought, months| today > add_months(bought, months),
                &mut gains,
            );
        }
        let tax = if taxed {
            tax_on(gains, rules, choice, exemption)
        } else {
            0.0
        };
        let kept = 1.0 - (charges + tax) / worth;
        for lot in lots.iter_mut().flatten() {
            lot.units *= kept;
        }
    }
    let last = frame.len() - 1;
    (0..lots.len())
        .map(|i| held(&lots[i]) * price(i, last))
        .sum()
}

/// The assumptions, one sentence each, as shown to the person.
pub fn assumptions(rules: &Rules, choice: &TaxChoice) -> Vec<String> {
    let g = crate::analysis::scoring::g;
    let slab = if choice.slab_chosen {
        format!(
            "Income tax slab used: {}%, as you chose.",
            g(choice.slab_pct)
        )
    } else {
        format!(
            "Income tax slab used: {}%, the highest, because you did not choose one.",
            g(choice.slab_pct)
        )
    };
    vec![
        format!(
            "Rules for tax year {}, read on 27 December 2026 from the sources named below: the memoranda to two Finance Bills directly, the others through web search results. The Acts as passed were not read.",
            rules.year
        ),
        format!(
            "The memoranda are to the Bills, not the Acts as passed: {}, {} (that address names no year and may later show a newer one), and {}, {}.",
            MEMO_2026.0, MEMO_2026.1, MEMO_2024.0, MEMO_2024.1
        ),
        slab,
        format!(
            "Shares and equity funds: {}% on gains if held {} months or less; {}% on longer gains above {} a year. Source: {}; {} proposes no change to the rates for this tax year.",
            g(rules.equity_short_pct),
            rules.listed_long_months,
            g(rules.long_pct),
            crate::backtest::simulation::rupees(rules.equity_exemption_inr),
            MEMO_2024.0,
            MEMO_2026.0
        ),
        "Debt funds: gains are taxed at your slab rate however long they are held. Source: TaxGuru, taxation of securities for the year before; nothing found says it has changed. The memorandum to the Finance (No. 2) Bill, 2024 redefines which funds this covers.".into(),
        format!(
            "Gold ETFs held over {} months and gold funds over {}: {}%; otherwise your slab rate. Source: {}.",
            rules.listed_long_months,
            rules.gold_fund_long_months,
            g(rules.long_pct),
            MEMO_2024.0
        ),
        format!(
            "Health and education cess {}%; surcharge {}% (at most {}% on the {}% and {}% gains). Source: {}.",
            g(rules.cess_pct),
            g(choice.surcharge_pct),
            g(rules.surcharge_cap_pct),
            g(rules.long_pct),
            g(rules.equity_short_pct),
            MEMO_2026.0
        ),
        format!(
            "Securities transaction tax: shares {}% buying and selling; equity funds and ETFs {}% selling. Stamp duty on buying: funds {}%, shares and ETFs {}%. Sources: Bajaj Finserv (transaction tax and fund stamp duty) and NSE (delivery stamp duty); the memoranda do not state these rates.",
            g(rules.share_stt_pct),
            num::round(rules.equity_unit_sale_stt_pct, 3),
            rules.fund_stamp_pct,
            rules.exchange_stamp_pct
        ),
        format!(
            "Exit load (an assumption: no free source lists it): {}% on equity funds sold within 12 months.",
            g(choice.exit_load_pct)
        ),
        format!(
            "Trading costs (an assumption): {}% of each share or ETF trade, for brokerage, charges and price spread.",
            g(choice.trading_cost_pct)
        ),
        "Not included: losses carried to later years, rebates for low incomes, older purchases' special rules and the different treatment of overseas funds. The simulated outcomes apply the yearly exemption; the backtest's rebalancing line applies it only when a starting capital is given. In the simulations each holding is followed lot by lot, first in, first out, to the final sale, and is assumed to keep the same return relative to the others as over the tested years. Monthly amounts needed for a target are before tax and costs.".into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice() -> TaxChoice {
        TaxChoice {
            slab_pct: 30.0,
            slab_chosen: false,
            surcharge_pct: 0.0,
            exit_load_pct: 1.0,
            trading_cost_pct: 0.1,
        }
    }

    fn near(value: f64, expected: f64) {
        assert!((value - expected).abs() < 1e-6, "{value} is not {expected}");
    }

    fn gains(kind: Kind, long: bool, gain: f64) -> Gains {
        let mut all = Gains::default();
        all.add(kind, long, gain);
        all
    }

    fn tax(of: Gains) -> f64 {
        tax_on(of, &RULES, &choice(), RULES.equity_exemption_inr)
    }

    #[test]
    fn the_budget_memoranda_are_cited_by_year_and_not_as_the_law() {
        let said = assumptions(&RULES, &choice());
        let cited = said.iter().find(|line| line.contains(MEMO_2026.1));
        let cited = cited.expect("no line cites the memoranda");
        assert!(cited.contains("not the Acts as passed"));
        // Each address has its year beside it, so it is still right if the address moves.
        for (name, address) in [MEMO_2026, MEMO_2024] {
            assert!(name.ends_with("2026") || name.ends_with("2024"), "{name}");
            assert!(cited.contains(&format!("{name}, {address}")), "{cited}");
        }
        // The rates they cover are sourced to them, and not to a secondary guide.
        let all = said.join(" ");
        assert!(!all.contains("Value Research"), "{all}");
        assert!(all.contains("the memoranda do not state these rates"));
    }

    #[test]
    fn each_kind_of_holding_is_taxed_by_its_own_rule() {
        // Equity: 20% short; 12.5% long above ₹1,25,000; 4% cess on the tax.
        for kind in [Kind::Share, Kind::EquityEtf, Kind::EquityFund] {
            near(tax(gains(kind, false, 100_000.0)), 20_800.0);
            near(tax(gains(kind, true, 225_000.0)), 13_000.0);
            near(tax(gains(kind, true, 125_000.0)), 0.0);
            near(tax(gains(kind, true, 125_100.0)), 13.0);
        }
        // Debt: the slab either way.
        for kind in [Kind::DebtEtf, Kind::DebtFund] {
            assert_eq!(kind.long_after(&RULES), None);
            near(tax(gains(kind, false, 100_000.0)), 31_200.0);
        }
        // Gold: no exemption when long.
        for kind in [Kind::GoldEtf, Kind::GoldFund] {
            near(tax(gains(kind, true, 100_000.0)), 13_000.0);
            near(tax(gains(kind, false, 100_000.0)), 31_200.0);
        }
        assert_eq!(Kind::GoldEtf.long_after(&RULES), Some(12));
        assert_eq!(Kind::GoldFund.long_after(&RULES), Some(24));
    }

    #[test]
    fn surcharge_is_capped_on_the_specially_rated_gains() {
        let mut high = choice();
        high.surcharge_pct = 25.0;
        let equity = tax_on(gains(Kind::Share, false, 100.0), &RULES, &high, 0.0);
        near(equity, 20.0 * 1.15 * 1.04);
        let debt = tax_on(gains(Kind::DebtFund, false, 100.0), &RULES, &high, 0.0);
        near(debt, 30.0 * 1.25 * 1.04);
    }

    #[test]
    fn losses_reduce_gains_only_where_the_law_lets_them() {
        // A long-term loss cannot touch a short-term gain.
        let mut mixed = gains(Kind::Share, true, -50_000.0);
        mixed.add(Kind::Share, false, 50_000.0);
        near(tax(mixed), 10_400.0);
        // A short-term loss can touch a long-term one, after the exemption's gains.
        let mut mixed = gains(Kind::Share, false, -100_000.0);
        mixed.add(Kind::Share, true, 325_000.0);
        near(tax(mixed), 13_000.0);
        // A loss alone costs nothing.
        near(tax(gains(Kind::DebtFund, false, -1.0)), 0.0);
    }

    #[test]
    fn a_holding_is_sorted_by_where_it_trades() {
        assert_eq!(Kind::of("equity", "Stocks", "ACME.NS"), Kind::Share);
        assert_eq!(
            Kind::of("equity", "Mutual Funds/ETFs", "NIFTYBEES.NS"),
            Kind::EquityEtf
        );
        assert_eq!(
            Kind::of("equity", "Mutual Funds/ETFs", "120716"),
            Kind::EquityFund
        );
        assert_eq!(
            Kind::of("debt", "Mutual Funds/ETFs", "LIQUIDBEES.NS"),
            Kind::DebtEtf
        );
        assert_eq!(Kind::of("debt", "Mutual Funds/ETFs", "1"), Kind::DebtFund);
        assert_eq!(
            Kind::of("gold", "Gold/Commodities", "GOLDBEES.NS"),
            Kind::GoldEtf
        );
        assert_eq!(Kind::of("gold", "Gold/Commodities", "2"), Kind::GoldFund);
        assert_eq!(Kind::of("cash", "Cash", "CASH"), Kind::Cash);
        near(Kind::Cash.buy_cost(&RULES, &choice()), 0.0);
        near(Kind::Cash.sell_cost(&RULES, &choice()), 0.0);
        near(Kind::Cash.exit_load(&choice()), 0.0);
        near(Kind::Share.buy_cost(&RULES, &choice()), 0.00215);
        near(Kind::Share.sell_cost(&RULES, &choice()), 0.002);
        near(Kind::EquityFund.buy_cost(&RULES, &choice()), 0.00005);
        near(Kind::EquityFund.sell_cost(&RULES, &choice()), 0.00001);
        near(Kind::EquityFund.exit_load(&choice()), 0.01);
        near(Kind::DebtFund.sell_cost(&RULES, &choice()), 0.0);
    }

    /// Two holdings over two and a bit years: the first doubles each year.
    fn frame() -> Frame {
        let dates = vec![
            date(2023, 1, 2),
            date(2024, 1, 3),
            date(2024, 6, 3),
            date(2025, 1, 3),
            date(2025, 6, 2),
        ];
        Frame {
            dates,
            columns: vec![
                vec![10.0, 20.0, 20.0, 20.0, 20.0],
                vec![10.0, 10.0, 10.0, 10.0, 10.0],
            ],
        }
    }

    fn free() -> Rules {
        Rules {
            equity_short_pct: 0.0,
            long_pct: 0.0,
            cess_pct: 0.0,
            share_stt_pct: 0.0,
            equity_unit_sale_stt_pct: 0.0,
            fund_stamp_pct: 0.0,
            exchange_stamp_pct: 0.0,
            ..RULES
        }
    }

    #[test]
    fn rebalancing_pays_tax_on_the_lot_it_sells() {
        let kinds = [Kind::Share, Kind::DebtFund];
        let nothing = TaxChoice {
            slab_pct: 0.0,
            slab_chosen: true,
            surcharge_pct: 0.0,
            exit_load_pct: 0.0,
            trading_cost_pct: 0.0,
        };
        let untaxed =
            rebalanced_value(&frame(), &[0.5, 0.5], &kinds, &free(), &nothing, None, true);
        // 50 doubles to 100, 50 stays: 150, reset to 75 and 75, then nothing moves.
        near(untaxed, 150.0);
        // Sold 25 of value, bought at 12.5: a 12.5 gain held just over a year, long.
        let taxed = rebalanced_value(&frame(), &[0.5, 0.5], &kinds, &RULES, &nothing, None, true);
        let charges = 25.0 * 0.001 + 25.0 * 0.00005;
        let tax = 12.5 * 0.125 * 1.04;
        near(taxed, 150.0 - charges - tax);
        let costs_only =
            rebalanced_value(&frame(), &[0.5, 0.5], &kinds, &RULES, &nothing, None, false);
        near(costs_only, 150.0 - charges);
        // With ₹100 of capital the exemption covers the whole gain.
        let exempt = rebalanced_value(
            &frame(),
            &[0.5, 0.5],
            &kinds,
            &RULES,
            &nothing,
            Some(100.0),
            true,
        );
        near(exempt, 150.0 - charges);
    }

    #[test]
    fn the_oldest_lot_is_sold_first_and_a_year_exactly_is_still_short() {
        let mut lots: VecDeque<Lot<i32>> = [(0, 10.0), (1, 30.0)]
            .map(|(bought, cost)| Lot {
                bought,
                units: 1.0,
                cost,
            })
            .into();
        let choice = choice();
        let sale = Sale {
            kind: Kind::EquityFund,
            rules: &RULES,
            choice: &choice,
            price: 100.0,
        };
        // In month 13 the first lot is 13 months old, the second exactly 12.
        let held_over = |bought: i32, months: i32| 13 - bought > months;
        let mut gains = Gains::default();
        let charges = sale.take(&mut lots, 1.5, held_over, &mut gains);
        near(gains.equity_long, 90.0);
        near(gains.equity_short, 35.0);
        // The transaction tax on 150 sold, and 1% exit load on the young 50 only.
        near(charges, 150.0 * 0.000_01 + 0.5);
        near(lots[0].units, 0.5);
        near(lots[0].cost, 30.0);
        // One month later the same lot is long-term and free of the load.
        let mut gains = Gains::default();
        let charges = sale.take(&mut lots, 0.5, |b, m| 14 - b > m, &mut gains);
        near(gains.equity_long, 35.0);
        near(charges, 50.0 * 0.000_01);
        assert!(lots.is_empty());
    }

    #[test]
    fn rebalancing_charges_the_exit_load_only_within_a_year() {
        let kinds = [Kind::EquityFund, Kind::DebtFund];
        let loaded = TaxChoice {
            exit_load_pct: 1.0,
            trading_cost_pct: 0.0,
            ..choice()
        };
        // Sold at the first anniversary that has a price: a day over a year, or,
        // with that day brought back to the anniversary itself, exactly a year.
        let value = |second: Date| {
            let mut prices = frame();
            prices.dates[1] = second;
            rebalanced_value(&prices, &[0.5, 0.5], &kinds, &free(), &loaded, None, false)
        };
        near(value(date(2024, 1, 3)), 150.0);
        near(value(date(2024, 1, 2)), 150.0 - 25.0 * 0.01);
    }

    #[test]
    fn the_exemption_is_described_as_each_replay_applies_it() {
        let said = assumptions(&RULES, &choice()).join(" ");
        assert!(said.contains("The simulated outcomes apply the yearly exemption; the backtest's rebalancing line applies it only when a starting capital is given."));
    }
}
