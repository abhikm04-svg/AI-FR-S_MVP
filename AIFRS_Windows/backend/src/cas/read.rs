//! Turns the lines of a statement into holdings. Only what describes an
//! investment is taken: the investor's name, PAN, address, contact, nominee,
//! bank, demat and folio details are never read into a value.

use super::pdf::Line;
use jiff::civil::Date;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// Which statement a holding came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// CAMS or KFintech with every transaction.
    Detailed,
    /// CAMS or KFintech with balances only.
    Summary,
    Nsdl,
    Cdsl,
}

impl Source {
    /// Demat statements come from a depository; the others from the fund registrars.
    pub fn is_demat(self) -> bool {
        matches!(self, Self::Nsdl | Self::Cdsl)
    }
}

/// What a transaction did. Its printed description is not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Purchase,
    Sip,
    Redemption,
    SwitchIn,
    SwitchOut,
    DividendPaid,
    DividendReinvested,
    Reversal,
    Bonus,
    /// Stamp duty, transaction tax or tax deducted: money without units.
    Charge,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transaction {
    pub date: Date,
    pub kind: Kind,
    /// Rupees, negative when money came back.
    pub amount: Option<f64>,
    /// Units added, negative when units left.
    pub units: Option<f64>,
    pub price: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Holding {
    pub isin: String,
    /// From AMFI's or NSE's list, or typed by the investor. Never the
    /// statement's own words, which could hold a person's name.
    pub name: String,
    /// What the statement printed beside the row, shown while the investor
    /// checks it and never stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_as: Option<String>,
    pub units: f64,
    pub price: Option<f64>,
    pub price_date: Option<Date>,
    /// Value the statement prints.
    pub value: Option<f64>,
    /// Cost the statement prints.
    pub cost: Option<f64>,
    /// What the investor says they paid.
    #[serde(default)]
    pub typed_cost: Option<f64>,
    /// Units held before the first transaction listed.
    pub opening_units: f64,
    pub transactions: Vec<Transaction>,
    pub source: Source,
    /// Things the user should look at.
    pub checks: Vec<String>,
    /// Units the newest depository statement showed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub demat_units: Option<f64>,
    /// Units the newest registrar statement showed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folio_units: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Statement {
    pub source: Source,
    /// Last day the statement covers.
    pub as_of: Option<Date>,
    pub holdings: Vec<Holding>,
    /// Holding lines that could not be understood, with long numbers masked.
    pub unmatched: Vec<String>,
    /// The statement's own total value.
    pub total: Option<f64>,
}

pub const UNKNOWN_LAYOUT: &str = "This does not look like a consolidated account statement from CAMS, KFintech, \
                                  NSDL or CDSL, or its layout is new to the app. Nothing was imported.";

/// Units differing by less than this are equal; statements print 3 or 4 decimals.
const UNIT_SLACK: f64 = 0.01;

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a fixed pattern")
}

static DATE: LazyLock<Regex> =
    LazyLock::new(|| regex(r"\b(\d{1,2})[-/ ]([A-Za-z]{3}|\d{2})[-/ ](\d{4})\b"));
static ISIN: LazyLock<Regex> = LazyLock::new(|| regex(r"\bIN[EF0-9][0-9A-Z]{8}[0-9]\b"));
static OPENING: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)opening\s+unit\s+balance\s*:?\s*([\d,.]+)"));
static CLOSING: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)closing\s+unit\s+balance\s*:?\s*([\d,.]+)"));
static NAV_ON: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?i)NAV\s+on\s+(\d{2}-[A-Za-z]{3}-\d{4})\s*:\s*(?:INR|Rs\.?)?\s*([\d,.]+)")
});
static VALUE_ON: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)(?:valuation|market\s+value)\s+on\s+\d{2}-[A-Za-z]{3}-\d{4}\s*:\s*(?:INR|Rs\.?)?\s*([\d,.]+)",
    )
});
static COST: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)(?:total\s+)?cost\s+value\s*:\s*(?:INR|Rs\.?)?\s*([\d,.]+)"));
/// "128TSDGG-" and the like: the registrar's scheme code before the name.
static SCHEME_CODE: LazyLock<Regex> = LazyLock::new(|| regex(r"^\s*[A-Z0-9]*[0-9A-Z]{2,}\s*-\s*"));
static AFTER_NAME: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)\s*[-(\s]*(?:ISIN\b|\(\s*advisor|registrar\s*:|\(\s*(?:non[- ]?)?demat|\(\s*formerly|\(\s*erstwhile).*$",
    )
});
static LONG_NUMBER: LazyLock<Regex> = LazyLock::new(|| regex(r"\d{6,}(?:\s*/\s*\d+)?"));
static PAN: LazyLock<Regex> = LazyLock::new(|| regex(r"\b[A-Z]{5}\d{4}[A-Z]\b"));
static EMAIL: LazyLock<Regex> = LazyLock::new(|| regex(r"\S+@\S+"));

/// A printed number: "1,23,456.78", "(12.5)" for a negative one.
fn number(text: &str) -> Option<f64> {
    let text = text.trim().trim_start_matches('₹').trim();
    let (negative, digits) = match text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        Some(inner) => (true, inner),
        None => (false, text),
    };
    let plain: String = digits.chars().filter(|c| *c != ',').collect();
    if plain.is_empty()
        || !plain
            .chars()
            .enumerate()
            .all(|(i, c)| c.is_ascii_digit() || c == '.' || (c == '-' && i == 0))
    {
        return None;
    }
    let value: f64 = plain.parse().ok()?;
    value
        .is_finite()
        .then_some(if negative { -value } else { value })
}

fn date_in(text: &str) -> Option<Date> {
    let found = DATE.captures(text)?;
    let month = match found[2].to_ascii_lowercase().as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        digits => digits.parse().ok()?,
    };
    Date::new(found[3].parse().ok()?, month, found[1].parse().ok()?).ok()
}

