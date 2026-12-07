use serde::{Deserialize, Serialize};

use crate::agent::notes::AgentNotes;
use crate::domain::Learner;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    pub learner: Learner,
    #[serde(default)]
    pub notes: AgentNotes,
}

impl Workspace {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            learner: Learner::new(name),
            notes: AgentNotes::default(),
        }
    }
}
