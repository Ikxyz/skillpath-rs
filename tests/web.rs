use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use skillpath::domain::SkillGraph;
use skillpath::store::Store;
use skillpath::web::{AppState, router};
use tower::ServiceExt;

async fn app() -> Router {
    let graph = SkillGraph::from_json(include_str!("../skills.json")).expect("valid graph");
    let store = Store::in_memory().await.expect("opens");
    router(AppState::new(graph, store))
}

async fn post(app: &Router, uri: &str, form: &'static str) -> (StatusCode, String) {
    let request = Request::post(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form))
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