/// The last date on the line: the end of "from X to Y".
fn last_date_in(text: &str) -> Option<Date> {
    DATE.find_iter(text)
        .filter_map(|m| date_in(m.as_str()))
        .last()
}

/// A line kept for the user to see, without account numbers, PAN or email.
fn masked(text: &str) -> String {
    let text = EMAIL.replace_all(text, "•••");
    let text = PAN.replace_all(&text, "•••");
    LONG_NUMBER.replace_all(&text, "•••").into_owned()
}

/// Which statement this is, from the words on its first two pages.
fn detect(lines: &[Line]) -> Option<Source> {
    let head: String = lines
        .iter()
        .filter(|l| l.page <= 2)
        .map(|l| l.text() + "\n")
        .collect();
    let all_has = |words: &str| lines.iter().any(|l| l.text().contains(words));
    if head.contains("NSDL Consolidated Account Statement") || head.contains("About NSDL") {
        Some(Source::Nsdl)
    } else if head.contains("Central Depository Services (India) Limited") {
        Some(Source::Cdsl)
    } else if all_has("Folio No") || head.contains("CAMSCASWS") || head.contains("KFINCASWS") {
        if all_has("Opening Unit Balance") {
            Some(Source::Detailed)
        } else if head
            .to_ascii_lowercase()
            .contains("consolidated account summary")
        {
            Some(Source::Summary)
        } else {
            None
        }
    } else {
        None
    }
}

fn holding(isin: &str, name: String, source: Source) -> Holding {
    Holding {
        isin: isin.to_string(),
        name,
        read_as: None,
        units: 0.0,
        price: None,
        price_date: None,
        value: None,
        cost: None,
        typed_cost: None,
        opening_units: 0.0,
        transactions: Vec::new(),
        source,
        checks: Vec::new(),
        demat_units: None,
        folio_units: None,
    }
}

/// How a name the app made up, for want of a listed one, begins.
pub const UNNAMED: &str = "Unnamed holding";

/// A name built from fixed words and the ISIN alone.
fn placeholder(isin: &str, printed: &str) -> String {
    let printed = printed.to_ascii_lowercase();
    match security(isin) {
        Security::Government if printed.contains("gold") || printed.contains("sgb") => {
            format!("Sovereign gold bond {isin}")
        }
        Security::Government => format!("Government security {isin}"),
        _ => format!("{UNNAMED} {isin}"),
    }
}

/// What an Indian ISIN says it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Security {
    Fund,
    Share,
    /// A company's bond, debenture, preference share or other paper.
    CompanyDebt,
    /// A unit of a listed property (REIT) or infrastructure (InvIT) trust.
    Trust,
    Government,
}

/// `INF` is a fund, `INE` a company's security whose 8th and 9th characters
/// say which kind (01 for ordinary shares), `IN9` a partly paid share, and the
/// other digits central and state governments.
pub fn security(isin: &str) -> Security {
    match isin.as_bytes() {
        [b'I', b'N', b'F', ..] => Security::Fund,
        [b'I', b'N', b'E', _, _, _, _, b'2', b'3' | b'5', ..] => Security::Trust,
        [b'I', b'N', b'E', _, _, _, _, a, b, ..]
            if a.is_ascii_digit() && b.is_ascii_digit() && [*a, *b] != *b"01" =>
        {
            Security::CompanyDebt
        }
        [b'I', b'N', b'0'..=b'8', ..] => Security::Government,
        _ => Security::Share,
    }
}

