use super::invented::{self, pack, workbook};
use super::overlap::{Direct, Fund, overlap};
use super::sheet::{Scheme, Security, date_in, schemes};
use super::*;
use super::{Holdings, MAX_DOWNLOAD, opened, sheet};
use jiff::civil::date;
use proptest::prelude::*;

const A: &str = "INE000A01011";
const B: &str = "INE000B01012";
const C: &str = "INE000C01013";
const BOND: &str = "INE000D07014";

fn scheme(holdings: &[(&str, f64)]) -> Scheme {
    Scheme {
        name: "A Fund".into(),
        as_of: Some(date(2026, 11, 30)),
        securities: holdings
            .iter()
            .map(|(isin, weight)| Security {
                isin: (*isin).into(),
                name: (*isin).into(),
                weight: *weight,
                not_a_share: false,
            })
            .collect(),
    }
}

fn pair(a: &Scheme, b: &Scheme) -> Option<f64> {
    let fund = |name, scheme| Fund {
        name,
        weight_pct: 30.0,
        scheme: Ok(scheme),
        old: false,
        opened: false,
        no_file: false,
    };
    let found = overlap(&[fund("a", a), fund("b", b)], &[], Vec::new()).unwrap();
    found.pairs[0].overlap_pct
}

#[test]
fn overlap_is_the_sum_of_the_smaller_weights() {
    let one = scheme(&[(A, 0.5), (B, 0.5)]);
    assert_eq!(pair(&one, &one), Some(100.0));
    assert_eq!(pair(&one, &scheme(&[(C, 0.9)])), Some(0.0));
    // min(50, 20) + min(50, 70) = 70; the bond in both is not a shared stock.
    let other = scheme(&[(A, 0.2), (B, 0.7), (BOND, 0.1)]);
    let one = scheme(&[(A, 0.5), (B, 0.5), (BOND, 0.1)]);
    assert_eq!(pair(&one, &other), Some(70.0));
}

#[test]
fn an_unknown_fund_is_named_and_never_shown_as_no_overlap() {
    let known = scheme(&[(A, 0.6), (B, 0.3)]);
    // A scale read wrong leaves too little in shares to be an equity fund.
    let wrong = scheme(&[(A, 0.006), (B, 0.003)]);
    let funds = [
        Fund {
            name: "known",
            weight_pct: 40.0,
            scheme: Ok(&known),
            old: true,
            opened: false,
            no_file: false,
        },
        Fund {
            name: "wrong",
            weight_pct: 20.0,
            scheme: Ok(&wrong),
            old: true,
            opened: false,
            no_file: false,
        },
        Fund {
            name: "absent",
            weight_pct: 10.0,
            scheme: Err("Not covered.".into()),
            old: false,
            opened: false,
            no_file: false,
        },
    ];
    let direct = [
        Direct {
            symbol: "AAA",
            isin: Some(A.into()),
            weight_pct: 5.0,
        },
        Direct {
            symbol: "ZZZ",
            isin: None,
            weight_pct: 2.0,
        },
    ];
    let found = overlap(&funds, &direct, Vec::new()).unwrap();
    assert!(found.pairs.iter().all(|p| p.overlap_pct.is_none()));
    assert_eq!(found.unknown_pct, 30.0);
    assert!(found.funds[0].old && !found.funds[1].old);
    assert_eq!(found.funds[1].as_of, None);
    assert!(found.funds[2].unknown_because.is_some());
    // 40% x 60% through the fund and 5% held directly.
    let top = &found.largest_stocks[0];
    assert_eq!((top.portfolio_pct, top.held_directly_pct), (29.0, 5.0));
    assert_eq!(found.largest_stocks.last().unwrap().name, "ZZZ");
    assert_eq!(overlap(&[], &direct, Vec::new()), None);
}

