//! A local stand-in for every outside data source, with deterministic answers
//! and switches that make a source fail.

use aifrs_backend::series::{date_at, day_number, today_utc};
use axum::Router;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use jiff::civil::{Date, Weekday};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct Fake {
    /// Path prefixes that answer with this status instead.
    pub failing: Mutex<Vec<(String, u16)>>,
    /// How often each path was asked for.
    pub hits: Mutex<BTreeMap<String, usize>>,
    /// The crumb that is accepted; changing it expires the one handed out.
    pub crumb: Mutex<String>,
    /// What every AI provider writes.
    pub reply: Mutex<String>,
    /// The last prompt an AI provider was sent.
    pub prompt: Mutex<String>,
    /// The cookie NSE's archives ask for; changing it expires the one handed out.
    pub nse_cookie: Mutex<String>,
    /// AI providers never answer.
    pub hang: AtomicBool,
    /// AI providers stop mid-sentence, out of room.
    pub cut_off: AtomicBool,
    /// Path prefixes that are accepted and never answered.
    pub stalled: Mutex<Vec<String>>,
}

/// The only key the fake providers accept.
pub const GOOD_KEY: &str = "test-key-123";

impl Fake {
    pub fn fail(&self, prefix: &str, status: u16) {
        self.failing
            .lock()
            .unwrap()
            .push((prefix.to_string(), status));
    }

    /// Ends every failure switched on with `fail`.
    pub fn heal(&self) {
        self.failing.lock().unwrap().clear();
        self.stalled.lock().unwrap().clear();
    }

    pub fn stall(&self, prefix: &str) {
        self.stalled.lock().unwrap().push(prefix.to_string());
    }

    pub fn hits(&self, prefix: &str) -> usize {
        let hits = self.hits.lock().unwrap();
        hits.iter()
            .filter(|(path, _)| path.starts_with(prefix))
            .map(|(_, n)| n)
            .sum()
    }

    /// Serves on a free loopback port and returns the base address.
    pub async fn serve(self: &Arc<Self>) -> String {
        *self.crumb.lock().unwrap() = "crumb-1".into();
        *self.nse_cookie.lock().unwrap() = "nsit=1".into();
        *self.reply.lock().unwrap() = "# **Summary**\nThe target mix fits the goal.".into();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new().fallback(answer).with_state(self.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        base
    }
}

pub const EQUITIES: [&str; 5] = ["INFY", "TCS", "RELIANCE", "M&M", "TINYCO"];
/// The NIFTY 500 parts, one symbol each.
const INDEX: [(&str, &str); 4] = [
    ("ind_nifty50list.csv", "INFY"),
    ("ind_niftynext50list.csv", "TCS"),
    ("ind_niftymidcap150list.csv", "RELIANCE"),
    ("ind_niftysmallcap250list.csv", "M&M"),
];

/// Schemes AMFI lists: code, name, plan, category.
pub const SCHEMES: [(&str, &str, &str, &str); 6] = [
    (
        "120716",
        "UTI Nifty 50 Index Fund",
        "Direct Plan",
        "Other Scheme - Index Funds",
    ),
    (
        "200001",
        "Alpha Liquid Fund",
        "Direct Plan",
        "Debt Scheme - Liquid Fund",
    ),
    (
        "200002",
        "Beta Flexi Cap Fund",
        "Direct Plan",
        "Equity Scheme - Flexi Cap Fund",
    ),
    (
        "300001",
        "Beta Flexi Cap Fund",
        "Regular Plan",
        "Equity Scheme - Flexi Cap Fund",
    ),
    (
        "200003",
        "Parag Parikh Flexi Cap Fund",
        "Direct Plan",
        "Equity Scheme - Flexi Cap Fund",
    ),
    (
        "200004",
        "Tata Flexi Cap Fund",
        "Direct Plan",
        // Not a second flexi-cap: two of one category are never both held.
        "Equity Scheme - Large Cap Fund",
    ),
];

/// Weekdays up to and including `end`, oldest first.
pub fn weekdays(end: Date, count: usize) -> Vec<Date> {
    let mut days: Vec<Date> = std::iter::successors(Some(end), |d| d.yesterday().ok())
        .filter(|d| !matches!(d.weekday(), Weekday::Saturday | Weekday::Sunday))
        .take(count)
        .collect();
    days.reverse();
    days
}

/// A steady rise with a small wobble: none for the liquid fund.
pub fn price(seed: u64, i: usize) -> f64 {
    let base = 100.0 + (seed % 50) as f64;
    if seed == seed_of("200001") {
        return base * 1.00025f64.powi(i as i32);
    }
    let wobble = 1.0 + 0.01 * (((i as u64 + seed) % 7) as f64 - 3.0) / 3.0;
    base * (1.0 + 0.0003 * (1 + seed % 3) as f64).powi(i as i32) * wobble
}

/// `yearly` growth with a swing of `swing` up or down each day, at random from `seed`.
fn uneven(mut seed: u64, yearly: f64, swing: f64, count: usize) -> Vec<f64> {
    let mut value = 100.0;
    (0..count)
        .map(|_| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let noise = if seed >> 63 == 0 { swing } else { -swing };
            value *= 1.0 + yearly / 261.0 + noise;
            value
        })
        .collect()
}

