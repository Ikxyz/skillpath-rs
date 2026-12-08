use serde::{Deserialize, Serialize};

use super::gap::GapItem;
use super::profile::Level;
use super::skill::SkillId;

const MINUTES_PER_LEVEL: u32 = 20 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Pending,
    InProgress,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub skill: SkillId,
    pub from: Option<Level>,
    pub to: Level,
    pub status: StepStatus,
    pub estimate_minutes: u32,
    pub spent_minutes: u32,
}

impl Step {
    fn from_gap(item: &GapItem) -> Self {
        let levels = item.target.rank() - item.current.map_or(0, Level::rank);
        Self {
            skill: item.skill,
            from: item.current,
            to: item.target,
            status: StepStatus::Pending,
            estimate_minutes: u32::from(levels) * MINUTES_PER_LEVEL,
            spent_minutes: 0,
        }
    }

    pub fn is_done(&self) -> bool {
        self.status == StepStatus::Done
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PathError {
    #[error("skill {0} is not a step on this path")]
    UnknownStep(SkillId),
    #[error("step for skill {0} is already done")]
    AlreadyDone(SkillId),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathDiff {
    pub added: Vec<SkillId>,
    pub removed: Vec<SkillId>,
    pub retargeted: Vec<SkillId>,
    pub kept: Vec<SkillId>,
}

impl PathDiff {
    pub fn is_unchanged(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.retargeted.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub spent_minutes: u32,
    pub projected_remaining_minutes: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearningPath {
    steps: Vec<Step>,
}

impl LearningPath {
    /// `gap` must already be ordered parent-first, as `gap::analyze` returns it.
    pub fn from_gap(gap: &[GapItem]) -> Self {
        Self {
            steps: gap.iter().map(Step::from_gap).collect(),
        }
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    pub fn next_step(&self) -> Option<&Step> {
        self.steps.iter().find(|step| !step.is_done())
    }

    fn open_step_mut(&mut self, skill: SkillId) -> Result<&mut Step, PathError> {
        // A skill can have a finished step and a newer open one after its target was raised.
        let open = self
            .steps
            .iter()
            .position(|step| step.skill == skill && !step.is_done());
        match open {
            Some(index) => Ok(&mut self.steps[index]),
            None if self.steps.iter().any(|step| step.skill == skill) => {
                Err(PathError::AlreadyDone(skill))
            }
            None => Err(PathError::UnknownStep(skill)),
        }
    }

    pub fn open_step(&self, skill: SkillId) -> Option<&Step> {
        self.steps
            .iter()
            .find(|step| step.skill == skill && !step.is_done())
    }

    pub fn start(&mut self, skill: SkillId) -> Result<(), PathError> {
        self.open_step_mut(skill)?.status = StepStatus::InProgress;
        Ok(())
    }

    pub fn log_time(&mut self, skill: SkillId, minutes: u32) -> Result<(), PathError> {
        let step = self.open_step_mut(skill)?;
        step.spent_minutes = step.spent_minutes.saturating_add(minutes);
        step.status = StepStatus::InProgress;
        Ok(())
    }

    pub fn complete(&mut self, skill: SkillId) -> Result<Option<&Step>, PathError> {
        self.open_step_mut(skill)?.status = StepStatus::Done;
        Ok(self.next_step())
    }

    /// Actual over estimated time across finished steps; `None` until a step with logged time is done.
    pub fn pace(&self) -> Option<f64> {
        let (spent, estimated) = self
            .steps
            .iter()
            .filter(|step| step.is_done() && step.spent_minutes > 0)
            .fold((0u32, 0u32), |(spent, estimated), step| {
                (
                    spent.saturating_add(step.spent_minutes),
                    estimated.saturating_add(step.estimate_minutes),
                )
            });
        (estimated > 0).then(|| f64::from(spent) / f64::from(estimated))
    }

    pub fn progress(&self) -> Progress {
        let remaining_estimate: u32 = self
            .steps
            .iter()
            .filter(|step| !step.is_done())
            .map(|step| step.estimate_minutes.saturating_sub(step.spent_minutes))
            .sum();
        let projected = f64::from(remaining_estimate) * self.pace().unwrap_or(1.0);

        Progress {
            done: self.steps.iter().filter(|step| step.is_done()).count(),
            total: self.steps.len(),
            spent_minutes: self
                .steps
                .iter()
                .fold(0, |sum, step| sum.saturating_add(step.spent_minutes)),
            // Saturating float-to-int cast; projected is never negative.
            projected_remaining_minutes: projected.round() as u32,
        }
    }

    pub fn replan(&self, gap: &[GapItem]) -> (LearningPath, PathDiff) {
        let mut diff = PathDiff::default();
        let mut steps: Vec<Step> = self.steps.iter().copied().filter(Step::is_done).collect();

        for item in gap {
            let mut step = Step::from_gap(item);
            match self
                .steps
                .iter()
                .find(|old| old.skill == item.skill && !old.is_done())
            {
                Some(old) => {
                    step.status = old.status;
                    step.spent_minutes = old.spent_minutes;
                    if old.to == step.to {
                        diff.kept.push(step.skill);
                    } else {
                        diff.retargeted.push(step.skill);
                    }
                }
                None => diff.added.push(step.skill),
            }
            steps.push(step);
        }

        diff.removed = self
            .steps
            .iter()
            .filter(|old| !old.is_done() && gap.iter().all(|item| item.skill != old.skill))
            .map(|old| old.skill)
            .collect();

        (LearningPath { steps }, diff)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::gap::GapReason;

    const A: SkillId = SkillId::new(1);
    const B: SkillId = SkillId::new(2);
    const C: SkillId = SkillId::new(3);

    fn item(skill: SkillId, current: Option<Level>, target: Level) -> GapItem {
        GapItem {
            skill,
            current,
            target,
            reason: GapReason::Required,
        }
    }

    fn path() -> LearningPath {
        LearningPath::from_gap(&[
            item(A, None, Level::Beginner),
            item(B, Some(Level::Beginner), Level::Advanced),
        ])
    }

    #[test]
    fn estimates_scale_with_levels_to_climb() {
        let path = path();

        assert_eq!(path.steps()[0].estimate_minutes, MINUTES_PER_LEVEL);
        assert_eq!(path.steps()[1].estimate_minutes, 2 * MINUTES_PER_LEVEL);
    }

    #[test]
    fn completing_a_step_returns_what_comes_next() {
        let mut path = path();

        let next = path.complete(A).expect("A is open").map(|step| step.skill);

        assert_eq!(next, Some(B));
        assert_eq!(path.complete(B).expect("B is open"), None);
    }

    #[test]
    fn a_finished_step_cannot_be_changed() {
        let mut path = path();
        path.complete(A).expect("A is open");

        assert_eq!(path.log_time(A, 30), Err(PathError::AlreadyDone(A)));
        assert_eq!(path.start(C), Err(PathError::UnknownStep(C)));
    }

    #[test]
    fn huge_logged_times_saturate_instead_of_overflowing() {
        let mut path = path();
        path.log_time(A, u32::MAX).expect("A is open");
        path.log_time(B, u32::MAX).expect("B is open");

        assert_eq!(path.progress().spent_minutes, u32::MAX);
    }

    #[test]
    fn pace_projects_remaining_time_from_finished_steps() {
        let mut path = path();
        path.log_time(A, 2 * MINUTES_PER_LEVEL).expect("A is open");
        path.complete(A).expect("A is open");

        let progress = path.progress();

        assert_eq!(path.pace(), Some(2.0));
        assert_eq!(progress.done, 1);
        assert_eq!(progress.projected_remaining_minutes, 4 * MINUTES_PER_LEVEL);
    }

    #[test]
    fn replan_keeps_finished_steps_and_logged_time() {
        let mut path = path();
        path.complete(A).expect("A is open");
        path.log_time(B, 90).expect("B is open");

        let new_gap = [
            item(B, Some(Level::Beginner), Level::Expert),
            item(C, None, Level::Beginner),
        ];
        let (replanned, diff) = path.replan(&new_gap);

        let skills: Vec<_> = replanned.steps().iter().map(|step| step.skill).collect();
        assert_eq!(skills, [A, B, C]);
        assert!(replanned.steps()[0].is_done());
        assert_eq!(replanned.steps()[1].spent_minutes, 90);
        assert_eq!(replanned.steps()[1].to, Level::Expert);
        assert_eq!(diff.retargeted, [B]);
        assert_eq!(diff.added, [C]);
        assert!(diff.removed.is_empty());
    }

    #[test]
    fn replan_drops_open_steps_that_left_the_gap() {
        let path = path();

        let (replanned, diff) = path.replan(&[item(B, Some(Level::Beginner), Level::Advanced)]);

        assert_eq!(replanned.steps().len(), 1);
        assert_eq!(diff.removed, [A]);
        assert_eq!(diff.kept, [B]);
        assert!(!diff.is_unchanged());
    }
}
