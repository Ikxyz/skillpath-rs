use std::error::Error;

use skillpath::domain::SkillGraph;
use skillpath::web::{AppState, router};

const DEFAULT_ADDR: &str = "127.0.0.1:3000";

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let graph = SkillGraph::from_json(include_str!("../skills.json"))?;
    let app = router(AppState::new(graph));

    let addr = std::env::var("SKILLPATH_ADDR").unwrap_or_else(|_| DEFAULT_ADDR.to_owned());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("skillpath listening on http://{addr}");

    axum::serve(listener, app).await?;
    Ok(())
}
