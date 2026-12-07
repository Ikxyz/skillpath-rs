use std::collections::BTreeMap;

use crate::domain::{Level, SkillGraph, SkillId};

const DEFAULT_TARGET: Level = Level::Intermediate;

struct RoleTemplate {
    keywords: &'static [&'static str],
    skills: &'static [&'static str],
}

const ROLE_TEMPLATES: &[RoleTemplate] = &[
    RoleTemplate {
        keywords: &["backend", "back-end", "back end"],
        skills: &["REST API", "SQL", "PostgreSQL", "Docker", "Git"],
    },
    RoleTemplate {
        keywords: &["frontend", "front-end", "front end"],
        skills: &["JavaScript", "TypeScript", "HTML", "CSS", "React.js", "Git"],
    },
    RoleTemplate {
        keywords: &["fullstack", "full-stack", "full stack"],
        skills: &[
            "TypeScript",
            "React.js",
            "Node.js",
            "SQL",
            "REST API",
            "Git",
        ],
    },
    RoleTemplate {
        keywords: &["mobile"],
        skills: &["Mobile", "REST API", "Firebase", "Git"],
    },
    RoleTemplate {
        keywords: &["devops", "sre", "platform", "infrastructure"],
        skills: &[
            "Docker",
            "Kubernetes",
            "Terraform",
            "Linux",
            "GitHub Actions",
        ],
    },
    RoleTemplate {
        keywords: &["data"],
        skills: &["SQL", "Python", "Pandas", "Data Engineering"],
    },
    RoleTemplate {
        keywords: &["ai", "llm", "agent", "agentic"],
        skills: &["Python", "AI Engineering", "Prompt Engineering", "RAG"],
    },
    RoleTemplate {
        keywords: &["qa", "tester", "testing"],
        skills: &["Automation Testing", "Playwright", "Postman"],
    },
];

// Whole-word match, so "Java" does not fire inside "JavaScript" nor "Git" inside "GitHub".
fn mentions(text: &str, term: &str) -> bool {
    let boundary = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    text.match_indices(term).any(|(start, matched)| {
        let before = text[..start].chars().next_back();
        let after = text[start + matched.len()..].chars().next();
        boundary(before) && boundary(after)
    })
}

pub fn map_goal_fallback(text: &str, graph: &SkillGraph) -> BTreeMap<SkillId, Level> {
    let text = text.to_lowercase();

    let named = graph
        .iter()
        .filter(|skill| mentions(&text, &skill.name.to_lowercase()))
        .map(|skill| skill.id);

    let templated = ROLE_TEMPLATES
        .iter()
        .filter(|template| {
            template
                .keywords
                .iter()
                .any(|keyword| mentions(&text, keyword))
        })
        .flat_map(|template| template.skills)
        .filter_map(|name| graph.find_by_name(name))
        .map(|skill| skill.id);

    named
        .chain(templated)
        .map(|skill| (skill, DEFAULT_TARGET))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph() -> SkillGraph {
        SkillGraph::from_json(include_str!("../../skills.json")).expect("valid graph")
    }

    fn names(graph: &SkillGraph, mapped: &BTreeMap<SkillId, Level>) -> Vec<String> {
        let mut names: Vec<_> = mapped
            .keys()
            .filter_map(|id| graph.get(*id))
            .map(|skill| skill.name.clone())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn picks_up_skills_named_in_the_goal() {
        let graph = graph();

        let mapped = map_goal_fallback("Ship a Flutter app with GraphQL", &graph);

        assert_eq!(names(&graph, &mapped), ["Flutter", "GraphQL"]);
    }

    #[test]
    fn matches_whole_words_only() {
        let graph = graph();

        let mapped = map_goal_fallback("Learn JavaScript and GitHub Actions", &graph);

        assert_eq!(names(&graph, &mapped), ["GitHub Actions", "JavaScript"]);
    }

    #[test]
    fn role_keywords_expand_to_a_template() {
        let graph = graph();

        let mapped = map_goal_fallback("Become a backend engineer", &graph);

        assert_eq!(
            names(&graph, &mapped),
            ["Docker", "Git", "PostgreSQL", "REST API", "SQL"]
        );
    }

    #[test]
    fn unknown_goals_map_to_nothing() {
        assert!(map_goal_fallback("Become a better listener", &graph()).is_empty());
    }
}
