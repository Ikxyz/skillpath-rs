use std::sync::Arc;

use askama::Template;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};

use crate::domain::{Skill, SkillGraph};

#[derive(Clone)]
pub struct AppState {
    graph: Arc<SkillGraph>,
}

impl AppState {
    pub fn new(graph: SkillGraph) -> Self {
        Self {
            graph: Arc::new(graph),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum WebError {
    #[error("could not render page: {0}")]
    Render(#[from] askama::Error),
}

impl IntoResponse for WebError {
    fn into_response(self) -> Response {
        (StatusCode::INTERNAL_SERVER_ERROR, self.to_string()).into_response()
    }
}

struct SkillRow<'a> {
    name: &'a str,
    depth: usize,
}

#[derive(Template)]
#[template(path = "index.html")]
struct IndexPage<'a> {
    skills: Vec<SkillRow<'a>>,
}

fn tree_rows<'a>(graph: &'a SkillGraph, parent: Option<&Skill>, rows: &mut Vec<SkillRow<'a>>) {
    let mut level: Vec<&Skill> = graph
        .iter()
        .filter(|skill| skill.parent == parent.map(|p| p.id))
        .collect();
    level.sort_by_key(|skill| skill.name.to_lowercase());

    for skill in level {
        rows.push(SkillRow {
            name: &skill.name,
            depth: graph.depth(skill.id),
        });
        tree_rows(graph, Some(skill), rows);
    }
}

async fn index(State(state): State<AppState>) -> Result<Html<String>, WebError> {
    let mut skills = Vec::with_capacity(state.graph.len());
    tree_rows(&state.graph, None, &mut skills);
    Ok(Html(IndexPage { skills }.render()?))
}

async fn list_skills(State(state): State<AppState>) -> Json<Vec<Skill>> {
    Json(state.graph.iter().cloned().collect())
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/api/skills", get(list_skills))
        .with_state(state)
}
