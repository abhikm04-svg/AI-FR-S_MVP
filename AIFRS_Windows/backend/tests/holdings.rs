//! Downloading the two fund houses' files, against local stand-ins.

mod common;

use aifrs_backend::db::Db;
use aifrs_backend::holdings::Holdings;
use aifrs_backend::model::PortfolioPosition;
use aifrs_backend::series::{add_days, today_utc};
use aifrs_backend::sources::Endpoints;
use common::fakes::{Fake, workbook};
use std::sync::Arc;

struct World {
    fake: Arc<Fake>,
    endpoints: Endpoints,
    db: Arc<Db>,
}

async fn world() -> World {
    let fake = Arc::new(Fake::default());
    let endpoints = Endpoints::all_at(&fake.serve().await);
    let db = Arc::new(Db::in_memory().unwrap());
    World {
        fake,
        endpoints,
        db,
    }
}

fn position(name: &str, ticker: &str, instrument: &str) -> PortfolioPosition {
    PortfolioPosition {
        ticker: ticker.into(),
        name: name.into(),
        instrument_type: instrument.into(),
        asset_class: "equity".into(),
        weight_pct: 40.0,
        goal_score: None,
        amount_inr: None,
        sip_inr: None,
    }
}

fn funds() -> Vec<PortfolioPosition> {
    let fund = "Mutual Funds/ETFs";
    vec![
        position(
            "Parag Parikh Flexi Cap Fund - Direct Plan - Growth",
            "1",
            fund,
        ),
        position("Tata Flexi Cap Fund - Direct Plan - Growth", "2", fund),
    ]
}

#[tokio::test]
async fn each_file_is_downloaded_once_and_overlap_worked_from_it() {
    let w = world().await;
    let holdings = Holdings::new(w.db.clone(), w.endpoints.clone());
    let today = today_utc();
    let found = holdings.overlap(&funds(), today).await.unwrap();
    // Infosys min(8, 5) + Reliance min(6, 4) + TCS min(5, 9).
    assert_eq!(found.pairs[0].overlap_pct, Some(14.0));
    assert_eq!(found.unknown_pct, 0.0);
    assert!(found.funds.iter().all(|f| !f.old), "this month's files");
    assert_eq!(w.fake.hits("/ppfas"), 2);
    assert_eq!(w.fake.hits("/tata"), 2);
    // Kept, also across a restart: nothing is asked for again.
    let again = Holdings::new(w.db.clone(), w.endpoints.clone());
    let second = again.overlap(&funds(), today).await.unwrap();
    assert_eq!(second, found);
    assert_eq!(w.fake.hits("/ppfas") + w.fake.hits("/tata"), 4);
    // Months later the page is looked at again; the same file is not fetched.
    let later = again.overlap(&funds(), add_days(today, 90)).await.unwrap();
    assert!(later.funds.iter().all(|f| f.old));
    assert_eq!(w.fake.hits("/ppfas") + w.fake.hits("/tata"), 6);
}

#[tokio::test]
async fn a_refusal_stops_the_asking_and_a_failure_is_said() {
    let w = world().await;
    w.fake.fail("/ppfas", 403);
    w.fake.fail("/tata", 500);
    let holdings = Holdings::new(w.db.clone(), w.endpoints.clone());
    let today = today_utc();
    let found = holdings.overlap(&funds(), today).await.unwrap();
    let why = |n: usize| found.funds[n].unknown_because.clone().unwrap();
    assert!(why(0).contains("refused"), "{}", why(0));
    assert!(why(1).contains("could not be downloaded"), "{}", why(1));
    assert_eq!(found.pairs[0].overlap_pct, None);
    w.fake.heal();
    let found = holdings
        .overlap(&funds(), add_days(today, 4))
        .await
        .unwrap();
    assert!(
        found.funds[0].unknown_because.is_some(),
        "not asked for a month"
    );
    assert!(found.funds[1].unknown_because.is_none());
    assert_eq!(w.fake.hits("/ppfas"), 1);
}

