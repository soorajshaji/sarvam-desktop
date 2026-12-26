//! Files changed by `write_file` and `edit_file`, and undoing them.
//!
//! Before a file is replaced or edited, its old content is copied to the
//! chat's scratch folder (`.backups/`). Undo restores the copies, or deletes
//! files the reply created. If a file changed again after Sarvam wrote it,
//! undo reports that instead of overwriting the newer content (unless forced).
//!
//! Files changed by commands (`run_command`) are not tracked.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};
use serde::Serialize;

use crate::storage::repo::now_ms;
use crate::storage::{Db, DbError};

/// FNV-1a, enough to notice that a file changed.
pub fn fingerprint(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}-{}", bytes.len())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub id: String,
    /// The user message the reply answers.
    pub user_message_id: String,
    pub path: String,
    /// `created` or `modified`.
    pub action: String,
    pub undone: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoResult {
    /// Files put back (or removed, if the reply created them).
    pub restored: Vec<String>,
    /// Files changed again since; nothing was undone when this is not empty.
    pub conflicts: Vec<String>,
}

/// Where one reply's changes are recorded.
#[derive(Clone)]
pub struct ChangeLog {
    pub db: Db,
    pub thread_id: String,
    pub user_message_id: String,
    pub backups: PathBuf,
}

/// Taken before a write: what to record afterwards.
pub struct Before {
    action: &'static str,
    backup: Option<PathBuf>,
    id: String,
}

impl ChangeLog {
    /// Back up `path` if it exists. Call before writing.
    pub fn before(&self, path: &Path) -> std::io::Result<Before> {
        let id = uuid::Uuid::new_v4().to_string();
        if path.is_file() {
            std::fs::create_dir_all(&self.backups)?;
            let backup = self.backups.join(&id);
            std::fs::copy(path, &backup)?;
            Ok(Before { action: "modified", backup: Some(backup), id })
        } else {
            Ok(Before { action: "created", backup: None, id })
        }
    }

    /// Record the change after a successful write.
    pub async fn record(&self, path: &Path, before: Before, written: &[u8]) -> Result<(), DbError> {
        let (thread, user) = (self.thread_id.clone(), self.user_message_id.clone());
        let path = path.display().to_string();
        let hash = fingerprint(written);
        self.db
            .call(move |c| {
                c.execute(
                    "INSERT INTO file_changes (id, thread_id, user_message_id, path, action, backup, after_hash, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        before.id,
                        thread,
                        user,
                        path,
                        before.action,
                        before.backup.map(|b| b.display().to_string()),
                        hash,
                        now_ms()
                    ],
                )?;
                Ok(())
            })
            .await
    }
}