/// Adds two printed amounts, keeping "not printed" when either is missing.
fn both(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    Some(a? + b?)
}

/// One fund in several folios or accounts is one holding.
fn add(holdings: &mut Vec<Holding>, new: Holding) {
    match holdings.iter_mut().find(|h| h.isin == new.isin) {
        Some(h) => {
            h.units += new.units;
            h.opening_units += new.opening_units;
            h.value = both(h.value, new.value);
            h.cost = both(h.cost, new.cost);
            h.price = h.price.or(new.price);
            h.price_date = h.price_date.max(new.price_date);
            h.transactions.extend(new.transactions);
            h.transactions.sort_by_key(|t| t.date);
            for check in new.checks {
                if !h.checks.contains(&check) {
                    h.checks.push(check);
                }
            }
        }
        None => holdings.push(new),
    }
}

fn kind_of(description: &str, units: Option<f64>) -> Kind {
    let d = description.to_ascii_lowercase();
    let has = |word: &str| d.contains(word);
    // A plan's name can say IDCW or dividend, so only a row that moves no
    // units is a payout.
    let payout = has("idcw") || has("dividend");
    let Some(units) = units else {
        return if has("stamp") || has("stt") || has("tds") || has("tax") {
            Kind::Charge
        } else if payout {
            Kind::DividendPaid
        } else {
            Kind::Other
        };
    };
    let switched = has("switch") || has("systematic transfer") || has("stp") || has("s t p");
    if [
        "reversal",
        "reversed",
        "rejection",
        "dishonoured",
        "payment not received",
        "insufficient",
    ]
    .iter()
    .any(|w| has(w))
    {
        Kind::Reversal
    } else if switched {
        if units < 0.0 {
            Kind::SwitchOut
        } else {
            Kind::SwitchIn
        }
    } else if units < 0.0 {
        Kind::Redemption
    } else if payout && has("reinvest") && !has("purchase") {
        Kind::DividendReinvested
    } else if has("bonus") {
        Kind::Bonus
    } else if has("sip") || has("systematic") || has("instalment") || has("installment") {
        Kind::Sip
    } else {
        Kind::Purchase
    }
}

/// A dated row of the transaction table, or `None` for any other line.
fn transaction(line: &Line) -> Option<Transaction> {
    let first = &line.cells.first()?.text;
    let found = DATE.find(first)?;
    if found.start() != 0 {
        return None;
    }
    let date = date_in(found.as_str())?;
    // Numbers stand at the right; the description is what lies before them.
    let mut numbers = Vec::new();
    let mut end = line.cells.len();
    while end > 1 {
        let Some(n) = number(&line.cells[end - 1].text) else {
            break;
        };
        numbers.insert(0, n);
        end -= 1;
    }
    let mut description = first[found.end()..].to_string();
    for cell in &line.cells[1..end] {
        description.push(' ');
        description.push_str(&cell.text);
    }
    let (amount, units, price) = match numbers[..] {
        [amount, units, price, _balance] => (Some(amount), Some(units), Some(price)),
        // Older statements leave the price out.
        [amount, units, _balance] => (
            Some(amount),
            Some(units),
            (units != 0.0).then(|| (amount / units).abs()),
        ),
        [amount] => (Some(amount), None, None),
        _ => return None,
    };
    Some(Transaction {
        date,
        kind: kind_of(&description, units),
        amount,
        units,
        price,
    })
}

/// The scheme's name from its heading, without codes, ISIN and registrar.
fn scheme_name(text: &str) -> String {
    let text = AFTER_NAME.replace(text, "");
    let text = SCHEME_CODE.replace(&text, "");
    text.trim().trim_end_matches(['-', '(', ' ']).to_string()
}

fn finish(holdings: &mut Vec<Holding>, unmatched: &mut Vec<String>, open: Option<Holding>) {
    if let Some(h) = open {
        // No closing balance arrived, so nothing about this one can be trusted.
        unmatched.push(format!(
            "{} ({}): no closing balance was found",
            h.name, h.isin
        ));
    }
    holdings.retain(|h| !h.isin.is_empty());
}

