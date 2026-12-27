//! Clients for the outside services the Python backend reached through nselib,
//! yfinance and mftool. Every request runs on this PC; nothing is redistributed.

pub mod amfi;
pub mod mfapi;
pub mod mospi;
pub mod nse;
pub mod yahoo;

use std::fmt;
use std::time::Duration;

/// An outside data source failed. The message is safe to show to the person.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceError(pub String);

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SourceError {}

/// Where each service lives. Tests point them all at a local fake.
#[derive(Clone, Debug)]
pub struct Endpoints {
    /// Visited once for NSE's cookies.
    pub nse_home: String,
    pub nse_archives: String,
    pub nse_new_archives: String,
    /// Visited once for Yahoo's cookie.
    pub yahoo_cookie: String,
    pub yahoo_query1: String,
    pub yahoo_query2: String,
    pub amfi: String,
    pub mfapi: String,
    /// The two fund houses whose portfolio files may be downloaded.
    pub ppfas: String,
    pub tata: String,
    /// The statistics ministry's service, for inflation.
    pub mospi: String,
}

/// The stand-in for every outside service named by `AIFRS_SOURCES`, used by
/// tests. Only an address on this PC is accepted.
pub fn stand_in() -> Option<String> {
    std::env::var("AIFRS_SOURCES")
        .ok()
        .filter(|base| base.starts_with("http://127.0.0.1:"))
}

impl Endpoints {
    pub fn live() -> Self {
        Self {
            nse_home: "https://www.nseindia.com".into(),
            nse_archives: "https://archives.nseindia.com".into(),
            nse_new_archives: "https://nsearchives.nseindia.com".into(),
            yahoo_cookie: "https://fc.yahoo.com".into(),
            yahoo_query1: "https://query1.finance.yahoo.com".into(),
            yahoo_query2: "https://query2.finance.yahoo.com".into(),
            amfi: "https://www.amfiindia.com".into(),
            mfapi: "https://api.mfapi.in".into(),
            ppfas: "https://amc.ppfas.com".into(),
            tata: "https://www.tatamutualfund.com".into(),
            mospi: "https://api.mospi.gov.in".into(),
        }
    }

    /// Every service under one address, each below its own path.
    pub fn all_at(base: &str) -> Self {
        let at = |name: &str| format!("{}/{name}", base.trim_end_matches('/'));
        Self {
            nse_home: at("nse-home"),
            nse_archives: at("nse-archives"),
            nse_new_archives: at("nse-new-archives"),
            yahoo_cookie: at("yahoo-cookie"),
            yahoo_query1: at("yahoo-query1"),
            yahoo_query2: at("yahoo-query2"),
            amfi: at("amfi"),
            mfapi: at("mfapi"),
            ppfas: at("ppfas"),
            tata: at("tata"),
            mospi: at("mospi"),
        }
    }
}

/// A browser's name: NSE and Yahoo turn away clients without one.
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                          (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// A client with its own cookie jar.
pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .cookie_store(true)
        .timeout(REQUEST_TIMEOUT)
        .build()
        .expect("static client settings")
}

/// The body of a successful GET.
pub(crate) async fn get_text(
    request: reqwest::RequestBuilder,
    what: &str,
) -> Result<String, SourceError> {
    let response = request.send().await.map_err(|e| failed(what, &e))?;
    read_text(response, what).await
}

/// The body of a reply that reports success.
pub(crate) async fn read_text(
    response: reqwest::Response,
    what: &str,
) -> Result<String, SourceError> {
    let status = response.status();
    if !status.is_success() {
        return Err(SourceError(format!(
            "{what} failed: HTTP {}",
            status.as_u16()
        )));
    }
    response.text().await.map_err(|e| failed(what, &e))
}

/// The address is left out of the message: it can carry a session value.
pub(crate) fn failed(what: &str, error: &reqwest::Error) -> SourceError {
    let why = if error.is_timeout() {
        "timed out"
    } else if error.is_connect() {
        "could not connect"
    } else {
        "the reply could not be read"
    };
    SourceError(format!("{what} failed: {why}"))
}
