//! Downloading the two fund houses' files, against local stand-ins.

mod common;

use aifrs_backend::db::Db;
use aifrs_backend::holdings::Holdings;
use aifrs_backend::model::PortfolioPosition;
use aifrs_backend::series::{add_days, today_utc};
use aifrs_backend::sources::Endpoints;
use common::fakes::Fake;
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
