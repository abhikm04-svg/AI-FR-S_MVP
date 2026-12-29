//! What this app's fund selection adds to the web app's rules: a ceiling on equity for
//! each risk level, a split of equity by company size, and what a holding counts as.
//! Every number is a judgement call, recorded in PLAN.md, and not a finding from data.

use crate::model::{Mix, Risk, UserPrefs};
use regex::Regex;
use std::sync::LazyLock;

/// Gold's price swings are judged over its whole history against this, not against
/// the limit for each holding of the person's risk level.
pub const GOLD_SWING_LIMIT_PCT: f64 = 25.0;
/// Debt that swings less than this has no meaningful risk ratios, and is weighted as
/// if it swung this much.
pub const DEBT_SWING_FLOOR_PCT: f64 = 1.0;
/// At this horizon or less, nothing is put in shares.
pub const NO_EQUITY_YEARS: f64 = 1.0;
/// Under this horizon, nothing is put in one sector or theme.
pub const NO_THEMES_YEARS: f64 = 5.0;

/// The risk level these rules apply to, a range counting as its upper end; none when
/// the web app's rules were asked for.
pub fn risk_level(prefs: &UserPrefs) -> Option<&str> {
    let (Risk::One(name) | Risk::Range(_, name)) = &prefs.risk;
    (!prefs.web_rules).then_some(name.as_str())
}

/// The company-size split these rules aim for; none under the web app's rules.
pub fn split_for(prefs: &UserPrefs, horizon_years: f64) -> Option<Size> {
    risk_level(prefs).map(|risk| size_split(horizon_years, risk))
}

/// The most equity, in percent, for this risk level and horizon.
pub fn equity_limit_pct(horizon_years: f64, risk: &str) -> f64 {
    if horizon_years <= NO_EQUITY_YEARS {
        0.0
    } else {
        equity_ceiling_pct(risk)
    }
}

/// Moves equity above the limit into debt.
pub fn limit_equity(mix: &mut Mix, limit_pct: f64) {
    let equity = mix.get("equity").copied().unwrap_or(0.0);
    if equity > limit_pct {
        mix.insert("equity".into(), limit_pct);
        *mix.entry("debt".into()).or_insert(0.0) += equity - limit_pct;
    }
}

/// Shares of large, mid and small companies, as fractions that sum to 1.
pub type Size = [f64; 3];

pub const LARGE: Size = [1.0, 0.0, 0.0];
pub const MID: Size = [0.0, 1.0, 0.0];
pub const SMALL: Size = [0.0, 0.0, 1.0];
/// A fund free to hold any size: assumed, as its holdings are not read for this.
pub const ANY_SIZE: Size = [0.7, 0.2, 0.1];
/// SEBI has a multi-cap fund keep at least a quarter each in large, mid and small
/// companies, so no more than half can be large.
pub const MULTI_CAP: Size = [0.5, 0.25, 0.25];
const LARGE_AND_MID: Size = [0.5, 0.5, 0.0];
const MID_AND_SMALL: Size = [0.0, 0.5, 0.5];

/// Equity's most, in percent of the portfolio. A level that is not known is taken as
/// Moderate's.
pub fn equity_ceiling_pct(risk: &str) -> f64 {
    match risk {
        "Ultra Conservative" => 20.0,
        "Conservative" => 40.0,
        "Aggressive" => 85.0,
        "Very Aggressive" | "Speculative / High Alpha" => 90.0,
        _ => 75.0,
    }
}

/// Whether the level is Aggressive or above.
pub fn is_aggressive(risk: &str) -> bool {
    matches!(
        risk,
        "Aggressive" | "Very Aggressive" | "Speculative / High Alpha"
    )
}

/// How the equity is split by company size.
pub fn size_split(horizon_years: f64, risk: &str) -> Size {
    let careful = matches!(risk, "Ultra Conservative" | "Conservative");
    let bold = is_aggressive(risk);
    let [careful_row, moderate_row, bold_row] = if horizon_years < 5.0 {
        [LARGE, [0.85, 0.15, 0.0], [0.75, 0.20, 0.05]]
    } else if horizon_years <= 10.0 {
        [[0.85, 0.15, 0.0], [0.70, 0.20, 0.10], [0.55, 0.25, 0.20]]
    } else {
        [[0.80, 0.20, 0.0], [0.60, 0.25, 0.15], [0.50, 0.25, 0.25]]
    };
    if careful {
        careful_row
    } else if bold {
        bold_row
    } else {
        moderate_row
    }
}

