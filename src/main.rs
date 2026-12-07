use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use skillpath::domain::SkillGraph;
use skillpath::llm::claude::{
    ClaudeClient, ClaudeConfig, DEFAULT_BASE_URL, DEFAULT_MODEL, DEFAULT_TIMEOUT,
};
use skillpath::llm::{LlmError, LlmSwitch};
use skillpath::store::Store;
use skillpath::web::{AppState, router};

const DEFAULT_ADDR: &str = "127.0.0.1:3000";
const DEFAULT_DATABASE: &str = "sqlite://skillpath.db";

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_owned())
}

fn llm_from_env() -> Result<LlmSwitch, LlmError> {
    let api_key = std::env::var("ANTHROPIC_API_KEY").unwrap_or_default();
    if api_key.trim().is_empty() {
        return Ok(LlmSwitch::not_configured());
    }
    let model = env_or("SKILLPATH_LLM_MODEL", DEFAULT_MODEL);
    let timeout = std::env::var("SKILLPATH_LLM_TIMEOUT_SECS")
        .ok()
        .and_then(|seconds| seconds.parse().ok())
        .map_or(DEFAULT_TIMEOUT, Duration::from_secs);
    let client = ClaudeClient::new(ClaudeConfig {
        api_key,
        model: model.clone(),
        base_url: env_or("ANTHROPIC_BASE_URL", DEFAULT_BASE_URL),
        timeout,
    })?;
    Ok(LlmSwitch::new(Arc::new(client), model))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let taxonomy = SkillGraph::from_json(include_str!("../skills.json"))?;
    let store = Store::connect(&env_or("SKILLPATH_DB", DEFAULT_DATABASE)).await?;
    let llm = llm_from_env()?;
    println!("LLM: {} ({:?})", llm.label(), llm.status());
    let app = router(AppState::new(taxonomy, store, llm));

    let addr = env_or("SKILLPATH_ADDR", DEFAULT_ADDR);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("skillpath listening on http://{addr}");

    axum::serve(listener, app).await?;
    Ok(())
}
