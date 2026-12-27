use super::invented::{
    self, DEBT_ISIN, EQUITY_ISIN, GOLD_ISIN, PASSWORD, PERSONAL, SHARE_ISIN, row,
};
use super::pdf::{self, ReadError};
use super::portfolio::{self, CostFrom, Portfolio};
use super::read::{self, Holding, Kind, Source, Statement};
use super::report::{self, Priced};
use crate::backtest::benchmark::{self as bm, Benchmarks, EQUITY_BENCHMARK};
use crate::series::{Series, add_days};
use std::collections::BTreeMap;

fn open(pages: &[Vec<invented::Row>]) -> Statement {
    let lines = pdf::lines(&invented::pdf(pages, PASSWORD), PASSWORD).expect("readable");
    read::statement(&lines).expect("understood")
}

fn held<'a>(s: &'a Statement, isin: &str) -> &'a Holding {
    s.holdings.iter().find(|h| h.isin == isin).expect(isin)
}

/// Nothing the statement said about the person may survive the reading.
fn assert_private(s: &Statement) {
    let kept = serde_json::to_string(s).expect("serialises");
    for detail in PERSONAL {
        for part in detail.split([' ', '/']).filter(|p| p.len() > 5) {
            assert!(!kept.contains(part), "{part} was kept: {kept}");
        }
    }
}

#[test]
fn a_detailed_statement_gives_holdings_and_their_history() {
    let s = open(&invented::detailed("31-Dec-2025"));
    assert_eq!(s.source, Source::Detailed);
    assert_eq!(s.as_of, Some(jiff::civil::date(2025, 12, 31)));
    assert_eq!(s.total, Some(81_000.0));
    assert!(s.unmatched.is_empty(), "{:?}", s.unmatched);
    assert_eq!(s.holdings.len(), 2);

    let fund = held(&s, EQUITY_ISIN);
    assert_eq!(
        fund.read_as.as_deref(),
        Some("Invented Flexi Cap Fund - Direct Growth")
    );
    assert_eq!(fund.name, format!("Unnamed holding {EQUITY_ISIN}"));
    assert_eq!(
        (fund.units, fund.value, fund.cost),
        (250.0, Some(40_000.0), Some(26_000.0))
    );
    assert_eq!(fund.price, Some(160.0));
    assert!(fund.checks.is_empty(), "{:?}", fund.checks);
    let kinds: Vec<Kind> = fund.transactions.iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        [Kind::Purchase, Kind::Charge, Kind::Sip, Kind::Redemption]
    );
    let redeemed = &fund.transactions[3];
    assert_eq!(
        (redeemed.amount, redeemed.units),
        (Some(-6000.0), Some(-50.0))
    );

    // Two folios of one fund are one holding.
    let debt = held(&s, DEBT_ISIN);
    assert_eq!(
        (debt.units, debt.value, debt.cost),
        (37.0, Some(40_700.0), Some(37_350.0))
    );
    assert_eq!(debt.transactions.len(), 2);
    assert_eq!(debt.transactions[1].kind, Kind::SwitchIn);
    assert_private(&s);
}

#[test]
fn a_summary_statement_gives_balances() {
    let s = open(&invented::summary());
    assert_eq!(s.source, Source::Summary);
    assert_eq!(s.total, Some(80_700.0));
    assert_eq!(s.as_of, Some(jiff::civil::date(2025, 12, 31)));
    let fund = held(&s, EQUITY_ISIN);
    assert_eq!(
        fund.read_as.as_deref(),
        Some("Invented Flexi Cap Fund Direct Growth")
    );
    assert_eq!(
        (fund.units, fund.cost, fund.value),
        (250.0, Some(26_000.0), Some(40_000.0))
    );
    let debt = held(&s, DEBT_ISIN);
    assert_eq!(
        (debt.units, debt.cost, debt.price),
        (37.0, None, Some(1100.0))
    );
    assert!(debt.transactions.is_empty());
    assert_private(&s);
}

#[test]
fn demat_statements_give_holdings_by_their_arithmetic() {
    let s = open(&invented::nsdl());
    assert_eq!((s.source, s.total), (Source::Nsdl, Some(69_000.0)));
    assert_eq!(s.as_of, Some(jiff::civil::date(2025, 12, 31)));
    let share = held(&s, SHARE_ISIN);
    assert_eq!(
        (share.units, share.price, share.value),
        (40.0, Some(500.0), Some(20_000.0))
    );
    assert_eq!(
        share.read_as.as_deref(),
        Some("INVENTED INDUSTRIES LIMITED")
    );
    assert_eq!(held(&s, GOLD_ISIN).units, 100.0);
    let fund = held(&s, EQUITY_ISIN);
    assert_eq!(
        (fund.units, fund.cost, fund.value),
        (250.0, Some(26_000.0), Some(40_000.0))
    );
    assert_private(&s);

    let s = open(&invented::cdsl());
    assert_eq!((s.source, s.total), (Source::Cdsl, Some(20_000.0)));
    assert_eq!(held(&s, SHARE_ISIN).units, 40.0);
    assert_eq!(s.holdings.len(), 1);
    // The row that does not add up is listed, its long number masked.
    assert_eq!(
        s.unmatched,
        ["INE000TEST02 UNREADABLE HOLDING ••• 3.000 7.00"]
    );
    assert_private(&s);
}