pub fn seed_of(symbol: &str) -> u64 {
    symbol
        .bytes()
        .fold(7, |a, b| a.wrapping_mul(31).wrapping_add(u64::from(b)))
}

/// The last day with data: today, as the engine asks about today.
pub fn last_day() -> Date {
    weekdays(today_utc(), 1)[0]
}

#[path = "../support/workbook.rs"]
pub mod workbook;

/// The month-end the invented fund-house files are for.
pub fn month_end() -> Date {
    today_utc().first_of_month().yesterday().unwrap()
}

/// The ministry's reply: last month's general inflation.
fn inflation() -> Response {
    let day = month_end();
    let month = day.strftime("%B").to_string();
    let reply = format!(
        r#"{{"data":[{{"base_year":"2024","year":"{}","month":"{month}","state":"All India","sector":"Combined","division":"CPI (General)","inflation":"6.17"}}]}}"#,
        day.year()
    );
    reply.into_response()
}

/// The two fund houses' pages and files.
fn fund_house(path: &str) -> Option<Response> {
    let day = month_end();
    let month = day.strftime("%B").to_string();
    let written = format!("{month} {}, {}", day.day(), day.year());
    if path == "/ppfas/downloads/portfolio-disclosure/" {
        // The address can sit on the line after `href`.
        return Some(text(format!(
            "<a href=\n  \"/downloads/portfolio-disclosure/{y}/PPFCF_PPFAS_Monthly_Portfolio_Report_{month}_{d}_{y}.xlsx?1\">File</a>",
            y = day.year(),
            d = day.day(),
        )));
    }
    if path.starts_with("/ppfas/downloads/") {
        let holdings = [
            ("Infosys Limited", "INE000TEST01", "0.08"),
            ("Reliance", "INE002A01018", "0.06"),
            ("Tata Consultancy", "INE467B01029", "0.05"),
            ("A Foreign Company", "US0000000001", "0.10"),
            ("A Debenture", "INE555A07019", "0.02"),
        ];
        let file = workbook::ppfas("Parag Parikh Flexi Cap Fund", &written, &holdings);
        return Some(file.into_response());
    }
    if path == "/tata/schemes-related/portfolio" {
        let link = |title: &str| {
            format!(
                "\\\"field_media_document\\\":\\\"https:\\/\\/www.tatamutualfund.com\\/system\\/files\\/x\\/{title}%20as%20on%20{}%20{month}%20{}.xlsx\\\"",
                day.day(),
                day.year()
            )
        };
        return Some(text(format!(
            "<script>self.__next_f.push([1,\"{},{}\"])</script>",
            link("Weekly%20Portfolio"),
            link("Monthly%20Portfolio")
        )));
    }
    if path.starts_with("/tata/system/files/") {
        let holdings: [(&str, &str, &str); 4] = [
            ("INFOSYS LTD", "INE000TEST01", "5"),
            ("TCS", "INE467B01029", "9"),
            ("M&M", "INE101A01026", "7"),
            ("RELIANCE", "INE002A01018", "4"),
        ];
        let file = workbook::tata(
            &day.strftime("%d-%m-%y").to_string(),
            &[("TFCF", "Tata Flexi Cap Fund", &holdings)],
        );
        return Some(file.into_response());
    }
    None
}

fn text(body: String) -> Response {
    body.into_response()
}

fn json_body(value: serde_json::Value) -> Response {
    (
        [(header::CONTENT_TYPE, "application/json")],
        value.to_string(),
    )
        .into_response()
}

fn decode(path: &str) -> String {
    path.replace("%5E", "^").replace("%26", "&")
}

