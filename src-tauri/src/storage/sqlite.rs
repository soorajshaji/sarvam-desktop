//! SQLite connection, pragmas and migrations.
//!
//! SQLite allows one writer at a time, so a single `Mutex<Connection>` is
//! used instead of a pool. Every call runs on the blocking thread pool.

use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use rusqlite_migration::{Migrations, M};

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("migration error: {0}")]
    Migration(#[from] rusqlite_migration::Error),
    #[error("database task failed: {0}")]
    Join(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

impl From<DbError> for crate::error::CmdError {
    fn from(e: DbError) -> Self {
        match e {
            DbError::NotFound(m) => crate::error::CmdError::new("notFound", m),
            DbError::Invalid(m) => crate::error::CmdError::invalid(m),
            other => crate::error::CmdError::new("storage", other.to_string()),
        }
    }
}

const MIGRATION_1: &str = r#"
CREATE TABLE threads (
    id          TEXT PRIMARY KEY NOT NULL,
    title       TEXT NOT NULL,
    model       TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE INDEX idx_threads_updated ON threads(updated_at DESC);

CREATE TABLE messages (
    id              TEXT PRIMARY KEY NOT NULL,
    thread_id       TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
    seq             INTEGER NOT NULL,
    role            TEXT NOT NULL CHECK (role IN ('system','developer','user','assistant','tool')),
    content         TEXT,
    reasoning       TEXT,
    tool_calls_json TEXT,
    tool_call_id    TEXT,
    status          TEXT NOT NULL DEFAULT 'complete' CHECK (status IN ('complete','cancelled','error')),
    created_at      INTEGER NOT NULL,
    UNIQUE (thread_id, seq)
);
CREATE INDEX idx_messages_thread ON messages(thread_id, seq);
"#;

/// Projects, file attachments on messages, and full-text search over
/// user and assistant text.
///
/// The FTS index uses `messages` as external content. Marks (`M*`) count as
/// token characters so Devanagari and other Indic words are not split at
/// vowel signs.
const MIGRATION_2: &str = r#"
CREATE TABLE projects (
    id               TEXT PRIMARY KEY NOT NULL,
    name             TEXT NOT NULL,
    instructions     TEXT NOT NULL DEFAULT '',
    default_model    TEXT,
    connectors_json  TEXT,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL
);

ALTER TABLE threads ADD COLUMN project_id TEXT REFERENCES projects(id) ON DELETE SET NULL;
CREATE INDEX idx_threads_project ON threads(project_id);

ALTER TABLE messages ADD COLUMN attachments_json TEXT;

CREATE VIRTUAL TABLE messages_fts USING fts5(
    content,
    content = 'messages',
    content_rowid = 'rowid',
    tokenize = "unicode61 remove_diacritics 2 categories 'L* N* Co M*'"
);

CREATE TRIGGER messages_fts_ai AFTER INSERT ON messages
WHEN new.role IN ('user', 'assistant') AND new.content IS NOT NULL BEGIN
    INSERT INTO messages_fts(rowid, content) VALUES (new.rowid, new.content);
END;

CREATE TRIGGER messages_fts_ad AFTER DELETE ON messages
WHEN old.role IN ('user', 'assistant') AND old.content IS NOT NULL BEGIN
    INSERT INTO messages_fts(messages_fts, rowid, content) VALUES ('delete', old.rowid, old.content);
END;

CREATE TRIGGER messages_fts_au AFTER UPDATE OF content ON messages BEGIN
    INSERT INTO messages_fts(messages_fts, rowid, content)
        SELECT 'delete', old.rowid, old.content
        WHERE old.role IN ('user', 'assistant') AND old.content IS NOT NULL;
    INSERT INTO messages_fts(rowid, content)
        SELECT new.rowid, new.content
        WHERE new.role IN ('user', 'assistant') AND new.content IS NOT NULL;
END;

INSERT INTO messages_fts(rowid, content)
    SELECT rowid, content FROM messages WHERE role IN ('user', 'assistant') AND content IS NOT NULL;
"#;

/// Project working folder and "run commands without asking".
const MIGRATION_3: &str = r#"
ALTER TABLE projects ADD COLUMN folder TEXT;
ALTER TABLE projects ADD COLUMN auto_run_commands INTEGER NOT NULL DEFAULT 0;
"#;

/// Files changed by write_file / edit_file, with backups for undo. A reply
/// is identified by the user message it answers.
const MIGRATION_4: &str = r#"
CREATE TABLE file_changes (
    id               TEXT PRIMARY KEY NOT NULL,
    thread_id        TEXT NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
    user_message_id  TEXT NOT NULL,
    path             TEXT NOT NULL,
    action           TEXT NOT NULL CHECK (action IN ('created', 'modified')),
    backup           TEXT,
    after_hash       TEXT NOT NULL,
    undone           INTEGER NOT NULL DEFAULT 0,
    created_at       INTEGER NOT NULL
);
CREATE INDEX idx_file_changes_thread ON file_changes(thread_id, created_at);
"#;

pub fn migrations() -> Migrations<'static> {
    Migrations::new(vec![M::up(MIGRATION_1), M::up(MIGRATION_2), M::up(MIGRATION_3), M::up(MIGRATION_4)])
}

/// Handle to the app database. Cheap to clone.
#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Db, DbError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Db, DbError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Db, DbError> {
        // journal_mode returns a row, so it must be queried, not executed.
        let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000;")?;
        migrations().to_latest(&mut conn)?;
        Ok(Db { conn: Arc::new(Mutex::new(conn)) })
    }

    /// Run `f` with the connection on the blocking pool.
    pub async fn call<F, T>(&self, f: F) -> Result<T, DbError>
    where
        F: FnOnce(&mut Connection) -> Result<T, DbError> + Send + 'static,
        T: Send + 'static,
    {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let mut guard = conn.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut guard)
        })
        .await
        .map_err(|e| DbError::Join(e.to_string()))?
    }

    /// Synchronous access (tests and setup only).
    pub fn with<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T, DbError>) -> Result<T, DbError> {
        let mut guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut guard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_valid() {
        migrations().validate().unwrap();
    }

    #[test]
    fn migrates_from_empty_database_and_enables_foreign_keys() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            assert_eq!(version, 4);
            let fk: i64 = c.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
            assert_eq!(fk, 1);
            let tables: Vec<String> = c
                .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'messages_fts_%' ORDER BY name")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            assert_eq!(tables, vec!["file_changes", "messages", "messages_fts", "projects", "threads"]);
            Ok(())
        })
        .unwrap();
    }

    /// A database created by version 1 keeps its chats and gets them indexed.
    #[test]
    fn upgrades_v1_database_and_indexes_existing_messages() {
        let mut conn = Connection::open_in_memory().unwrap();
        Migrations::new(vec![M::up(MIGRATION_1)]).to_latest(&mut conn).unwrap();
        conn.execute_batch(
            "INSERT INTO threads VALUES ('t', 'Old', 'm', 1, 1);
             INSERT INTO messages (id, thread_id, seq, role, content, created_at) VALUES ('a', 't', 1, 'user', 'monsoon rainfall', 1);
             INSERT INTO messages (id, thread_id, seq, role, content, created_at) VALUES ('b', 't', 2, 'tool', 'monsoon tool output', 1);",
        )
        .unwrap();
        let db = Db::init(conn).unwrap();
        db.with(|c| {
            let hits: i64 = c.query_row("SELECT COUNT(*) FROM messages_fts WHERE messages_fts MATCH 'monsoon'", [], |r| r.get(0))?;
            assert_eq!(hits, 1, "tool rows are not indexed");
            let project: Option<String> = c.query_row("SELECT project_id FROM threads WHERE id = 't'", [], |r| r.get(0))?;
            assert_eq!(project, None);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn file_database_uses_wal_and_reopens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("sarvam.db");
        {
            let db = Db::open(&path).unwrap();
            db.with(|c| {
                let mode: String = c.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
                assert_eq!(mode.to_lowercase(), "wal");
                Ok(())
            })
            .unwrap();
        }
        // Re-opening an already migrated file is a no-op.
        Db::open(&path).unwrap();
    }
}
