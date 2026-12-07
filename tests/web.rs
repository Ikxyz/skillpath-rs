use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use skillpath::domain::SkillGraph;
use std::sync::Arc;

use serde_json::{Value, json};
use skillpath::llm::fake::Scripted;
use skillpath::llm::{LlmError, LlmSwitch};
use skillpath::store::Store;
use skillpath::web::{AppState, router};
use tower::ServiceExt;

async fn app_with(llm: LlmSwitch) -> Router {
    let graph = SkillGraph::from_json(include_str!("../skills.json")).expect("valid graph");
    let store = Store::in_memory().await.expect("opens");
    router(AppState::new(graph, store, llm))
}

async fn app() -> Router {
    app_with(LlmSwitch::not_configured()).await
}

async fn app_with_replies(replies: impl IntoIterator<Item = Result<Value, LlmError>>) -> Router {
    app_with(LlmSwitch::new(Arc::new(Scripted::new(replies)), "scripted")).await
}

async fn post(app: &Router, uri: &str, form: &str) -> (StatusCode, String) {
    let request = Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form.to_owned()))
        .expect("valid request");
    let response = app.clone().oneshot(request).await.expect("responds");
    let location = response
        .headers()
        .get(header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    (response.status(), location)
}

async fn get(app: &Router, uri: &str) -> (StatusCode, String) {
    let request = Request::get(uri)
        .body(Body::empty())
        .expect("valid request");
    let response = app.clone().oneshot(request).await.expect("responds");
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("reads body");
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn a_user_goes_from_goal_to_finished_step() {
    let app = app().await;

    let (status, dashboard) = post(&app, "/users", "name=Ada").await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(dashboard, "/u/1");

    post(&app, "/u/1/skills", "skill=92&level=advanced&months=36").await;
    post(&app, "/u/1/goal", "kind=role&title=Backend+engineer").await;
    let (_, page) = get(&app, "/u/1").await;
    assert!(page.contains("PostgreSQL"));
    assert!(page.contains("0 / 5"));

    post(&app, "/u/1/gap", "skill=&new_name=Rust&level=beginner").await;
    post(&app, "/u/1/path/13/log", "minutes=90").await;
    let (status, _) = post(&app, "/u/1/path/13/done", "").await;
    assert_eq!(status, StatusCode::SEE_OTHER);

    let (status, page) = get(&app, "/u/1").await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("1 / 6"));
    assert!(page.contains("Rust"));
    assert!(page.contains("Last path change"));
}

#[tokio::test]
async fn bad_requests_get_client_errors() {
    let app = app().await;
    post(&app, "/users", "name=Ada").await;

    assert_eq!(get(&app, "/u/99").await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        post(&app, "/users", "name=Ada").await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        post(&app, "/u/1/path/13/done", "").await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn json_api_reports_gap_and_progress() {
    let app = app().await;
    post(&app, "/users", "name=Ada").await;
    post(&app, "/u/1/goal", "kind=stack&title=Learn+Docker").await;

    let (status, body) = get(&app, "/api/users/1").await;

    assert_eq!(status, StatusCode::OK);
    let detail: serde_json::Value = serde_json::from_str(&body).expect("valid JSON");
    assert_eq!(detail["gap"].as_array().map(Vec::len), Some(1));
    assert_eq!(detail["progress"]["total"], 1);
}

#[tokio::test]
async fn claude_drives_goal_steps_check_and_explanation() {
    let app = app_with_replies([
        Ok(json!({
            "skills": [{ "id": 13, "level": "intermediate" }],
            "new_skills": [{ "name": "Rust", "level": "beginner" }]
        })),
        Ok(json!({
            "steps": [{
                "skill_id": 13,
                "rationale": "Containers first.",
                "activities": ["Containerise an app you already wrote"]
            }]
        })),
        Ok(json!({ "explanation": "You now have two steps." })),
        Ok(json!({ "questions": ["What is an image layer?"] })),
        Ok(json!({ "passed": true, "feedback": "Solid on layers." })),
    ])
    .await;
    post(&app, "/users", "name=Ada").await;

    post(&app, "/u/1/goal", "kind=project&title=Ship+a+Rust+service").await;
    post(&app, "/u/1/path/personalise", "").await;
    post(&app, "/u/1/change/explain", "").await;
    post(&app, "/u/1/path/13/quiz", "").await;
    let (_, page) = get(&app, "/u/1").await;
    assert!(page.contains("mapped by Claude"));
    assert!(page.contains("Rust"));
    assert!(page.contains("Containerise an app you already wrote"));
    assert!(page.contains("You now have two steps."));
    assert!(page.contains("What is an image layer?"));

    post(
        &app,
        "/u/1/path/13/assess",
        "answer_1=A+read-only+filesystem+diff",
    )
    .await;
    let (_, page) = get(&app, "/u/1").await;
    assert!(page.contains("Docker: passed"));
    assert!(page.contains("Solid on layers."));
    assert!(page.contains("1 / 2"));
}

#[tokio::test]
async fn every_agent_feature_survives_an_outage() {
    let app = app_with_replies([]).await;
    post(&app, "/users", "name=Ada").await;
    let (status, back) = post(&app, "/llm/outage", "back=%2Fu%2F1").await;
    assert_eq!((status, back.as_str()), (StatusCode::SEE_OTHER, "/u/1"));

    post(&app, "/u/1/goal", "kind=role&title=Backend+engineer").await;
    post(&app, "/u/1/path/personalise", "").await;
    post(&app, "/u/1/change/explain", "").await;
    post(&app, "/u/1/path/13/quiz", "").await;
    let (status, page) = get(&app, "/u/1").await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("simulated outage"));
    assert!(page.contains("mapped by fallback"));
    assert!(page.contains("questions by fallback"));
    assert!(page.contains("explained by fallback"));
    assert!(page.contains("Template steps are shown instead."));

    post(
        &app,
        "/u/1/path/13/assess",
        "answer_1=no&answer_2=no&answer_3=no",
    )
    .await;
    let (_, page) = get(&app, "/u/1").await;
    assert!(page.contains("Docker: not yet"));
    assert!(page.contains("0 / 6"));
}

#[tokio::test]
async fn outage_redirect_only_follows_local_paths() {
    let app = app().await;

    for back in [
        "%2F%2Fevil.example",
        "%2F%5Cevil.example",
        "https%3A%2F%2Fevil.example",
    ] {
        let (_, location) = post(&app, "/llm/outage", &format!("back={back}")).await;

        assert_eq!(location, "/", "{back} must not be followed");
    }
}