async fn answer(State(fake): State<Arc<Fake>>, request: Request) -> Response {
    let path = decode(request.uri().path());
    let query = request.uri().query().unwrap_or_default().to_string();
    *fake.hits.lock().unwrap().entry(path.clone()).or_default() += 1;
    let stalled = fake
        .stalled
        .lock()
        .unwrap()
        .iter()
        .any(|p| path.starts_with(p));
    if stalled {
        std::future::pending::<()>().await;
    }
    let failing = fake.failing.lock().unwrap().clone();
    if let Some((_, status)) = failing.iter().find(|(p, _)| path.starts_with(p)) {
        return StatusCode::from_u16(*status).unwrap().into_response();
    }
    if let Some(response) = fund_house(&path) {
        return response;
    }
    if path == "/mospi/api/cpi/getCPIData" {
        return inflation();
    }
    let last = path.rsplit('/').next().unwrap_or_default();
    if let Some(rest) = path.strip_prefix("/llm/") {
        let rest = rest.to_string();
        return ai(fake, rest, request).await;
    }

    let nse = fake.nse_cookie.lock().unwrap().clone();
    if path == "/nse-home" {
        return ([(header::SET_COOKIE, format!("{nse}; Path=/"))], "").into_response();
    }
    let sent = request
        .headers()
        .get(header::COOKIE)
        .and_then(|c| c.to_str().ok())
        .unwrap_or_default();
    if path.starts_with("/nse-") && !sent.split("; ").any(|cookie| cookie == nse) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if last == "EQUITY_L.csv" {
        let mut csv = "SYMBOL,NAME OF COMPANY, SERIES, ISIN NUMBER\n".to_string();
        for symbol in EQUITIES {
            // The ISINs of the invented holdings files; Infosys's is the statements' too.
            let isin = match symbol {
                "INFY" => "INE000TEST01",
                "TCS" => "INE467B01029",
                "M&M" => "INE101A01026",
                "RELIANCE" => "INE002A01018",
                _ => "",
            };
            csv += &format!("{symbol},{symbol} LIMITED,EQ,{isin}\n");
        }
        return text(csv);
    }
    if let Some((_, symbol)) = INDEX.iter().find(|(file, _)| *file == last) {
        return text(format!(
            "Company Name,Industry,Symbol\nA Limited,Things,{symbol}\n"
        ));
    }
    if let Some(day) = last.strip_prefix("sec_bhavdata_full_") {
        // Nothing for the weekend or for the days after the data ends.
        let day = Date::strptime("%d%m%Y", day.trim_end_matches(".csv")).unwrap();
        if day > last_day() || matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday) {
            return StatusCode::NOT_FOUND.into_response();
        }
        return text(
            "SYMBOL, SERIES, DATE1\nINFY, EQ, x\nGOLDBEES, EQ, x\nNIFTYBEES, EQ, x\n\
             SILVERBEES, EQ, x\nSOMEBOND, GB, x\n"
                .into(),
        );
    }
    if path == "/yahoo-cookie" {
        return (
            StatusCode::NOT_FOUND,
            [(header::SET_COOKIE, "A3=yes; Path=/")],
        )
            .into_response();
    }
    let has_cookie = request
        .headers()
        .get(header::COOKIE)
        .is_some_and(|c| c.to_str().unwrap_or_default().contains("A3=yes"));
    let crumb = fake.crumb.lock().unwrap().clone();
    if path.ends_with("/v1/test/getcrumb") {
        return if has_cookie {
            text(crumb)
        } else {
            StatusCode::UNAUTHORIZED.into_response()
        };
    }
    if path.contains("/v8/finance/chart/") {
        if last.starts_with("GONE") {
            return StatusCode::NOT_FOUND.into_response();
        }
        let days = weekdays(last_day(), 1500);
        let times: Vec<i64> = days
            .iter()
            .map(|d| day_number(*d) * 86_400 + 3 * 3600 + 45 * 60)
            .collect();
        assert_eq!(date_at(times[0] + 19800).unwrap(), days[0]);
        // The app's picture of money left not invested asks for modest shares and
        // for gold that has done badly.
        let closes: Vec<f64> = if std::env::var_os("AIFRS_FAKES_POOR_GOLD").is_some() {
            if last.starts_with("GOLDBEES") {
                uneven(99, -0.05, 0.005, days.len())
            } else {
                uneven(seed_of(last), 0.06, 0.006, days.len())
            }
        } else {
            (0..days.len()).map(|i| price(seed_of(last), i)).collect()
        };
        return json_body(json!({"chart": {"result": [{
            "meta": {"gmtoffset": 19800},
            "timestamp": times,
            "indicators": {"adjclose": [{"adjclose": closes}]},
        }]}}));
    }
    if path.contains("/quoteSummary/") || path.ends_with("/v7/finance/quote") {
        if !(has_cookie && query.contains(&format!("crumb={crumb}"))) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        return json_body(if path.contains("/quoteSummary/") {
            json!({"quoteSummary": {"result": [{
                "summaryDetail": {"trailingPE": 25.0, "dividendYield": 0.0123, "marketCap": 1234567},
                "financialData": {"returnOnEquity": {"raw": 0.2}, "debtToEquity": 40.5},
                "defaultKeyStatistics": {"priceToBook": 3.5},
            }]}})
        } else {
            json!({"quoteResponse": {"result": [{"epsTrailingTwelveMonths": 61.2, "dividendYield": 1.23}]}})
        });
    }
    if last == "NAVAll.txt" {
        let mut body =
            "Scheme Code;ISIN;ISIN;Scheme Name;Net Asset Value;Date;Plan;Option\n".to_string();
        // The app's picture of long names asks for names as long as real ones get.
        let long = if std::env::var_os("AIFRS_FAKES_LONG_NAMES").is_some() {
            " Large and Midcap Opportunities Advantage Fund of Funds"
        } else {
            ""
        };
        for (code, name, plan, _) in SCHEMES {
            // The ISINs of the invented statements' funds.
            let isin = match code {
                "200002" => "INF000TEST01",
                "200001" => "INF000TEST02",
                _ => "-",
            };
            body += &format!("{code};{isin};-;{name}{long};10;30-Jun-2026;{plan};Growth Option\n");
        }
        return text(body);
    }
    if path.starts_with("/mfapi/mf/") {
        let Some((_, _, _, category)) = SCHEMES.iter().find(|s| s.0 == last) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let days = weekdays(last_day(), 1500);
        let data: Vec<_> = days
            .iter()
            .enumerate()
            .rev()
            .map(|(i, d)| {
                json!({"date": d.strftime("%d-%m-%Y").to_string(),
                       "nav": format!("{:.4}", price(seed_of(last), i))})
            })
            .collect();
        return json_body(json!({"meta": {"scheme_category": category}, "data": data}));
    }
    StatusCode::NOT_FOUND.into_response()
}

