//! `aifrs-backend probe`: asks every outside source for a little real data and
//! says what came back, to find out early when one has changed or blocks us.

use crate::sources::mfapi::{MfApi, REQUESTS_PER_MINUTE};
use crate::sources::nse::Nse;
use crate::sources::yahoo::Yahoo;
use crate::sources::{Endpoints, SourceError, amfi, mospi};
use jiff::civil::Date;
use std::fmt::Write;

/// The report, and whether every source answered.
pub async fn probe(endpoints: Endpoints, today: Date) -> (String, bool) {
    let mut report = String::new();
    let mut all_ok = true;
    let mut line = |name: &str, result: Result<String, SourceError>| {
        let (mark, detail) = match result {
            Ok(detail) => ("ok  ", detail),
            Err(error) => {
                all_ok = false;
                ("FAIL", error.0)
            }
        };
        let _ = writeln!(report, "{mark} {name}: {detail}");
    };

    let nse = Nse::new(endpoints.clone());
    let equities = nse.equities().await;
    line(
        "NSE equity list",
        equities.clone().map(|e| format!("{} companies", e.len())),
    );
    line(
        "NSE NIFTY 500",
        nse.nifty500().await.map(|s| format!("{} symbols", s.len())),
    );
    let names = equities.unwrap_or_default();
    line(
        "NSE bhavcopy (ETFs)",
        nse.etfs(&names, today)
            .await
            .map(|e| format!("{} funds", e.len())),
    );

    let client = crate::sources::client();
    line(
        "AMFI catalogue",
        amfi::catalog(&client, &endpoints)
            .await
            .map(|c| format!("{} schemes", c.len())),
    );
    let mfapi = MfApi::new(&endpoints, REQUESTS_PER_MINUTE);
    line(
        "mfapi history",
        mfapi.history("120716").await.map(|h| {
            format!(
                "{} prices, category {}",
                h.navs.len(),
                h.category.as_deref().unwrap_or("none")
            )
        }),
    );

    line(
        "MoSPI inflation",
        mospi::latest(&endpoints)
            .await
            .map(|(month, value)| format!("{value}% to {month}"))
            .map_err(|why| SourceError(format!("{why:?}"))),
    );

    let yahoo = Yahoo::new(endpoints);
    for symbol in ["^NSEI", "GOLDBEES.NS", "M&M.NS"] {
        let history = yahoo.history(symbol, today).await.and_then(|series| {
            match (series.first_date(), series.last_date()) {
                (Some(first), Some(last)) => {
                    Ok(format!("{} days, {first} to {last}", series.len()))
                }
                _ => Err(SourceError("no prices".into())),
            }
        });
        line(&format!("Yahoo history {symbol}"), history);
    }
    line(
        "Yahoo fundamentals RELIANCE.NS",
        yahoo.fundamentals("RELIANCE.NS").await.map(|facts| {
            let parts: Vec<String> = facts.iter().map(|(k, v)| format!("{k}={v}")).collect();
            parts.join(" ")
        }),
    );
    (report, all_ok)
}
