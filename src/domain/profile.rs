use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use super::skill::SkillId;

// Variant order is the proficiency order; `Ord` and gap analysis rely on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Beginner,
    Intermediate,
    Advanced,
    Expert,
}

impl Level {
    pub const ALL: [Level; 4] = [
        Level::Beginner,
        Level::Intermediate,
        Level::Advanced,
        Level::Expert,
    ];

    pub const fn rank(self) -> u8 {
        match self {
            Level::Beginner => 1,
            Level::Intermediate => 2,
            Level::Advanced => 3,
            Level::Expert => 4,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Level::Beginner => "beginner",
            Level::Intermediate => "intermediate",
            Level::Advanced => "advanced",
            Level::Expert => "expert",
        }
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("unknown level {0:?}")]
pub struct ParseLevelError(String);

impl FromStr for Level {
    type Err = ParseLevelError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Level::ALL
            .into_iter()
            .find(|level| level.as_str().eq_ignore_ascii_case(s.trim()))
            .ok_or_else(|| ParseLevelError(s.to_owned()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proficiency {
    pub level: Level,
    pub months_experience: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalKind {
    Role,
    Project,
    Stack,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goal {
    pub kind: GoalKind,
    pub title: String,
    pub requirements: BTreeMap<SkillId, Level>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    skills: BTreeMap<SkillId, Proficiency>,
    pub goal: Option<Goal>,
}

impl Profile {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    pub fn set_skill(&mut self, skill: SkillId, proficiency: Proficiency) -> Option<Proficiency> {
        self.skills.insert(skill, proficiency)
    }

    pub fn remove_skill(&mut self, skill: SkillId) -> Option<Proficiency> {
        self.skills.remove(&skill)
    }

    pub fn level_of(&self, skill: SkillId) -> Option<Level> {
        self.skills.get(&skill).map(|p| p.level)
    }

    pub fn skills(&self) -> impl Iterator<Item = (SkillId, Proficiency)> {
        self.skills.iter().map(|(id, p)| (*id, *p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_order_by_proficiency() {
        assert!(Level::Beginner < Level::Intermediate);
        assert!(Level::Advanced < Level::Expert);
        assert!(None < Some(Level::Beginner));
    }

    #[test]
    fn level_parses_case_insensitively() {
        assert_eq!(" Advanced ".parse(), Ok(Level::Advanced));
        assert!("wizard".parse::<Level>().is_err());
    }

    #[test]
    fn setting_a_skill_replaces_the_previous_proficiency() {
        let mut profile = Profile::new("dev");
        let id = SkillId::new(7);
        let first = Proficiency {
            level: Level::Beginner,
            months_experience: 6,
        };
        let second = Proficiency {
            level: Level::Advanced,
            months_experience: 48,
        };

        assert_eq!(profile.set_skill(id, first), None);
        assert_eq!(profile.set_skill(id, second), Some(first));
        assert_eq!(profile.level_of(id), Some(Level::Advanced));
    }
}
