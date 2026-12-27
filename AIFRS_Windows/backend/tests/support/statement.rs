//! Writes invented statements: every person, number and holding is made up.
//! The layouts follow published descriptions and the open-source reader
//! casparser (MIT); no real statement was used.
// Each program that includes this uses some of it.
#![allow(dead_code)]

use lopdf::content::{Content, Operation};
use lopdf::encryption::crypt_filters::{Aes128CryptFilter, CryptFilter};
use lopdf::{
    Document, EncryptionState, EncryptionVersion, Object, Permissions, Stream, dictionary,
};
use std::sync::Arc;

pub const PASSWORD: &str = "ABCDE1234F";
/// Made-up personal details, marked so a test can prove they go nowhere.
pub const PERSONAL: [&str; 9] = [
    "ZZNAME INVESTOR",
    "ABCDE1234F",
    "ZZSTREET 42",
    "zz.person@example.invalid",
    "9999988888",
    "ZZNOMINEE",
    "ZZBANK 000111222333",
    "IN30999912345678",
    "55544433/77",
];

/// A row of a page: the pieces of text and how far from the left each starts.
pub type Row = Vec<(i64, String)>;

pub fn row(pieces: &[(i64, &str)]) -> Row {
    pieces.iter().map(|(x, t)| (*x, (*t).to_string())).collect()
}

/// A PDF of the pages, locked with `password` unless it is empty.
pub fn pdf(pages: &[Vec<Row>], password: &str) -> Vec<u8> {
    let mut doc = Document::with_version("1.7");
    let tree = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier", "Encoding" => "WinAnsiEncoding"
    });
    let resources = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
    let mut kids: Vec<Object> = Vec::new();
    for rows in pages {
        let mut operations = vec![];
        for (line, pieces) in rows.iter().enumerate() {
            let y = 560 - 11 * line as i64;
            for (x, text) in pieces {
                operations.extend([
                    Operation::new("BT", vec![]),
                    Operation::new("Tf", vec!["F1".into(), 7.into()]),
                    Operation::new("Td", vec![(*x).into(), y.into()]),
                    Operation::new("Tj", vec![Object::string_literal(text.as_str())]),
                    Operation::new("ET", vec![]),
                ]);
            }
        }
        let content = Content { operations }.encode().expect("content");
        let stream = doc.add_object(Stream::new(dictionary! {}, content));
        kids.push(
            doc.add_object(
                dictionary! { "Type" => "Page", "Parent" => tree, "Contents" => stream },
            )
            .into(),
        );
    }
    let count = kids.len() as i64;
    doc.objects.insert(
        tree,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => kids, "Count" => count, "Resources" => resources,
            "MediaBox" => vec![0.into(), 0.into(), 842.into(), 595.into()]
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", catalog);
    let id = Object::string_literal("0123456789abcdef");
    doc.trailer.set("ID", vec![id.clone(), id]);
    if !password.is_empty() {
        let filter: Arc<dyn CryptFilter> = Arc::new(Aes128CryptFilter);
        let state: EncryptionState = EncryptionVersion::V4 {
            document: &doc,
            encrypt_metadata: true,
            crypt_filters: [(b"StdCF".to_vec(), filter)].into(),
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: "owner-of-the-invented-file",
            user_password: password,
            permissions: Permissions::all(),
        }
        .try_into()
        .expect("encryption");
        doc.encrypt(&state).expect("encrypt");
    }
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).expect("save");
    bytes
}

fn personal_block() -> Vec<Row> {
    let mut rows: Vec<Row> = PERSONAL.iter().map(|p| row(&[(30, p)])).collect();
    rows.push(row(&[(
        30,
        "PAN: ABCDE1234F  Email Id: zz.person@example.invalid",
    )]));
    rows
}

/// A transaction row: date, description, then amount, units, price and balance.
fn txn(date: &str, what: &str, numbers: &[&str]) -> Row {
    let columns: &[i64] = match numbers.len() {
        1 => &[400],
        3 => &[400, 480, 640],
        _ => &[400, 480, 560, 640],
    };
    let mut pieces = row(&[(30, date), (100, what)]);
    for (x, n) in columns.iter().zip(numbers) {
        pieces.push((*x, (*n).to_string()));
    }
    pieces
}

