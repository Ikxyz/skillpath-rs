use axum::Json;
use axum::extract::{Path, State};
use serde::Serialize;

use super::{AppError, AppState};
use crate::agent::notes::AgentNotes;
use crate::domain::{GapItem, Learner, Progress, Skill};
use crate::store::{UserId, UserSummary};

pub(super) async fn skills(State(state): State<AppState>) -> Result<Json<Vec<Skill>>, AppError> {
    let graph = state.graph().await?;
    Ok(Json(graph.iter().cloned().collect()))
}

pub(super) async fn users(
    State(state): State<AppState>,
) -> Result<Json<Vec<UserSummary>>, AppError> {
    Ok(Json(state.store.users().await?))
}

#[derive(Serialize)]
pub(super) struct UserDetail {
    learner: Learner,
    notes: AgentNotes,
    gap: Vec<GapItem>,
    progress: Progress,
}

pub(super) async fn user(
    State(state): State<AppState>,
    Path(id): Path<UserId>,
) -> Result<Json<UserDetail>, AppError> {
    let graph = state.graph().await?;
    let workspace = state.workspace(id).await?;
    Ok(Json(UserDetail {
        gap: workspace.learner.gap(&graph),
        progress: workspace.learner.path().progress(),
        learner: workspace.learner,
        notes: workspace.notes,
    }))
}
