use serde::Deserialize;
use serde_json::json;

use super::Outcome;
use crate::llm::{self, LlmClient, Prompt};

const SYSTEM: &str = "You explain to a software developer why their learning path just changed. \
Three sentences at most, plain words, second person. \
Say what changed, what it means for the time left, and what to do next. \
Use only the facts you are given.";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChangeFacts {
    pub goal: Option<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub retargeted: Vec<String>,
    pub kept: usize,
    pub remaining: String,
    pub pace: Option<f64>,
    pub next: Option<String>,
}

#[derive(Deserialize)]
struct Reply {
    explanation: String,
}

pub fn fallback_explanation(facts: &ChangeFacts) -> String {
    let mut parts = Vec::new();
    if !facts.added.is_empty() {
        parts.push(format!("Added: {}.", facts.added.join(", ")));
    }
    if !facts.removed.is_empty() {
        parts.push(format!("Removed: {}.", facts.removed.join(", ")));
    }
    if !facts.retargeted.is_empty() {
        parts.push(format!(
            "New target level: {}.",
            facts.retargeted.join(", ")
        ));
    }
    parts.push(format!(
        "{} open step(s) stayed as they were; about {} left.",
        facts.kept, facts.remaining
    ));
    if let Some(next) = &facts.next {
        parts.push(format!("Next up: {next}."));
    }
    parts.join(" ")
}

fn prompt(facts: &ChangeFacts) -> Prompt {
    let list = |items: &[String]| {
        if items.is_empty() {
            "none".to_owned()
        } else {
            items.join(", ")
        }
    };
    let pace = facts.pace.map_or_else(
        || "unknown (no finished step with logged time yet)".to_owned(),
        |pace| format!("{pace:.1}x the estimate"),
    );
    Prompt {
        system: SYSTEM,
        user: format!(
            "Goal: {}\nSteps added: {}\nSteps removed: {}\nSteps with a new target level: {}\n\
             Open steps unchanged: {}\nProjected time left: {}\nPace so far: {pace}\nNext step: {}",
            facts.goal.as_deref().unwrap_or("none"),
            list(&facts.added),
            list(&facts.removed),
            list(&facts.retargeted),
            facts.kept,
            facts.remaining,
            facts.next.as_deref().unwrap_or("none"),
        ),
        schema: json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["explanation"],
            "properties": { "explanation": { "type": "string" } },
        }),
    }
}

pub async fn explain_change(llm: &dyn LlmClient, facts: &ChangeFacts) -> Outcome<String> {
    match llm::ask::<Reply>(llm, &prompt(facts)).await {
        Ok(reply) if !reply.explanation.trim().is_empty() => {
            Outcome::from_llm(reply.explanation.trim().to_owned())
        }
        Ok(_) => Outcome::from_fallback(
            fallback_explanation(facts),
            &llm::LlmError::Malformed("empty explanation".to_owned()),
        ),
        Err(error) => Outcome::from_fallback(fallback_explanation(facts), &error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Source;
    use crate::llm::LlmError;
    use crate::llm::fake::Scripted;

    fn facts() -> ChangeFacts {
        ChangeFacts {
            added: vec!["Rust".to_owned()],
            removed: vec!["Git".to_owned()],
            kept: 3,
            remaining: "12h".to_owned(),
            next: Some("Docker".to_owned()),
            ..ChangeFacts::default()
        }
    }

    #[tokio::test]
    async fn uses_the_model_text_when_present() {
        let llm = Scripted::new([Ok(json!({ "explanation": " You added Rust. " }))]);

        let outcome = explain_change(&llm, &facts()).await;

        assert_eq!(outcome.value, "You added Rust.");
        assert_eq!(outcome.attribution.source, Source::Llm);
    }

    #[tokio::test]
    async fn falls_back_to_a_plain_summary_of_the_diff() {
        let llm = Scripted::new([Err(LlmError::Timeout)]);

        let outcome = explain_change(&llm, &facts()).await;

        assert_eq!(outcome.attribution.source, Source::Fallback);
        assert_eq!(
            outcome.value,
            "Added: Rust. Removed: Git. 3 open step(s) stayed as they were; about 12h left. Next up: Docker."
        );
    }
}
