pub mod claude;
pub mod fake;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::de::DeserializeOwned;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LlmError {
    #[error("no API key is configured")]
    NotConfigured,
    #[error("the LLM is switched off (simulated outage)")]
    SimulatedOutage,
    #[error("the request timed out")]
    Timeout,
    #[error("could not reach the API: {0}")]
    Transport(String),
    #[error("the API answered {status}: {message}")]
    Api { status: u16, message: String },
    #[error("the model declined the request")]
    Refused,
    #[error("the reply was cut off")]
    Truncated,
    #[error("the reply was not usable: {0}")]
    Malformed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    pub system: &'static str,
    pub user: String,
    /// JSON Schema the reply must follow.
    pub schema: Value,
}

pub type LlmFuture<'a> = Pin<Box<dyn Future<Output = Result<Value, LlmError>> + Send + 'a>>;

// Boxed future instead of `async fn` so the trait stays usable as `dyn LlmClient`.
pub trait LlmClient: Send + Sync {
    fn complete<'a>(&'a self, prompt: &'a Prompt) -> LlmFuture<'a>;
}

pub async fn ask<T: DeserializeOwned>(llm: &dyn LlmClient, prompt: &Prompt) -> Result<T, LlmError> {
    let reply = llm.complete(prompt).await?;
    serde_json::from_value(reply).map_err(|error| LlmError::Malformed(error.to_string()))
}

struct Unavailable(LlmError);

impl LlmClient for Unavailable {
    fn complete<'a>(&'a self, _prompt: &'a Prompt) -> LlmFuture<'a> {
        Box::pin(async move { Err(self.0.clone()) })
    }
}

static OUTAGE: Unavailable = Unavailable(LlmError::SimulatedOutage);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LlmStatus {
    Ready,
    NotConfigured,
    SimulatedOutage,
}

pub struct LlmSwitch {
    client: Arc<dyn LlmClient>,
    label: String,
    configured: bool,
    outage: AtomicBool,
}

impl LlmSwitch {
    pub fn new(client: Arc<dyn LlmClient>, label: impl Into<String>) -> Self {
        Self {
            client,
            label: label.into(),
            configured: true,
            outage: AtomicBool::new(false),
        }
    }

    pub fn not_configured() -> Self {
        Self {
            client: Arc::new(Unavailable(LlmError::NotConfigured)),
            label: "none".to_owned(),
            configured: false,
            outage: AtomicBool::new(false),
        }
    }

    pub fn client(&self) -> &dyn LlmClient {
        if self.outage.load(Ordering::Relaxed) {
            &OUTAGE
        } else {
            self.client.as_ref()
        }
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn status(&self) -> LlmStatus {
        if self.outage.load(Ordering::Relaxed) {
            LlmStatus::SimulatedOutage
        } else if self.configured {
            LlmStatus::Ready
        } else {
            LlmStatus::NotConfigured
        }
    }

    pub fn toggle_outage(&self) {
        self.outage.fetch_xor(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::fake::Scripted;
    use super::*;

    fn prompt() -> Prompt {
        Prompt {
            system: "system",
            user: "user".to_owned(),
            schema: json!({}),
        }
    }

    #[tokio::test]
    async fn ask_deserializes_the_reply() {
        let llm = Scripted::new([Ok(json!({ "answer": 42 }))]);

        #[derive(serde::Deserialize)]
        struct Reply {
            answer: u32,
        }
        let reply: Reply = ask(&llm, &prompt()).await.expect("valid reply");

        assert_eq!(reply.answer, 42);
    }

    #[tokio::test]
    async fn ask_reports_a_reply_of_the_wrong_shape() {
        let llm = Scripted::new([Ok(json!({ "unexpected": true }))]);

        let reply: Result<Vec<u32>, _> = ask(&llm, &prompt()).await;

        assert!(matches!(reply, Err(LlmError::Malformed(_))));
    }

    #[tokio::test]
    async fn outage_switch_overrides_a_working_client() {
        let switch = LlmSwitch::new(Arc::new(Scripted::new([Ok(json!(1))])), "fake");
        switch.toggle_outage();

        let reply = switch.client().complete(&prompt()).await;

        assert_eq!(reply, Err(LlmError::SimulatedOutage));
        assert_eq!(switch.status(), LlmStatus::SimulatedOutage);
    }

    #[tokio::test]
    async fn unconfigured_switch_fails_without_calling_anything() {
        let switch = LlmSwitch::not_configured();

        let reply = switch.client().complete(&prompt()).await;

        assert_eq!(reply, Err(LlmError::NotConfigured));
    }
}
