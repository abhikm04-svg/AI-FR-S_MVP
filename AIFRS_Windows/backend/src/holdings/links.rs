//! The monthly portfolio files named on a fund house's page.

use super::sheet::date_in;
use jiff::civil::Date;
use regex::Regex;
use std::sync::LazyLock;

static PPFAS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"href\s*=\s*"(?:https://amc\.ppfas\.com)?(/downloads/portfolio-disclosure/\d{4}/[A-Z]+_PPFAS_Monthly_Portfolio_Report_([A-Za-z]+_\d{1,2}_\d{4})\.xlsx(?:\?[0-9]*)?)""#,
    )
    .expect("a fixed pattern")
});
static TATA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""field_media_document":"(?:https://www\.tatamutualfund\.com)?(/system/files/[^"]+?\.xlsx)""#)
        .expect("a fixed pattern")
});

/// `%20` and the like, as written in an address.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| bytes.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The files of the latest month that is not after `today`.
fn latest(found: Vec<(String, Date)>, today: Date) -> Option<(Date, Vec<String>)> {
    let date = found.iter().map(|f| f.1).filter(|d| *d <= today).max()?;
    let mut paths: Vec<String> = found
        .into_iter()
        .filter(|f| f.1 == date)
        .map(|f| f.0)
        .collect();
    paths.sort();
    paths.dedup();
    Some((date, paths))
}

pub fn ppfas(page: &str, today: Date) -> Option<(Date, Vec<String>)> {
    let found = PPFAS
        .captures_iter(page)
        .filter_map(|c| Some((c[1].to_string(), date_in(&c[2].replace('_', " "))?)))
        .collect();
    latest(found, today)
}

/// The links sit inside script data, with quotes and slashes escaped.
pub fn tata(page: &str, today: Date) -> Option<(Date, Vec<String>)> {
    let plain = page
        .replace("\\\"", "\"")
        .replace("\\/", "/")
        .replace("\\u0026", "&");
    let found = TATA
        .captures_iter(&plain)
        .filter_map(|c| {
            let file = decode(c[1].rsplit('/').next()?)
                .to_lowercase()
                .replace('-', " ");
            // Weekly, fortnightly and other files sit on the same page.
            let rest = file.strip_prefix("monthly portfolio as on ")?;
            Some((c[1].to_string(), date_in(rest)?))
        })
        .collect();
    // One workbook holds every scheme. Of two for one month, the longer name is
    // the re-upload.
    let (date, mut paths) = latest(found, today)?;
    paths.sort_by_key(String::len);
    paths.drain(..paths.len() - 1);
    Some((date, paths))
}