#[test]
fn transactions_that_do_not_add_up_are_flagged() {
    let mut pages = invented::detailed("31-Dec-2025");
    pages[1].retain(|r| !r.iter().any(|(_, t)| t == "Redemption"));
    let s = open(&pages);
    let fund = held(&s, EQUITY_ISIN);
    assert_eq!(fund.units, 250.0);
    assert!(fund.checks[0].contains("do not add up"));
}

#[test]
fn a_holding_without_a_closing_balance_is_not_guessed() {
    let mut pages = invented::detailed("31-Dec-2025");
    while !pages[1].last().expect("rows")[0].1.starts_with("Folio No") {
        pages[1].pop();
    }
    pages[1].pop();
    pages[1].extend([
        row(&[(30, "Folio No: 99988877")]),
        row(&[(30, "128CCCG-Invented Open Fund - ISIN: INF000TEST04")]),
    ]);
    let s = open(&pages);
    assert_eq!(s.holdings.len(), 2);
    assert!(
        s.unmatched
            .iter()
            .any(|u| u.contains("INF000TEST04") && u.contains("no closing balance"))
    );
}

#[test]
fn what_cannot_be_read_says_why() {
    let locked = invented::pdf(&invented::summary(), PASSWORD);
    assert_eq!(pdf::lines(&locked, "wrong"), Err(ReadError::WrongPassword));
    assert_eq!(pdf::lines(&locked, ""), Err(ReadError::WrongPassword));
    let open_file = invented::pdf(&invented::summary(), "");
    assert!(pdf::lines(&open_file, "").is_ok());
    assert_eq!(pdf::lines(b"not a pdf", ""), Err(ReadError::Damaged));
    assert_eq!(
        pdf::lines(&locked[..locked.len() / 2], PASSWORD).err(),
        Some(ReadError::Damaged)
    );
    let scanned = invented::pdf(&[vec![]], PASSWORD);
    assert_eq!(pdf::lines(&scanned, PASSWORD), Err(ReadError::Scanned));
    assert_eq!(
        pdf::lines(&vec![0; pdf::MAX_BYTES + 1], ""),
        Err(ReadError::TooBig)
    );
    for error in [
        ReadError::WrongPassword,
        ReadError::Scanned,
        ReadError::Damaged,
        ReadError::TooBig,
    ] {
        assert!(error.message().ends_with('.'));
    }
    let other = invented::pdf(&[vec![row(&[(30, "An electricity bill")])]], "");
    let lines = pdf::lines(&other, "").expect("text");
    assert_eq!(read::statement(&lines), Err(read::UNKNOWN_LAYOUT));
}

#[test]
fn damage_anywhere_is_an_error_not_a_crash() {
    let good = invented::pdf(&invented::detailed("31-Dec-2025"), "");
    for at in (0..good.len()).step_by(97) {
        let mut bad = good.clone();
        bad[at..(at + 40).min(good.len())].fill(b'(');
        if let Ok(lines) = pdf::lines(&bad, "") {
            let _ = read::statement(&lines);
        }
    }
}

#[test]
fn a_yearly_return_matches_worked_examples() {
    let day = jiff::civil::date;
    // 100 growing to 121 over two years of 365 days is 10% a year.
    let rate = portfolio::xirr(&[(day(2021, 1, 1), -100.0), (day(2023, 1, 1), 121.0)]).unwrap();
    assert!((rate - 0.10).abs() < 1e-9, "{rate}");
    // Two payments, checked by putting the rate back.
    let flows = [
        (day(2022, 1, 1), -1000.0),
        (day(2023, 1, 1), -1000.0),
        (day(2024, 1, 1), 2310.0),
    ];
    assert!((portfolio::xirr(&flows).unwrap() - 0.10).abs() < 1e-9);
    assert_eq!(portfolio::xirr(&[(day(2021, 1, 1), -100.0)]), None);
    assert_eq!(portfolio::xirr(&[]), None);
}

#[test]
fn gains_need_a_history_for_a_yearly_return() {
    let s = open(&invented::detailed("31-Dec-2025"));
    let today = jiff::civil::date(2025, 12, 31);
    let fund = held(&s, EQUITY_ISIN);
    let gain = portfolio::gain(fund, 40_000.0, today);
    assert_eq!(
        (gain.cost, gain.cost_from),
        (Some(26_000.0), Some(CostFrom::Statement))
    );
    assert_eq!(gain.gain, Some(14_000.0));
    assert!(gain.yearly_return_pct.is_some_and(|r| r > 0.0), "{gain:?}");
    let mut paid = fund.clone();
    paid.typed_cost = Some(30_000.0);
    let typed = portfolio::gain(&paid, 40_000.0, today);
    assert_eq!(
        (typed.cost_from, typed.gain),
        (Some(CostFrom::Typed), Some(10_000.0))
    );
    // Under a year: the gain, and why there is no yearly figure.
    let short = portfolio::gain(fund, 40_000.0, jiff::civil::date(2024, 6, 1));
    assert!(short.why_no_yearly_return.unwrap().contains("under a year"));
    // Without the printed cost it is what the units left cost, oldest sold first.
    let mut bare = fund.clone();
    bare.cost = None;
    let gain = portfolio::gain(&bare, 40_000.0, today);
    assert_eq!(
        (gain.cost, gain.cost_from),
        (Some(26_000.75), Some(CostFrom::Transactions))
    );
    let none = portfolio::gain(held(&open(&invented::cdsl()), SHARE_ISIN), 20_000.0, today);
    assert_eq!(
        (none.cost, none.gain, none.yearly_return_pct),
        (None, None, None)
    );
    assert!(
        none.why_no_yearly_return
            .unwrap()
            .contains("purchase history")
    );
}

