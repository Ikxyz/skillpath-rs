use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use super::{LlmClient, LlmError, LlmFuture, Prompt};

pub const DEFAULT_MODEL: &str = "claude-opus-5-5";
pub const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(45);

const API_VERSION: &str = "2026-10-21";
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
const MAX_TOKENS: u32 = 16_000;
const ATTEMPTS: u32 = 2;
const RETRY_DELAY: Duration = Duration::from_millis(500);

// No `Debug`: the config holds the API key and must never end up in a log line.
#[derive(Clone)]
pub struct ClaudeConfig {
    pub api_key: String,
    pub model: String,
    pub base_url: String,
    pub timeout: Duration,
}

#[derive(Clone)]
pub struct ClaudeClient {
    http: reqwest::Client,
    config: ClaudeConfig,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ContentBlock {
    Text {
        text: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct MessageResponse {
    content: Vec<ContentBlock>,
    stop_reason: Option<String>,
}

#[derive(Deserialize)]
struct ErrorResponse {
    error: ApiError,
}

#[derive(Deserialize)]
struct ApiError {
    message: String,
}

impl From<reqwest::Error> for LlmError {
    fn from(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            LlmError::Timeout
        } else {
            // `without_url` keeps a gateway address with embedded credentials out of messages.
            LlmError::Transport(error.without_url().to_string())
        }
    }
}

impl LlmError {
    fn is_retryable(&self) -> bool {
        match self {
            LlmError::Transport(_) => true,
            LlmError::Api { status, .. } => matches!(status, 429 | 500 | 502 | 503 | 529),
            _ => false,
        }
    }
}

fn parse_reply(response: MessageResponse) -> Result<Value, LlmError> {
    match response.stop_reason.as_deref() {
        Some("refusal") => return Err(LlmError::Refused),
        Some("max_tokens") => return Err(LlmError::Truncated),
        _ => {}
    }
    let text = response
        .content
        .into_iter()
        .find_map(|block| match block {
            ContentBlock::Text { text } => Some(text),
            ContentBlock::Other => None,
        })
        .ok_or_else(|| LlmError::Malformed("reply had no text block".to_owned()))?;
    serde_json::from_str(&text).map_err(|error| LlmError::Malformed(error.to_string()))
}

impl ClaudeClient {
    pub fn new(config: ClaudeConfig) -> Result<Self, LlmError> {
        let http = reqwest::Client::builder().timeout(config.timeout).build()?;
        Ok(Self { http, config })
    }

    fn body(&self, prompt: &Prompt) -> Value {
        json!({
            "model": self.config.model,
            "max_tokens": MAX_TOKENS,
            "system": prompt.system,
            "messages": [{ "role": "user", "content": prompt.user }],
            "output_config": {
                "effort": "low",
                "format": { "type": "json_schema", "schema": prompt.schema },
            },
            "fallbacks": "default",
        })
    }

    async fn send(&self, prompt: &Prompt) -> Result<Value, LlmError> {
        let url = format!("{}/v1/messages", self.config.base_url.trim_end_matches('/'));
        let response = self
            .http
            .post(url)
            .header("x-api-key", &self.config.api_key)
            .header("anthropic-version", API_VERSION)
            .header("anthropic-beta", FALLBACK_BETA)
            .json(&self.body(prompt))
            .send()
            .await?;

        let status = response.status();
        if !status.is_success() {
            let message = match response.json::<ErrorResponse>().await {
                Ok(body) => body.error.message,
                Err(_) => "no error details".to_owned(),
            };
            return Err(LlmError::Api {
                status: status.as_u16(),
                message,
            });
        }
        parse_reply(response.json().await?)
    }
}

impl LlmClient for ClaudeClient {
    fn complete<'a>(&'a self, prompt: &'a Prompt) -> LlmFuture<'a> {
        Box::pin(async move {
            let mut attempt = 1;
            loop {
                match self.send(prompt).await {
                    Err(error) if error.is_retryable() && attempt < ATTEMPTS => {
                        attempt += 1;
                        tokio::time::sleep(RETRY_DELAY).await;
                    }
                    outcome => return outcome,
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(json: Value) -> MessageResponse {
        serde_json::from_value(json).expect("valid response fixture")
    }

    #[test]
    fn reads_json_from_the_first_text_block() {
        let reply = parse_reply(response(json!({
            "stop_reason": "end_turn",
            "content": [
                { "type": "thinking", "thinking": "", "signature": "sig" },
                { "type": "text", "text": "{\"ok\": true}" }
            ]
        })));

        assert_eq!(reply, Ok(json!({ "ok": true })));
    }

    #[test]
    fn refusals_and_cut_off_replies_are_errors() {
        let refused = response(json!({ "stop_reason": "refusal", "content": [] }));
        let cut_off = response(json!({
            "stop_reason": "max_tokens",
            "content": [{ "type": "text", "text": "{\"ok\":" }]
        }));

        assert_eq!(parse_reply(refused), Err(LlmError::Refused));
        assert_eq!(parse_reply(cut_off), Err(LlmError::Truncated));
    }

    #[test]
    fn text_that_is_not_json_is_malformed() {
        let reply = parse_reply(response(json!({
            "stop_reason": "end_turn",
            "content": [{ "type": "text", "text": "Sure! Here you go." }]
        })));

        assert!(matches!(reply, Err(LlmError::Malformed(_))));
    }

    #[test]
    fn only_transient_failures_are_retried() {
        let overloaded = LlmError::Api {
            status: 529,
            message: String::new(),
        };
        let bad_key = LlmError::Api {
            status: 401,
            message: String::new(),
        };

        assert!(overloaded.is_retryable());
        assert!(!bad_key.is_retryable());
        assert!(!LlmError::Timeout.is_retryable());
    }

    #[tokio::test]
    async fn an_unreachable_api_is_a_transport_error() {
        let client = ClaudeClient::new(ClaudeConfig {
            api_key: "test-key".to_owned(),
            model: DEFAULT_MODEL.to_owned(),
            // Port 9 (discard) on localhost refuses connections.
            base_url: "http://127.0.0.1:9".to_owned(),
            timeout: Duration::from_secs(2),
        })
        .expect("builds");
        let prompt = Prompt {
            system: "system",
            user: "user".to_owned(),
            schema: json!({}),
        };

        let reply = client.complete(&prompt).await;

        assert!(matches!(
            reply,
            Err(LlmError::Transport(_) | LlmError::Timeout)
        ));
    }
}
