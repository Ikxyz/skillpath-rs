use std::error::Error;

use skillpath::domain::SkillGraph;
use skillpath::store::Store;
use skillpath::web::{AppState, router};

const DEFAULT_ADDR: &str = "127.0.0.1:3000";
const DEFAULT_DATABASE: &str = "sqlite://skillpath.db";

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_owned())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let taxonomy = SkillGraph::from_json(include_str!("../skills.json"))?;
    let store = Store::connect(&env_or("SKILLPATH_DB", DEFAULT_DATABASE)).await?;
    let app = router(AppState::new(taxonomy, store));

    let addr = env_or("SKILLPATH_ADDR", DEFAULT_ADDR);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("skillpath listening on http://{addr}");

    axum::serve(listener, app).await?;
    Ok(())
}