fn detailed(lines: &[Line], out: &mut Statement) {
    let mut open: Option<Holding> = None;
    let mut before = String::new();
    for (i, line) in lines.iter().enumerate() {
        let text = line.text();
        if out.as_of.is_none() && text.contains(" To ") && date_in(&text).is_some() {
            out.as_of = last_date_in(&text);
        }
        if let Some(found) = OPENING.captures(&text) {
            if let Some(h) = open.as_mut() {
                h.opening_units = number(&found[1]).unwrap_or(0.0);
            }
        } else if let Some(found) = CLOSING.captures(&text) {
            let Some(mut h) = open.take() else {
                continue;
            };
            h.units = number(&found[1]).unwrap_or(0.0);
            // The valuation may run on to the next lines.
            let tail: String = lines[i..]
                .iter()
                .take(3)
                .map(Line::text)
                .collect::<Vec<_>>()
                .join(" ");
            if let Some(nav) = NAV_ON.captures(&tail) {
                h.price_date = date_in(&nav[1]);
                h.price = number(&nav[2]);
            }
            h.value = VALUE_ON.captures(&tail).and_then(|v| number(&v[1]));
            h.cost = COST.captures(&tail).and_then(|v| number(&v[1]));
            let moved: f64 = h.transactions.iter().filter_map(|t| t.units).sum();
            if (h.opening_units + moved - h.units).abs() > UNIT_SLACK {
                h.checks.push(
                    "The transactions read do not add up to the closing units. A split, merger or a \
                     line the app could not read may be the reason."
                        .into(),
                );
            }
            add(&mut out.holdings, h);
        } else if text.contains("ISIN") {
            let joined = format!(
                "{text}{}",
                lines.get(i + 1).map(Line::text).unwrap_or_default()
            );
            let Some(isin) = ISIN.find(&text).or_else(|| ISIN.find(&joined)) else {
                out.unmatched.push(masked(&text));
                continue;
            };
            let mut name = scheme_name(&text);
            if name.is_empty() {
                name = scheme_name(&before);
            }
            finish(&mut out.holdings, &mut out.unmatched, open.take());
            open = Some(holding(isin.as_str(), name, out.source));
        } else if let Some(t) = transaction(line)
            && let Some(h) = open.as_mut()
        {
            h.transactions.push(t);
        }
        before = text;
    }
    finish(&mut out.holdings, &mut out.unmatched, open);
}

/// A registrar's summary prints one row per holding: folio, ISIN, name,
/// optional cost, units, NAV date, NAV, value, registrar.
fn summary(lines: &[Line], out: &mut Statement) {
    for (i, line) in lines.iter().enumerate() {
        let text = line.text();
        let Some(at) = line.cells.iter().position(|c| ISIN.is_match(&c.text)) else {
            continue;
        };
        let isin = ISIN.find(&line.cells[at].text).expect("matched above");
        let rest = &line.cells[at..];
        let dated = rest.iter().position(|c| date_in(&c.text).is_some());
        let read = dated.and_then(|d| {
            let before: Vec<f64> = rest[..d].iter().filter_map(|c| number(&c.text)).collect();
            let after: Vec<f64> = rest[d + 1..]
                .iter()
                .filter_map(|c| number(&c.text))
                .collect();
            let (cost, units) = match before[..] {
                [units] => (None, units),
                [cost, units] => (Some(cost), units),
                _ => return None,
            };
            let [price, value] = after[..] else {
                return None;
            };
            Some((cost, units, date_in(&rest[d].text), price, value))
        });
        let Some((cost, units, date, price, value)) = read else {
            out.unmatched.push(masked(&text));
            continue;
        };
        let mut name = scheme_name(&line.cells[at].text[isin.end()..]);
        for cell in &rest[1..] {
            if number(&cell.text).is_some() || date_in(&cell.text).is_some() {
                break;
            }
            name = format!("{name} {}", cell.text);
        }
        // A long name wraps below, alone on its line.
        if let Some(next) = lines.get(i + 1)
            && next.cells.len() == 1
            && number(&next.cells[0].text).is_none()
            && !ISIN.is_match(&next.cells[0].text)
            && !next.cells[0].text.starts_with("Total")
        {
            name = format!("{name} {}", next.cells[0].text);
        }
        let mut h = holding(isin.as_str(), scheme_name(&name), out.source);
        (h.cost, h.units, h.price_date, h.price, h.value) =
            (cost, units, date, Some(price), Some(value));
        out.as_of = out.as_of.max(date);
        add(&mut out.holdings, h);
    }
}

fn product(a: f64, b: f64, c: f64) -> bool {
    a > 0.0 && b > 0.0 && c > 0.0 && (a * b - c).abs() <= (c * 0.001).max(1.0)
}