#[test]
fn both_houses_layouts_are_read() {
    let holdings = [("Alpha", A, "0.3"), ("Beta", B, "0.2"), ("Alpha", A, "0.1")];
    let file = invented::ppfas(
        "Parag Parikh Flexi Cap Fund",
        "November 30, 2026",
        &holdings,
    );
    let found = schemes(&file, House::Ppfas.scale()).unwrap();
    assert_eq!(found[0].name, "Parag Parikh Flexi Cap Fund");
    assert_eq!(found[0].as_of, Some(date(2026, 11, 30)));
    // Two rows of one company are added; rows after the total are not read.
    let weights: Vec<(&str, f64)> = found[0]
        .securities
        .iter()
        .map(|s| (s.isin.as_str(), crate::num::round(s.weight, 6)))
        .collect();
    assert_eq!(weights, [(A, 0.4), (B, 0.2)]);

    let per_cent = [("ALPHA & CO", A, "7.19"), ("BETA", B, "1,0.5%")];
    let file = invented::tata(
        "30-11-26",
        &[
            ("TFCF", "Tata Flexi Cap Fund", &per_cent),
            ("TGLD", "Tata Gold ETF", &[]),
        ],
    );
    let found = schemes(&file, House::Tata.scale()).unwrap();
    assert_eq!(found.len(), 2, "the index sheet holds no scheme");
    // Neither the link in the first cell nor a note's date is taken.
    assert_eq!(found[0].name, "TATA FLEXI CAP FUND");
    assert_eq!(found[0].as_of, Some(date(2026, 11, 30)));
    assert_eq!(found[0].securities[0].name, "ALPHA & CO");
    assert!((found[0].securities[0].weight - 0.0719).abs() < 1e-12);
    assert!(found[1].securities.is_empty());
    // The wrong house's scale makes more than a whole scheme: refused.
    let too_much = [("ALPHA", A, "60"), ("BETA", B, "50")];
    let file = invented::tata("30-11-26", &[("T", "Tata Fund", &too_much)]);
    assert!(schemes(&file, House::Ppfas.scale()).is_err());
}

#[test]
fn dates_are_read_in_the_ways_they_are_written() {
    let expected = Some(date(2026, 11, 30));
    for text in [
        "Portfolio as on 30-11-26",
        "as on November 30, 2026",
        "as on 30th November 2026",
        "30-Nov-2026",
        "30/11/2026",
    ] {
        assert_eq!(date_in(text), expected, "{text}");
    }
    for text in ["no date here", "31-02-2026", "Portfolio 2026"] {
        assert_eq!(date_in(text), None, "{text}");
    }
}

#[test]
fn only_the_latest_monthly_files_are_taken_from_a_page() {
    let today = date(2026, 12, 27);
    let link = |name: &str, month: &str| {
        format!(
            "<a href=\n\"/downloads/portfolio-disclosure/2026/{name}_PPFAS_Monthly_Portfolio_Report_{month}.xlsx?09122026\">x</a>"
        )
    };
    let page = link("PPFCF", "November_30_2026")
        + &link("PPLF", "November_30_2026")
        + &link("PPFCF", "October_31_2026")
        + &link("PPFCF", "January_31_2027");
    let (day, paths) = links::ppfas(&page, today).unwrap();
    assert_eq!((day, paths.len()), (date(2026, 11, 30), 2));
    assert!(paths[0].ends_with(".xlsx?09122026"));
    assert_eq!(
        links::ppfas("<a href=\"https://elsewhere/x.xlsx\">", today),
        None
    );

    let entry = |file: &str| {
        format!(
            r#"\"field_media_document\":\"https:\/\/www.tatamutualfund.com\/system\/files\/2026-12\/{file}\""#
        )
    };
    let page = entry("Monthly%20Portfolio%20as%20on%2030th%20November%202026.xlsx")
        + &entry("Monthly%20Portfolio%20as%20on%2030th%20November%202026%20%281%29.xlsx")
        + &entry("monthly-portfolio-as-on-31st-october-2026.xlsx")
        + &entry("Fortnightly%20Portfolio%20as%20on%2015th%20December%202026.xlsx")
        + &entry("Debt%20Index%20Replication%20Factor%20as%20on%2030th%20November%202026.xlsx");
    let (day, paths) = links::tata(&page, today).unwrap();
    assert_eq!(day, date(2026, 11, 30));
    assert_eq!(paths.len(), 1);
    assert!(paths[0].contains("%281%29"), "{paths:?}");
}

#[test]
fn a_page_is_looked_at_only_while_a_month_is_missing() {
    let today = date(2026, 12, 27);
    assert_eq!(expected(today), date(2026, 11, 30));
    assert_eq!(expected(date(2026, 12, 10)), date(2026, 10, 31));
    let mut kept = Kept::default();
    assert!(due(&kept, today));
    kept.checked = Some(today);
    assert!(!due(&kept, today));
    assert!(due(&kept, date(2026, 12, 30)));
    kept.problem = Some(REFUSED.into());
    assert!(!due(&kept, date(2027, 1, 25)));
    assert!(due(&kept, date(2027, 1, 26)));
    kept.problem = None;
    kept.fetched = Some(date(2026, 11, 30));
    assert!(!due(&kept, today));
    assert!(due(&kept, date(2027, 1, 11)));
}