fn scheme(folio: &str, code: &str, name: &str, isin: &str) -> Vec<Row> {
    vec![
        row(&[
            (30, &format!("Folio No: {folio}")),
            (200, "PAN: ABCDE1234F"),
            (330, "KYC: OK  PAN: OK"),
        ]),
        row(&[(30, "ZZNAME INVESTOR")]),
        row(&[(30, "Nominee 1: ZZNOMINEE  Nominee 2:  Nominee 3:")]),
        row(&[
            (
                30,
                &format!("{code}-{name} - ISIN: {isin}(Advisor: ARN-0000)"),
            ),
            (600, "Registrar : CAMS"),
        ]),
    ]
}

fn closing(units: &str, date: &str, nav: &str, value: &str, cost: &str) -> Vec<Row> {
    vec![row(&[
        (30, &format!("Closing Unit Balance: {units}")),
        (190, &format!("NAV on {date}: INR {nav}")),
        (380, &format!("Total Cost Value: {cost}")),
        (550, &format!("Valuation on {date}: INR {value}")),
    ])]
}

pub const EQUITY_ISIN: &str = "INF000TEST01";
pub const DEBT_ISIN: &str = "INF000TEST02";
pub const GOLD_ISIN: &str = "INF000TEST03";
pub const SHARE_ISIN: &str = "INE000TEST01";

/// CAMS or KFintech, detailed: an equity fund with a SIP and a redemption, and
/// a debt fund held in two folios.
pub fn detailed(to: &str) -> Vec<Vec<Row>> {
    let mut first = vec![
        row(&[(300, "Consolidated Account Statement"), (700, "CAMSCASWS")]),
        row(&[(300, &format!("01-Jan-2024 To {to}"))]),
    ];
    first.extend(personal_block());
    first.push(row(&[
        (30, "Mutual Fund"),
        (400, "Cost Value"),
        (560, "Market Value"),
    ]));
    first.push(row(&[
        (30, "Total"),
        (400, "65,000.00"),
        (560, "81,000.00"),
    ]));
    let mut second = vec![row(&[(30, "Invented Mutual Fund")])];
    second.extend(scheme(
        "55544433/77",
        "128AAAG",
        "Invented Flexi Cap Fund - Direct Growth",
        EQUITY_ISIN,
    ));
    second.push(row(&[(30, "Opening Unit Balance: 0.000")]));
    second.push(txn(
        "05-Jan-2024",
        "Purchase",
        &["20,000.00", "200.000", "100.0000", "200.000"],
    ));
    second.push(txn("05-Jan-2024", "*** Stamp Duty ***", &["1.00"]));
    second.push(txn(
        "05-Feb-2024",
        "Systematic Investment - Instalment 1",
        &["11,000.00", "100.000", "110.0000", "300.000"],
    ));
    second.push(txn(
        "05-Mar-2025",
        "Redemption",
        &["(6,000.00)", "(50.000)", "120.0000", "250.000"],
    ));
    second.extend(closing(
        "250.000",
        "31-Dec-2025",
        "160.0000",
        "40,000.00",
        "26,000.00",
    ));
    second.extend(scheme(
        "11122233",
        "128BBBG",
        "Invented Liquid Fund - Direct Growth",
        DEBT_ISIN,
    ));
    second.push(row(&[(30, "Opening Unit Balance: 0.000")]));
    second.push(txn(
        "10-Jan-2024",
        "Purchase",
        &["30,000.00", "30.000", "1,000.0000", "30.000"],
    ));
    second.extend(closing(
        "30.000",
        "31-Dec-2025",
        "1,100.0000",
        "33,000.00",
        "30,000.00",
    ));
    second.extend(scheme(
        "99988877",
        "128BBBG",
        "Invented Liquid Fund - Direct Growth",
        DEBT_ISIN,
    ));
    second.push(row(&[(30, "Opening Unit Balance: 0.000")]));
    second.push(txn(
        "10-Jan-2025",
        "Switch In - From Invented Fund",
        &["7,350.00", "7.000", "1,050.0000", "7.000"],
    ));
    second.extend(closing(
        "7.000",
        "31-Dec-2025",
        "1,100.0000",
        "7,700.00",
        "7,350.00",
    ));
    vec![first, second]
}