#[test]
fn a_later_statement_counts_nothing_twice() {
    let first = portfolio::merge(
        Portfolio::default(),
        open(&invented::detailed("31-Dec-2025")),
    );
    let again = portfolio::merge(first.clone(), open(&invented::detailed("31-Dec-2025")));
    assert_eq!(again, first);
    // The depository lists the same fund: still one, with its history.
    let both = portfolio::merge(first.clone(), open(&invented::nsdl()));
    let funds: Vec<_> = both
        .holdings
        .iter()
        .filter(|h| h.isin == EQUITY_ISIN)
        .collect();
    assert_eq!(funds.len(), 1);
    assert_eq!((funds[0].units, funds[0].transactions.len()), (250.0, 4));
    assert_eq!(both.holdings.len(), 4);
    // A newer depository statement without the share means it was sold.
    let mut later = invented::nsdl();
    later[0].retain(|r| !r.iter().any(|(_, t)| t == SHARE_ISIN));
    let sold = portfolio::merge(both, open(&later));
    assert!(sold.holdings.iter().all(|h| h.isin != SHARE_ISIN));
    assert!(sold.holdings.iter().any(|h| h.isin == DEBT_ISIN));
}

#[test]
fn a_newer_statement_adds_to_the_history_and_an_older_one_does_not_wind_back() {
    let first = portfolio::merge(
        Portfolio::default(),
        open(&invented::detailed("31-Dec-2025")),
    );
    let mut newer = invented::detailed("31-Jan-2026");
    let fund_rows = &mut newer[1];
    let closing = fund_rows
        .iter()
        .position(|r| r[0].1.starts_with("Closing Unit Balance: 250.000"))
        .unwrap();
    fund_rows[closing][0].1 = "Closing Unit Balance: 260.000".into();
    // Only the new instalment is printed: the period starts later.
    fund_rows.retain(|r| {
        !["Purchase", "Redemption", "*** Stamp Duty ***"]
            .iter()
            .any(|w| r.len() > 1 && r[1].1 == *w)
    });
    let at = fund_rows
        .iter()
        .position(|r| r.len() > 1 && r[1].1.starts_with("Systematic"))
        .unwrap();
    fund_rows[at] = row(&[
        (30, "05-Jan-2026"),
        (100, "Systematic Investment - Instalment 2"),
        (400, "1,700.00"),
        (480, "10.000"),
        (560, "170.0000"),
        (640, "260.000"),
    ]);
    let second = portfolio::merge(first.clone(), open(&newer));
    let fund = second
        .holdings
        .iter()
        .find(|h| h.isin == EQUITY_ISIN)
        .unwrap();
    assert_eq!(
        (fund.units, fund.transactions.len(), fund.opening_units),
        (260.0, 5, 0.0)
    );
    let back = portfolio::merge(second.clone(), open(&invented::detailed("31-Dec-2025")));
    assert_eq!(back.as_of, second.as_of);
    let fund = back
        .holdings
        .iter()
        .find(|h| h.isin == EQUITY_ISIN)
        .unwrap();
    assert_eq!((fund.units, fund.transactions.len()), (260.0, 5));
}

/// Weekly prices ending on the last day of 2025, growing `yearly` a year with a
/// small wobble, and ending at `last`.
fn prices_to(last: f64, yearly: f64, years: i64) -> Series {
    let end = jiff::civil::date(2025, 12, 31);
    let weeks = years * 52;
    let points = (0..=weeks)
        .map(|i| {
            let back = (weeks - i) as f64 / 52.0;
            let wobble = if i % 2 == 0 || i == weeks { 1.0 } else { 0.99 };
            let price = last * (1.0 + yearly).powf(-back) * wobble;
            (add_days(end, -7 * (weeks - i)), price)
        })
        .collect();
    Series::from_points(points)
}

fn priced(ticker: &str, series: Series) -> Priced {
    Priced {
        ticker: Some(ticker.into()),
        series: Some(series),
        category: None,
        public_name: Some(format!("Public {ticker}")),
    }
}

struct Case {
    portfolio: Portfolio,
    prices: BTreeMap<String, Priced>,
    benchmarks: Benchmarks,
}