#[test]
fn names_are_compared_without_plan_and_option() {
    for (amfi, file) in [
        (
            "Parag Parikh Flexi Cap Fund - Direct Plan - Growth",
            "Parag Parikh Flexi Cap Fund",
        ),
        (
            "Tata Large & Mid Cap Fund-Direct Plan Growth",
            "TATA LARGE AND MID CAP FUND",
        ),
        (
            "Tata Ethical Fund Direct Plan",
            "TATA ETHICAL FUND (formerly)",
        ),
    ] {
        assert_eq!(plain_name(amfi), plain_name(file), "{amfi}");
    }
    assert_ne!(
        plain_name("Tata Gold Fund"),
        plain_name("Tata Gold Fund of Fund")
    );
    assert_eq!(House::of("Tata Flexi Cap Fund"), Some(House::Tata));
    assert_eq!(House::of("Parag Parikh Liquid Fund"), Some(House::Ppfas));
    assert_eq!(House::of("SBI Tata Theme Fund"), None);
}

#[test]
fn a_damaged_or_hostile_file_is_an_error() {
    for bytes in [&b"not a zip"[..], &[], &pack(&[])] {
        assert!(schemes(bytes, 1.0).is_err());
    }
    // A part that unpacks to far more than a portfolio holds.
    let huge = " ".repeat(31_000_000);
    let bomb = pack(&[
        ("xl/workbook.xml".into(), "<workbook/>".into()),
        ("xl/_rels/workbook.xml.rels".into(), huge),
    ]);
    assert!(bomb.len() < 100_000);
    assert!(schemes(&bomb, 1.0).unwrap_err().contains("larger than"));
    // A cell far down the sheet, and one naming text that is not there.
    let with = |sheet: &str| {
        pack(&[
            (
                "xl/workbook.xml".into(),
                r#"<workbook><sheets><sheet name="a" r:id="r1"/></sheets></workbook>"#.into(),
            ),
            (
                "xl/_rels/workbook.xml.rels".into(),
                r#"<Relationships><Relationship Id="r1" Target="/xl/s.xml"/></Relationships>"#
                    .into(),
            ),
            ("xl/s.xml".into(), sheet.into()),
        ])
    };
    let far = with(r#"<worksheet><c r="A900000"><v>1</v></c></worksheet>"#);
    assert!(schemes(&far, 1.0).unwrap_err().contains("larger than"));
    let missing = with(r#"<worksheet><c r="A1" t="s"><v>9</v></c></worksheet>"#);
    assert!(
        schemes(&missing, 1.0)
            .unwrap_err()
            .contains("not a spreadsheet")
    );
    assert!(schemes(&with("<a></b>"), 1.0).is_err());
    let empty = workbook(&[("a", Vec::new())]);
    assert!(schemes(&empty, 1.0).unwrap_err().contains("No scheme"));
}

proptest! {
    #[test]
    fn any_bytes_and_any_cells_are_taken(bytes in prop::collection::vec(any::<u8>(), 0..400), xml in "(<c r=\"[A-Z]{0,4}[0-9]{0,7}\"( t=\"(s|inlineStr|str)\")?>|<v>|</v>|</c>|<is><t>|[0-9&;é ]){0,30}") {
        let _ = schemes(&bytes, 1.0);
        let parts = pack(&[
            ("xl/workbook.xml".into(), "<workbook><sheets><sheet name=\"a\" r:id=\"r\"/></sheets></workbook>".into()),
            ("xl/_rels/workbook.xml.rels".into(), "<Relationship Id=\"r\" Target=\"s.xml\"/>".into()),
            ("xl/s.xml".into(), xml),
        ]);
        let _ = schemes(&parts, 1.0);
        let _ = date_in(std::str::from_utf8(&bytes).unwrap_or("30-11-26"));
    }
}

#[test]
fn a_foreign_bond_or_fund_unit_is_not_a_company() {
    let holdings = [
        ("Alpha", A, "0.3"),
        ("A Foreign Company Inc", "US0000000001", "0.2"),
        ("Overseas Nasdaq 100 ETF", "US0000000002", "0.1"),
        ("US Treasury 4.5 2030", "US0000000003", "0.1"),
    ];
    let file = invented::ppfas(
        "Parag Parikh Flexi Cap Fund",
        "November 30, 2026",
        &holdings,
    );
    let mut found = schemes(&file, 1.0).unwrap().remove(0);
    let marked: Vec<bool> = found.securities.iter().map(|s| s.not_a_share).collect();
    assert_eq!(marked, [false, false, true, true]);
    assert_eq!(pair(&found, &found), Some(50.0));
    // A yield marks a row whose name does not say.
    found.securities[1].not_a_share = true;
    assert_eq!(pair(&found, &found), Some(30.0));
    let row = |cells: &[&str]| cells.iter().map(ToString::to_string).collect::<Vec<_>>();
    let file = workbook(&[(
        "T",
        vec![
            row(&["A Fund"]),
            row(&["Name of the Instrument", "ISIN", "Yield (%)", "% to NAV"]),
            row(&["A Company", "US0000000001", "", "0.4"]),
            row(&["A Paper", "US0000000002", "4.51", "0.4"]),
        ],
    )]);
    let found = schemes(&file, 1.0).unwrap().remove(0);
    let marked: Vec<bool> = found.securities.iter().map(|s| s.not_a_share).collect();
    assert_eq!(marked, [false, true]);
}

#[test]
fn a_small_file_cannot_be_read_into_far_more_than_it_is() {
    // Long text repeated in a wide sheet.
    let long = "x".repeat(300);
    let rows = vec![vec![long; 26]; 2_500];
    let file = workbook(&[("a", rows)]);
    assert!(file.len() < 1_000_000);
    assert!(schemes(&file, 1.0).unwrap_err().contains("larger than"));
    // One cell far along every row of many sheets.
    let mut row = vec![String::new(); 25];
    row.push("1".into());
    let rows = vec![row; 20_000];
    let file = workbook(&[("a", rows.clone()), ("b", rows)]);
    assert!(schemes(&file, 1.0).unwrap_err().contains("larger than"));
}

#[test]
fn an_indian_company_with_fund_in_its_name_is_still_a_company() {
    let holdings = [("SBI Funds Management Ltd", A, "0.5")];
    let file = invented::ppfas(
        "Parag Parikh Flexi Cap Fund",
        "November 30, 2026",
        &holdings,
    );
    let found = schemes(&file, 1.0).unwrap().remove(0);
    assert!(found.securities[0].not_a_share);
    assert_eq!(pair(&found, &found), Some(50.0));
}

/// A sheet of an invented house: its name above the scheme's, and a total.
fn another_house(scheme: &str, date: &str, shares: [&str; 2], total: &str) -> Vec<u8> {
    let row = |cells: &[&str]| cells.iter().map(ToString::to_string).collect::<Vec<_>>();
    let mut rows = vec![
        row(&["HDFC Mutual Fund"]),
        row(&["", scheme]),
        row(&[date]),
        row(&["ISIN", "Name Of the Instrument", "% to NAV"]),
        row(&[A, "Alpha Ltd", shares[0]]),
        row(&[B, "Beta Ltd", shares[1]]),
    ];
    if !total.is_empty() {
        rows.push(row(&["", "Grand Total", total]));
    }
    workbook(&[("One", rows)])
}

const DATED: &str = "Portfolio as on 30-11-2026";

fn weights(contents: &opened::Contents) -> Vec<f64> {
    contents.schemes[0]
        .securities
        .iter()
        .map(|s| crate::num::round(s.weight, 6))
        .collect()
}

#[test]
fn an_opened_file_says_itself_how_its_shares_are_written() {
    let per_cent = another_house("HDFC Flexi Cap Fund", DATED, ["40", "35"], "100");
    let fractions = another_house("HDFC Flexi Cap Fund", DATED, ["0.4", "0.35"], "1");
    for file in [per_cent, fractions] {
        let read = opened::judge(&file).unwrap();
        assert_eq!(read.schemes[0].name, "HDFC Flexi Cap Fund");
        assert_eq!(read.schemes[0].as_of, Some(date(2026, 11, 30)));
        assert_eq!(weights(&read), [0.4, 0.35]);
        assert!(read.refused.is_empty());
    }
}

/// A layout whose portfolio total leaves out the cash below it.
#[test]
fn cash_below_the_portfolio_total_does_not_hide_the_scale() {
    let row = |cells: &[&str]| cells.iter().map(ToString::to_string).collect::<Vec<_>>();
    let file = |share: &str, totals: [&str; 3]| {
        let rows = vec![
            row(&["HDFC Focused Fund"]),
            row(&[DATED]),
            row(&["ISIN", "Name Of the Instrument", "% to NAV"]),
            row(&[A, "Alpha Ltd", share]),
            row(&["", "PORTFOLIO TOTAL", totals[0]]),
            row(&["", "CASH / NET CURRENT ASSET", totals[1]]),
            row(&["", "NET ASSETS", totals[2]]),
        ];
        opened::judge(&workbook(&[("One", rows)]))
    };
    let per_cent = file("40", ["94.6", "5.4", "100"]).unwrap();
    let fraction = file("0.4", ["0.946", "0.054", "1"]).unwrap();
    for read in [per_cent, fraction] {
        assert_eq!(weights(&read), [0.4]);
    }
    for totals in [["94.6", "5.4", ""], ["100", "", "1"]] {
        assert!(file("40", totals).unwrap_err().contains(sheet::NO_TOTAL));
    }
}

#[test]
fn a_houses_banner_is_not_taken_for_the_schemes_name() {
    let row = |cells: &[&str]| cells.iter().map(ToString::to_string).collect::<Vec<_>>();
    for banner in [
        "HDFC Mutual Fund Portfolio Disclosure",
        "HDFC Asset Management Company Limited",
        "HDFC Monthly Portfolio Disclosure",
    ] {
        let rows = vec![
            row(&[banner]),
            row(&["HDFC Flexi Cap Fund"]),
            row(&[DATED]),
            row(&["ISIN", "Name Of the Instrument", "% to NAV"]),
            row(&[A, "Alpha Ltd", "40"]),
            row(&["", "Grand Total", "100"]),
        ];
        let read = opened::judge(&workbook(&[("One", rows)])).unwrap();
        assert_eq!(read.schemes[0].name, "HDFC Flexi Cap Fund", "{banner}");
    }
}

#[test]
fn an_unclear_file_is_refused_and_never_guessed() {
    let file = |date, total| another_house("HDFC Flexi Cap Fund", date, ["40", "35"], total);
    let why = |bytes: &[u8]| opened::judge(bytes).unwrap_err();
    for total in ["", "50", "10", "180"] {
        assert!(
            why(&file(DATED, total)).contains(sheet::NO_TOTAL),
            "{total}"
        );
    }
    assert!(why(&file("Portfolio", "100")).contains("which date"));
    // Shares adding to more than the whole that the total claims.
    let over = another_house("HDFC Flexi Cap Fund", DATED, ["80", "80"], "100");
    assert!(why(&over).contains("more than the whole fund"));
    assert!(why(&[0xD0, 0xCF, 0x11, 0xE0, 1]).contains("old .xls"));
    assert!(why(b"%PDF-1.7").contains("not an Excel workbook"));
    assert!(why(b"PK\x03\x04 nonsense").contains("not a spreadsheet"));
    assert!(why(&vec![b'P'; MAX_DOWNLOAD + 1]).contains("too large"));
    let empty = workbook(&[("Notes", vec![vec!["nothing".to_string()]])]);
    assert!(why(&empty).contains("layout"));
}

fn sheet_of(above: &[&str]) -> Vec<Vec<String>> {
    let row = |cells: &[&str]| cells.iter().map(ToString::to_string).collect::<Vec<_>>();
    let mut rows: Vec<_> = above.iter().map(|c| row(&[c])).collect();
    rows.push(row(&["ISIN", "Name Of the Instrument", "% to NAV"]));
    rows.push(row(&[A, "Alpha Ltd", "40"]));
    rows.push(row(&["", "Grand Total", "100"]));
    rows
}

#[test]
fn a_managers_own_name_is_not_taken_for_the_schemes_name() {
    for manager in [
        "SBI Funds Management Limited",
        "DSP Asset Managers Private Limited",
        "Mirae Asset Investment Managers (India) Private Limited",
        "quant Money Managers Limited",
        "HDFC Trustee Company Ltd.",
    ] {
        let rows = sheet_of(&[manager, "HDFC Flexi Cap Fund", DATED]);
        let read = opened::judge(&workbook(&[("One", rows)])).unwrap();
        assert_eq!(read.schemes[0].name, "HDFC Flexi Cap Fund", "{manager}");
    }
    let labelled = sheet_of(&["HDFC Mutual Fund", "Scheme: HDFC Flexi Cap Fund", DATED]);
    let read = opened::judge(&workbook(&[("One", labelled)])).unwrap();
    assert_eq!(read.schemes[0].name, "HDFC Flexi Cap Fund");
    let unnamed = sheet_of(&["HDFC Mutual Fund", DATED]);
    let why = opened::judge(&workbook(&[("One", unnamed)])).unwrap_err();
    assert!(why.contains("only the fund house"), "{why}");
}

#[test]
fn the_ways_a_statement_is_dated_are_read() {
    for dated in [
        "As on November 30, 2026",
        "As on 30-Nov-2026",
        "As of 30/11/2026",
        "Portfolio for the month ended November 30, 2026",
        "Statement for month ending 30-11-2026",
    ] {
        let rows = sheet_of(&["HDFC Flexi Cap Fund", dated]);
        let read = opened::judge(&workbook(&[("One", rows)])).unwrap();
        assert_eq!(read.schemes[0].as_of, Some(date(2026, 11, 30)), "{dated}");
    }
}

#[test]
fn a_sheet_adding_to_too_much_is_said_beside_the_good_one() {
    let good = sheet_of(&["HDFC Flexi Cap Fund", DATED]);
    let mut over = sheet_of(&["HDFC Mid Cap Fund", DATED]);
    over[3][2] = "90".into();
    over.insert(4, over[3].clone());
    let read = opened::judge(&workbook(&[("One", good), ("Two", over)])).unwrap();
    assert_eq!(read.schemes.len(), 1);
    assert!(
        read.refused[0].contains("HDFC Mid Cap Fund lists shares adding to more"),
        "{:?}",
        read.refused
    );
}

#[test]
fn only_plan_and_option_words_are_taken_off_a_name() {
    let db = std::sync::Arc::new(crate::db::Db::in_memory().unwrap());
    let holdings = Holdings::new(db, crate::sources::Endpoints::all_at("http://127.0.0.1:9"));
    let scheme = |name: &str| sheet::Scheme {
        name: name.into(),
        as_of: Some(date(2026, 11, 30)),
        securities: Vec::new(),
    };
    for [kept, other] in [
        [
            "Nippon India Index Fund - Nifty 50 Plan",
            "Nippon India Index Fund - BSE Sensex Plan",
        ],
        ["UTI - Mid Cap Fund", "UTI - Large Cap Fund"],
        ["UTI - Bond Fund", "UTI - Dividend Yield Fund"],
    ] {
        assert!(!Holdings::names(&[scheme(kept)], other), "{other}");
    }
    for (file, fund) in [
        (
            "UTI - Mid Cap Fund",
            "UTI - Mid Cap Fund - Direct Plan - Growth Option",
        ),
        (
            "HDFC Flexi Cap Fund",
            "HDFC Flexi Cap Fund (Formerly HDFC Equity Fund) - Regular Plan - IDCW Payout",
        ),
        (
            "Axis Large & Mid Cap Fund",
            "Axis Large and Mid Cap Fund-Direct Plan-Growth",
        ),
    ] {
        assert!(Holdings::names(&[scheme(file)], fund), "{fund}");
    }
    holdings
        .keep_opened(vec![scheme("UTI - Mid Cap Fund")])
        .unwrap();
    assert!(!holdings.remove_opened("UTI - Large Cap Fund").unwrap());
    assert!(holdings.remove_opened("UTI - Mid Cap Fund").unwrap());
    assert!(holdings.opened().is_empty());
}

#[test]
fn two_tables_for_one_fund_are_both_left_out() {
    let holdings = [("Alpha", A, "60")];
    let file = invented::tata(
        "30-11-26",
        &[
            ("ONE", "Tata Flexi Cap Fund", &holdings),
            ("TWO", "Tata Flexi Cap Fund", &holdings),
            ("MID", "Tata Mid Cap Fund", &holdings),
        ],
    );
    let read = opened::judge(&file).unwrap();
    assert_eq!(read.schemes.len(), 1);
    assert!(
        read.refused[0].contains("listed twice"),
        "{:?}",
        read.refused
    );
}

#[test]
fn an_older_file_never_replaces_a_newer_one() {
    let db = std::sync::Arc::new(crate::db::Db::in_memory().unwrap());
    let holdings = Holdings::new(db, crate::sources::Endpoints::all_at("http://127.0.0.1:9"));
    let dated = |month| {
        let mut one = scheme(&[(A, 0.5)]);
        one.as_of = Some(date(2026, month, 28));
        one
    };
    assert!(holdings.keep_opened(vec![dated(10)]).unwrap().is_empty());
    assert_eq!(holdings.keep_opened(vec![dated(9)]).unwrap().len(), 1);
    assert_eq!(holdings.opened()[0].as_of, Some(date(2026, 10, 28)));
    assert!(holdings.keep_opened(vec![dated(11)]).unwrap().is_empty());
    assert_eq!(holdings.opened(), [dated(11)]);
}