/// CAMS or KFintech, summary: balances only.
pub fn summary() -> Vec<Vec<Row>> {
    let mut page = vec![row(&[
        (300, "Consolidated Account Summary"),
        (700, "KFINCASWS"),
    ])];
    page.extend(personal_block());
    page.push(row(&[
        (30, "Folio No."),
        (110, "ISIN"),
        (200, "Scheme Name"),
        (460, "Cost Value"),
        (540, "Unit Balance"),
        (620, "NAV Date"),
        (690, "NAV"),
        (750, "Market Value"),
    ]));
    page.push(row(&[
        (30, "55544433/77"),
        (110, EQUITY_ISIN),
        (200, "128AAAG-Invented Flexi Cap Fund"),
        (460, "26,000.00"),
        (540, "250.000"),
        (620, "31-Dec-2025"),
        (690, "160.0000"),
        (750, "40,000.00"),
    ]));
    page.push(row(&[(200, "Direct Growth")]));
    page.push(row(&[
        (30, "11122233"),
        (110, DEBT_ISIN),
        (200, "128BBBG-Invented Liquid Fund"),
        (540, "37.000"),
        (620, "31-Dec-2025"),
        (690, "1,100.0000"),
        (750, "40,700.00"),
    ]));
    page.push(row(&[(30, "Total"), (750, "80,700.00")]));
    vec![page]
}

/// NSDL: a share and a gold ETF in a demat account, and a fund folio.
pub fn nsdl() -> Vec<Vec<Row>> {
    let mut page = vec![
        row(&[(250, "NSDL Consolidated Account Statement")]),
        row(&[(
            250,
            "Statement for the period from 01-Dec-2025 to 31-Dec-2025",
        )]),
    ];
    page.extend(personal_block());
    page.push(row(&[
        (30, "NSDL Demat Account"),
        (250, "DP ID: IN309999 Client ID: 12345678"),
    ]));
    page.push(row(&[
        (30, "ISIN"),
        (130, "Company Name"),
        (400, "Face Value"),
        (480, "Shares"),
        (560, "Price"),
        (650, "Value"),
    ]));
    page.push(row(&[
        (30, SHARE_ISIN),
        (130, "INVENTED INDUSTRIES LIMITED"),
        (400, "10.00"),
        (480, "40"),
        (560, "500.00"),
        (650, "20,000.00"),
    ]));
    page.push(row(&[
        (30, GOLD_ISIN),
        (130, "INVENTED GOLD ETF"),
        (480, "100"),
        (560, "90.00"),
        (650, "9,000.00"),
    ]));
    page.push(row(&[(30, "Mutual Fund Folios (F)")]));
    page.push(row(&[
        (30, EQUITY_ISIN),
        (120, "Invented Flexi Cap Fund"),
        (300, "55544433/77"),
        (370, "250.000"),
        (440, "104.0000"),
        (510, "26,000.00"),
        (580, "160.0000"),
        (650, "40,000.00"),
        (720, "14,000.00"),
    ]));
    page.push(row(&[(30, "Grand Total"), (650, "69,000.00")]));
    vec![page]
}

/// CDSL: the same kind of holdings in its own column order.
pub fn cdsl() -> Vec<Vec<Row>> {
    let mut page = vec![
        row(&[(250, "Central Depository Services (India) Limited")]),
        row(&[(250, "Statement for the period 01-12-2025 to 31-12-2025")]),
    ];
    page.extend(personal_block());
    page.push(row(&[
        (30, "ISIN"),
        (130, "Security"),
        (400, "Current Bal."),
        (480, "Frozen Bal."),
        (560, "Market Price"),
        (650, "Value"),
    ]));
    page.push(row(&[
        (30, SHARE_ISIN),
        (130, "INVENTED INDUSTRIES LIMITED"),
        (400, "40.000"),
        (480, "0.000"),
        (560, "500.00"),
        (650, "20,000.00"),
    ]));
    page.push(row(&[
        (30, "INE000TEST02"),
        (130, "UNREADABLE HOLDING 123456789"),
        (400, "3.000"),
        (560, "7.00"),
    ]));
    page.push(row(&[(30, "Total Portfolio Value"), (650, "20,000.00")]));
    vec![page]
}
