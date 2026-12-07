mod api;
mod pages;

use std::sync::Arc;

use axum::Router;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};

use crate::domain::{GraphError, Learner, PathError, SkillGraph};
use crate::store::{Store, StoreError, UserId};

#[derive(Clone)]
pub struct AppState {
    taxonomy: Arc<SkillGraph>,
    store: Store,
}

impl AppState {
    pub fn new(taxonomy: SkillGraph, store: Store) -> Self {
        Self {
            taxonomy: Arc::new(taxonomy),
            store,
        }
    }

    async fn graph(&self) -> Result<SkillGraph, AppError> {
        let custom = self.store.custom_skills().await?;
        let skills = self.taxonomy.iter().cloned().chain(custom);
        Ok(SkillGraph::from_skills(skills)?)
    }

    async fn learner(&self, id: UserId) -> Result<Learner, AppError> {
        self.store.load(id).await?.ok_or(AppError::UserNotFound)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("user not found")]
    UserNotFound,
    #[error("{0}")]
    BadInput(String),
    #[error(transparent)]
    Path(#[from] PathError),
    #[error(transparent)]
    Graph(#[from] GraphError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("could not render page: {0}")]
    Render(#[from] askama::Error),
}

impl AppError {
    fn status(&self) -> StatusCode {
        match self {
            AppError::UserNotFound => StatusCode::NOT_FOUND,
            AppError::BadInput(_)
            | AppError::Path(_)
            | AppError::Graph(_)
            | AppError::Store(StoreError::NameTaken(_)) => StatusCode::BAD_REQUEST,
            AppError::Store(_) | AppError::Render(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status();
        if status.is_server_error() {
            eprintln!("request failed: {self}");
            return (status, "something went wrong on our side").into_response();
        }
        (status, self.to_string()).into_response()
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(pages::index))
        .route("/users", post(pages::create_user))
        .route("/u/{id}", get(pages::dashboard))
        .route("/u/{id}/skills", post(pages::set_skill))
        .route("/u/{id}/skills/{skill}/delete", post(pages::remove_skill))
        .route("/u/{id}/goal", post(pages::set_goal))
        .route("/u/{id}/gap", post(pages::add_to_gap))
        .route("/u/{id}/gap/reset", post(pages::reset_gap))
        .route("/u/{id}/gap/{skill}/remove", post(pages::remove_from_gap))
        .route("/u/{id}/path/{skill}/start", post(pages::start_step))
        .route("/u/{id}/path/{skill}/stop", post(pages::stop_timer))
        .route("/u/{id}/path/{skill}/log", post(pages::log_time))
        .route("/u/{id}/path/{skill}/done", post(pages::complete_step))
        .route("/api/skills", get(api::skills))
        .route("/api/users", get(api::users))
        .route("/api/users/{id}", get(api::user))
        .with_state(state)
}
