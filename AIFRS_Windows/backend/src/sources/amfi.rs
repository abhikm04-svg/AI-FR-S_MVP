//! AMFI's daily list of every mutual fund scheme.

use super::{Endpoints, SourceError, get_text};

/// Where the name sat before the file had a header row.
const LEGACY_NAME_COLUMN: usize = 3;

/// `(scheme code, full name)` for every scheme listed.
pub async fn catalog(
    client: &reqwest::Client,
    endpoints: &Endpoints,
) -> Result<Vec<(String, String)>, SourceError> {
    let url = format!("{}/spages/NAVAll.txt", endpoints.amfi);
    let text = get_text(client.get(url), "AMFI scheme catalogue").await?;
    let schemes = parse(&text);
    if schemes.is_empty() {
        return Err(SourceError(
            "AMFI scheme catalogue failed: it held no schemes".into(),
        ));
    }
    Ok(schemes)
}

/// AMFI publishes plan and option in columns of their own, so the full name is
/// put together from them; the header row says where each column is.
fn parse(text: &str) -> Vec<(String, String)> {
    let mut header: Vec<&str> = Vec::new();
    let mut schemes = Vec::new();
    for line in text.lines().filter(|line| line.contains(';')) {
        let fields: Vec<&str> = line.split(';').map(str::trim).collect();
        if line.starts_with("Scheme Code") {
            header = fields;
            continue;
        }
        let column = |name: &str| header.iter().position(|h| *h == name);
        let name_column = column("Scheme Name").unwrap_or(LEGACY_NAME_COLUMN);
        let code = fields[0];
        if fields.len() <= name_column
            || code.is_empty()
            || !code.bytes().all(|b| b.is_ascii_digit())
        {
            continue;
        }
        let mut name = vec![fields[name_column]];
        for extra in ["Plan", "Option"] {
            if let Some(value) = column(extra).and_then(|i| fields.get(i))
                && !value.is_empty()
            {
                name.push(value);
            }
        }
        schemes.push((code.to_string(), name.join(" - ")));
    }
    schemes
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn plan_and_option_are_added_to_the_name() {
        let text = "Scheme Code;ISIN;ISIN2;Scheme Name;NAV;Date;Plan;Option\n\
                    Open Ended Schemes\n\n\
                    100;a;b;Alpha Fund;10;01-Jan-2026;Direct Plan;Growth Option\r\n\
                    bad;a;b;Not A Scheme;10;x;;\n\
                    101;a;b;Beta Fund - Direct - Growth;10;01-Jan-2026;;\n";
        assert_eq!(
            parse(text),
            vec![
                (
                    "100".into(),
                    "Alpha Fund - Direct Plan - Growth Option".into()
                ),
                ("101".into(), "Beta Fund - Direct - Growth".into()),
            ]
        );
    }

    #[test]
    fn without_a_header_the_old_column_is_used() {
        assert_eq!(
            parse("7;a;b;Old Fund;1;x\n8;short"),
            vec![("7".into(), "Old Fund".into())]
        );
    }

    proptest! {
        #[test]
        fn any_catalogue_text_is_taken(text in any::<String>(), rows in "(Scheme Code;|Scheme Name|Plan|[0-9]{0,6};|;|\n| |é){0,60}") {
            let _ = parse(&text);
            let _ = parse(&rows);
        }
    }
}