macro_rules! pattern {
    ($name:ident, $expression:expr) => {
        static $name: LazyLock<Regex> =
            LazyLock::new(|| Regex::new($expression).expect("the pattern compiles"));
    };
}

pattern!(LARGE_MID_NAME, r"(?i)large\s*(&|and)?\s*mid");
pattern!(MID_SMALL_NAME, r"(?i)mid\s*small");
pattern!(SMALL_NAME, r"(?i)small|sml|micro");
pattern!(MID_NAME, r"(?i)mid\s*cap");
pattern!(WHOLE_MARKET_NAME, r"(?i)\b500\b|total market");
pattern!(MULTI_CAP_NAME, r"(?i)multi\s*cap");
pattern!(
    LARGE_INDEX_NAME,
    r"(?i)nifty\s*(50\b|next\s*50|100\b)|sensex"
);
// Read off the list of traded funds that `examples/compare_rules.rs` prints.
pattern!(
    LARGE_INDEX_SYMBOL,
    r"^([A-Z]*NIFTY(1|50)?(BEES|IETF|ETF|CASE|ADD|BETA|BETF|AXIS|ET)?|JUNIORBEES|SETFNIF50|SETFNN50|[A-Z]*NIF(ETF|TETF)|[A-Z]*NIF100(BEES|IETF)?|[A-Z]*NIFTY100(EW)?|[A-Z]*(NEXT|NXT)50(IETF|ETF|ADD|BETA)?|SNXT(30BEES|50BETA)|[A-Z]*NN50[A-Z]*|[A-Z]*SENSEX[A-Z]*|[A-Z]*SEN[SX]?ETF[A-Z]*|LICNETF(N50|SEN))\.NS$"
);
// An index of another country's companies.
pattern!(
    FOREIGN_INDEX_NAME,
    r"(?i)s\s*&\s*p\s*500|nasdaq|hang\s*seng|msci"
);
pattern!(FOREIGN_INDEX_SYMBOL, r"SP500");
// One that picks or weighs by a factor. Where it states a size, it is that size.
pattern!(
    FACTOR_INDEX_NAME,
    r"(?i)low\s*vol|quality|value|equal\s*weight|momentum|alpha"
);
pattern!(
    FACTOR_INDEX_SYMBOL,
    r"LOWVOL|QUAL|VAL|EQUAL|EQ50|EW\.|NV20|MOM|ALPHA"
);
pattern!(SILVER, r"(?i)silver|silv|slvr");
pattern!(CREDIT_RISK, r"(?i)credit\s*risk");

pub fn is_silver(ticker: &str, name: &str, category: Option<&str>) -> bool {
    [ticker, name, category.unwrap_or_default()]
        .iter()
        .any(|text| SILVER.is_match(text))
}

pub fn is_credit_risk(name: &str, category: Option<&str>) -> bool {
    CREDIT_RISK.is_match(name) || CREDIT_RISK.is_match(category.unwrap_or_default())
}

/// The company sizes an equity holding stands for. `category` is AMFI's for a fund, and
/// for a share the size of the NSE index it is in.
pub fn size_of(ticker: &str, name: &str, is_share: bool, category: Option<&str>) -> Size {
    let cat = category.unwrap_or_default().to_lowercase();
    if is_share {
        return match cat.as_str() {
            "mid cap" => MID,
            "small cap" => SMALL,
            _ => LARGE,
        };
    }
    let listed = ticker.ends_with(".NS");
    if cat.contains("large & mid") {
        return LARGE_AND_MID;
    }
    if cat.contains("multi cap") {
        return MULTI_CAP;
    }
    if cat.contains("large cap") {
        return LARGE;
    }
    if cat.contains("mid cap") {
        return MID;
    }
    if cat.contains("small cap") {
        return SMALL;
    }
    // Index funds and ETFs are known by their name, or an ETF by its symbol alone.
    let indexed = listed || cat.contains("index") || cat.contains("etf");
    if !indexed {
        return ANY_SIZE;
    }
    let text = if listed { ticker } else { name };
    let (foreign, factor) = if listed {
        (&FOREIGN_INDEX_SYMBOL, &FACTOR_INDEX_SYMBOL)
    } else {
        (&FOREIGN_INDEX_NAME, &FACTOR_INDEX_NAME)
    };
    if foreign.is_match(text) {
        SMALL
    } else if MULTI_CAP_NAME.is_match(text) {
        MULTI_CAP
    } else if LARGE_MID_NAME.is_match(text) {
        LARGE_AND_MID
    } else if MID_SMALL_NAME.is_match(text) {
        MID_AND_SMALL
    } else if SMALL_NAME.is_match(text) {
        SMALL
    } else if MID_NAME.is_match(text) || (listed && text.contains("MID")) {
        MID
    } else if factor.is_match(text) {
        SMALL
    } else if WHOLE_MARKET_NAME.is_match(text) || (listed && text.contains("500")) {
        ANY_SIZE
    } else if is_large_index(ticker, name) {
        LARGE
    } else {
        SMALL
    }
}

