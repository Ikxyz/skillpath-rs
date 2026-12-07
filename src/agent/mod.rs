pub mod goal;
pub mod steps;

use serde::{Deserialize, Serialize};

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
