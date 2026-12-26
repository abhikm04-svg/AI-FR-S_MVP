//! The AI providers that can write a report, over their plain HTTP APIs.
//!
//! Error messages are written for the person and never carry a response body,
//! which could repeat the key.

use reqwest::{Client, RequestBuilder, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

const ATTEMPTS: u32 = 3;
/// For the Test button: with the model list, under the app's 100 second limit.
const TEST_TIMEOUT: Duration = Duration::from_secs(45);
/// Reasoning models can take minutes.
const GENERATE_TIMEOUT: Duration = Duration::from_secs(180);
const SHORT_TIMEOUT: Duration = Duration::from_secs(30);
/// Room for a model's thinking as well as the report.
const CLAUDE_MAX_TOKENS: u32 = 16_000;
const ANTHROPIC_VERSION: &str = "2023-06-01";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    OpenRouter,
    Gemini,
    Claude,
    OpenAi,
    /// Any other service that speaks OpenAI's chat completions.
    Custom,
}

impl Provider {
    pub const ALL: [Self; 5] = [
        Self::OpenRouter,
        Self::Gemini,
        Self::Claude,
        Self::OpenAi,
        Self::Custom,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::OpenRouter => "openrouter",
            Self::Gemini => "gemini",
            Self::Claude => "claude",
            Self::OpenAi => "openai",
            Self::Custom => "custom",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::OpenRouter => "OpenRouter",
            Self::Gemini => "Gemini",
            Self::Claude => "Claude",
            Self::OpenAi => "OpenAI",
            Self::Custom => "custom provider",
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::Gemini => "https://generativelanguage.googleapis.com",
            Self::Claude => "https://api.anthropic.com",
            Self::OpenAi => "https://api.openai.com",
            Self::Custom => "",
        }
    }

    /// Models tried for "Automatic", best first. They have not been compared
    /// with real accounts; the person can choose any other.
    pub fn preferred_models(self) -> &'static [&'static str] {
        match self {
            Self::OpenRouter => &["openrouter/auto"],
            Self::Gemini => &["gemini-3.8-flash", "gemini-3.5-flash"],
            Self::Claude => &["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5"],
            Self::OpenAi => &["gpt-6.3-astra", "gpt-6.2-astra", "gpt-6-astra"],
            Self::Custom => &[],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum LlmError {
    KeyRejected,
    ModelNotFound,
    Refused,
    /// The model ran out of room before it finished.
    CutOff,
    /// Unreachable, overloaded or an answer that could not be read.
    NoAnswer,
}

impl LlmError {
    /// "the Gemini API key was rejected"
    pub fn reason(&self, provider: Provider) -> String {
        let name = provider.name();
        match self {
            Self::KeyRejected => format!("the {name} API key was rejected"),
            Self::ModelNotFound => format!("the {name} model was not found"),
            Self::Refused => format!("the {name} request was refused"),
            Self::CutOff => format!("the {name} answer was cut off before it finished"),
            Self::NoAnswer => format!("the {name} service did not answer"),
        }
    }
}

/// Whether the address is a service on this PC.
pub fn is_this_pc(address: &str) -> bool {
    reqwest::Url::parse(address)
        .is_ok_and(|url| matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")))
}

/// One provider, ready to be asked.
pub struct Llm {
    pub provider: Provider,
    base: String,
    key: String,
    client: Client,
    /// The wait before the second attempt; doubles for the third.
    pub backoff: Duration,
}

impl Llm {
    pub fn new(provider: Provider, base_url: &str, key: &str) -> Self {
        // No redirects: a key goes only to the address it was entered for.
        let mut client = Client::builder().redirect(reqwest::redirect::Policy::none());
        // A service on this PC is not reached through a proxy, which would see the key.
        if is_this_pc(base_url) {
            client = client.no_proxy();
        }
        Self {
            provider,
            base: base_url.trim_end_matches('/').to_string(),
            key: key.to_string(),
            client: client.build().expect("static client settings"),
            backoff: Duration::from_secs(1),
        }
    }

    fn authorised(&self, request: RequestBuilder) -> RequestBuilder {
        match self.provider {
            Provider::Gemini => request.header("x-goog-api-key", &self.key),
            Provider::Claude => request
                .header("x-api-key", &self.key)
                .header("anthropic-version", ANTHROPIC_VERSION),
            _ if self.key.is_empty() => request,
            _ => request.bearer_auth(&self.key),
        }
    }

    async fn send(&self, request: RequestBuilder, timeout: Duration) -> Result<Value, LlmError> {
        let response = self
            .authorised(request.timeout(timeout))
            .send()
            .await
            .map_err(|_| LlmError::NoAnswer)?;
        let status = response.status();
        if status.is_success() {
            return response.json().await.map_err(|_| LlmError::NoAnswer);
        }
        // Google answers an unknown key with 400 and says so only in the text.
        let body = response.text().await.unwrap_or_default();
        Err(match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => LlmError::KeyRejected,
            StatusCode::NOT_FOUND => LlmError::ModelNotFound,
            StatusCode::TOO_MANY_REQUESTS => LlmError::NoAnswer,
            _ if body.contains("API key not valid") => LlmError::KeyRejected,
            _ if status.is_client_error() => LlmError::Refused,
            _ => LlmError::NoAnswer,
        })
    }

    fn request(&self, model: &str, prompt: &str) -> RequestBuilder {
        let base = &self.base;
        let (url, body) = match self.provider {
            Provider::Gemini => (
                format!("{base}/v1beta/models/{model}:generateContent"),
                json!({ "contents": [{ "role": "user", "parts": [{ "text": prompt }] }] }),
            ),
            Provider::Claude => (
                format!("{base}/v1/messages"),
                json!({
                    "model": model,
                    "max_tokens": CLAUDE_MAX_TOKENS,
                    "messages": [{ "role": "user", "content": prompt }],
                }),
            ),
            Provider::OpenAi => (
                format!("{base}/v1/responses"),
                json!({ "model": model, "input": prompt, "store": false }),
            ),
            Provider::OpenRouter | Provider::Custom => (
                format!("{base}/chat/completions"),
                json!({ "model": model, "messages": [{ "role": "user", "content": prompt }] }),
            ),
        };
        self.client.post(url).json(&body)
    }

    /// The model's text for `prompt`. A refusal is not retried.
    pub async fn generate(&self, model: &str, prompt: &str) -> Result<String, LlmError> {
        let mut wait = self.backoff;
        let mut attempt = 1;
        loop {
            let answer = match self
                .send(self.request(model, prompt), GENERATE_TIMEOUT)
                .await
            {
                Ok(body) => text_of(self.provider, &body),
                Err(error) => Err(error),
            };
            match answer {
                Err(LlmError::NoAnswer) if attempt < ATTEMPTS => {
                    tokio::time::sleep(wait).await;
                    wait *= 2;
                    attempt += 1;
                }
                done => return done,
            }
        }
    }

    /// One short, single attempt, to show that the model answers.
    pub async fn check(&self, model: &str) -> Result<(), LlmError> {
        let request = self.request(model, "Reply with the word: ready");
        let body = self.send(request, TEST_TIMEOUT).await?;
        text_of(self.provider, &body).map(|_| ())
    }

    /// The model ids the account offers.
    pub async fn models(&self) -> Result<Vec<String>, LlmError> {
        let base = &self.base;
        let url = match self.provider {
            Provider::Gemini => format!("{base}/v1beta/models?pageSize=1000"),
            Provider::Claude => format!("{base}/v1/models?limit=1000"),
            Provider::OpenAi => format!("{base}/v1/models"),
            Provider::OpenRouter | Provider::Custom => format!("{base}/models"),
        };
        let body = self.send(self.client.get(url), SHORT_TIMEOUT).await?;
        let (list, field) = match self.provider {
            Provider::Gemini => (&body["models"], "name"),
            _ => (&body["data"], "id"),
        };
        let mut ids: Vec<String> = list
            .as_array()
            .ok_or(LlmError::NoAnswer)?
            .iter()
            .filter(|m| {
                m["supportedGenerationMethods"]
                    .as_array()
                    .is_none_or(|how| how.iter().any(|h| h == "generateContent"))
            })
            .filter_map(|m| m[field].as_str())
            .map(|id| id.trim_start_matches("models/").to_string())
            .collect();
        ids.sort();
        Ok(ids)
    }

    /// The model "Automatic" stands for: the first preferred one on offer, or
    /// the first preferred one when the list cannot be had.
    pub async fn automatic_model(&self) -> Option<String> {
        let preferred = self.provider.preferred_models();
        // OpenRouter's router is not necessarily listed like a model.
        if self.provider == Provider::OpenRouter {
            return preferred.first().map(|m| m.to_string());
        }
        let offered = self.models().await.unwrap_or_default();
        preferred
            .iter()
            .find(|p| offered.iter().any(|o| o == *p))
            .or(preferred.first())
            .map(|m| m.to_string())
    }
}

/// The written text in a successful reply.
fn text_of(provider: Provider, body: &Value) -> Result<String, LlmError> {
    let join = |parts: &Value, keep: &dyn Fn(&Value) -> bool| -> String {
        parts
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| keep(p))
            .filter_map(|p| p["text"].as_str())
            .collect()
    };
    let cut_off = match provider {
        Provider::Gemini => body["candidates"][0]["finishReason"] == "MAX_TOKENS",
        Provider::Claude => body["stop_reason"] == "max_tokens",
        Provider::OpenAi => body["status"] == "incomplete",
        Provider::OpenRouter | Provider::Custom => body["choices"][0]["finish_reason"] == "length",
    };
    if cut_off {
        return Err(LlmError::CutOff);
    }
    let text = match provider {
        Provider::Gemini => join(&body["candidates"][0]["content"]["parts"], &|p| {
            p["thought"] != true
        }),
        Provider::Claude => {
            if body["stop_reason"] == "refusal" {
                return Err(LlmError::Refused);
            }
            join(&body["content"], &|p| p["type"] == "text")
        }
        Provider::OpenAi => body["output"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| item["type"] == "message")
            .map(|item| join(&item["content"], &|p| p["type"] == "output_text"))
            .collect(),
        Provider::OpenRouter | Provider::Custom => body["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    };
    if text.trim().is_empty() {
        // Nothing written usually means the request was blocked.
        return Err(LlmError::Refused);
    }
    Ok(text)
}
