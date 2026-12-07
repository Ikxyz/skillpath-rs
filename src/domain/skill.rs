use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

// Ids below this come from the Proxify taxonomy; custom skills start here to never collide.
const FIRST_CUSTOM_ID: u32 = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SkillId(u32);

impl SkillId {
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for SkillId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skill {
    pub id: SkillId,
    pub name: String,
    #[serde(rename = "parent_id")]
    pub parent: Option<SkillId>,
}

#[derive(Debug, thiserror::Error)]
pub enum GraphError {
    #[error("skill graph is not valid JSON: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("skill {0} is defined more than once")]
    DuplicateId(SkillId),
    #[error("skill {child} points at unknown parent {parent}")]
    UnknownParent { child: SkillId, parent: SkillId },
    #[error("skill {0} is part of a parent cycle")]
    Cycle(SkillId),
    #[error("a skill named {0:?} already exists")]
    DuplicateName(String),
    #[error("skill name must not be empty")]
    EmptyName,
}

#[derive(Debug, Clone, Default)]
pub struct SkillGraph {
    skills: BTreeMap<SkillId, Skill>,
}

impl SkillGraph {
    pub fn from_json(json: &str) -> Result<Self, GraphError> {
        let skills: Vec<Skill> = serde_json::from_str(json)?;
        Self::from_skills(skills)
    }

    pub fn from_skills(skills: impl IntoIterator<Item = Skill>) -> Result<Self, GraphError> {
        let mut map = BTreeMap::new();
        for skill in skills {
            let id = skill.id;
            if map.insert(id, skill).is_some() {
                return Err(GraphError::DuplicateId(id));
            }
        }
        let graph = Self { skills: map };
        graph.validate()?;
        Ok(graph)
    }

    fn validate(&self) -> Result<(), GraphError> {
        for skill in self.skills.values() {
            if let Some(parent) = skill.parent
                && !self.skills.contains_key(&parent)
            {
                return Err(GraphError::UnknownParent {
                    child: skill.id,
                    parent,
                });
            }
        }
        for skill in self.skills.values() {
            if self.ancestors(skill.id).take(self.skills.len() + 1).count() > self.skills.len() {
                return Err(GraphError::Cycle(skill.id));
            }
        }
        Ok(())
    }

    pub fn get(&self, id: SkillId) -> Option<&Skill> {
        self.skills.get(&id)
    }

    pub fn contains(&self, id: SkillId) -> bool {
        self.skills.contains_key(&id)
    }

    pub fn len(&self) -> usize {
        self.skills.len()
    }

    pub fn is_empty(&self) -> bool {
        self.skills.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Skill> {
        self.skills.values()
    }

    fn parent_of(&self, id: SkillId) -> Option<&Skill> {
        self.get(id)?.parent.and_then(|parent| self.get(parent))
    }

    /// Nearest parent first, root last.
    pub fn ancestors(&self, id: SkillId) -> impl Iterator<Item = &Skill> {
        std::iter::successors(self.parent_of(id), |skill| self.parent_of(skill.id))
    }

    pub fn depth(&self, id: SkillId) -> usize {
        self.ancestors(id).count()
    }

    pub fn children(&self, id: SkillId) -> impl Iterator<Item = &Skill> {
        self.skills
            .values()
            .filter(move |skill| skill.parent == Some(id))
    }

    pub fn find_by_name(&self, name: &str) -> Option<&Skill> {
        let name = name.trim();
        self.skills
            .values()
            .find(|skill| skill.name.eq_ignore_ascii_case(name))
    }

    pub fn add_custom(
        &mut self,
        name: &str,
        parent: Option<SkillId>,
    ) -> Result<SkillId, GraphError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(GraphError::EmptyName);
        }
        if self.find_by_name(name).is_some() {
            return Err(GraphError::DuplicateName(name.to_owned()));
        }
        let id = self.next_custom_id();
        if let Some(parent) = parent
            && !self.contains(parent)
        {
            return Err(GraphError::UnknownParent { child: id, parent });
        }
        self.skills.insert(
            id,
            Skill {
                id,
                name: name.to_owned(),
                parent,
            },
        );
        Ok(id)
    }

    fn next_custom_id(&self) -> SkillId {
        let highest = self.skills.keys().next_back().map_or(0, |id| id.get());
        SkillId::new(highest.max(FIRST_CUSTOM_ID - 1) + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(id: u32, name: &str, parent: Option<u32>) -> Skill {
        Skill {
            id: SkillId::new(id),
            name: name.to_owned(),
            parent: parent.map(SkillId::new),
        }
    }

    fn taxonomy() -> SkillGraph {
        SkillGraph::from_json(include_str!("../../skills.json")).expect("bundled graph is valid")
    }

    #[test]
    fn loads_the_bundled_taxonomy() {
        assert_eq!(taxonomy().len(), 100);
    }

    #[test]
    fn ancestors_run_from_parent_to_root() {
        let graph = taxonomy();
        let express = graph.find_by_name("express.js").expect("Express.js exists");

        let names: Vec<_> = graph
            .ancestors(express.id)
            .map(|s| s.name.as_str())
            .collect();

        assert_eq!(names, ["Node.js", "JavaScript"]);
        assert_eq!(graph.depth(express.id), 2);
    }

    #[test]
    fn rejects_unknown_parent() {
        let result = SkillGraph::from_skills([skill(1, "Orphan", Some(9))]);

        assert!(matches!(result, Err(GraphError::UnknownParent { .. })));
    }

    #[test]
    fn rejects_parent_cycle() {
        let result = SkillGraph::from_skills([skill(1, "A", Some(2)), skill(2, "B", Some(1))]);

        assert!(matches!(result, Err(GraphError::Cycle(_))));
    }

    #[test]
    fn custom_skills_get_ids_outside_the_taxonomy_range() {
        let mut graph = taxonomy();

        let rust = graph.add_custom(" Rust ", None).expect("Rust is new");
        let axum = graph.add_custom("axum", Some(rust)).expect("axum is new");

        assert_eq!(rust.get(), FIRST_CUSTOM_ID);
        assert_eq!(axum.get(), FIRST_CUSTOM_ID + 1);
        assert_eq!(graph.get(rust).map(|s| s.name.as_str()), Some("Rust"));
    }

    #[test]
    fn custom_skill_names_must_be_unique_ignoring_case() {
        let mut graph = taxonomy();

        let result = graph.add_custom("postgresql", None);

        assert!(matches!(result, Err(GraphError::DuplicateName(_))));
    }
}
