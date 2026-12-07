mod api;
mod pages;

use std::sync::Arc;

use axum::Router;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};

use crate::domain::{GraphError, PathError, SkillGraph, SkillId};
use crate::llm::LlmSwitch;
use crate::store::{Store, StoreError, UserId};
use crate::workspace::Workspace;

#[derive(Clone)]
pub struct AppState {
    taxonomy: Arc<SkillGraph>,
    store: Store,
    llm: Arc<LlmSwitch>,
}

impl AppState {
    pub fn new(taxonomy: SkillGraph, store: Store, llm: LlmSwitch) -> Self {
        Self {
            taxonomy: Arc::new(taxonomy),
            store,
            llm: Arc::new(llm),
        }
    }

    async fn graph(&self) -> Result<SkillGraph, AppError> {
        let custom = self.store.custom_skills().await?;
        let skills = self.taxonomy.iter().cloned().chain(custom);
        Ok(SkillGraph::from_skills(skills)?)
    }

    async fn workspace(&self, id: UserId) -> Result<Workspace, AppError> {
        self.store.load(id).await?.ok_or(AppError::UserNotFound)
    }

    async fn save(&self, id: UserId, workspace: &mut Workspace) -> Result<(), AppError> {
        workspace.notes.prune(&workspace.learner);
        Ok(self.store.save(id, workspace).await?)
    }

    async fn create_skill(&self, graph: &mut SkillGraph, name: &str) -> Result<SkillId, AppError> {
        let created = graph.add_custom(name, None)?;
        if let Some(skill) = graph.get(created) {
            self.store.add_custom_skill(skill).await?;
        }
        Ok(created)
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

const DM_SANS: &[u8] = include_bytes!("../../assets/fonts/dm-sans-latin.woff2");
const SPACE_GROTESK: &[u8] = include_bytes!("../../assets/fonts/space-grotesk-latin.woff2");

fn font(bytes: &'static [u8]) -> impl IntoResponse {
    let headers = [
        (header::CONTENT_TYPE, "font/woff2"),
        (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
    ];
    (headers, bytes)
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/assets/dm-sans.woff2", get(|| async { font(DM_SANS) }))
        .route(
            "/assets/space-grotesk.woff2",
            get(|| async { font(SPACE_GROTESK) }),
        )
        .route("/", get(pages::index))
        .route("/users", post(pages::create_user))
        .route("/llm/outage", post(pages::toggle_outage))
        .route("/u/{id}", get(pages::dashboard))
        .route("/u/{id}/skills", post(pages::set_skill))
        .route("/u/{id}/skills/{skill}/delete", post(pages::remove_skill))
        .route("/u/{id}/goal", post(pages::set_goal))
        .route("/u/{id}/gap", post(pages::add_to_gap))
        .route("/u/{id}/gap/reset", post(pages::reset_gap))
        .route("/u/{id}/gap/{skill}/remove", post(pages::remove_from_gap))
        .route("/u/{id}/change/explain", post(pages::explain_change))
        .route("/u/{id}/path/personalise", post(pages::personalise))
        .route("/u/{id}/path/{skill}/start", post(pages::start_step))
        .route("/u/{id}/path/{skill}/stop", post(pages::stop_timer))
        .route("/u/{id}/path/{skill}/log", post(pages::log_time))
        .route("/u/{id}/path/{skill}/quiz", post(pages::start_check))
        .route("/u/{id}/path/{skill}/assess", post(pages::submit_check))
        .route("/u/{id}/path/{skill}/done", post(pages::complete_step))
        .route("/api/skills", get(api::skills))
        .route("/api/users", get(api::users))
        .route("/api/users/{id}", get(api::user))
        .with_state(state)
}