/// Quantity, price and value are found by their arithmetic, not their columns,
/// which differ between depositories and years. Where several triples multiply
/// out, the one that the cost and gain columns agree with is taken; if two
/// still differ, the row is left for the investor.
fn demat_row(numbers: &[f64]) -> Option<(f64, f64, f64, Option<f64>)> {
    let mut best: Vec<(f64, f64, f64, Option<f64>)> = Vec::new();
    let mut score = 0;
    for k in 2..numbers.len() {
        for j in 1..k {
            for i in 0..j {
                let (units, price, value) = (numbers[i], numbers[j], numbers[k]);
                if !product(units, price, value) {
                    continue;
                }
                // Funds print average cost and total cost before today's price.
                let cost = (i + 2..j)
                    .rev()
                    .find(|&c| product(units, numbers[c - 1], numbers[c]))
                    .map(|c| numbers[c]);
                let gain = cost.is_some_and(|cost| {
                    numbers[k + 1..]
                        .iter()
                        .any(|g| (g - (value - cost)).abs() <= 1.0)
                });
                let explains = u8::from(cost.is_some()) + u8::from(gain);
                if explains > score || best.is_empty() {
                    (best, score) = (Vec::new(), explains);
                }
                if explains == score {
                    best.push((units, price, value, cost));
                }
            }
        }
    }
    let first = *best.first()?;
    best.iter()
        .all(|b| (b.0, b.2) == (first.0, first.2))
        .then_some(first)
}

fn demat(lines: &[Line], out: &mut Statement) {
    for (i, line) in lines.iter().enumerate() {
        let text = line.text();
        let lower = text.to_ascii_lowercase();
        if out.as_of.is_none() && lower.contains("period") && date_in(&text).is_some() {
            out.as_of = last_date_in(&text);
        }
        if (lower.starts_with("grand total") || lower.contains("total portfolio value"))
            && let Some(total) = line.cells.iter().rev().find_map(|c| number(&c.text))
        {
            out.total = Some(total);
        }
        let Some(isin) = ISIN.find(&text) else {
            continue;
        };
        let mut name = Vec::new();
        let mut numbers = Vec::new();
        for cell in &line.cells {
            let rest = cell.text.replace(isin.as_str(), "");
            match number(&rest) {
                Some(n) => numbers.push(n),
                None if rest.chars().any(char::is_alphabetic) => name.push(rest.trim().to_string()),
                None => {}
            }
        }
        let Some((units, price, value, cost)) = demat_row(&numbers) else {
            // Rows with no holding, such as a transaction, carry no value.
            if numbers.len() >= 2 {
                out.unmatched.push(masked(&text));
            }
            continue;
        };
        let mut name = name.join(" ");
        if name.is_empty()
            && let Some(next) = lines.get(i + 1)
            && next.cells.len() == 1
        {
            name = next.cells[0].text.clone();
        }
        let mut h = holding(isin.as_str(), scheme_name(&name), out.source);
        (h.units, h.price, h.value, h.cost) = (units, Some(price), Some(value), cost);
        let note = match security(&h.isin) {
            Security::CompanyDebt => "This is not an ordinary share, so it is counted as debt.",
            Security::Trust => "This is a unit of a REIT or InvIT, counted with equity.",
            _ => "",
        };
        if !note.is_empty() {
            h.checks.push(note.into());
        }
        h.price_date = out.as_of;
        add(&mut out.holdings, h);
    }
}

/// Reads the holdings out of a statement's lines.
pub fn statement(lines: &[Line]) -> Result<Statement, &'static str> {
    let source = detect(lines).ok_or(UNKNOWN_LAYOUT)?;
    let mut out = Statement {
        source,
        as_of: None,
        holdings: Vec::new(),
        unmatched: Vec::new(),
        total: None,
    };
    match source {
        Source::Detailed => detailed(lines, &mut out),
        Source::Summary => summary(lines, &mut out),
        Source::Nsdl | Source::Cdsl => demat(lines, &mut out),
    }
    if out.total.is_none() && !source.is_demat() {
        // The registrars' total row: cost, then value.
        out.total = lines
            .iter()
            .filter(|l| l.cells.first().is_some_and(|c| c.text == "Total"))
            .find_map(|l| l.cells.iter().rev().find_map(|c| number(&c.text)));
    }
    if out.holdings.is_empty() {
        return Err(UNKNOWN_LAYOUT);
    }
    for h in &mut out.holdings {
        let printed = std::mem::take(&mut h.name);
        h.name = placeholder(&h.isin, &printed);
        h.read_as = Some(masked(&printed)).filter(|p| !p.is_empty());
    }
    Ok(out)
}