fn is_large_index(ticker: &str, name: &str) -> bool {
    if ticker.ends_with(".NS") {
        // A bank index is one sector, whatever else its symbol says.
        !ticker.contains("BANK") && LARGE_INDEX_SYMBOL.is_match(ticker)
    } else {
        LARGE_INDEX_NAME.is_match(name)
    }
}

/// The category an equity fund counts towards, for the limit on any one of them; none
/// for a share, and for a large-company index fund or ETF, which carries no manager's
/// style.
pub fn capped_category(
    ticker: &str,
    name: &str,
    is_share: bool,
    category: Option<&str>,
) -> Option<String> {
    if is_share {
        return None;
    }
    let cat = category.unwrap_or_default().to_lowercase();
    let indexed = ticker.ends_with(".NS") || cat.contains("index") || cat.contains("etf");
    if indexed {
        let size = size_of(ticker, name, false, category);
        return match size {
            LARGE => None,
            MID => Some("mid cap fund".into()),
            SMALL
                if SMALL_NAME.is_match(if ticker.ends_with(".NS") {
                    ticker
                } else {
                    name
                }) =>
            {
                Some("small cap fund".into())
            }
            SMALL => Some("other index fund".into()),
            _ => Some("whole market index fund".into()),
        };
    }
    // "Equity Scheme - Mid Cap Fund" and "Equity Schemes - Mid Cap Fund" are one.
    let own = cat.rsplit(" - ").next().unwrap_or_default().trim();
    let own = if own.contains("elss") { "elss" } else { own };
    (!own.is_empty()).then(|| own.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equity_above_the_limit_goes_to_debt() {
        let mut mix = Mix::from([("equity".into(), 85.0), ("debt".into(), 5.0)]);
        limit_equity(&mut mix, equity_limit_pct(12.0, "Moderate"));
        assert_eq!((mix["equity"], mix["debt"]), (75.0, 15.0));
        limit_equity(&mut mix, equity_limit_pct(12.0, "Aggressive"));
        assert_eq!(mix["equity"], 75.0);
        limit_equity(&mut mix, equity_limit_pct(1.0, "Aggressive"));
        assert_eq!((mix["equity"], mix["debt"]), (0.0, 90.0));
    }

    #[test]
    fn each_step_of_risk_allows_more_equity() {
        let levels = [
            "Ultra Conservative",
            "Conservative",
            "Moderate",
            "Aggressive",
            "Very Aggressive",
            "Speculative / High Alpha",
        ];
        let ceilings = levels.map(equity_ceiling_pct);
        assert_eq!(ceilings, [20.0, 40.0, 75.0, 85.0, 90.0, 90.0]);
        assert_eq!(equity_ceiling_pct("Unheard of"), 75.0);
        assert!(!is_aggressive("Moderate"));
        assert!(levels[3..].iter().all(|l| is_aggressive(l)));
    }

    #[test]
    fn the_split_moves_down_in_size_with_time_and_willingness() {
        // The boundaries: 5 and 10 years belong to the middle row.
        assert_eq!(size_split(4.9, "Moderate"), [0.85, 0.15, 0.0]);
        assert_eq!(size_split(5.0, "Moderate"), [0.70, 0.20, 0.10]);
        assert_eq!(size_split(10.0, "Moderate"), [0.70, 0.20, 0.10]);
        assert_eq!(size_split(25.0, "Moderate"), [0.60, 0.25, 0.15]);
        assert_eq!(size_split(3.0, "Conservative"), LARGE);
        assert_eq!(size_split(7.0, "Ultra Conservative"), [0.85, 0.15, 0.0]);
        assert_eq!(size_split(25.0, "Conservative"), [0.80, 0.20, 0.0]);
        assert_eq!(size_split(3.0, "Aggressive"), [0.75, 0.20, 0.05]);
        assert_eq!(size_split(7.0, "Very Aggressive"), [0.55, 0.25, 0.20]);
        assert_eq!(size_split(25.0, "Aggressive"), [0.50, 0.25, 0.25]);
        for years in [1.0, 7.0, 25.0] {
            for risk in ["Conservative", "Moderate", "Aggressive"] {
                let total: f64 = size_split(years, risk).iter().sum();
                assert!((total - 1.0).abs() < 1e-9, "{years} {risk}");
            }
        }
    }

    #[test]
    fn a_holding_has_the_size_its_category_name_or_index_says() {
        let fund = |category: &str, name: &str| size_of("100001", name, false, Some(category));
        let cases = [
            ("Equity Scheme - Large Cap Fund", "ABC Bluechip", LARGE),
            ("Equity Scheme - Mid Cap Fund", "ABC Fund", MID),
            ("Equity Scheme - Small Cap Fund", "ABC Fund", SMALL),
            ("Equity Scheme - Large & Mid Cap Fund", "ABC", LARGE_AND_MID),
            ("Equity Scheme - Flexi Cap Fund", "ABC", ANY_SIZE),
            ("Equity Scheme - Multi Cap Fund", "ABC", MULTI_CAP),
            (
                "Other Scheme - Index Funds",
                "ABC Nifty500 Multicap 50:25:25 Index Fund",
                MULTI_CAP,
            ),
            ("Equity Schemes - ELSS- Tax Saver Fund", "ABC", ANY_SIZE),
            (
                "Other Scheme - Index Funds",
                "HDFC Nifty 50 Index Fund",
                LARGE,
            ),
            (
                "Other Scheme - Index Funds",
                "ABC Nifty Next 50 Index",
                LARGE,
            ),
            (
                "Other Scheme - Index Funds",
                "ABC Nifty Midcap 150 Index",
                MID,
            ),
            (
                "Other Scheme - Index Funds",
                "ABC Nifty Smallcap 250 Index",
                SMALL,
            ),
            (
                "Other Scheme - Index Funds",
                "ABC Nifty LargeMidcap 250",
                LARGE_AND_MID,
            ),
            (
                "Other Scheme - Index Funds",
                "ABC Nifty MidSmallcap 400",
                MID_AND_SMALL,
            ),
            (
                "Other Scheme - Index Funds",
                "ABC Nifty 500 Index Fund",
                ANY_SIZE,
            ),
        ];
        for (category, name, size) in cases {
            assert_eq!(fund(category, name), size, "{category}, {name}");
        }
        let etf = |symbol: &str| size_of(symbol, symbol, false, None);
        assert_eq!(etf("NIFTYBEES.NS"), LARGE);
        assert_eq!(etf("JUNIORBEES.NS"), LARGE);
        assert_eq!(etf("MID150BEES.NS"), MID);
        assert_eq!(etf("HDFCSML250.NS"), SMALL);
        assert_eq!(etf("MOSMALL250.NS"), SMALL);
        assert_eq!(etf("HDFCMID150.NS"), MID);
        for large in [
            "SETFNIF50.NS",
            "HDFCNIFTY.NS",
            "NIFTYIETF.NS",
            "SETFNN50.NS",
            "HDFCSENSEX.NS",
            "UTINIFTETF.NS",
            "LICNETFN50.NS",
            "HDFCNIF100.NS",
            "NEXT50BETA.NS",
            "GROWWNXT50.NS",
            "SNXT30BEES.NS",
        ] {
            assert_eq!(etf(large), LARGE, "{large}");
        }
        // Not known to be large Indian companies: held with care.
        for other in [
            "MOM100.NS",
            "MON100.NS",
            "HNGSNGBEES.NS",
            "BANKBEES.NS",
            "BANKNIFTY1.NS",
            "EBANKNIFTY.NS",
            "MOSP500.NS",
            "NV20BEES.NS",
            "NIFTY100EW.NS",
            "LOWVOLIETF.NS",
            "EQUAL50ADD.NS",
        ] {
            assert_eq!(etf(other), SMALL, "{other}");
        }
        for name in [
            "ABC Nifty Microcap 250",
            "ABC Nasdaq 100 Index Fund",
            "Motilal Oswal S&P 500 Index Fund",
            "UTI Nifty 100 Low Volatility 30",
            "HDFC NIFTY100 Quality 30",
            "ABC Nifty 50 Value 20",
            "ABC Nifty 50 Equal Weight",
        ] {
            assert_eq!(fund("Other Scheme - Index Funds", name), SMALL, "{name}");
            assert!(
                capped_category("1", name, false, Some("Other Scheme - Index Funds")).is_some()
            );
        }
        for (name, size) in [
            ("UTI Nifty Midcap 150 Quality 50", MID),
            ("Edelweiss Nifty Midcap150 Momentum 50", MID),
            ("Kotak Nifty Midcap 150 Momentum 50", MID),
            (
                "UTI Nifty Midsmallcap 400 Momentum Quality 100",
                MID_AND_SMALL,
            ),
            ("ABC Nifty Smallcap 250 Quality 50", SMALL),
            ("ABC Nifty 500 Momentum 50", SMALL),
        ] {
            assert_eq!(fund("Other Scheme - Index Funds", name), size, "{name}");
        }
        assert_eq!(etf("MIDQ50ADD.NS"), MID);
        assert_eq!(etf("MONIFTY500.NS"), ANY_SIZE);
        let share = |index: Option<&str>| size_of("X.NS", "X Limited", true, index);
        assert_eq!(share(Some("Mid Cap")), MID);
        assert_eq!(share(Some("Small Cap")), SMALL);
        assert_eq!(share(Some("Large Cap")), LARGE);
        assert_eq!(share(None), LARGE);
    }

    #[test]
    fn only_a_large_company_index_is_outside_the_category_limit() {
        let of = |ticker: &str, category: &str, name: &str| {
            capped_category(ticker, name, false, Some(category))
        };
        let index = "Other Scheme - Index Funds";
        assert_eq!(of("1", index, "ABC Nifty 50 Index Fund"), None);
        assert_eq!(of("NIFTYBEES.NS", "", "NIFTYBEES (ETF)"), None);
        let mid = Some("mid cap fund".to_string());
        assert_eq!(of("1", index, "ABC Nifty Midcap 150 Index"), mid);
        assert_eq!(of("1", "Equity Scheme - Mid Cap Fund", "ABC"), mid);
        assert_eq!(of("1", "Equity Schemes - Mid Cap Fund", "ABC"), mid);
        assert_eq!(
            of("1", index, "ABC Nifty Smallcap 250"),
            Some("small cap fund".into())
        );
        assert_eq!(
            of("1", index, "ABC Nifty 500"),
            Some("whole market index fund".into())
        );
        assert_eq!(
            of("1", "Equity Scheme - Large Cap Fund", "ABC"),
            Some("large cap fund".into())
        );
        assert_eq!(
            of("1", "Equity Schemes - ELSS- Tax Saver Fund", "ABC"),
            Some("elss".into())
        );
        assert_eq!(of("1", "", "ABC Fund"), None);
        assert_eq!(capped_category("X.NS", "X", true, Some("Mid Cap")), None);
    }

    #[test]
    fn silver_and_credit_risk_are_recognised() {
        assert!(is_silver("SILVERBEES.NS", "SILVERBEES (ETF)", None));
        assert!(is_silver("TATSILV.NS", "TATSILV (ETF)", None));
        assert!(is_silver("GROWWSLVR.NS", "GROWWSLVR (ETF)", None));
        assert!(is_silver("1", "ABC ETF FoF", Some("FoF - Silver")));
        assert!(!is_silver("GOLDBEES.NS", "GOLDBEES (ETF)", None));
        assert!(is_credit_risk("ABC Credit Risk Fund", None));
        assert!(is_credit_risk(
            "ABC Fund",
            Some("Debt Scheme - Credit Risk Fund")
        ));
        assert!(!is_credit_risk(
            "ABC Liquid Fund",
            Some("Debt Scheme - Liquid Fund")
        ));
    }
}