fn case() -> Case {
    let portfolio = portfolio::merge(
        Portfolio::default(),
        open(&invented::detailed("31-Dec-2025")),
    );
    let prices = BTreeMap::from([
        (
            EQUITY_ISIN.to_string(),
            priced("100", prices_to(160.0, 0.12, 6)),
        ),
        (
            DEBT_ISIN.to_string(),
            Priced {
                category: Some("Open Ended Schemes(Debt Scheme - Liquid Fund)".into()),
                ..priced("101", prices_to(1100.0, 0.06, 6))
            },
        ),
    ]);
    let mut downloaded = BTreeMap::new();
    downloaded.insert(EQUITY_BENCHMARK.to_string(), prices_to(100.0, 0.10, 6));
    Case {
        portfolio,
        prices,
        benchmarks: bm::select_benchmarks(&downloaded, None),
    }
}

fn inputs(case: &Case) -> report::Inputs<'_> {
    report::Inputs {
        ten_year_pct: None,
        portfolio: &case.portfolio,
        prices: &case.prices,
        benchmarks: &case.benchmarks,
        today: jiff::civil::date(2025, 12, 31),
    }
}

#[test]
fn each_holding_shows_its_value_gain_and_record() {
    let case = case();
    let r = report::report(&inputs(&case));
    // 250 units at 160 and 37 at 1,100.
    assert_eq!(r.total_value, 80_700.0);
    assert_eq!(r.mix["equity"], 49.57);
    assert_eq!(r.mix["debt"], 50.43);
    let fund = r.holdings.iter().find(|h| h.isin == EQUITY_ISIN).unwrap();
    assert_eq!(
        (fund.value, fund.value_from_statement),
        (Some(40_000.0), false)
    );
    assert_eq!(fund.gain.gain, Some(14_000.0));
    let record = fund.record.as_ref().unwrap();
    assert_eq!(record.benchmark, "Nifty 50 (price index)");
    assert!((record.yearly_pct - 12.0).abs() < 0.3, "{record:?}");
    assert!(
        (record.benchmark_yearly_pct - 10.0).abs() < 0.3,
        "{record:?}"
    );
    let backtest = r.backtest.unwrap();
    assert!(backtest.excluded.is_empty());
    assert!(backtest.portfolio.cagr_pct > 6.0 && backtest.portfolio.cagr_pct < 12.0);
}

#[test]
fn a_holding_without_history_is_named_with_its_share() {
    let mut case = case();
    case.prices.remove(DEBT_ISIN);
    let r = report::report(&inputs(&case));
    let debt = r.holdings.iter().find(|h| h.isin == DEBT_ISIN).unwrap();
    // The statement's own value stands in.
    assert_eq!(
        (debt.value, debt.value_from_statement),
        (Some(40_700.0), true)
    );
    assert!(debt.record.is_none());
    let excluded = r.backtest.unwrap().excluded;
    assert_eq!(excluded.len(), 1);
    assert_eq!(excluded[0].share_pct, 50.43);

    case.prices.clear();
    let r = report::report(&inputs(&case));
    assert!(r.backtest.is_none());
    assert_eq!(r.total_value, 80_700.0);
}

fn prefs() -> crate::model::UserPrefs {
    serde_json::from_value(serde_json::json!({
        "instruments": ["Mutual Funds/ETFs"], "risk": "Moderate", "target_return": "10%",
        "horizon": "10 years", "goal": "retirement", "goal_type": "retirement",
        "horizon_years": 10.0, "target_amount": 200000.0
    }))
    .unwrap()
}

#[test]
fn the_chosen_holdings_are_tested_against_the_goal() {
    let case = case();
    let chosen = [EQUITY_ISIN.to_string()];
    let g = report::goal(&inputs(&case), &chosen, &prefs()).unwrap();
    assert_eq!((g.value, g.horizon_years), (40_000.0, 10.0));
    assert_eq!(g.mix["equity"], 100.0);
    assert!(g.target_mix["equity"] < 100.0);
    let outcome = g.goal_outcome.unwrap();
    let chance = outcome.probability_of_target.unwrap();
    assert!((0.0..=100.0).contains(&chance));
    // A monthly amount can only help.
    let mut with_sip = prefs();
    with_sip.monthly_sip = Some(2000.0);
    let more = report::goal(&inputs(&case), &chosen, &with_sip).unwrap();
    assert!(more.goal_outcome.unwrap().probability_of_target.unwrap() >= chance);
    assert!(report::goal(&inputs(&case), &[], &prefs()).is_err());
}

#[test]
fn a_closed_holding_is_counted_not_shown() {
    let mut case = case();
    case.portfolio.holdings[0].units = 0.0;
    let r = report::report(&inputs(&case));
    assert_eq!(r.holdings.len(), 1);
    assert!(r.notes[0].starts_with("1 holding(s) with no units left"));
}

