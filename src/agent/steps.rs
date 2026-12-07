use crate::domain::Level;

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