/// The AI providers, each speaking its own format.
async fn ai(fake: Arc<Fake>, path: String, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let body = axum::body::to_bytes(body, 1_000_000).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    let (provider, rest) = path.split_once('/').unwrap_or((&path, ""));
    let header = |name: &str| {
        parts
            .headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };
    if provider == "openrouter" && rest == "auth/keys" {
        return if body["code"] == "good-code" && body["code_verifier"].is_string() {
            json_body(json!({ "key": GOOD_KEY }))
        } else {
            StatusCode::FORBIDDEN.into_response()
        };
    }
    let key = match provider {
        "gemini" => header("x-goog-api-key"),
        "claude" => header("x-api-key"),
        _ => header("authorization").replace("Bearer ", ""),
    };
    // A local service needs no key.
    if provider != "custom" && key != GOOD_KEY {
        return if provider == "gemini" {
            (StatusCode::BAD_REQUEST, "API key not valid").into_response()
        } else {
            StatusCode::UNAUTHORIZED.into_response()
        };
    }
    if rest.ends_with("models") {
        return json_body(match provider {
            "gemini" => json!({"models": [
                {"name": "models/gemini-3.5-flash", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/embedder", "supportedGenerationMethods": ["embedContent"]},
            ]}),
            "claude" => json!({"data": [{"id": "claude-sonnet-5-6"}]}),
            _ => json!({"data": [{"id": "gpt-6.3-astra"}, {"id": "other/model"}]}),
        });
    }
    if rest.contains("gone-model") || body["model"] == "gone-model" {
        return StatusCode::NOT_FOUND.into_response();
    }
    let prompt = match provider {
        "gemini" => &body["contents"][0]["parts"][0]["text"],
        "openai" => &body["input"],
        _ => &body["messages"][0]["content"],
    };
    *fake.prompt.lock().unwrap() = prompt.as_str().unwrap_or_default().to_string();
    if fake.hang.load(Ordering::Relaxed) {
        std::future::pending::<()>().await;
    }
    let reply = fake.reply.lock().unwrap().clone();
    if fake.cut_off.load(Ordering::Relaxed) {
        return json_body(match provider {
            "gemini" => json!({"candidates": [{"finishReason": "MAX_TOKENS",
                "content": {"parts": [{"text": reply}]}}]}),
            "claude" => json!({"stop_reason": "max_tokens",
                "content": [{"type": "text", "text": reply}]}),
            "openai" => json!({"status": "incomplete", "output": [
                {"type": "message", "content": [{"type": "output_text", "text": reply}]}]}),
            _ => json!({"choices": [{"finish_reason": "length", "message": {"content": reply}}]}),
        });
    }
    json_body(match provider {
        "gemini" => json!({"candidates": [{"content": {"parts": [
            {"text": "thinking", "thought": true}, {"text": reply}]}}]}),
        "claude" => json!({"stop_reason": "end_turn", "content": [
            {"type": "thinking", "thinking": "hmm"}, {"type": "text", "text": reply}]}),
        "openai" => json!({"output": [
            {"type": "reasoning", "content": []},
            {"type": "message", "content": [{"type": "output_text", "text": reply}]}]}),
        _ => json!({"choices": [{"message": {"content": reply}}]}),
    })
}