/// A one-page PDF drawing `content`, with a Courier font F1, a two-byte font F2
/// and a form X1 that holds `inside`.
fn drawn(content: &str, inside: &str) -> Vec<u8> {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut doc = Document::with_version("1.7");
    let tree = doc.new_object_id();
    let courier = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier", "Encoding" => "WinAnsiEncoding",
        "FirstChar" => 65, "Widths" => vec![600.into(), 1200.into()]
    });
    let map = doc.add_object(Stream::new(
        dictionary! {},
        b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n\
3 beginbfchar\n<0001> <0058>\n<0002> <0059>\n<0003> <005A>\nendbfchar\n\
endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend"
            .to_vec(),
    ));
    let descendant = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "DW" => 500,
        "W" => vec![1.into(), Object::Array(vec![700.into()]), 2.into(), 3.into(), 800.into()]
    });
    let composite = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "Encoding" => "Identity-H",
        "DescendantFonts" => vec![descendant.into()], "ToUnicode" => map
    });
    let fonts = dictionary! { "F1" => courier, "F2" => composite };
    let mut form = Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "Matrix" => vec![1.into(), 0.into(), 0.into(), 1.into(), 0.into(), (-100).into()]
        },
        inside.as_bytes().to_vec(),
    );
    form.compress().expect("compressed");
    let form = doc.add_object(form);
    let resources = doc.add_object(dictionary! {
        "Font" => fonts, "XObject" => dictionary! { "X1" => form }
    });
    let stream = doc.add_object(Stream::new(dictionary! {}, content.as_bytes().to_vec()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => tree, "Contents" => stream, "Resources" => resources,
        "MediaBox" => vec![0.into(), 0.into(), 842.into(), 595.into()]
    });
    doc.objects.insert(
        tree,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 },
        ),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).expect("save");
    bytes
}

fn texts(bytes: &[u8]) -> Vec<String> {
    pdf::lines(bytes, "")
        .expect("read")
        .iter()
        .map(pdf::Line::text)
        .collect()
}

#[test]
fn every_way_of_placing_text_is_followed() {
    let content = "q 1 0 0 1 10 0 cm BT /F1 10 Tf 100 Tz 0 Tc 0 Tw 0 Ts 12 TL 20 500 Td (AB) Tj \
        T* (next) Tj (quoted) ' 0 0 (spaced out) \" 0 -20 TD (below) Tj ET Q \
        BT /F1 10 Tf 1 0 0 1 30 300 Tm [(to) -20 (gether) -5000 (apart)] TJ ET \
        BT /F2 10 Tf 30 200 Td <000100020003> Tj ET /X1 Do /Missing Do \
        BT /Nope 10 Tf 30 100 Td (unseen) Tj ET";
    let found = texts(&drawn(content, "BT /F1 10 Tf 40 250 Td (in a form) Tj ET"));
    assert_eq!(
        found,
        [
            "AB",
            "next",
            "quoted",
            "spaced out",
            "below",
            "together apart",
            "XYZ",
            "in a form"
        ]
    );
    // Widths from the font move the pen: B is twice as wide as A.
    let lines = pdf::lines(&drawn(content, ""), "").expect("read");
    let first = &lines[0].cells[0];
    assert_eq!((first.x, first.end), (30.0, 48.0));
    let wide = lines
        .iter()
        .find(|l| l.text() == "XYZ")
        .expect("two-byte text");
    assert_eq!((wide.cells[0].x, wide.cells[0].end), (30.0, 53.0));
}

#[test]
fn a_page_without_text_or_with_endless_drawing_is_refused() {
    assert_eq!(
        pdf::lines(&drawn("0 0 10 10 re f", ""), ""),
        Err(pdf::ReadError::Scanned)
    );
    // A form that draws itself many times over, at every level.
    let again = "/X1 Do ".repeat(20);
    assert_eq!(
        pdf::lines(&drawn(&again, &again), ""),
        Err(pdf::ReadError::TooBig)
    );
}

#[test]
fn a_name_near_a_row_never_becomes_the_holdings_name() {
    // A folio with a letter in the row, a nameless row above a person's name, a
    // nominee under a summary row, and a name above a bare ISIN heading.
    let mut demat = invented::cdsl();
    demat.last_mut().unwrap().extend([
        row(&[
            (30, "INF000TEST01"),
            (130, "Invented Fund"),
            (330, "N5554443"),
            (450, "10.000"),
            (550, "20.0000"),
            (650, "200.00"),
        ]),
        row(&[
            (30, "INF000TEST02"),
            (450, "10.000"),
            (550, "30.0000"),
            (650, "300.00"),
        ]),
        row(&[(30, "ZZNAME INVESTOR")]),
    ]);
    let mut summary = invented::summary();
    summary[0].push(row(&[(30, "Nominee: ZZNOMINEE")]));
    let mut detailed = invented::detailed("31-Dec-2025");
    detailed[1].extend([
        row(&[(30, "ZZNAME INVESTOR")]),
        row(&[(30, "ISIN: INF000TEST04")]),
        row(&[(30, "Opening Unit Balance: 0.000")]),
        row(&[(30, "Closing Unit Balance: 5.000")]),
    ]);
    for pages in [demat, summary, detailed] {
        let mut s = open(&pages);
        for h in &s.holdings {
            assert!(
                h.name == format!("Unnamed holding {}", h.isin)
                    || h.name.ends_with(&format!(" {}", h.isin)),
                "{}",
                h.name
            );
        }
        // What was read is for the review only, and is not stored.
        for h in &mut s.holdings {
            h.read_as = None;
        }
        let kept = serde_json::to_string(&s.holdings).unwrap();
        for detail in ["ZZNAME", "ZZNOMINEE", "N5554443"] {
            assert!(!kept.contains(detail), "{detail}: {kept}");
        }
    }
}

