//! The data sources, database and ingestion against local fakes.

mod common;

use aifrs_backend::db::Db;
use aifrs_backend::ingest::{IngestError, Ingestion};
use aifrs_backend::market::{FUNDS, GOLD, Market, STOCKS};
use aifrs_backend::probe::probe;
use aifrs_backend::series::{add_days, day_number};
use aifrs_backend::sources::Endpoints;
use aifrs_backend::sources::mfapi::MfApi;
use aifrs_backend::sources::nse::Nse;
use aifrs_backend::sources::yahoo::Yahoo;
use common::fakes::{Fake, SCHEMES, last_day};
use jiff::{SignedDuration, Timestamp};
use std::sync::Arc;
use std::time::Duration;

/// Far above any real limit, so tests do not wait for the pacing.
const FAST: u32 = 60_000;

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

impl World {
    fn ingestion(&self) -> Ingestion {
        let mut ingestion = Ingestion::new(self.db.clone(), self.endpoints.clone(), FAST);
        let mut mfapi = MfApi::new(&self.endpoints, FAST);
        mfapi.backoff = Duration::from_millis(1);
        ingestion.mfapi = Arc::new(mfapi);
        ingestion
    }

    fn market(&self) -> Market {
        Market::new(self.db.clone(), self.endpoints.clone())
    }
}

/// A moment after the fake data ends.
fn now() -> Timestamp {
    Timestamp::from_second(day_number(last_day()) * 86_400 + 12 * 3600).unwrap()
}

fn all() -> Vec<String> {
    [STOCKS, FUNDS, GOLD].map(String::from).to_vec()
}

#[tokio::test]
async fn ingestion_stores_direct_growth_funds_once() {
    let w = world().await;
    assert!(w.db.needs_ingestion(now()).unwrap());

    let first = w.ingestion().run(now()).await.unwrap();
    assert_eq!((first.total, first.succeeded, first.failed), (5, 5, 0));
    assert_eq!(first.new_rows, 5 * 1500);
    let schemes = w.db.active_schemes().unwrap();
    assert_eq!(schemes.len(), 5);
    assert_eq!(
        schemes["200001"],
        "Alpha Liquid Fund - Direct Plan - Growth Option"
    );
    assert_eq!(w.db.categories().unwrap()["200001"], SCHEMES[1].3);

    let again = w.ingestion().run(now()).await.unwrap();
    assert_eq!(again.new_rows, 0);
    let run = w.db.latest_run().unwrap().unwrap();
    assert_eq!(
        (run.status.as_str(), run.total, run.succeeded),
        ("completed", 5, 5)
    );
    assert!(!w.db.needs_ingestion(now()).unwrap());
    assert!(
        w.db.needs_ingestion(now() + SignedDuration::from_hours(25))
            .unwrap()
    );
}

#[tokio::test]
async fn a_scheme_that_cannot_be_fetched_is_counted_not_fatal() {
    let w = world().await;
    w.fake.fail("/mfapi/mf/200001", 429);
    let summary = w.ingestion().run(now()).await.unwrap();
    assert_eq!((summary.succeeded, summary.failed), (4, 1));
    assert_eq!(w.fake.hits("/mfapi/mf/200001"), 3);
    // One in five missing is not fresh data: try again after the pause.
    assert!(
        !w.db
            .needs_ingestion(now() + SignedDuration::from_hours(5))
            .unwrap()
    );
    assert!(
        w.db.needs_ingestion(now() + SignedDuration::from_hours(7))
            .unwrap()
    );
}

#[tokio::test]
async fn a_failed_catalogue_ends_the_run_with_the_reason() {
    let w = world().await;
    w.fake.fail("/amfi", 503);
    let error = w.ingestion().run(now()).await.unwrap_err();
    assert_eq!(error.to_string(), "AMFI scheme catalogue failed: HTTP 503");
    let run = w.db.latest_run().unwrap().unwrap();
    assert_eq!(run.status, "failed");
    assert_eq!(
        run.error.as_deref(),
        Some("AMFI scheme catalogue failed: HTTP 503")
    );
}

