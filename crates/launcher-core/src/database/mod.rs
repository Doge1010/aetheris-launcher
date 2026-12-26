use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;

use crate::error::{LauncherError, Result};

const MIGRATIONS: &[(i64, &str, &str)] = &[
    (
        1,
        "initial_schema",
        r#"
    CREATE TABLE IF NOT EXISTS settings (
        key TEXT PRIMARY KEY NOT NULL,
        value_json TEXT NOT NULL,
        updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
    );

    CREATE TABLE IF NOT EXISTS accounts (
        id TEXT PRIMARY KEY NOT NULL,
        username TEXT NOT NULL,
        mc_uuid TEXT NOT NULL,
        account_type TEXT NOT NULL CHECK (account_type IN ('microsoft', 'offline')),
        is_active INTEGER NOT NULL DEFAULT 0,
        created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        last_used_at TEXT
    );

    CREATE TABLE IF NOT EXISTS instances (
        id TEXT PRIMARY KEY NOT NULL,
        name TEXT NOT NULL,
        description TEXT NOT NULL DEFAULT '',
        icon TEXT,
        mc_version TEXT NOT NULL,
        mod_loader TEXT NOT NULL CHECK (mod_loader IN ('vanilla', 'fabric', 'forge', 'neoforge', 'quilt')),
        loader_version TEXT,
        game_dir TEXT NOT NULL,
        java_path TEXT,
        min_memory_mb INTEGER,
        max_memory_mb INTEGER,
        jvm_args TEXT,
        custom_width INTEGER,
        custom_height INTEGER,
        created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        last_played_at TEXT,
        total_playtime_secs INTEGER NOT NULL DEFAULT 0
    );

    CREATE TABLE IF NOT EXISTS servers (
        id TEXT PRIMARY KEY NOT NULL,
        name TEXT NOT NULL,
        address TEXT NOT NULL,
        description TEXT NOT NULL DEFAULT '',
        icon TEXT,
        instance_id TEXT REFERENCES instances(id) ON DELETE SET NULL,
        last_played_at TEXT
    );
    "#,
    ),
    (
        2,
        "instance_modpack_tracking",
        r#"
    ALTER TABLE instances ADD COLUMN modpack_source TEXT;
    ALTER TABLE instances ADD COLUMN modpack_project_id TEXT;
    ALTER TABLE instances ADD COLUMN modpack_version_id TEXT;
    ALTER TABLE instances ADD COLUMN modpack_version_number TEXT;
    "#,
    ),
    (
        3,
        "installed_content_tracking",
        r#"
    CREATE TABLE IF NOT EXISTS installed_content (
        instance_id TEXT NOT NULL REFERENCES instances(id) ON DELETE CASCADE,
        content_type TEXT NOT NULL,
        world TEXT NOT NULL DEFAULT '',
        project_source TEXT NOT NULL,
        project_id TEXT NOT NULL,
        version_id TEXT NOT NULL,
        file_name TEXT NOT NULL,
        installed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
        PRIMARY KEY (instance_id, content_type, world, project_source, project_id)
    );
    "#,
    ),
];

/// Thread-safe asynchronous wrapper around SQLite using WAL mode.
#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    /// Opens or creates the SQLite database at `path` and runs pending migrations.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let conn = tokio::task::spawn_blocking(move || -> Result<Connection> {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let conn = Connection::open(&path)?;
            conn.pragma_update(None, "journal_mode", "WAL")?;
            conn.pragma_update(None, "foreign_keys", "ON")?;
            conn.busy_timeout(std::time::Duration::from_secs(5))?;
            run_migrations(&conn)?;
            Ok(conn)
        })
        .await??;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Executes a blocking database closure on Tokio's blocking thread pool.
    pub async fn with_conn<F, T>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Connection) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let guard = conn
                .lock()
                .map_err(|_| LauncherError::Validation("Database mutex poisoned".to_string()))?;
            f(&guard)
        })
        .await?
    }

    /// Returns the highest applied migration version.
    pub async fn schema_version(&self) -> Result<i64> {
        self.with_conn(|conn| {
            let version: i64 = conn.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )?;
            Ok(version)
        })
        .await
    }
}

fn run_migrations(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY NOT NULL,
            name TEXT NOT NULL,
            applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
        );
        "#,
    )?;

    let current_version: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;

    for &(version, name, sql) in MIGRATIONS {
        if version > current_version {
            let tx = conn.unchecked_transaction()?;
            tx.execute_batch(sql)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, name) VALUES (?1, ?2)",
                rusqlite::params![version, name],
            )?;
            tx.commit()?;
            tracing::info!(version, name, "Applied SQLite migration");
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn opens_and_applies_initial_migration() {
        let tmp = tempdir().unwrap();
        let db_path = tmp.path().join("launcher.db");
        let db = Database::open(&db_path).await.unwrap();

        assert_eq!(db.schema_version().await.unwrap(), 3);

        // Re-opening is idempotent
        let db2 = Database::open(&db_path).await.unwrap();
        assert_eq!(db2.schema_version().await.unwrap(), 3);
    }
}