#[test]
fn an_idcw_plan_bought_or_switched_into_is_not_a_payout() {
    let descriptions = [
        (
            "Switch In - From Invented Liquid Fund - Daily IDCW",
            Kind::SwitchIn,
        ),
        (
            "Switch In - From Invented Fund - IDCW Reinvestment Plan",
            Kind::SwitchIn,
        ),
        ("Purchase - IDCW Payout", Kind::Purchase),
        ("Purchase - IDCW Reinvestment Plan", Kind::Purchase),
        ("Dividend Reinvestment", Kind::DividendReinvested),
    ];
    for (what, kind) in descriptions {
        let mut pages = invented::detailed("31-Dec-2025");
        for r in &mut pages[1] {
            for piece in r.iter_mut() {
                if piece.1 == "Purchase" {
                    piece.1 = what.to_string();
                }
            }
        }
        let s = open(&pages);
        assert_eq!(held(&s, EQUITY_ISIN).transactions[0].kind, kind, "{what}");
    }
    // A payout moves money and no units.
    let mut pages = invented::detailed("31-Dec-2025");
    for r in &mut pages[1] {
        for piece in r.iter_mut() {
            if piece.1 == "*** Stamp Duty ***" {
                piece.1 = "IDCW Payout".to_string();
            }
        }
    }
    let s = open(&pages);
    assert_eq!(
        held(&s, EQUITY_ISIN).transactions[1].kind,
        Kind::DividendPaid
    );
}

/// An NSDL-style fund row: units, average cost, total cost, NAV, value, gain
/// and return.
fn fund_row(numbers: &[&str]) -> Vec<invented::Row> {
    let mut pieces = vec![(30, "INF000TEST05"), (130, "Invented Fund")];
    for (i, n) in numbers.iter().enumerate() {
        pieces.push((250 + 75 * i as i64, n));
    }
    vec![row(&pieces)]
}

fn read_row(numbers: &[String]) -> Option<(f64, f64, Option<f64>)> {
    let mut pages = invented::nsdl();
    let strs: Vec<&str> = numbers.iter().map(String::as_str).collect();
    pages.last_mut().unwrap().extend(fund_row(&strs));
    let s = open(&pages);
    s.holdings
        .iter()
        .find(|h| h.isin == "INF000TEST05")
        .map(|h| (h.units, h.value.unwrap(), h.cost))
}

#[test]
fn a_fund_that_doubled_is_valued_at_its_value_not_its_gain() {
    let row = |n: [&str; 7]| read_row(&n.map(str::to_string));
    assert_eq!(
        row([
            "421.212", "31.4756", "13257.90", "63.0647", "26563.61", "13305.71", "100.36"
        ]),
        Some((421.212, 26_563.61, Some(13_257.90)))
    );
    // Gain equal to the cost.
    assert_eq!(
        row([
            "100.000", "50.0000", "5000.00", "100.0000", "10000.00", "5000.00", "100.00"
        ]),
        Some((100.0, 10_000.0, Some(5_000.0)))
    );
    // Two readings that nothing tells apart are not guessed.
    assert_eq!(
        read_row(&["2.000", "50.0000", "100.00", "4.000", "25.0000", "100.00"].map(str::to_string)),
        None
    );
}

#[test]
fn many_invented_fund_rows_are_read_right_or_not_at_all() {
    // A fixed, repeatable spread of rows around the doubling that once misled.
    let mut pages = invented::nsdl();
    let mut expected = Vec::new();
    let mut seed = 7_u64;
    let mut next = move || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as f64 / (1_u64 << 31) as f64
    };
    for i in 0..200 {
        let units = (next() * 1000.0 + 1.0) * 1000.0;
        let units = units.round() / 1000.0;
        let cost_each = ((next() * 500.0 + 10.0) * 10_000.0).round() / 10_000.0;
        let nav = ((cost_each * (1.8 + 0.4 * next())) * 10_000.0).round() / 10_000.0;
        let cost = (units * cost_each * 100.0).round() / 100.0;
        let value = (units * nav * 100.0).round() / 100.0;
        let numbers = [
            format!("{units:.3}"),
            format!("{cost_each:.4}"),
            format!("{cost:.2}"),
            format!("{nav:.4}"),
            format!("{value:.2}"),
            format!("{:.2}", value - cost),
            format!("{:.2}", (value / cost - 1.0) * 100.0),
        ];
        let isin = format!("INF000R{i:04}1");
        let mut pieces = vec![(30, isin.as_str()), (130, "Invented Fund")];
        for (k, n) in numbers.iter().enumerate() {
            pieces.push((250 + 75 * k as i64, n));
        }
        if i % 40 == 0 {
            pages.push(Vec::new());
        }
        pages.last_mut().unwrap().push(row(&pieces));
        expected.push((isin, units, value));
    }
    let s = open(&pages);
    for (isin, units, value) in expected {
        let h = held(&s, &isin);
        assert_eq!((h.units, h.value), (units, Some(value)), "{isin}");
    }
}