#[tokio::test]
async fn only_one_run_at_a_time_and_a_closed_app_does_not_block_the_next() {
    let folder = std::env::temp_dir().join(format!("aifrs-db-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("data.sqlite");
    let db = Db::open(&file).unwrap();
    assert!(db.start_run(now()).unwrap().is_some());
    assert!(db.start_run(now()).unwrap().is_none());
    assert!(!db.needs_ingestion(now()).unwrap());

    let w = world().await;
    let busy = w.ingestion();
    busy.db.start_run(now()).unwrap();
    assert!(matches!(
        busy.run(now()).await,
        Err(IngestError::AlreadyRunning)
    ));

    drop(db);
    let reopened = Db::open(&file).unwrap();
    assert_eq!(
        reopened.latest_run().unwrap().unwrap().status,
        "interrupted"
    );
    assert!(reopened.needs_ingestion(now()).unwrap());
    drop(reopened);
    std::fs::remove_dir_all(folder).unwrap();
}

#[tokio::test]
async fn keeping_current_runs_an_ingestion_when_the_data_is_stale() {
    let w = world().await;
    let ingestion = w.ingestion();
    let looping = tokio::time::timeout(Duration::from_secs(5), ingestion.keep_current());
    let finished = async {
        loop {
            if w.db
                .latest_run()
                .unwrap()
                .is_some_and(|r| r.status == "completed")
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::select! {
        _ = looping => panic!("the run did not finish in time"),
        () = finished => {}
    }
}

#[tokio::test]
async fn the_universe_follows_the_chosen_instruments() {
    let w = world().await;
    w.ingestion().run(now()).await.unwrap();
    let universe = w.market().universe(&all(), last_day()).await.unwrap();
    assert!(universe.warnings.is_empty(), "{:?}", universe.warnings);
    let find = |ticker: &str| universe.assets.iter().find(|a| a.ticker == ticker);
    assert_eq!(find("INFY.NS").unwrap().name, "Infy Limited");
    assert_eq!(find("M&M.NS").unwrap().instrument_type, STOCKS);
    assert!(find("TINYCO.NS").is_none(), "not in the NIFTY 500");
    assert_eq!(find("NIFTYBEES.NS").unwrap().instrument_type, FUNDS);
    // Gold ETFs are listed under gold when both are chosen.
    assert_eq!(find("GOLDBEES.NS").unwrap().instrument_type, GOLD);
    assert_eq!(find("GOLDBEES.NS").unwrap().name, "GOLDBEES (ETF)");
    assert!(find("SOMEBOND.NS").is_none());
    assert_eq!(
        find("200001").unwrap().category.as_deref(),
        Some(SCHEMES[1].3)
    );
    assert!(find("300001").is_none());
}

#[tokio::test]
async fn gold_that_is_not_ticked_is_not_considered() {
    let w = world().await;
    w.ingestion().run(now()).await.unwrap();
    let without = [STOCKS, FUNDS].map(String::from);
    let universe = w.market().universe(&without, last_day()).await.unwrap();
    let has = |ticker: &str| universe.assets.iter().any(|a| a.ticker == ticker);
    assert!(has("NIFTYBEES.NS"));
    assert!(!has("GOLDBEES.NS"), "gold came in through the funds");
}

#[tokio::test]
async fn a_missing_list_is_said_and_nothing_is_guessed() {
    let w = world().await;
    w.fake
        .fail("/nse-new-archives/content/indices/ind_nifty50list", 500);
    w.fake.fail("/nse-new-archives/products", 500);
    let universe = w.market().universe(&all(), last_day()).await.unwrap();
    assert!(universe.assets.is_empty());
    assert_eq!(universe.warnings.len(), 2);
    assert!(universe.warnings[0].contains("NIFTY 500"));

    w.fake.fail("/nse-archives/content/equities", 403);
    let error = w.market().universe(&all(), last_day()).await.unwrap_err();
    assert_eq!(error.0, "NSE equity list failed: HTTP 403");
    // Funds alone still work without the equity list.
    let funds = w
        .market()
        .universe(&[FUNDS.to_string()], last_day())
        .await
        .unwrap();
    assert_eq!(funds.warnings.len(), 1);
}

#[tokio::test]
async fn prices_come_from_yahoo_and_the_database() {
    let w = world().await;
    w.ingestion().run(now()).await.unwrap();
    let market = w.market();
    let tickers = ["INFY.NS", "M&M.NS", "200001", "GONE.NS", "999999"].map(String::from);
    let prices = market.prices(&tickers, last_day()).await.unwrap();
    assert_eq!(
        prices.keys().collect::<Vec<_>>(),
        ["200001", "INFY.NS", "M&M.NS"]
    );
    assert_eq!(prices["INFY.NS"].len(), 1500);
    assert_eq!(prices["INFY.NS"].last_date(), Some(last_day()));

    let benchmarks = market.benchmarks(last_day()).await;
    assert_eq!(
        benchmarks.keys().collect::<Vec<_>>(),
        ["120716", "GOLDBEES.NS", "^NSEI"]
    );
    assert!(market.prices(&[], last_day()).await.unwrap().is_empty());
}

#[tokio::test]
async fn prices_fail_only_when_yahoo_answers_nothing() {
    let w = world().await;
    w.fake.fail("/yahoo-query2", 403);
    let market = w.market();
    let error = market
        .prices(&["INFY.NS".to_string()], last_day())
        .await
        .unwrap_err();
    assert_eq!(error.0, "Yahoo Finance price download failed: HTTP 403");
    assert!(market.benchmarks(last_day()).await.is_empty());
}

#[tokio::test]
async fn yahoo_is_retried_when_it_asks_us_to_slow_down() {
    let w = world().await;
    w.fake.fail("/yahoo-query2/v8", 429);
    let mut yahoo = Yahoo::new(w.endpoints.clone());
    yahoo.backoff = Duration::from_millis(1);
    assert!(yahoo.history("INFY.NS", last_day()).await.is_err());
    assert_eq!(w.fake.hits("/yahoo-query2/v8"), 3);
}

#[tokio::test]
async fn facts_need_the_crumb_and_renew_it_when_it_expires() {
    let w = world().await;
    let market = w.market();
    let facts = market.fundamentals("INFY.NS").await;
    assert_eq!(facts["market_cap_cr"], "1,234,567");
    assert_eq!(facts["pe_ratio"], "25.00");
    assert_eq!(facts["pb_ratio"], "3.50");
    assert_eq!(facts["debt_to_equity"], "40.50");
    assert_eq!(facts["roe"], "20.00%");
    assert_eq!(facts["eps_ttm"], "61.20");
    assert_eq!(facts["dividend_yield"], "1.23%");
    assert_eq!(facts["expense_ratio"], "N/A");

    *w.fake.crumb.lock().unwrap() = "crumb-2".into();
    assert_eq!(market.fundamentals("TCS.NS").await["pe_ratio"], "25.00");
    assert!(market.fundamentals("200001").await.is_empty());
    w.fake.fail("/yahoo-query2/v10", 500);
    assert!(market.fundamentals("INFY.NS").await.is_empty());
}

#[tokio::test]
async fn an_empty_or_partial_nse_answer_is_an_error() {
    let w = world().await;
    let nse = Nse::new(w.endpoints.clone());
    let names = nse.equities().await.unwrap();
    // A week after the data ends there is no bhavcopy.
    let later = add_days(last_day(), 20);
    assert!(nse.etfs(&names, later).await.is_err());
    w.fake
        .fail("/nse-archives/content/indices/ind_niftymidcap150list", 404);
    assert!(nse.nifty500().await.is_err());
}

#[tokio::test]
async fn the_probe_reports_each_source() {
    let w = world().await;
    let (report, ok) = probe(w.endpoints.clone(), last_day()).await;
    assert!(ok, "{report}");
    assert_eq!(report.lines().count(), 10, "{report}");

    w.fake.fail("/amfi", 500);
    let (report, ok) = probe(w.endpoints.clone(), last_day()).await;
    assert!(!ok);
    assert!(report.contains("FAIL AMFI catalogue: AMFI scheme catalogue failed: HTTP 500"));
}

#[tokio::test]
async fn the_probe_command_exits_with_the_verdict() {
    let w = world().await;
    let base = w.endpoints.mfapi.trim_end_matches("/mfapi").to_string();
    let probe = |base: String| {
        tokio::task::spawn_blocking(move || {
            std::process::Command::new(env!("CARGO_BIN_EXE_aifrs-backend"))
                .arg("probe")
                .env("AIFRS_SOURCES", base)
                .output()
                .unwrap()
        })
    };
    // The command asks about today, long after the fake data ends.
    let output = probe(base).await.unwrap();
    let report = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        report.contains("ok   NSE equity list: 5 companies"),
        "{report}"
    );
    assert_eq!(
        output.status.success(),
        !report.contains("FAIL"),
        "{report}"
    );
}

#[tokio::test]
async fn price_requests_are_spaced_to_the_services_limit() {
    let w = world().await;
    // Ten a second: six requests cannot take less than half a second.
    let mfapi = Arc::new(MfApi::new(&w.endpoints, 600));
    let started = std::time::Instant::now();
    let mut running = tokio::task::JoinSet::new();
    for _ in 0..6 {
        let mfapi = mfapi.clone();
        running.spawn(async move { mfapi.history("120716").await.unwrap() });
    }
    running.join_all().await;
    assert!(started.elapsed() >= Duration::from_millis(500));
}

#[tokio::test]
async fn nse_cookies_are_tried_again_until_had_and_renewed_when_refused() {
    let w = world().await;
    let nse = Nse::new(w.endpoints.clone());
    w.fake.fail("/nse-home", 500);
    assert_eq!(
        nse.equities().await.unwrap_err().to_string(),
        "NSE equity list failed: HTTP 403"
    );
    w.fake.heal();
    assert!(nse.equities().await.is_ok());
    let visits = w.fake.hits("/nse-home");
    assert!(nse.equities().await.is_ok());
    assert_eq!(w.fake.hits("/nse-home"), visits, "had cookies are kept");

    *w.fake.nse_cookie.lock().unwrap() = "nsit=2".into();
    assert!(nse.equities().await.is_ok());
    assert_eq!(w.fake.hits("/nse-home"), visits + 1);
}

#[tokio::test]
async fn a_start_without_a_network_does_not_hold_back_the_next_download() {
    let w = world().await;
    w.fake.fail("/amfi", 503);
    w.ingestion().run(now()).await.unwrap_err();
    assert!(w.db.needs_ingestion(now()).unwrap());
    w.fake.heal();
    assert_eq!(w.ingestion().run(now()).await.unwrap().succeeded, 5);
}

/// Longer than any of the limits below, far shorter than a request's own.
const SOON: Duration = Duration::from_secs(10);

#[tokio::test]
async fn a_sign_on_page_that_hangs_costs_one_wait_and_no_facts() {
    let w = world().await;
    w.fake.stall("/yahoo-cookie");
    let mut yahoo = Yahoo::new(w.endpoints.clone());
    yahoo.sign_on_limit = Duration::from_millis(400);
    let started = std::time::Instant::now();
    // The lookups behind the first share its failure instead of waiting in turn.
    let (first, second, third) = tokio::time::timeout(SOON, async {
        tokio::join!(
            yahoo.fundamentals("INFY.NS"),
            yahoo.fundamentals("TCS.NS"),
            yahoo.fundamentals("M&M.NS"),
        )
    })
    .await
    .expect("lookups are limited");
    assert!(first.is_err() && second.is_err() && third.is_err());
    assert!(started.elapsed() < Duration::from_millis(800));
    assert_eq!(w.fake.hits("/yahoo-cookie"), 1);

    // After the pause it is tried again.
    w.fake.heal();
    assert!(yahoo.fundamentals("INFY.NS").await.is_err());
    yahoo.sign_on_pause = Duration::ZERO;
    assert_eq!(
        yahoo.fundamentals("INFY.NS").await.unwrap()["pe_ratio"],
        "25.00"
    );
}

#[tokio::test]
async fn facts_that_hang_are_given_up() {
    let w = world().await;
    w.fake.stall("/yahoo-query2/v10");
    let mut yahoo = Yahoo::new(w.endpoints.clone());
    yahoo.facts_limit = Duration::from_millis(400);
    let found = tokio::time::timeout(SOON, yahoo.fundamentals("INFY.NS"))
        .await
        .expect("a lookup is limited");
    assert_eq!(
        found.unwrap_err().to_string(),
        "Yahoo Finance fundamentals timed out"
    );
}

#[tokio::test]
async fn a_home_page_that_hangs_is_waited_for_once() {
    let w = world().await;
    w.fake.stall("/nse-home");
    let mut nse = Nse::new(w.endpoints.clone());
    nse.home_limit = Duration::from_millis(200);
    // These archives answer without a cookie.
    *w.fake.nse_cookie.lock().unwrap() = String::new();
    tokio::time::timeout(SOON, async {
        let _ = nse.equities().await;
        let _ = nse.equities().await;
        let _ = nse.nifty500().await;
    })
    .await
    .expect("the visit is limited");
    assert_eq!(w.fake.hits("/nse-home"), 1);
}
