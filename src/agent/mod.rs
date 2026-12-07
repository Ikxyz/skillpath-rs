pub mod assess;
pub mod explain;
pub mod goal;
pub mod notes;
pub mod steps;

use serde::{Deserialize, Serialize};

use crate::llm::LlmError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Llm,
    Fallback,
}

impl Source {
    pub const fn label(self) -> &'static str {
        match self {
            Source::Llm => "Claude",
            Source::Fallback => "fallback",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attribution {
    pub source: Source,
    pub note: Option<String>,
}

impl Attribution {
    pub const LLM: Self = Self {
        source: Source::Llm,
        note: None,
    };

    pub fn fallback(error: &LlmError) -> Self {
        Self {
            source: Source::Fallback,
            note: Some(format!("Claude was not used: {error}.")),
        }
    }
}

/// An agent result together with who produced it, so the UI can always say which one answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome<T> {
    pub value: T,
    pub attribution: Attribution,
}

impl<T> Outcome<T> {
    fn from_llm(value: T) -> Self {
        Self {
            value,
            attribution: Attribution::LLM,
        }
    }

    fn from_fallback(value: T, error: &LlmError) -> Self {
        Self {
            value,
            attribution: Attribution::fallback(error),
        }
    }
}
