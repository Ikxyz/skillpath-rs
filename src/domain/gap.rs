use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::profile::{Goal, Level, Profile};
use super::skill::{SkillGraph, SkillId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum GapReason {
    Required,
    Added,
    Prerequisite { of: SkillId },
}

impl GapReason {
    // An explicit ask outranks an inferred prerequisite when both name the same skill.
    const fn priority(self) -> u8 {
        match self {
            GapReason::Required => 2,
            GapReason::Added => 1,
            GapReason::Prerequisite { .. } => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GapItem {
    pub skill: SkillId,
    pub current: Option<Level>,
    pub target: Level,
    pub reason: GapReason,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Adjustments {
    pub added: BTreeMap<SkillId, Level>,
    pub removed: BTreeSet<SkillId>,
}

#[derive(Clone, Copy)]
struct Target {
    level: Level,
    reason: GapReason,
}

fn raise(targets: &mut BTreeMap<SkillId, Target>, skill: SkillId, level: Level, reason: GapReason) {
    targets
        .entry(skill)
        .and_modify(|target| {
            target.level = target.level.max(level);
            if reason.priority() > target.reason.priority() {
                target.reason = reason;
            }
        })
        .or_insert(Target { level, reason });
}

/// Missing skills ordered so a parent always comes before its children.
pub fn analyze(
    profile: &Profile,
    goal: &Goal,
    graph: &SkillGraph,
    adjustments: &Adjustments,
) -> Vec<GapItem> {
    let mut targets = BTreeMap::new();

    let asks = goal
        .requirements
        .iter()
        .map(|(skill, level)| (*skill, *level, GapReason::Required))
        .chain(
            adjustments
                .added
                .iter()
                .map(|(skill, level)| (*skill, *level, GapReason::Added)),
        )
        .filter(|(skill, ..)| graph.contains(*skill));

    for (skill, level, reason) in asks {
        raise(&mut targets, skill, level, reason);
        for ancestor in graph.ancestors(skill) {
            let reason = GapReason::Prerequisite { of: skill };
            raise(&mut targets, ancestor.id, Level::Beginner, reason);
        }
    }

    let mut gap: Vec<GapItem> = targets
        .into_iter()
        .filter(|(skill, _)| !adjustments.removed.contains(skill))
        .map(|(skill, target)| GapItem {
            skill,
            current: profile.level_of(skill),
            target: target.level,
            reason: target.reason,
        })
        .filter(|item| item.current < Some(item.target))
        .collect();

    gap.sort_by_cached_key(|item| {
        let name = graph.get(item.skill).map(|s| s.name.to_lowercase());
        (graph.depth(item.skill), name)
    });
    gap
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::profile::{GoalKind, Proficiency};

    struct Fixture {
        graph: SkillGraph,
        javascript: SkillId,
        node: SkillId,
        express: SkillId,
        postgres: SkillId,
        sql: SkillId,
    }

    fn fixture() -> Fixture {
        let graph = SkillGraph::from_json(include_str!("../../skills.json")).expect("valid graph");
        let id = |name: &str| graph.find_by_name(name).expect("skill exists").id;
        Fixture {
            javascript: id("JavaScript"),
            node: id("Node.js"),
            express: id("Express.js"),
            postgres: id("PostgreSQL"),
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

    fn knows(profile: &mut Profile, skill: SkillId, level: Level) {
        let proficiency = Proficiency {
            level,
            months_experience: 12,
        };
        profile.set_skill(skill, proficiency);
    }

    fn skills(gap: &[GapItem]) -> Vec<SkillId> {
        gap.iter().map(|item| item.skill).collect()
    }

    #[test]
    fn parents_come_before_children() {
        let f = fixture();
        let goal = goal([(f.express, Level::Intermediate)]);

        let gap = analyze(
            &Profile::new("dev"),
            &goal,
            &f.graph,
            &Adjustments::default(),
        );

        assert_eq!(skills(&gap), [f.javascript, f.node, f.express]);
        assert_eq!(gap[0].reason, GapReason::Prerequisite { of: f.express });
        assert_eq!(gap[0].target, Level::Beginner);
        assert_eq!(gap[2].reason, GapReason::Required);
    }

    #[test]
    fn skills_already_at_target_are_not_in_the_gap() {
        let f = fixture();
        let goal = goal([
            (f.express, Level::Intermediate),
            (f.postgres, Level::Advanced),
        ]);
        let mut profile = Profile::new("dev");
        knows(&mut profile, f.javascript, Level::Advanced);
        knows(&mut profile, f.node, Level::Beginner);
        knows(&mut profile, f.sql, Level::Intermediate);
        knows(&mut profile, f.postgres, Level::Intermediate);

        let gap = analyze(&profile, &goal, &f.graph, &Adjustments::default());

        assert_eq!(skills(&gap), [f.postgres, f.express]);
        assert_eq!(gap[0].current, Some(Level::Intermediate));
        assert_eq!(gap[0].target, Level::Advanced);
    }

    #[test]
    fn adjustments_add_and_remove_skills() {
        let f = fixture();
        let goal = goal([(f.express, Level::Intermediate)]);
        let adjustments = Adjustments {
            added: [(f.sql, Level::Intermediate)].into(),
            removed: [f.javascript].into(),
        };

        let gap = analyze(&Profile::new("dev"), &goal, &f.graph, &adjustments);

        assert_eq!(skills(&gap), [f.sql, f.node, f.express]);
        assert_eq!(gap[0].reason, GapReason::Added);
    }

    #[test]
    fn a_required_skill_keeps_its_level_when_it_is_also_a_prerequisite() {
        let f = fixture();
        let goal = goal([(f.node, Level::Advanced), (f.express, Level::Beginner)]);

        let gap = analyze(
            &Profile::new("dev"),
            &goal,
            &f.graph,
            &Adjustments::default(),
        );

        let node = gap
            .iter()
            .find(|item| item.skill == f.node)
            .expect("node in gap");
        assert_eq!(node.target, Level::Advanced);
        assert_eq!(node.reason, GapReason::Required);
    }

    #[test]
    fn requirements_outside_the_graph_are_ignored() {
        let f = fixture();
        let goal = goal([(SkillId::new(999_999), Level::Expert)]);

        let gap = analyze(
            &Profile::new("dev"),
            &goal,
            &f.graph,
            &Adjustments::default(),
        );

        assert!(gap.is_empty());
    }
}