#[test]
fn bonds_and_government_securities_are_not_shares() {
    use read::Security;
    for (isin, kind) in [
        ("INF000TEST01", Security::Fund),
        ("INE009A01021", Security::Share),
        ("IN9002A01024", Security::Share),
        ("INE000A07012", Security::CompanyDebt),
        ("IN0020230012", Security::Government),
    ] {
        assert_eq!(read::security(isin), kind, "{isin}");
    }
    let mut pages = invented::cdsl();
    let line = |isin: &'static str, name: &'static str| {
        row(&[
            (30, isin),
            (130, name),
            (450, "10.000"),
            (550, "5600.0000"),
            (650, "56000.00"),
        ])
    };
    pages.last_mut().unwrap().extend([
        line("INE000A07012", "INVENTED NCD 9% 2028"),
        line("IN0020230012", "SGB 2028 GOLD BOND"),
        line("IN0020240019", "INVENTED GOVT STOCK"),
    ]);
    let s = open(&pages);
    assert_eq!(
        held(&s, "IN0020230012").name,
        "Sovereign gold bond IN0020230012"
    );
    assert_eq!(
        held(&s, "IN0020240019").name,
        "Government security IN0020240019"
    );
    assert!(held(&s, "INE000A07012").checks[0].contains("counted as debt"));

    let case = Case {
        portfolio: portfolio::merge(Portfolio::default(), s),
        ..case()
    };
    let r = report::report(&inputs(&case));
    let class = |isin: &str| {
        r.holdings
            .iter()
            .find(|h| h.isin == isin)
            .unwrap()
            .asset_class
            .clone()
    };
    assert_eq!(class("INE000A07012"), "debt");
    assert_eq!(class("IN0020240019"), "debt");
    assert_eq!(class("IN0020230012"), "gold");
    assert_eq!(class(SHARE_ISIN), "equity");
}

#[test]
fn units_in_folios_and_in_demat_that_differ_are_pointed_out() {
    let folio = open(&invented::detailed("31-Dec-2025"));
    let mut demat = open(&invented::nsdl());
    demat.as_of = Some(jiff::civil::date(2025, 6, 30));
    for h in &mut demat.holdings {
        if h.isin == EQUITY_ISIN {
            h.units = 50.0;
        }
    }
    let mut newer = demat.clone();
    newer.as_of = Some(jiff::civil::date(2026, 3, 31));
    for (first, second) in [(demat, folio.clone()), (folio, newer)] {
        let both = portfolio::merge(portfolio::merge(Portfolio::default(), first), second);
        let fund = both
            .holdings
            .iter()
            .find(|h| h.isin == EQUITY_ISIN)
            .unwrap();
        let check = fund.checks.iter().find(|c| c.contains("depository"));
        let check = check.unwrap_or_else(|| panic!("{:?}", fund.checks));
        assert!(
            check.contains("50 units") && check.contains("250"),
            "{check}"
        );
    }
}

#[test]
fn a_gain_already_made_is_taxed() {
    let taxed = || {
        let mut p = prefs();
        p.tax = Some(
            serde_json::from_value(serde_json::json!({
                "slab_pct": 30.0, "slab_chosen": true, "surcharge_pct": 0.0,
                "exit_load_pct": 1.0, "trading_cost_pct": 0.1
            }))
            .unwrap(),
        );
        p
    };
    let case = case();
    let run = |typed: Option<f64>| {
        let mut portfolio = case.portfolio.clone();
        for h in &mut portfolio.holdings {
            h.typed_cost = typed.filter(|_| h.isin == EQUITY_ISIN);
            // Enough that the gain passes the tax-free part.
            h.units *= 100.0;
        }
        let changed = Case {
            portfolio,
            prices: case.prices.clone(),
            benchmarks: case.benchmarks.clone(),
        };
        let goal = report::goal(&inputs(&changed), &[EQUITY_ISIN.to_string()], &taxed())
            .expect("simulated");
        goal.goal_outcome
            .unwrap()
            .after_tax
            .unwrap()
            .typical
            .after_inr
    };
    // 40,000 that cost 40,000, or cost next to nothing.
    assert!(run(Some(1.0)) < run(Some(40_000.0)));
}

#[test]
fn an_older_statement_does_not_bring_back_what_was_sold() {
    use jiff::civil::date;
    let folio = |as_of, isins: &[&str]| {
        let mut s = open(&invented::detailed("31-Dec-2025"));
        s.as_of = Some(as_of);
        s.holdings.retain(|h| isins.contains(&h.isin.as_str()));
        s
    };
    let isins = |p: &Portfolio| {
        let mut all: Vec<String> = p.holdings.iter().map(|h| h.isin.clone()).collect();
        all.sort();
        all
    };
    let now = portfolio::merge(
        Portfolio::default(),
        folio(date(2025, 12, 31), &[EQUITY_ISIN]),
    );
    let after = portfolio::merge(now, folio(date(2025, 6, 30), &[EQUITY_ISIN, DEBT_ISIN]));
    assert_eq!(isins(&after), [EQUITY_ISIN]);

    // The first depository statement is taken even though it is older.
    let mut demat = open(&invented::cdsl());
    demat.as_of = Some(date(2025, 3, 31));
    let with_shares = portfolio::merge(after, demat.clone());
    assert_eq!(isins(&with_shares), [SHARE_ISIN, EQUITY_ISIN]);

    // A later one without the share, still older than the folios, drops it.
    demat.as_of = Some(date(2025, 9, 30));
    demat.holdings.clear();
    let sold = portfolio::merge(with_shares, demat);
    assert_eq!(isins(&sold), [EQUITY_ISIN]);
}