pub fn list(conn: &Connection, thread_id: &str) -> Result<Vec<FileChange>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT id, user_message_id, path, action, undone, created_at FROM file_changes
         WHERE thread_id = ?1 ORDER BY created_at, rowid",
    )?;
    let rows = stmt
        .query_map([thread_id], |r| {
            Ok(FileChange {
                id: r.get(0)?,
                user_message_id: r.get(1)?,
                path: r.get(2)?,
                action: r.get(3)?,
                undone: r.get(4)?,
                created_at: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

struct Pending {
    id: String,
    path: PathBuf,
    action: String,
    backup: Option<PathBuf>,
    after_hash: String,
}

/// Undo one reply's changes, newest first. With `force`, files changed
/// again since are overwritten too.
pub fn undo(conn: &mut Connection, thread_id: &str, user_message_id: &str, force: bool) -> Result<UndoResult, DbError> {
    let pending: Vec<Pending> = {
        let mut stmt = conn.prepare(
            "SELECT id, path, action, backup, after_hash FROM file_changes
             WHERE thread_id = ?1 AND user_message_id = ?2 AND undone = 0 ORDER BY created_at DESC, rowid DESC",
        )?;
        let rows = stmt
            .query_map(params![thread_id, user_message_id], |r| {
                Ok(Pending {
                    id: r.get(0)?,
                    path: PathBuf::from(r.get::<_, String>(1)?),
                    action: r.get(2)?,
                    backup: r.get::<_, Option<String>>(3)?.map(PathBuf::from),
                    after_hash: r.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    if pending.is_empty() {
        return Ok(UndoResult { restored: Vec::new(), conflicts: Vec::new() });
    }

    // Each change's "after" must match the file as it will be when its turn
    // comes: the newest against the disk, older ones against the newer
    // change's backup of the same file.
    if !force {
        let mut expected: std::collections::HashMap<PathBuf, Option<String>> = Default::default();
        let mut conflicts = Vec::new();
        for p in &pending {
            let current = match expected.get(&p.path) {
                Some(v) => v.clone(),
                None => std::fs::read(&p.path).ok().map(|b| fingerprint(&b)),
            };
            if current.as_deref().is_some_and(|h| h != p.after_hash) {
                conflicts.push(p.path.display().to_string());
            }
            let restored = p.backup.as_ref().and_then(|b| std::fs::read(b).ok()).map(|b| fingerprint(&b));
            expected.insert(p.path.clone(), restored);
        }
        if !conflicts.is_empty() {
            conflicts.dedup();
            return Ok(UndoResult { restored: Vec::new(), conflicts });
        }
    }

    let mut restored = Vec::new();
    for p in &pending {
        let shown = p.path.display().to_string();
        match (p.action.as_str(), &p.backup) {
            ("modified", Some(b)) => {
                std::fs::copy(b, &p.path)?;
            }
            _ => {
                if p.path.is_file() {
                    std::fs::remove_file(&p.path)?;
                }
            }
        }
        conn.execute("UPDATE file_changes SET undone = 1 WHERE id = ?1", [&p.id])?;
        if !restored.contains(&shown) {
            restored.push(shown);
        }
    }
    Ok(UndoResult { restored, conflicts: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::repo;

    async fn setup() -> (tempfile::TempDir, ChangeLog) {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open_in_memory().unwrap();
        let t = db.with(|c| repo::create_thread(c, "T", "m", None)).unwrap();
        let log = ChangeLog { db, thread_id: t.id, user_message_id: "u1".into(), backups: dir.path().join(".backups") };
        (dir, log)
    }

    async fn write(log: &ChangeLog, path: &Path, text: &str) {
        let b = log.before(path).unwrap();
        std::fs::write(path, text).unwrap();
        log.record(path, b, text.as_bytes()).await.unwrap();
    }

    #[tokio::test]
    async fn undo_restores_edits_and_removes_created_files() {
        let (dir, log) = setup().await;
        let existing = dir.path().join("report.txt");
        std::fs::write(&existing, "v1").unwrap();
        let created = dir.path().join("new.py");
        write(&log, &existing, "v2").await;
        write(&log, &existing, "v3").await;
        write(&log, &created, "print(1)").await;

        let changes = log.db.with(|c| list(c, &log.thread_id)).unwrap();
        assert_eq!(changes.iter().map(|c| c.action.as_str()).collect::<Vec<_>>(), vec!["modified", "modified", "created"]);

        let r = log.db.with(|c| undo(c, &log.thread_id, "u1", false)).unwrap();
        assert!(r.conflicts.is_empty());
        assert_eq!(std::fs::read_to_string(&existing).unwrap(), "v1");
        assert!(!created.exists());
        assert_eq!(r.restored.len(), 2);
        assert!(log.db.with(|c| list(c, &log.thread_id)).unwrap().iter().all(|c| c.undone));
        // Undoing again does nothing.
        assert!(log.db.with(|c| undo(c, &log.thread_id, "u1", false)).unwrap().restored.is_empty());
    }

    #[tokio::test]
    async fn files_changed_since_are_not_overwritten_unless_forced() {
        let (dir, log) = setup().await;
        let f = dir.path().join("notes.txt");
        std::fs::write(&f, "mine").unwrap();
        write(&log, &f, "sarvam").await;
        std::fs::write(&f, "edited by hand later").unwrap();

        let r = log.db.with(|c| undo(c, &log.thread_id, "u1", false)).unwrap();
        assert_eq!(r.conflicts, vec![f.display().to_string()]);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "edited by hand later");

        let r = log.db.with(|c| undo(c, &log.thread_id, "u1", true)).unwrap();
        assert!(r.conflicts.is_empty());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "mine");
    }

    #[test]
    fn fingerprint_changes_with_content() {
        assert_ne!(fingerprint(b"a"), fingerprint(b"b"));
        assert_eq!(fingerprint(b"same"), fingerprint(b"same"));
    }
}
