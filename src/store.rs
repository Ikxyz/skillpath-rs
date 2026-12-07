use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};

use crate::domain::{Skill, SkillId};
use crate::workspace::Workspace;

const FILE_POOL_SIZE: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UserId(i64);

impl fmt::Display for UserId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UserSummary {
    pub id: UserId,
    pub name: String,
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("migration failed: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("stored workspace is unreadable: {0}")]
    Corrupt(#[from] serde_json::Error),
    #[error("a user named {0:?} already exists")]
    NameTaken(String),
    #[error("stored skill id {0} is out of range")]
    SkillIdOutOfRange(i64),
}

fn skill_id(raw: i64) -> Result<SkillId, StoreError> {
    u32::try_from(raw)
        .map(SkillId::new)
        .map_err(|_| StoreError::SkillIdOutOfRange(raw))
}

#[derive(Debug, Clone)]
pub struct Store {
    pool: SqlitePool,
}

impl Store {
    pub async fn connect(url: &str) -> Result<Self, StoreError> {
        let options = SqliteConnectOptions::from_str(url)?.create_if_missing(true);
        Self::open(options, FILE_POOL_SIZE).await
    }

    pub async fn in_memory() -> Result<Self, StoreError> {
        // Each in-memory connection is its own database, so the pool must hold exactly one.
        Self::open(SqliteConnectOptions::from_str("sqlite::memory:")?, 1).await
    }

    async fn open(options: SqliteConnectOptions, pool_size: u32) -> Result<Self, StoreError> {
        let pool = SqlitePoolOptions::new()
            .max_connections(pool_size)
            .connect_with(options)
            .await?;
        sqlx::migrate!().run(&pool).await?;
        Ok(Self { pool })
    }

    pub async fn create_user(&self, workspace: &Workspace) -> Result<UserId, StoreError> {
        let name = &workspace.learner.profile().name;
        let state = serde_json::to_string(workspace)?;
        let inserted = sqlx::query("INSERT INTO users (name, state) VALUES (?, ?)")
            .bind(name)
            .bind(state)
            .execute(&self.pool)
            .await;

        match inserted {
            Ok(done) => Ok(UserId(done.last_insert_rowid())),
            Err(sqlx::Error::Database(error)) if error.is_unique_violation() => {
                Err(StoreError::NameTaken(name.clone()))
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn users(&self) -> Result<Vec<UserSummary>, StoreError> {
        let rows: Vec<(i64, String)> = sqlx::query_as("SELECT id, name FROM users ORDER BY name")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(|(id, name)| UserSummary {
                id: UserId(id),
                name,
            })
            .collect())
    }

    pub async fn load(&self, id: UserId) -> Result<Option<Workspace>, StoreError> {
        let state: Option<String> = sqlx::query_scalar("SELECT state FROM users WHERE id = ?")
            .bind(id.0)
            .fetch_optional(&self.pool)
            .await?;
        Ok(state.as_deref().map(serde_json::from_str).transpose()?)
    }

    pub async fn save(&self, id: UserId, workspace: &Workspace) -> Result<(), StoreError> {
        sqlx::query("UPDATE users SET state = ? WHERE id = ?")
            .bind(serde_json::to_string(workspace)?)
            .bind(id.0)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn custom_skills(&self) -> Result<Vec<Skill>, StoreError> {
        let rows: Vec<(i64, String, Option<i64>)> =
            sqlx::query_as("SELECT id, name, parent_id FROM custom_skills ORDER BY id")
                .fetch_all(&self.pool)
                .await?;
        rows.into_iter()
            .map(|(id, name, parent)| {
                Ok(Skill {
                    id: skill_id(id)?,
                    name,
                    parent: parent.map(skill_id).transpose()?,
                })
            })
            .collect()
    }

    pub async fn add_custom_skill(&self, skill: &Skill) -> Result<(), StoreError> {
        sqlx::query("INSERT INTO custom_skills (id, name, parent_id) VALUES (?, ?, ?)")
            .bind(i64::from(skill.id.get()))
            .bind(&skill.name)
            .bind(skill.parent.map(|parent| i64::from(parent.get())))
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn workspace_round_trips_through_the_database() {
        let store = Store::in_memory().await.expect("opens");
        let workspace = Workspace::new("ada");

        let id = store.create_user(&workspace).await.expect("creates");

        assert_eq!(store.load(id).await.expect("loads"), Some(workspace));
        assert_eq!(store.users().await.expect("lists").len(), 1);
    }

    #[tokio::test]
    async fn user_names_are_unique() {
        let store = Store::in_memory().await.expect("opens");
        store
            .create_user(&Workspace::new("ada"))
            .await
            .expect("creates");

        let second = store.create_user(&Workspace::new("ada")).await;

        assert!(matches!(second, Err(StoreError::NameTaken(name)) if name == "ada"));
    }

    #[tokio::test]
    async fn custom_skills_are_stored_with_their_parent() {
        let store = Store::in_memory().await.expect("opens");
        let rust = Skill {
            id: SkillId::new(100_000),
            name: "Rust".to_owned(),
            parent: None,
        };
        let axum = Skill {
            id: SkillId::new(100_001),
            name: "axum".to_owned(),
            parent: Some(rust.id),
        };

        store.add_custom_skill(&rust).await.expect("adds");
        store.add_custom_skill(&axum).await.expect("adds");

        assert_eq!(store.custom_skills().await.expect("lists"), [rust, axum]);
    }
}
