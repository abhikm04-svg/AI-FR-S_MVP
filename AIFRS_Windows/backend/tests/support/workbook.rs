//! Invented fund-house workbooks, in the two published layouts.

use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// A sheet: its name and its cells, row by row.
pub type Sheet<'a> = (&'a str, Vec<Vec<String>>);

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The files of an `.xlsx`, packed. Numbers are stored as numbers and text as
/// shared strings.
pub fn workbook(sheets: &[Sheet]) -> Vec<u8> {
    let mut shared: Vec<String> = Vec::new();
    let (mut listed, mut relations, mut parts) = (String::new(), String::new(), Vec::new());
    for (n, (name, rows)) in sheets.iter().enumerate() {
        let id = n + 1;
        listed += &format!(
            "<sheet name=\"{}\" sheetId=\"{id}\" r:id=\"rId{id}\"/>",
            escape(name)
        );
        relations += &format!("<Relationship Id=\"rId{id}\" Target=\"worksheets/sheet{id}.xml\"/>");
        let mut xml = String::from("<worksheet><sheetData>");
        for (r, row) in rows.iter().enumerate() {
            xml += &format!("<row r=\"{}\">", r + 1);
            for (c, value) in row.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
                let at = format!("{}{}", char::from(b'A' + u8::try_from(c).unwrap()), r + 1);
                if value.parse::<f64>().is_ok() {
                    xml += &format!("<c r=\"{at}\"><v>{value}</v></c>");
                } else {
                    xml += &format!("<c r=\"{at}\" t=\"s\"><v>{}</v></c>", shared.len());
                    shared.push(value.clone());
                }
            }
            xml += "</row>";
        }
        xml += "</sheetData></worksheet>";
        parts.push((format!("xl/worksheets/sheet{id}.xml"), xml));
    }
    parts.push((
        "xl/workbook.xml".into(),
        format!("<workbook><sheets>{listed}</sheets></workbook>"),
    ));
    parts.push((
        "xl/_rels/workbook.xml.rels".into(),
        format!("<Relationships>{relations}</Relationships>"),
    ));
    let strings: String = shared
        .iter()
        .map(|s| format!("<si><t>{}</t></si>", escape(s)))
        .collect();
    parts.push((
        "xl/sharedStrings.xml".into(),
        format!("<sst>{strings}</sst>"),
    ));
    pack(&parts)
}

pub fn pack(parts: &[(String, String)]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, content) in parts {
        zip.start_file(name.as_str(), options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn row(cells: &[&str]) -> Vec<String> {
    cells.iter().map(ToString::to_string).collect()
}

/// PPFAS: a code before the name, and the share of net assets as a fraction.
/// `holdings` are `(name, ISIN, share)`.
pub fn ppfas(scheme: &str, date: &str, holdings: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut rows = vec![
        row(&[&format!("{scheme} (An open-ended scheme)")]),
        row(&[&format!("Monthly Portfolio Statement as on {date}")]),
        row(&[
            "",
            "Name of the Instrument",
            "ISIN",
            "Industry / Rating",
            "Quantity",
            "Market/Fair Value (Rs. in Lakhs)",
            "% to Net Assets",
            "YTM",
            "YTC",
        ]),
        row(&["", "Equity & Equity related"]),
    ];
    for (name, isin, share) in holdings {
        rows.push(row(&["X1", name, isin, "Things", "10", "100", share]));
    }
    rows.extend([
        row(&["", "TREPS", "", "", "", "5", "0.01"]),
        row(&["", "GRAND TOTAL", "", "", "", "100", "1"]),
        row(&[
            "",
            "A note after the totals",
            "INE999Z01019",
            "",
            "",
            "",
            "0.5",
        ]),
    ]);
    workbook(&[("PPFCF", rows)])
}

/// `(name, ISIN, share)` of each holding.
pub type Holdings<'a> = &'a [(&'a str, &'a str, &'a str)];

/// Tata: one workbook, a sheet for each scheme, the share in per cent beside a
/// yield column headed with a per cent too. `schemes` are `(code, name,
/// holdings)`.
pub fn tata(date: &str, schemes: &[(&str, &str, Holdings)]) -> Vec<u8> {
    let index = vec![row(&["CLASSIFICATION", "SCHEME CODE", "SCHEME NAME"])];
    let mut sheets: Vec<Sheet> = vec![("Index", index)];
    for (code, scheme, holdings) in schemes {
        let mut rows = vec![
            // A link back to the index sits before the name.
            row(&["Index", &scheme.to_uppercase()]),
            row(&["", "A segregated portfolio was created on 26-04-2024."]),
            row(&["", scheme]),
            row(&["", &format!("Portfolio as on {date}")]),
            row(&[
                "",
                "NAME OF THE INSTRUMENT",
                "YIELD ( IN % )",
                "INDUSTRY",
                "ISIN CODE",
                "QUANTITY",
                "MKT VAL(Rs. Lacs)",
                "% to NAV",
            ]),
        ];
        for (name, isin, share) in *holdings {
            rows.push(row(&["", name, "", "Things", isin, "10", "100", share]));
        }
        rows.push(row(&["", "PORTFOLIO TOTAL", "", "", "", "", "100", "100"]));
        sheets.push((code, rows));
    }
    workbook(&sheets)
}