#[test]
fn each_kind_of_statement_is_compared_with_its_own_kind() {
    use jiff::civil::date;
    let folio = |as_of, units: &[(&str, f64)]| {
        let mut s = open(&invented::detailed("31-Dec-2025"));
        s.as_of = Some(as_of);
        s.holdings.retain_mut(|h| {
            let found = units.iter().find(|u| u.0 == h.isin);
            if let Some(u) = found {
                h.units = u.1;
            }
            found.is_some()
        });
        s
    };
    let demat = |as_of| {
        let mut s = open(&invented::cdsl());
        s.as_of = Some(as_of);
        s
    };
    let units =
        |p: &Portfolio, isin: &str| p.holdings.iter().find(|h| h.isin == isin).map(|h| h.units);
    let first = folio(
        date(2025, 10, 31),
        &[(EQUITY_ISIN, 100.0), (DEBT_ISIN, 50.0)],
    );
    let both = portfolio::merge(
        portfolio::merge(Portfolio::default(), first),
        demat(date(2025, 12, 31)),
    );
    // Newer than the last fund statement, though older than the depository one.
    let after = portfolio::merge(both, folio(date(2025, 11, 30), &[(EQUITY_ISIN, 120.0)]));
    assert_eq!(units(&after, EQUITY_ISIN), Some(120.0));
    assert_eq!(units(&after, DEBT_ISIN), None);
    assert_eq!(units(&after, SHARE_ISIN), Some(40.0));

    // A fund in both kinds stays while either still shows it.
    let mut listed = demat(date(2025, 12, 31));
    let mut fund = open(&invented::detailed("31-Dec-2025")).holdings[0].clone();
    fund.isin = EQUITY_ISIN.into();
    fund.units = 30.0;
    fund.transactions.clear();
    listed.holdings.push(fund);
    let both = portfolio::merge(after, listed);
    let gone = portfolio::merge(both.clone(), folio(date(2026, 1, 31), &[]));
    assert_eq!(units(&gone, EQUITY_ISIN), Some(30.0));
    let sold = portfolio::merge(gone, demat(date(2026, 2, 28)));
    assert_eq!(units(&sold, EQUITY_ISIN), None);
}

#[test]
fn the_cost_left_after_a_part_sale_is_that_of_the_units_left() {
    use jiff::civil::date;
    use read::Transaction;
    let t = |day, kind, amount: Option<f64>, units: Option<f64>| Transaction {
        date: day,
        kind,
        amount,
        units,
        price: None,
    };
    let mut h = open(&invented::detailed("31-Dec-2025")).holdings[0].clone();
    (h.cost, h.typed_cost, h.opening_units, h.units) = (None, None, 0.0, 50.0);
    h.checks.clear();
    h.transactions = vec![
        t(
            date(2023, 1, 2),
            Kind::Purchase,
            Some(10_000.0),
            Some(100.0),
        ),
        t(
            date(2024, 1, 2),
            Kind::Redemption,
            Some(-10_000.0),
            Some(-50.0),
        ),
    ];
    let cost = |h: &Holding| portfolio::gain(h, 10_000.0, date(2025, 12, 31)).cost;
    assert_eq!(cost(&h), Some(5_000.0));
    // Stamp duty joins its purchase; a reversed purchase leaves nothing behind;
    // bonus units cost nothing.
    h.transactions.extend([
        t(date(2024, 2, 1), Kind::Purchase, Some(1_000.0), Some(5.0)),
        t(date(2024, 2, 1), Kind::Charge, Some(1.0), None),
        t(date(2024, 3, 1), Kind::Bonus, None, Some(5.0)),
        t(date(2024, 4, 1), Kind::Purchase, Some(900.0), Some(4.0)),
        t(date(2024, 4, 2), Kind::Reversal, Some(-900.0), Some(-4.0)),
    ]);
    assert_eq!(cost(&h), Some(6_001.0));
    h.transactions
        .push(t(date(2024, 5, 1), Kind::Purchase, None, Some(1.0)));
    assert_eq!(cost(&h), None);
}

#[test]
fn listed_trusts_count_with_equity() {
    assert_eq!(read::security("INE041025011"), read::Security::Trust);
    assert_eq!(read::security("INE219X23014"), read::Security::Trust);
    let mut pages = invented::cdsl();
    pages.last_mut().unwrap().push(row(&[
        (30, "INE041025011"),
        (130, "INVENTED REIT"),
        (450, "10.000"),
        (550, "300.0000"),
        (650, "3000.00"),
    ]));
    let s = open(&pages);
    assert!(held(&s, "INE041025011").checks[0].contains("REIT or InvIT"));
    let case = Case {
        portfolio: portfolio::merge(Portfolio::default(), s),
        ..case()
    };
    let r = report::report(&inputs(&case));
    let trust = r
        .holdings
        .iter()
        .find(|h| h.isin == "INE041025011")
        .unwrap();
    assert_eq!(trust.asset_class, "equity");
}
