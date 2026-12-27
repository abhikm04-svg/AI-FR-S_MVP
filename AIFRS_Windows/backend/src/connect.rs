//! "Connect with OpenRouter": OAuth with PKCE. The person signs in in their own
//! browser; OpenRouter sends a code back to a one-off loopback address, and the
//! code is exchanged for a key that is stored like any other.

use crate::llm::Provider;
use crate::settings::Settings;
use axum::Router;
use axum::extract::{Query, State};
use axum::response::Html;
use axum::routing::get;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::Notify;

/// How long the person has to finish signing in.
const WAIT: Duration = Duration::from_secs(300);
const AUTHORIZE_URL: &str = "https://openrouter.ai/auth";

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(tag = "state", content = "message", rename_all = "lowercase")]
pub enum Status {
    Idle,
    Waiting,
    Connected,
    Failed(String),
}

#[derive(Clone)]
pub struct Connector {
    settings: Arc<Settings>,
    authorize_url: String,
    status: Arc<Mutex<Status>>,
    /// Ends the listener of the attempt under way.
    current: Arc<Mutex<Option<Arc<Notify>>>>,
}

struct Attempt {
    connector: Connector,
    verifier: String,
    done: Arc<Notify>,
}

/// Unreserved characters, from the system's secure random source.
pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system can give random bytes");
    base64url(&bytes)
}

fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

pub fn challenge(verifier: &str) -> String {
    base64url(&Sha256::digest(verifier.as_bytes()))
}

impl Connector {
    pub fn new(settings: Arc<Settings>, stand_in: Option<&str>) -> Self {
        Self {
            settings,
            authorize_url: stand_in.map_or(AUTHORIZE_URL.to_string(), |base| {
                format!("{base}/openrouter/auth")
            }),
            status: Arc::new(Mutex::new(Status::Idle)),
            current: Arc::default(),
        }
    }

    pub fn status(&self) -> Status {
        self.status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    fn set(&self, status: Status) {
        *self.status.lock().unwrap_or_else(|p| p.into_inner()) = status;
    }

    /// Starts an attempt, ending any earlier one, and returns the address to
    /// open in the browser.
    pub async fn start(&self) -> Result<String, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|e| format!("Could not wait for the sign-in: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Could not wait for the sign-in: {e}"))?
            .port();
        let verifier = random_token();
        // Only the browser page we open knows the path.
        let path = format!("/callback/{}", random_token());
        let callback = format!("http://localhost:{port}{path}");
        let url = reqwest::Url::parse_with_params(
            &self.authorize_url,
            [
                ("callback_url", callback.as_str()),
                ("code_challenge", &challenge(&verifier)),
                ("code_challenge_method", "S256"),
            ],
        )
        .map_err(|e| format!("Could not build the sign-in address: {e}"))?;

        let done = Arc::new(Notify::new());
        let earlier = self
            .current
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .replace(done.clone());
        if let Some(earlier) = earlier {
            earlier.notify_one();
        }
        self.set(Status::Waiting);

        let attempt = Arc::new(Attempt {
            connector: self.clone(),
            verifier,
            done: done.clone(),
        });
        let router = Router::new()
            .route(&path, get(callback_page))
            .with_state(attempt);
        let connector = self.clone();
        tokio::spawn(async move {
            let finished = done.clone();
            let server = axum::serve(listener, router)
                .with_graceful_shutdown(async move { finished.notified().await });
            if tokio::time::timeout(WAIT, server.into_future())
                .await
                .is_err()
            {
                connector.set(Status::Failed(
                    "The sign-in was not finished in time".into(),
                ));
            }
        });
        Ok(url.into())
    }

    /// Exchanges the code for a key and makes OpenRouter the report provider.
    async fn finish(&self, code: &str, verifier: &str) -> Result<(), String> {
        let failed = |_| "OpenRouter did not answer".to_string();
        let base = self
            .settings
            .base_url(Provider::OpenRouter)
            .map_err(|e| e.to_string())?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(failed)?;
        let response = client
            .post(format!("{base}/auth/keys"))
            .json(&json!({
                "code": code,
                "code_verifier": verifier,
                "code_challenge_method": "S256",
            }))
            .send()
            .await
            .map_err(failed)?;
        if !response.status().is_success() {
            return Err("OpenRouter refused the sign-in".into());
        }
        let body: Value = response.json().await.map_err(failed)?;
        let key = body["key"]
            .as_str()
            .filter(|k| !k.is_empty())
            .ok_or("OpenRouter sent no key")?;
        self.settings
            .set_key(Provider::OpenRouter, key)
            .and_then(|()| self.settings.choose(Some(Provider::OpenRouter)))
            .map_err(|e| e.to_string())
    }
}

async fn callback_page(
    State(attempt): State<Arc<Attempt>>,
    Query(query): Query<HashMap<String, String>>,
) -> Html<&'static str> {
    let connector = &attempt.connector;
    let result = match query.get("code").filter(|c| !c.is_empty()) {
        Some(code) => connector.finish(code, &attempt.verifier).await,
        None => Err("The sign-in was cancelled".to_string()),
    };
    let page = match result {
        Ok(()) => {
            connector.set(Status::Connected);
            "<!doctype html><meta charset=utf-8><title>AIFRS</title><p>Connected. You can close this page and go back to AIFRS."
        }
        Err(message) => {
            connector.set(Status::Failed(message));
            "<!doctype html><meta charset=utf-8><title>AIFRS</title><p>The sign-in did not work. Go back to AIFRS to try again."
        }
    };
    attempt.done.notify_one();
    Html(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_matches_the_published_example() {
        // RFC 7636, appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn base64url_has_no_padding() {
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(b"foobar"), "Zm9vYmFy");
        assert_eq!(random_token().len(), 43);
        assert_ne!(random_token(), random_token());
    }
}
