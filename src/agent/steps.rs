use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::Outcome;
use crate::domain::{Learner, Level, SkillGraph, SkillId};
use crate::llm::{self, LlmClient, LlmError, Prompt};

const MAX_ACTIVITIES: usize = 4;

const SYSTEM: &str = "You plan learning steps for a software developer. \
For each step, write 3 concrete activities that build on what this developer already knows: \
name the skill they can transfer from and what is different. \
Each activity is one sentence that starts with a verb. \
Add a one-sentence rationale for why the step sits where it does. \
Only use the skill ids you are given.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepPlan {
    pub rationale: String,
    pub activities: Vec<String>,
}

pub fn fallback_activities(skill: &str, target: Level) -> Vec<String> {
    match target {
        Level::Beginner => vec![
            format!("Work through the official {skill} getting-started guide"),
            format!("Build a hello-world that uses {skill}"),
            format!("Write down the three core ideas of {skill} in your own words"),
        ],
        Level::Intermediate => vec![
            format!("Build a small project with {skill} from start to finish"),
            "Add tests and error handling to it".to_owned(),
            format!("Read one well-known open-source codebase that uses {skill}"),
        ],
        Level::Advanced => vec![
            format!("Ship a production-grade feature with {skill}"),
            "Measure it, find the slowest part and fix it".to_owned(),
            format!("Review someone else's {skill} code and explain the trade-offs"),
        ],
        Level::Expert => vec![
            format!("Design a system where {skill} is the critical part"),
            format!("Teach {skill}: a talk, a write-up or mentoring"),
            format!("Contribute a fix or feature to the {skill} ecosystem"),
        ],
    }
}

#[derive(Deserialize)]
struct PlannedStep {
    skill_id: u32,
    rationale: String,
    activities: Vec<String>,
}

#[derive(Deserialize)]
struct Reply {
    steps: Vec<PlannedStep>,
}

fn prompt(learner: &Learner, graph: &SkillGraph) -> Prompt {
    let name = |skill: SkillId| graph.get(skill).map_or("unknown", |s| s.name.as_str());
    let profile = learner.profile();

    let mut user = String::new();
    if let Some(goal) = &profile.goal {
        let _ = writeln!(user, "Goal: {}", goal.title);
    }
    user.push_str("\nAlready known:\n");
    for (skill, proficiency) in profile.skills() {
        let months = proficiency.months_experience;
        let _ = writeln!(
            user,
            "- {} ({}, {months} months)",
            name(skill),
            proficiency.level
        );
    }
    user.push_str("\nSteps to plan, in order (skill id: skill, from -> to):\n");
    for step in learner.path().steps().iter().filter(|step| !step.is_done()) {
        let from = step.from.map_or("none", Level::as_str);
        let _ = writeln!(
            user,
            "{}: {}, {from} -> {}",
            step.skill.get(),
            name(step.skill),
            step.to
        );
    }

    Prompt {
        system: SYSTEM,
        user,
        schema: json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["steps"],
            "properties": {
                "steps": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["skill_id", "rationale", "activities"],
                        "properties": {
                            "skill_id": { "type": "integer" },
                            "rationale": { "type": "string" },
                            "activities": { "type": "array", "items": { "type": "string" } },
                        },
                    },
                },
            },
        }),
    }
}

fn validate(reply: Reply, learner: &Learner) -> BTreeMap<SkillId, StepPlan> {
    reply
        .steps
        .into_iter()
        .filter_map(|step| {
            let skill = SkillId::new(step.skill_id);
            learner.path().open_step(skill)?;
            let activities: Vec<String> = step
                .activities
                .iter()
                .map(|activity| activity.trim())
                .filter(|activity| !activity.is_empty())
                .take(MAX_ACTIVITIES)
                .map(str::to_owned)
                .collect();
            (!activities.is_empty()).then(|| {
                let rationale = step.rationale.trim().to_owned();
                (
                    skill,
                    StepPlan {
                        rationale,
                        activities,
                    },
                )
            })
        })
        .collect()
}

async fn personalise_llm(
    llm: &dyn LlmClient,
    learner: &Learner,
    graph: &SkillGraph,
) -> Result<BTreeMap<SkillId, StepPlan>, LlmError> {
    let reply: Reply = llm::ask(llm, &prompt(learner, graph)).await?;
    let plans = validate(reply, learner);
    if plans.is_empty() {
        return Err(LlmError::Malformed(
            "no usable steps in the reply".to_owned(),
        ));
    }
    Ok(plans)
}

/// Plans for the open steps; an empty map on fallback means "show the template activities".
pub async fn personalise(
    llm: &dyn LlmClient,
    learner: &Learner,
    graph: &SkillGraph,
) -> Outcome<BTreeMap<SkillId, StepPlan>> {
    match personalise_llm(llm, learner, graph).await {
        Ok(plans) => Outcome::from_llm(plans),
        Err(error) => Outcome::from_fallback(BTreeMap::new(), &error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Source;
    use crate::domain::{Goal, GoalKind};
    use crate::llm::fake::Scripted;

    const DOCKER: SkillId = SkillId::new(13);

    fn learner(graph: &SkillGraph) -> Learner {
        let mut learner = Learner::new("dev");
        let goal = Goal {
            kind: GoalKind::Stack,
            title: "Learn Docker".to_owned(),
            requirements: [(DOCKER, Level::Intermediate)].into(),
        };
        learner.set_goal(goal, graph);
        learner
    }

    fn graph() -> SkillGraph {
        SkillGraph::from_json(include_str!("../../skills.json")).expect("valid graph")
    }

    #[tokio::test]
    async fn keeps_plans_for_open_steps_only() {
        let graph = graph();
        let llm = Scripted::new([Ok(json!({
            "steps": [
                { "skill_id": 13, "rationale": " First. ", "activities": ["Run a container", " ", "Write a Dockerfile"] },
                { "skill_id": 7, "rationale": "Not on the path", "activities": ["Ignore me"] }
            ]
        }))]);

        let outcome = personalise(&llm, &learner(&graph), &graph).await;

        assert_eq!(outcome.attribution.source, Source::Llm);
        assert_eq!(outcome.value.len(), 1);
        let plan = &outcome.value[&DOCKER];
        assert_eq!(plan.rationale, "First.");
        assert_eq!(plan.activities, ["Run a container", "Write a Dockerfile"]);
    }

    #[tokio::test]
    async fn failure_yields_no_plans_and_a_reason() {
        let graph = graph();
        let llm = Scripted::new([Err(LlmError::Refused)]);

        let outcome = personalise(&llm, &learner(&graph), &graph).await;

        assert!(outcome.value.is_empty());
        assert_eq!(outcome.attribution.source, Source::Fallback);
    }
}