#[tokio::test]
async fn without_a_fund_of_either_house_nothing_is_asked_for() {
    let w = world().await;
    let holdings = Holdings::new(w.db.clone(), w.endpoints.clone());
    let others = [
        position("Beta Flexi Cap Fund", "3", "Mutual Funds/ETFs"),
        position("Infy Limited", "INFY.NS", "Stocks"),
    ];
    let found = holdings.overlap(&others, today_utc()).await.unwrap();
    assert!(found.funds[0].unknown_because.is_some());
    assert!(found.pairs.is_empty());
    assert_eq!(found.largest_stocks[0].name, "INFY");
    assert!(holdings.overlap(&others[1..], today_utc()).await.is_none());
    assert_eq!(w.fake.hits("/ppfas") + w.fake.hits("/tata"), 0);
}

/// A stand-in for PPFAS whose page and replies a test sets.
#[derive(Default)]
struct Site {
    /// The files the page links, each `(prefix, month_day_year, scheme)`.
    files: std::sync::Mutex<Vec<(&'static str, &'static str, &'static str)>>,
    /// Sends every request elsewhere.
    redirect: std::sync::Mutex<Option<String>>,
    /// Pads the page past what is taken.
    bloat: std::sync::atomic::AtomicBool,
    asked: std::sync::Mutex<Vec<String>>,
}

async fn site(site: Arc<Site>) -> String {
    let answer = move |request: axum::extract::Request| {
        let site = site.clone();
        async move {
            use axum::response::IntoResponse;
            let path = request.uri().path().to_string();
            site.asked.lock().unwrap().push(path.clone());
            if let Some(to) = site.redirect.lock().unwrap().clone() {
                return axum::response::Redirect::temporary(&format!("{to}{path}")).into_response();
            }
            let files = site.files.lock().unwrap().clone();
            let link = |name: &str, day: &str| {
                format!(
                    "/downloads/portfolio-disclosure/2026/{name}_PPFAS_Monthly_Portfolio_Report_{day}.xlsx"
                )
            };
            if let Some((_, day, scheme)) = files.iter().find(|f| path == link(f.0, f.1)) {
                let date = day.replace('_', " ");
                let holdings = [("Alpha", "INE000A01011", "0.5")];
                let file = if scheme.is_empty() {
                    b"not a workbook".to_vec()
                } else {
                    workbook::ppfas(scheme, &format!("as on {date}"), &holdings)
                };
                return file.into_response();
            }
            let mut page: String = files
                .iter()
                .map(|f| format!("<a href=\"{}\">x</a>", link(f.0, f.1)))
                .collect();
            if site.bloat.load(std::sync::atomic::Ordering::Relaxed) {
                page += &" ".repeat(21_000_000);
            }
            page.into_response()
        }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let router = axum::Router::new().fallback(answer);
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    base
}

fn ppfas_funds() -> Vec<PortfolioPosition> {
    let fund = "Mutual Funds/ETFs";
    vec![
        position("Parag Parikh Flexi Cap Fund", "1", fund),
        position("Parag Parikh Large Cap Fund", "2", fund),
    ]
}

const FLEXI: &str = "Parag Parikh Flexi Cap Fund";
const LARGE: &str = "Parag Parikh Large Cap Fund";

async fn against(stand_in: &Arc<Site>) -> Holdings {
    let w = world().await;
    let mut endpoints = w.endpoints.clone();
    endpoints.ppfas = site(stand_in.clone()).await;
    Holdings::new(w.db.clone(), endpoints)
}

#[tokio::test]
async fn a_month_partly_out_keeps_what_was_known_and_is_looked_at_again() {
    let date = jiff::civil::date;
    let stand_in = Arc::new(Site::default());
    let holdings = against(&stand_in).await;
    let set = |files: &[(&'static str, &'static str, &'static str)]| {
        *stand_in.files.lock().unwrap() = files.to_vec();
    };
    let dates = |found: aifrs_backend::model::Overlap| {
        found.funds.iter().map(|f| f.as_of).collect::<Vec<_>>()
    };
    let (october, november) = (Some(date(2026, 10, 31)), Some(date(2026, 11, 30)));
    set(&[
        ("PPFCF", "October_31_2026", FLEXI),
        ("PPLCF", "October_31_2026", LARGE),
    ]);
    let found = holdings.overlap(&ppfas_funds(), date(2026, 11, 20)).await;
    assert_eq!(dates(found.unwrap()), [october, october]);
    // Only one of November's files is up.
    set(&[("PPFCF", "November_30_2026", FLEXI)]);
    let found = holdings.overlap(&ppfas_funds(), date(2026, 12, 11)).await;
    assert_eq!(dates(found.unwrap()), [november, october]);
    set(&[
        ("PPFCF", "November_30_2026", FLEXI),
        ("PPLCF", "November_30_2026", LARGE),
    ]);
    let found = holdings.overlap(&ppfas_funds(), date(2026, 12, 20)).await;
    assert_eq!(dates(found.unwrap()), [november, november]);
    // Each file once: two for October, two for November.
    let asked = stand_in.asked.lock().unwrap().clone();
    assert_eq!(asked.iter().filter(|p| p.ends_with(".xlsx")).count(), 4);
}

#[tokio::test]
async fn another_site_is_never_followed_to_and_a_huge_reply_is_dropped() {
    let today = jiff::civil::date(2026, 12, 20);
    let elsewhere = Arc::new(Site::default());
    let away = site(elsewhere.clone()).await;
    let stand_in = Arc::new(Site::default());
    *stand_in.files.lock().unwrap() = vec![("PPFCF", "November_30_2026", FLEXI)];
    *stand_in.redirect.lock().unwrap() = Some(away);
    let found = against(&stand_in)
        .await
        .overlap(&ppfas_funds(), today)
        .await;
    assert!(found.unwrap().funds[0].unknown_because.is_some());
    assert!(elsewhere.asked.lock().unwrap().is_empty());

    *stand_in.redirect.lock().unwrap() = None;
    stand_in
        .bloat
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let found = against(&stand_in)
        .await
        .overlap(&ppfas_funds(), today)
        .await;
    let why = found.unwrap().funds[0].unknown_because.clone().unwrap();
    assert!(why.contains("could not be downloaded"), "{why}");
}

#[tokio::test]
async fn a_share_whose_isin_cannot_be_had_is_said() {
    let w = world().await;
    w.fake.fail("/nse-", 500);
    let holdings = Holdings::new(w.db.clone(), w.endpoints.clone());
    let mut held = funds();
    held.push(position("Infy Limited", "INFY.NS", "Stocks"));
    let found = holdings.overlap(&held, today_utc()).await.unwrap();
    assert!(found.notes[0].contains("listed apart"), "{:?}", found.notes);
}

#[tokio::test]
async fn a_scheme_that_is_gone_is_not_waited_for_and_in_time_is_dropped() {
    let date = jiff::civil::date;
    let stand_in = Arc::new(Site::default());
    let holdings = against(&stand_in).await;
    let set = |files: &[(&'static str, &'static str, &'static str)]| {
        *stand_in.files.lock().unwrap() = files.to_vec();
    };
    let pages = || {
        let asked = stand_in.asked.lock().unwrap();
        asked.iter().filter(|p| !p.ends_with(".xlsx")).count()
    };
    set(&[
        ("PPFCF", "October_31_2026", FLEXI),
        ("PPLCF", "October_31_2026", LARGE),
    ]);
    holdings.overlap(&ppfas_funds(), date(2026, 11, 20)).await;
    // Large Cap has no file from now on. November is still waited for.
    set(&[("PPFCF", "November_30_2026", FLEXI)]);
    holdings.overlap(&ppfas_funds(), date(2026, 12, 11)).await;
    set(&[("PPFCF", "December_31_2026", FLEXI)]);
    holdings.overlap(&ppfas_funds(), date(2027, 1, 11)).await;
    let before = pages();
    holdings.overlap(&ppfas_funds(), date(2027, 1, 20)).await;
    assert_eq!(pages(), before, "December is complete without it");
    set(&[("PPFCF", "January_31_2027", FLEXI)]);
    let found = holdings.overlap(&ppfas_funds(), date(2027, 2, 11)).await;
    let why = found.unwrap().funds[1].unknown_because.clone().unwrap();
    assert!(why.contains("no scheme of this name"), "{why}");
}

#[tokio::test]
async fn an_unreadable_file_beside_a_good_one_is_given_as_the_reason() {
    let stand_in = Arc::new(Site::default());
    *stand_in.files.lock().unwrap() = vec![
        ("PPFCF", "November_30_2026", FLEXI),
        ("PPLCF", "November_30_2026", ""),
    ];
    let holdings = against(&stand_in).await;
    let today = jiff::civil::date(2026, 12, 20);
    let found = holdings.overlap(&ppfas_funds(), today).await.unwrap();
    assert!(found.funds[0].unknown_because.is_none());
    let why = found.funds[1].unknown_because.clone().unwrap();
    assert!(why.contains("layout"), "{why}");
}
