use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::gap::{self, Adjustments, GapItem};
use super::path::{LearningPath, PathDiff, PathError};
use super::profile::{Goal, Level, Proficiency, Profile};
use super::skill::{SkillGraph, SkillId};

const SECONDS_PER_MINUTE: u64 = 60;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Learner {
    profile: Profile,
    adjustments: Adjustments,
    path: LearningPath,
    last_change: Option<PathDiff>,
    #[serde(default)]
    timers: BTreeMap<SkillId, u64>,
}

impl Learner {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            profile: Profile::new(name),
            ..Self::default()
        }
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn adjustments(&self) -> &Adjustments {
        &self.adjustments
    }

    pub fn path(&self) -> &LearningPath {
        &self.path
    }

    pub fn last_change(&self) -> Option<&PathDiff> {
        self.last_change.as_ref()
    }

    pub fn timer_started_at(&self, skill: SkillId) -> Option<u64> {
        self.timers.get(&skill).copied()
    }

    pub fn gap(&self, graph: &SkillGraph) -> Vec<GapItem> {
        match &self.profile.goal {
            Some(goal) => gap::analyze(&self.profile, goal, graph, &self.adjustments),
            None => Vec::new(),
        }
    }

    fn replan(&mut self, graph: &SkillGraph) {
        let (path, diff) = self.path.replan(&self.gap(graph));
        self.path = path;
        self.timers
            .retain(|skill, _| self.path.open_step(*skill).is_some());
        if !diff.is_unchanged() {
            self.last_change = Some(diff);
        }
    }

    pub fn set_skill(&mut self, skill: SkillId, proficiency: Proficiency, graph: &SkillGraph) {
        self.profile.set_skill(skill, proficiency);
        self.replan(graph);
    }

    pub fn remove_skill(&mut self, skill: SkillId, graph: &SkillGraph) {
        self.profile.remove_skill(skill);
        self.replan(graph);
    }

    pub fn set_goal(&mut self, goal: Goal, graph: &SkillGraph) {
        self.profile.goal = Some(goal);
        self.adjustments = Adjustments::default();
        self.replan(graph);
    }

    pub fn add_to_gap(&mut self, skill: SkillId, level: Level, graph: &SkillGraph) {
        self.adjustments.removed.remove(&skill);
        self.adjustments.added.insert(skill, level);
        self.replan(graph);
    }

    pub fn remove_from_gap(&mut self, skill: SkillId, graph: &SkillGraph) {
        self.adjustments.added.remove(&skill);
        self.adjustments.removed.insert(skill);
        self.replan(graph);
    }

    pub fn reset_adjustments(&mut self, graph: &SkillGraph) {
        self.adjustments = Adjustments::default();
        self.replan(graph);
    }

    /// `now` is seconds since the Unix epoch; passed in so the domain never reads a clock.
    pub fn start_step(&mut self, skill: SkillId, now: u64) -> Result<(), PathError> {
        self.path.start(skill)?;
        self.timers.entry(skill).or_insert(now);
        Ok(())
    }

    /// Returns the minutes logged; zero when no timer was running.
    pub fn stop_timer(&mut self, skill: SkillId, now: u64) -> Result<u32, PathError> {
        let Some(started) = self.timers.remove(&skill) else {
            return Ok(0);
        };
        // Round up so a short session still shows on the tracker.
        let minutes = now
            .saturating_sub(started)
            .div_ceil(SECONDS_PER_MINUTE)
            .max(1);
        let minutes = u32::try_from(minutes).unwrap_or(u32::MAX);
        self.path.log_time(skill, minutes)?;
        Ok(minutes)
    }

    pub fn log_time(&mut self, skill: SkillId, minutes: u32) -> Result<(), PathError> {
        self.path.log_time(skill, minutes)
    }

    pub fn complete_step(
        &mut self,
        skill: SkillId,
        now: u64,
        graph: &SkillGraph,
    ) -> Result<Option<SkillId>, PathError> {
        let reached = self
            .path
            .open_step(skill)
            .map(|step| step.to)
            .ok_or(PathError::UnknownStep(skill));
        self.stop_timer(skill, now)?;
        self.path.complete(skill)?;

        let months_experience = self
            .profile
            .skills()
            .find(|(id, _)| *id == skill)
            .map_or(0, |(_, proficiency)| proficiency.months_experience);
        let proficiency = Proficiency {
            level: reached?,
            months_experience,
        };
        self.profile.set_skill(skill, proficiency);
        self.replan(graph);

        Ok(self.path.next_step().map(|step| step.skill))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::path::StepStatus;
    use crate::domain::profile::GoalKind;

    struct Fixture {
        graph: SkillGraph,
        javascript: SkillId,
        node: SkillId,
        express: SkillId,
        sql: SkillId,
    }

    fn fixture() -> Fixture {
        let graph = SkillGraph::from_json(include_str!("../../skills.json")).expect("valid graph");
        let id = |name: &str| graph.find_by_name(name).expect("skill exists").id;
        Fixture {
            javascript: id("JavaScript"),
            node: id("Node.js"),
            express: id("Express.js"),
            sql: id("SQL"),
            graph,
        }
    }

    fn goal(requirements: impl IntoIterator<Item = (SkillId, Level)>) -> Goal {
        Goal {
            kind: GoalKind::Role,
            title: "Backend engineer".to_owned(),
            requirements: requirements.into_iter().collect(),
        }
    }

    fn path_skills(learner: &Learner) -> Vec<SkillId> {
        learner
            .path()
            .steps()
            .iter()
            .map(|step| step.skill)
            .collect()
    }

    #[test]
    fn setting_a_goal_builds_the_path() {
        let f = fixture();
        let mut learner = Learner::new("dev");

        learner.set_goal(goal([(f.express, Level::Intermediate)]), &f.graph);

        assert_eq!(path_skills(&learner), [f.javascript, f.node, f.express]);
    }

    #[test]
    fn completing_a_step_updates_the_profile_and_points_at_the_next_step() {
        let f = fixture();
        let mut learner = Learner::new("dev");
        learner.set_goal(goal([(f.express, Level::Intermediate)]), &f.graph);

        let next = learner
            .complete_step(f.javascript, 0, &f.graph)
            .expect("step is open");

        assert_eq!(next, Some(f.node));
        assert_eq!(
            learner.profile().level_of(f.javascript),
            Some(Level::Beginner)
        );
        assert_eq!(learner.path().steps()[0].status, StepStatus::Done);
        assert_eq!(learner.gap(&f.graph).len(), 2);
    }

    #[test]
    fn timer_logs_elapsed_minutes_rounded_up() {
        let f = fixture();
        let mut learner = Learner::new("dev");
        learner.set_goal(goal([(f.sql, Level::Beginner)]), &f.graph);

        learner.start_step(f.sql, 1_000).expect("step is open");
        let minutes = learner.stop_timer(f.sql, 1_000 + 61).expect("step is open");

        assert_eq!(minutes, 2);
        assert_eq!(learner.path().steps()[0].spent_minutes, 2);
        assert_eq!(learner.timer_started_at(f.sql), None);
    }

    #[test]
    fn changing_the_gap_replans_and_records_what_changed() {
        let f = fixture();
        let mut learner = Learner::new("dev");
        learner.set_goal(goal([(f.express, Level::Intermediate)]), &f.graph);
        learner
            .complete_step(f.javascript, 0, &f.graph)
            .expect("step is open");

        learner.add_to_gap(f.sql, Level::Intermediate, &f.graph);
        learner.remove_from_gap(f.node, &f.graph);

        assert_eq!(path_skills(&learner), [f.javascript, f.sql, f.express]);
        let change = learner.last_change().expect("path changed");
        assert_eq!(change.removed, [f.node]);
        assert!(learner.path().steps()[0].is_done());
    }

    #[test]
    fn survives_a_json_round_trip() {
        let f = fixture();
        let mut learner = Learner::new("dev");
        learner.set_goal(goal([(f.express, Level::Intermediate)]), &f.graph);
        learner.start_step(f.javascript, 42).expect("step is open");

        let json = serde_json::to_string(&learner).expect("serializes");
        let restored: Learner = serde_json::from_str(&json).expect("deserializes");

        assert_eq!(restored, learner);
    }
}
