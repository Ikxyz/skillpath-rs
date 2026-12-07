use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Attribution;
use super::assess::{Quiz, Verdict};
use super::steps::StepPlan;
use crate::domain::{Learner, PathDiff, SkillId};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Explanation {
    // Kept so the text is only shown for the change it was written about.
    pub about: PathDiff,
    pub text: String,
    pub attribution: Attribution,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuizNote {
    pub quiz: Quiz,
    pub attribution: Attribution,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckResult {
    pub skill: SkillId,
    pub verdict: Verdict,
    pub attribution: Attribution,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentNotes {
    pub goal: Option<Attribution>,
    pub plans: BTreeMap<SkillId, StepPlan>,
    pub plans_attribution: Option<Attribution>,
    pub quizzes: BTreeMap<SkillId, QuizNote>,
    pub last_check: Option<CheckResult>,
    pub explanation: Option<Explanation>,
}

impl AgentNotes {
    pub fn prune(&mut self, learner: &Learner) {
        let open = |skill: &SkillId| learner.path().open_step(*skill).is_some();
        self.plans.retain(|skill, _| open(skill));
        self.quizzes.retain(|skill, _| open(skill));
        if self.explanation.as_ref().map(|e| &e.about) != learner.last_change() {
            self.explanation = None;
        }
    }
}
