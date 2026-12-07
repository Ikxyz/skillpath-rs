use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::Outcome;
use crate::domain::{Learner, Level, SkillGraph, SkillId};
use crate::llm::{self, LlmClient, LlmError, Prompt};

const MAX_ACTIVITIES: usize = 4;
// Four plans take about 12s live; the whole path would run into the request timeout.
const STEPS_PER_CALL: usize = 4;
// The live API sometimes answers with an empty stub; a second ask usually gets real plans.
const ATTEMPTS: u32 = 2;

const SYSTEM: &str = "You plan learning steps for a software developer. \
For each step, write 3 concrete activities that build on what this developer already knows: \
name the skill they can transfer from and what is different. \
Each activity is one sentence that starts with a verb. \
Add a one-sentence rationale for why the step sits where it does. \
Return exactly one entry per listed step, with skill_id set to that step's skill_id number.";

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
    skill_id: i64,
    rationale: String,
    activities: Vec<String>,
}

#[derive(Deserialize)]
struct Reply {
    steps: Vec<PlannedStep>,
}

fn prompt(learner: &Learner, graph: &SkillGraph, planned: &BTreeMap<SkillId, StepPlan>) -> Prompt {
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
    user.push_str("\nSteps to plan, in order:\n");
    let open = || learner.path().steps().iter().filter(|step| !step.is_done());
    let mut batch: Vec<_> = open()
        .filter(|step| !planned.contains_key(&step.skill))
        .take(STEPS_PER_CALL)
        .collect();
    if batch.is_empty() {
        batch = open().take(STEPS_PER_CALL).collect();
    }
    for step in batch {
        let from = step.from.map_or("none", Level::as_str);
        let _ = writeln!(
            user,
            "- skill_id {}: {}, from {from} to {}",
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
                    "minItems": 1,
                    "description": "One entry per listed step, in the same order.",
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["skill_id", "rationale", "activities"],
                        "properties": {
                            "skill_id": {
                                "type": "integer",
                                "description": "The skill_id number of the listed step.",
                            },
                            "rationale": { "type": "string" },
                            "activities": {
                                "type": "array",
                                "minItems": 1,
                                "items": { "type": "string" },
                                "description": "Three activities, one sentence each.",
                            },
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
            let skill = SkillId::new(u32::try_from(step.skill_id).ok()?);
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
    planned: &BTreeMap<SkillId, StepPlan>,
) -> Result<BTreeMap<SkillId, StepPlan>, LlmError> {
    let prompt = prompt(learner, graph, planned);
    let mut returned = 0;
    for _ in 0..ATTEMPTS {
        let reply: Reply = llm::ask(llm, &prompt).await?;
        returned = reply.steps.len();
        let plans = validate(reply, learner);
        if !plans.is_empty() {
            return Ok(plans);
        }
    }
    Err(LlmError::Malformed(format!(
        "none of the {returned} steps in the reply matched an open step"
    )))
}

/// Plans for the next batch of open steps; an empty map on fallback means "show the template activities".
pub async fn personalise(
    llm: &dyn LlmClient,
    learner: &Learner,
    graph: &SkillGraph,
    planned: &BTreeMap<SkillId, StepPlan>,
) -> Outcome<BTreeMap<SkillId, StepPlan>> {
    match personalise_llm(llm, learner, graph, planned).await {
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

        let outcome = personalise(&llm, &learner(&graph), &graph, &BTreeMap::new()).await;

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

        let outcome = personalise(&llm, &learner(&graph), &graph, &BTreeMap::new()).await;

        assert!(outcome.value.is_empty());
        assert_eq!(outcome.attribution.source, Source::Fallback);
    }

    #[test]
    fn asks_for_the_next_unplanned_batch() {
        let graph = graph();
        let mut learner = Learner::new("dev");
        let requirements = [13, 14, 88, 92, 97, 134]
            .map(|id| (SkillId::new(id), Level::Beginner))
            .into();
        let goal = Goal {
            kind: GoalKind::Stack,
            title: "Platform".to_owned(),
            requirements,
        };
        learner.set_goal(goal, &graph);
        let listed = |prompt: &Prompt| prompt.user.matches("- skill_id ").count();

        let first = prompt(&learner, &graph, &BTreeMap::new());
        let planned: BTreeMap<SkillId, StepPlan> = learner
            .path()
            .steps()
            .iter()
            .take(STEPS_PER_CALL)
            .map(|step| {
                let plan = StepPlan {
                    rationale: String::new(),
                    activities: vec!["Do it".to_owned()],
                };
                (step.skill, plan)
            })
            .collect();
        let second = prompt(&learner, &graph, &planned);

        assert_eq!(listed(&first), STEPS_PER_CALL);
        assert!(listed(&second) >= 1);
        for skill in planned.keys() {
            assert!(
                !second
                    .user
                    .contains(&format!("- skill_id {}:", skill.get()))
            );
        }
    }

    #[tokio::test]
    async fn an_empty_stub_reply_is_asked_again() {
        let graph = graph();
        let stub = json!({ "steps": [{ "skill_id": 13, "rationale": "", "activities": [""] }] });
        let real =
            json!({ "steps": [{ "skill_id": 13, "rationale": "Why", "activities": ["Run it"] }] });
        let llm = Scripted::new([Ok(stub.clone()), Ok(real)]);
        let outcome = personalise(&llm, &learner(&graph), &graph, &BTreeMap::new()).await;
        assert_eq!(outcome.attribution.source, Source::Llm);

        let llm = Scripted::new([Ok(stub.clone()), Ok(stub)]);
        let outcome = personalise(&llm, &learner(&graph), &graph, &BTreeMap::new()).await;
        assert_eq!(outcome.attribution.source, Source::Fallback);
    }
}
