//! Thread and message queries, plus rebuilding API history from stored rows.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, Row};
use sarvam_sdk::{Message, ToolCall};
use serde::{Deserialize, Serialize};

use super::sqlite::DbError;

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Thread title: first 60 characters of the prompt on one line.
pub fn title_from_prompt(prompt: &str) -> String {
    let one_line = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    let title: String = one_line.chars().take(60).collect();
    if title.is_empty() {
        "New chat".into()
    } else if one_line.chars().count() > 60 {
        format!("{}…", title.trim_end())
    } else {
        title
    }
}

// ---------------------------------------------------------------------------
// Rows
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadRow {
    pub id: String,
    pub title: String,
    pub model: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub project_id: Option<String>,
}

/// A group of chats with its own instructions, default model and connectors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRow {
    pub id: String,
    pub name: String,
    pub instructions: String,
    pub default_model: Option<String>,
    /// MCP server names this project may use. `None` means every connected server.
    pub connectors: Option<Vec<String>>,
    /// Default folder for commands in this project's chats.
    pub folder: Option<String>,
    /// Run every command and file change without asking.
    pub auto_run_commands: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Editable project fields.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPatch {
    pub name: String,
    pub instructions: String,
    pub default_model: Option<String>,
    pub connectors: Option<Vec<String>>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub auto_run_commands: bool,
}

pub const MAX_PROJECT_NAME: usize = 80;
pub const MAX_PROJECT_INSTRUCTIONS: usize = 8_000;

/// A file the user dropped into a message. The extracted text goes to the
/// model with the message but is never sent to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub name: String,
    /// `text`, `pdf`, `document`, `spreadsheet` or `presentation`.
    pub kind: String,
    /// File size in bytes.
    pub size: u64,
    /// Characters of extracted text (after truncation).
    pub chars: usize,
    pub truncated: bool,
    /// Where the file was dropped from, so scripts can open the original.
    pub path: Option<String>,
    #[serde(skip)]
    pub text: String,
}

/// On-disk form of an attachment, text included.
#[derive(Serialize, Deserialize)]
struct StoredAttachment {
    id: String,
    name: String,
    kind: String,
    size: u64,
    chars: usize,
    truncated: bool,
    #[serde(default)]
    path: Option<String>,
    text: String,
}

impl From<&Attachment> for StoredAttachment {
    fn from(a: &Attachment) -> Self {
        StoredAttachment {
            id: a.id.clone(),
            name: a.name.clone(),
            kind: a.kind.clone(),
            size: a.size,
            chars: a.chars,
            truncated: a.truncated,
            path: a.path.clone(),
            text: a.text.clone(),
        }
    }
}

impl From<StoredAttachment> for Attachment {
    fn from(a: StoredAttachment) -> Self {
        Attachment {
            id: a.id,
            name: a.name,
            kind: a.kind,
            size: a.size,
            chars: a.chars,
            truncated: a.truncated,
            path: a.path,
            text: a.text,
        }
    }
}

fn attachments_to_json(a: &[Attachment]) -> Result<Option<String>, DbError> {
    if a.is_empty() {
        return Ok(None);
    }
    let stored: Vec<StoredAttachment> = a.iter().map(StoredAttachment::from).collect();
    serde_json::to_string(&stored)
        .map(Some)
        .map_err(|e| DbError::Sqlite(rusqlite::Error::ToSqlConversionFailure(Box::new(e))))
}

fn attachments_from_json(j: Option<String>) -> Vec<Attachment> {
    j.and_then(|j| serde_json::from_str::<Vec<StoredAttachment>>(&j).ok())
        .map(|v| v.into_iter().map(Attachment::from).collect())
        .unwrap_or_default()
}

/// User message text as sent to the model: attached files first, then the prompt.
pub fn user_content_with_attachments(prompt: &str, attachments: &[Attachment]) -> String {
    if attachments.is_empty() {
        return prompt.to_string();
    }
    let mut out = String::from("The user attached these files.\n\n");
    for a in attachments {
        let name = a.name.replace('"', "'");
        let path = a.path.as_deref().map(|p| format!(" path=\"{}\"", p.replace('"', "'"))).unwrap_or_default();
        out.push_str(&format!("<file name=\"{name}\"{path}>\n{}\n", a.text.trim_end()));
        if a.truncated {
            out.push_str("[File truncated: only the first part is included.]\n");
        }
        out.push_str("</file>\n\n");
    }
    out.push_str(prompt);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageStatus {
    Complete,
    Cancelled,
    Error,
}

impl MessageStatus {
    fn as_str(self) -> &'static str {
        match self {
            MessageStatus::Complete => "complete",
            MessageStatus::Cancelled => "cancelled",
            MessageStatus::Error => "error",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "cancelled" => MessageStatus::Cancelled,
            "error" => MessageStatus::Error,
            _ => MessageStatus::Complete,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageRow {
    pub id: String,
    pub thread_id: String,
    pub seq: i64,
    pub role: String,
    pub content: Option<String>,
    pub reasoning: Option<String>,
    pub tool_calls: Option<Vec<ToolCall>>,
    pub tool_call_id: Option<String>,
    pub status: MessageStatus,
    pub created_at: i64,
    /// Files attached to a user message (metadata only on the wire).
    pub attachments: Vec<Attachment>,
}

/// A message to insert.
#[derive(Debug, Clone, PartialEq)]
pub struct NewMessage {
    pub message: Message,
    pub status: MessageStatus,
    pub attachments: Vec<Attachment>,
}

impl NewMessage {
    pub fn complete(message: Message) -> Self {
        NewMessage { message, status: MessageStatus::Complete, attachments: Vec::new() }
    }

    pub fn with_status(message: Message, status: MessageStatus) -> Self {
        NewMessage { message, status, attachments: Vec::new() }
    }
}

const THREAD_COLS: &str = "id, title, model, created_at, updated_at, project_id";

fn thread_from_row(r: &Row<'_>) -> rusqlite::Result<ThreadRow> {
    Ok(ThreadRow {
        id: r.get(0)?,
        title: r.get(1)?,
        model: r.get(2)?,
        created_at: r.get(3)?,
        updated_at: r.get(4)?,
        project_id: r.get(5)?,
    })
}

const MESSAGE_COLS: &str =
    "id, thread_id, seq, role, content, reasoning, tool_calls_json, tool_call_id, status, created_at, attachments_json";

fn message_from_row(r: &Row<'_>) -> rusqlite::Result<MessageRow> {
    let tool_calls_json: Option<String> = r.get(6)?;
    let status: String = r.get(8)?;
    Ok(MessageRow {
        id: r.get(0)?,
        thread_id: r.get(1)?,
        seq: r.get(2)?,
        role: r.get(3)?,
        content: r.get(4)?,
        reasoning: r.get(5)?,
        tool_calls: tool_calls_json.and_then(|j| serde_json::from_str(&j).ok()),
        tool_call_id: r.get(7)?,
        status: MessageStatus::parse(&status),
        created_at: r.get(9)?,
        attachments: attachments_from_json(r.get(10)?),
    })
}

// ---------------------------------------------------------------------------
// Threads
// ---------------------------------------------------------------------------

pub fn create_thread(conn: &Connection, title: &str, model: &str, project_id: Option<&str>) -> Result<ThreadRow, DbError> {
    if let Some(p) = project_id {
        if get_project(conn, p)?.is_none() {
            return Err(DbError::NotFound(format!("project {p} not found")));
        }
    }
    let now = now_ms();
    let t = ThreadRow {
        id: new_id(),
        title: title.to_string(),
        model: model.to_string(),
        created_at: now,
        updated_at: now,
        project_id: project_id.map(str::to_string),
    };
    conn.execute(
        "INSERT INTO threads (id, title, model, created_at, updated_at, project_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![t.id, t.title, t.model, t.created_at, t.updated_at, t.project_id],
    )?;
    Ok(t)
}

pub fn get_thread(conn: &Connection, id: &str) -> Result<Option<ThreadRow>, DbError> {
    Ok(conn
        .query_row(&format!("SELECT {THREAD_COLS} FROM threads WHERE id = ?1"), [id], thread_from_row)
        .optional()?)
}

pub fn list_threads(conn: &Connection) -> Result<Vec<ThreadRow>, DbError> {
    let mut stmt = conn.prepare(&format!("SELECT {THREAD_COLS} FROM threads ORDER BY updated_at DESC, rowid DESC"))?;
    let rows = stmt.query_map([], thread_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Move a thread into a project, or out of any project with `None`.
pub fn set_thread_project(conn: &Connection, id: &str, project_id: Option<&str>) -> Result<(), DbError> {
    if let Some(p) = project_id {
        if get_project(conn, p)?.is_none() {
            return Err(DbError::NotFound(format!("project {p} not found")));
        }
    }
    let n = conn.execute("UPDATE threads SET project_id = ?2 WHERE id = ?1", params![id, project_id])?;
    if n == 0 {
        return Err(DbError::NotFound(format!("thread {id} not found")));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Projects
// ---------------------------------------------------------------------------

const PROJECT_COLS: &str =
    "id, name, instructions, default_model, connectors_json, created_at, updated_at, folder, auto_run_commands";

fn project_from_row(r: &Row<'_>) -> rusqlite::Result<ProjectRow> {
    let connectors: Option<String> = r.get(4)?;
    Ok(ProjectRow {
        id: r.get(0)?,
        name: r.get(1)?,
        instructions: r.get(2)?,
        default_model: r.get(3)?,
        connectors: connectors.and_then(|j| serde_json::from_str(&j).ok()),
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
        folder: r.get(7)?,
        auto_run_commands: r.get(8)?,
    })
}

fn clean_patch(p: ProjectPatch) -> Result<ProjectPatch, DbError> {
    let name: String = p.name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_PROJECT_NAME).collect();
    if name.is_empty() {
        return Err(DbError::Invalid("Project name is empty".into()));
    }
    let instructions = p.instructions.chars().take(MAX_PROJECT_INSTRUCTIONS).collect::<String>().trim().to_string();
    let default_model = p.default_model.map(|m| m.trim().to_string()).filter(|m| !m.is_empty());
    let connectors = p.connectors.map(|mut c| {
        c.retain(|s| !s.trim().is_empty());
        c.sort();
        c.dedup();
        c
    });
    let folder = p.folder.map(|f| f.trim().trim_matches('"').to_string()).filter(|f| !f.is_empty());
    if let Some(f) = &folder {
        let path = std::path::Path::new(f);
        if !path.is_absolute() {
            return Err(DbError::Invalid("Use a full folder path, for example C:\\Users\\you\\Documents\\thesis".into()));
        }
        if !path.is_dir() {
            return Err(DbError::Invalid(format!("The folder {f} does not exist")));
        }
    }
    Ok(ProjectPatch { name, instructions, default_model, connectors, folder, auto_run_commands: p.auto_run_commands })
}

fn connectors_json(c: &Option<Vec<String>>) -> Option<String> {
    c.as_ref().and_then(|c| serde_json::to_string(c).ok())
}

pub fn create_project(conn: &Connection, patch: ProjectPatch) -> Result<ProjectRow, DbError> {
    let p = clean_patch(patch)?;
    let now = now_ms();
    let row = ProjectRow {
        id: new_id(),
        name: p.name,
        instructions: p.instructions,
        default_model: p.default_model,
        connectors: p.connectors,
        folder: p.folder,
        auto_run_commands: p.auto_run_commands,
        created_at: now,
        updated_at: now,
    };
    conn.execute(
        &format!("INSERT INTO projects ({PROJECT_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"),
        params![
            row.id,
            row.name,
            row.instructions,
            row.default_model,
            connectors_json(&row.connectors),
            now,
            now,
            row.folder,
            row.auto_run_commands
        ],
    )?;
    Ok(row)
}

pub fn get_project(conn: &Connection, id: &str) -> Result<Option<ProjectRow>, DbError> {
    Ok(conn
        .query_row(&format!("SELECT {PROJECT_COLS} FROM projects WHERE id = ?1"), [id], project_from_row)
        .optional()?)
}

pub fn list_projects(conn: &Connection) -> Result<Vec<ProjectRow>, DbError> {
    let mut stmt = conn.prepare(&format!("SELECT {PROJECT_COLS} FROM projects ORDER BY name COLLATE NOCASE, created_at"))?;
    let rows = stmt.query_map([], project_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn update_project(conn: &Connection, id: &str, patch: ProjectPatch) -> Result<ProjectRow, DbError> {
    let p = clean_patch(patch)?;
    let n = conn.execute(
        "UPDATE projects SET name = ?2, instructions = ?3, default_model = ?4, connectors_json = ?5, updated_at = ?6,
             folder = ?7, auto_run_commands = ?8
         WHERE id = ?1",
        params![
            id,
            p.name,
            p.instructions,
            p.default_model,
            connectors_json(&p.connectors),
            now_ms(),
            p.folder,
            p.auto_run_commands
        ],
    )?;
    if n == 0 {
        return Err(DbError::NotFound(format!("project {id} not found")));
    }
    Ok(get_project(conn, id)?.expect("just updated"))
}

/// Compare folders the way the OS does: case-insensitive on Windows, and
/// ignoring a trailing separator.
pub fn same_folder(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let s = s.trim().trim_end_matches(['\\', '/']).replace('\\', "/");
        if cfg!(windows) || cfg!(target_os = "macos") {
            s.to_lowercase()
        } else {
            s
        }
    };
    norm(a) == norm(b)
}

/// The project for `folder`, or a new one named after the folder.
pub fn project_for_folder(conn: &Connection, folder: &std::path::Path) -> Result<ProjectRow, DbError> {
    let f = folder.display().to_string();
    if let Some(p) = list_projects(conn)?.into_iter().find(|p| p.folder.as_deref().is_some_and(|x| same_folder(x, &f))) {
        return Ok(p);
    }
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| f.clone());
    create_project(
        conn,
        ProjectPatch {
            name,
            instructions: String::new(),
            default_model: None,
            connectors: None,
            folder: Some(f),
            auto_run_commands: false,
        },
    )
}

/// Delete a project. Its chats are kept and move out of the project.
pub fn delete_project(conn: &Connection, id: &str) -> Result<bool, DbError> {
    Ok(conn.execute("DELETE FROM projects WHERE id = ?1", [id])? > 0)
}

pub fn rename_thread(conn: &Connection, id: &str, title: &str) -> Result<(), DbError> {
    let title = title.trim();
    let title = if title.is_empty() { "Untitled" } else { title };
    let n = conn.execute("UPDATE threads SET title = ?2, updated_at = ?3 WHERE id = ?1", params![id, title, now_ms()])?;
    if n == 0 {
        return Err(DbError::NotFound(format!("thread {id} not found")));
    }
    Ok(())
}

/// Record activity (and the model last used) on a thread.
pub fn touch_thread(conn: &Connection, id: &str, model: &str) -> Result<(), DbError> {
    conn.execute("UPDATE threads SET model = ?2, updated_at = ?3 WHERE id = ?1", params![id, model, now_ms()])?;
    Ok(())
}

/// Delete a thread and (via cascade) its messages. Returns false if missing.
pub fn delete_thread(conn: &Connection, id: &str) -> Result<bool, DbError> {
    Ok(conn.execute("DELETE FROM threads WHERE id = ?1", [id])? > 0)
}

// ---------------------------------------------------------------------------
// Messages
// ---------------------------------------------------------------------------

/// Append messages in order, atomically. Returns the stored rows.
pub fn append_messages(conn: &mut Connection, thread_id: &str, msgs: &[NewMessage]) -> Result<Vec<MessageRow>, DbError> {
    let tx = conn.transaction()?;
    let mut seq: i64 =
        tx.query_row("SELECT COALESCE(MAX(seq), 0) FROM messages WHERE thread_id = ?1", [thread_id], |r| r.get(0))?;
    let mut out = Vec::with_capacity(msgs.len());
    for m in msgs {
        seq += 1;
        let row = to_row(thread_id, seq, m);
        let tool_calls_json = row.tool_calls.as_ref().map(serde_json::to_string).transpose().map_err(|e| {
            DbError::Sqlite(rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
        })?;
        let attachments_json = attachments_to_json(&row.attachments)?;
        tx.execute(
            &format!("INSERT INTO messages ({MESSAGE_COLS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"),
            params![
                row.id,
                row.thread_id,
                row.seq,
                row.role,
                row.content,
                row.reasoning,
                tool_calls_json,
                row.tool_call_id,
                row.status.as_str(),
                row.created_at,
                attachments_json
            ],
        )?;
        out.push(row);
    }
    tx.execute("UPDATE threads SET updated_at = ?2 WHERE id = ?1", params![thread_id, now_ms()])?;
    tx.commit()?;
    Ok(out)
}

fn to_row(thread_id: &str, seq: i64, m: &NewMessage) -> MessageRow {
    let (content, reasoning, tool_calls, tool_call_id) = match &m.message {
        Message::System { content } | Message::Developer { content } => (Some(content.clone()), None, None, None),
        Message::User { content } => (Some(content.text()), None, None, None),
        Message::Assistant { content, reasoning_content, tool_calls } => {
            (content.clone(), reasoning_content.clone(), tool_calls.clone().filter(|c| !c.is_empty()), None)
        }
        Message::Tool { tool_call_id, content } => (Some(content.clone()), None, None, Some(tool_call_id.clone())),
    };
    MessageRow {
        id: new_id(),
        thread_id: thread_id.to_string(),
        seq,
        role: m.message.role().to_string(),
        content,
        reasoning,
        tool_calls,
        tool_call_id,
        status: m.status,
        created_at: now_ms(),
        attachments: m.attachments.clone(),
    }
}

pub fn get_messages(conn: &Connection, thread_id: &str) -> Result<Vec<MessageRow>, DbError> {
    let mut stmt = conn.prepare(&format!("SELECT {MESSAGE_COLS} FROM messages WHERE thread_id = ?1 ORDER BY seq"))?;
    let rows = stmt.query_map([thread_id], message_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// For editing a sent message: delete that user message and everything
/// after it. Returns the deleted message's attachments so the edited
/// message keeps them.
pub fn truncate_for_edit(conn: &mut Connection, thread_id: &str, message_id: &str) -> Result<Vec<Attachment>, DbError> {
    let tx = conn.transaction()?;
    let found: Option<(i64, String, Option<String>)> = tx
        .query_row(
            "SELECT seq, role, attachments_json FROM messages WHERE id = ?1 AND thread_id = ?2",
            params![message_id, thread_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((seq, role, attachments)) = found else {
        return Err(DbError::NotFound("That message no longer exists".into()));
    };
    if role != "user" {
        return Err(DbError::Invalid("Only your own messages can be edited".into()));
    }
    tx.execute("DELETE FROM messages WHERE thread_id = ?1 AND seq >= ?2", params![thread_id, seq])?;
    tx.commit()?;
    Ok(attachments_from_json(attachments))
}

/// For regenerating the last reply: delete everything after the last user
/// message. Fails if the thread has no user message.
pub fn truncate_for_regenerate(conn: &mut Connection, thread_id: &str) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    let seq: Option<i64> =
        tx.query_row("SELECT MAX(seq) FROM messages WHERE thread_id = ?1 AND role = 'user'", [thread_id], |r| r.get(0))?;
    let Some(seq) = seq else {
        return Err(DbError::Invalid("There is no message to answer again".into()));
    };
    tx.execute("DELETE FROM messages WHERE thread_id = ?1 AND seq > ?2", params![thread_id, seq])?;
    tx.commit()?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

/// Start and end of a highlighted match inside `SearchHit::snippet`.
pub const MARK_START: char = '\u{1}';
pub const MARK_END: char = '\u{2}';

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub thread_id: String,
    pub title: String,
    pub project_id: Option<String>,
    pub updated_at: i64,
    /// Best-matching message, if the match was in a message.
    pub message_id: Option<String>,
    /// Text around the match, with matches wrapped in U+0001 / U+0002.
    pub snippet: Option<String>,
}

/// FTS5 query from user text: every word must match, the last one as a prefix.
/// Words are quoted so FTS syntax characters are taken literally.
pub fn fts_query(text: &str) -> Option<String> {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| w.replace('"', ""))
        // Words of only punctuation produce no tokens and would break the query.
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .map(|w| format!("\"{w}\""))
        .collect();
    if words.is_empty() {
        return None;
    }
    Some(format!("{}*", words.join(" ")))
}

fn like_pattern(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    format!("%{escaped}%")
}

/// Chats whose title or messages match `text`, one hit per chat.
/// Title matches come first, then message matches by relevance.
pub fn search(conn: &Connection, text: &str, limit: usize) -> Result<Vec<SearchHit>, DbError> {
    let text = text.trim();
    let Some(q) = fts_query(text) else { return Ok(Vec::new()) };
    let mut hits: Vec<SearchHit> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut by_title = conn.prepare(&format!(
        "SELECT {THREAD_COLS} FROM threads WHERE title LIKE ?1 ESCAPE '\\' ORDER BY updated_at DESC LIMIT ?2"
    ))?;
    for t in by_title.query_map(params![like_pattern(text), limit as i64], thread_from_row)? {
        let t = t?;
        seen.insert(t.id.clone());
        hits.push(SearchHit {
            thread_id: t.id,
            title: t.title,
            project_id: t.project_id,
            updated_at: t.updated_at,
            message_id: None,
            snippet: None,
        });
    }

    let mut by_text = conn.prepare(
        "SELECT t.id, t.title, t.project_id, t.updated_at, m.id,
                snippet(messages_fts, 0, char(1), char(2), '…', 16)
         FROM messages_fts
         JOIN messages m ON m.rowid = messages_fts.rowid
         JOIN threads t ON t.id = m.thread_id
         WHERE messages_fts MATCH ?1
         ORDER BY rank
         LIMIT 300",
    )?;
    let rows = by_text.query_map([q], |r| {
        Ok(SearchHit {
            thread_id: r.get(0)?,
            title: r.get(1)?,
            project_id: r.get(2)?,
            updated_at: r.get(3)?,
            message_id: Some(r.get(4)?),
            snippet: Some(r.get(5)?),
        })
    })?;
    for h in rows {
        let h = h?;
        if seen.contains(&h.thread_id) {
            // A title hit with no snippet yet: show the best message too.
            if let Some(t) = hits.iter_mut().find(|x| x.thread_id == h.thread_id && x.snippet.is_none()) {
                t.message_id = h.message_id;
                t.snippet = h.snippet;
            }
            continue;
        }
        if hits.len() >= limit {
            break;
        }
        seen.insert(h.thread_id.clone());
        hits.push(h);
    }
    hits.truncate(limit);
    Ok(hits)
}

// ---------------------------------------------------------------------------
// History rebuild
// ---------------------------------------------------------------------------

/// Longest tool result kept from earlier turns.
const OLD_RESULT_CHARS: usize = 2_000;

/// First and last part of an old tool result.
fn shorten_old_result(s: &str) -> String {
    let n = s.chars().count();
    if n <= OLD_RESULT_CHARS {
        return s.to_string();
    }
    let head: String = s.chars().take(OLD_RESULT_CHARS * 3 / 4).collect();
    let tail: String = s.chars().skip(n - OLD_RESULT_CHARS / 4).collect();
    format!("{head}\n[… {} characters from an earlier step not repeated …]\n{tail}", n - OLD_RESULT_CHARS)
}

/// Rebuild the message list to send to the API from stored rows:
/// - reasoning is never sent;
/// - `error` rows are skipped (failed turns);
/// - `cancelled` partial text is kept as plain assistant content;
/// - assistant `tool_calls` without a matching `tool` row are dropped, and
///   `tool` rows without a matching call are dropped, so the API never sees
///   a dangling call;
/// - empty assistant messages are dropped;
/// - tool results from before the last user message are shortened.
pub fn history_for_api(rows: &[MessageRow]) -> Vec<Message> {
    let usable: Vec<&MessageRow> = rows.iter().filter(|r| r.status != MessageStatus::Error).collect();
    let last_user = usable.iter().rposition(|r| r.role == "user");
    let mut out = Vec::with_capacity(usable.len());
    let mut i = 0;
    while i < usable.len() {
        let r = usable[i];
        match r.role.as_str() {
            "system" => out.push(Message::system(r.content.clone().unwrap_or_default())),
            "developer" => out.push(Message::Developer { content: r.content.clone().unwrap_or_default() }),
            "user" => out.push(Message::user(user_content_with_attachments(
                r.content.as_deref().unwrap_or_default(),
                &r.attachments,
            ))),
            "assistant" => {
                // Tool results that directly follow this assistant message.
                let mut j = i + 1;
                let mut results: Vec<&MessageRow> = Vec::new();
                while j < usable.len() && usable[j].role == "tool" {
                    results.push(usable[j]);
                    j += 1;
                }
                let calls: Vec<ToolCall> = r.tool_calls.clone().unwrap_or_default();
                let answered: HashSet<&str> = results.iter().filter_map(|t| t.tool_call_id.as_deref()).collect();
                let kept: Vec<ToolCall> = calls.into_iter().filter(|c| answered.contains(c.id.as_str())).collect();
                let kept_ids: HashSet<String> = kept.iter().map(|c| c.id.clone()).collect();
                let content = r.content.clone().filter(|c| !c.trim().is_empty());
                if content.is_some() || !kept.is_empty() {
                    out.push(Message::Assistant {
                        content,
                        reasoning_content: None,
                        tool_calls: (!kept.is_empty()).then_some(kept),
                    });
                    // Results from earlier turns are shortened; the model has already used them.
                    let old = last_user.is_some_and(|u| j <= u);
                    let mut seen = HashSet::new();
                    for t in results {
                        if let Some(id) = t.tool_call_id.as_deref() {
                            if kept_ids.contains(id) && seen.insert(id) {
                                let content = t.content.clone().unwrap_or_default();
                                out.push(Message::tool(id, if old { shorten_old_result(&content) } else { content }));
                            }
                        }
                    }
                }
                i = j;
                continue;
            }
            // Orphan tool row (no assistant directly before it): drop.
            _ => {}
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::sqlite::Db;

    fn assistant_call(ids: &[&str]) -> Message {
        Message::Assistant {
            content: None,
            reasoning_content: Some("thinking".into()),
            tool_calls: Some(ids.iter().map(|id| ToolCall::new(*id, "echo", "{}")).collect()),
        }
    }

    #[test]
    fn title_rules() {
        assert_eq!(title_from_prompt("  hello\n world "), "hello world");
        let long = "क".repeat(80);
        let t = title_from_prompt(&long);
        assert_eq!(t.chars().count(), 61);
        assert!(t.ends_with('…'));
        assert_eq!(title_from_prompt("   "), "New chat");
    }

    #[test]
    fn thread_crud_and_ordering() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let a = create_thread(c, "A", "sarvam-105b", None)?;
            std::thread::sleep(std::time::Duration::from_millis(5));
            let b = create_thread(c, "B", "gemma4", None)?;
            let ids: Vec<_> = list_threads(c)?.into_iter().map(|t| t.id).collect();
            assert_eq!(ids, vec![b.id.clone(), a.id.clone()]);

            std::thread::sleep(std::time::Duration::from_millis(5));
            append_messages(c, &a.id, &[NewMessage::complete(Message::user("hi"))])?;
            assert_eq!(list_threads(c)?[0].id, a.id, "activity moves thread to the top");

            rename_thread(c, &a.id, "  Renamed ")?;
            assert_eq!(get_thread(c, &a.id)?.unwrap().title, "Renamed");
            assert!(matches!(rename_thread(c, "nope", "x"), Err(DbError::NotFound(_))));

            touch_thread(c, &a.id, "glm5.3")?;
            assert_eq!(get_thread(c, &a.id)?.unwrap().model, "glm5.3");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn messages_roundtrip_with_seq_and_tool_calls() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let t = create_thread(c, "T", "m", None)?;
            append_messages(c, &t.id, &[NewMessage::complete(Message::user("use tool echo"))])?;
            append_messages(
                c,
                &t.id,
                &[
                    NewMessage::complete(assistant_call(&["c1"])),
                    NewMessage::complete(Message::tool("c1", "ok")),
                    NewMessage::with_status(Message::assistant("partial"), MessageStatus::Cancelled),
                ],
            )?;
            let rows = get_messages(c, &t.id)?;
            assert_eq!(rows.iter().map(|r| r.seq).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
            assert_eq!(rows[1].tool_calls.as_ref().unwrap()[0].id, "c1");
            assert_eq!(rows[1].reasoning.as_deref(), Some("thinking"));
            assert_eq!(rows[2].tool_call_id.as_deref(), Some("c1"));
            assert_eq!(rows[3].status, MessageStatus::Cancelled);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn delete_cascades_to_messages() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let t = create_thread(c, "T", "m", None)?;
            append_messages(c, &t.id, &[NewMessage::complete(Message::user("a")), NewMessage::complete(Message::assistant("b"))])?;
            assert!(delete_thread(c, &t.id)?);
            let n: i64 = c.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))?;
            assert_eq!(n, 0);
            assert!(!delete_thread(c, &t.id)?);
            // Inserting into a deleted thread fails (foreign key).
            assert!(append_messages(c, &t.id, &[NewMessage::complete(Message::user("x"))]).is_err());
            Ok(())
        })
        .unwrap();
    }

    fn rows_for(msgs: Vec<NewMessage>) -> Vec<MessageRow> {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let t = create_thread(c, "T", "m", None)?;
            append_messages(c, &t.id, &msgs)?;
            get_messages(c, &t.id)
        })
        .unwrap()
    }

    #[test]
    fn history_after_tool_round_trip_keeps_matching_ids_and_drops_reasoning() {
        let rows = rows_for(vec![
            NewMessage::complete(Message::user("q")),
            NewMessage::complete(assistant_call(&["c1", "c2"])),
            NewMessage::complete(Message::tool("c1", "r1")),
            NewMessage::complete(Message::tool("c2", "r2")),
            NewMessage::complete(Message::Assistant {
                content: Some("answer".into()),
                reasoning_content: Some("secret".into()),
                tool_calls: None,
            }),
        ]);
        let h = history_for_api(&rows);
        assert_eq!(h.len(), 5);
        let Message::Assistant { tool_calls: Some(calls), reasoning_content: None, .. } = &h[1] else { panic!("{h:?}") };
        let ids: Vec<_> = calls.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["c1", "c2"]);
        assert_eq!(h[2], Message::tool("c1", "r1"));
        assert_eq!(h[3], Message::tool("c2", "r2"));
        assert!(matches!(&h[4], Message::Assistant { reasoning_content: None, content: Some(c), .. } if c == "answer"));
    }

    #[test]
    fn cancelled_run_never_produces_dangling_tool_calls() {
        let rows = rows_for(vec![
            NewMessage::complete(Message::user("q")),
            // c2 never got a result (e.g. app crashed mid-run).
            NewMessage::complete(assistant_call(&["c1", "c2"])),
            NewMessage::complete(Message::tool("c1", "r1")),
            // Orphan tool result after a plain assistant message.
            NewMessage::with_status(Message::assistant("partial"), MessageStatus::Cancelled),
            NewMessage::complete(Message::tool("zzz", "orphan")),
            // A call with no results at all, and no content: dropped entirely.
            NewMessage::with_status(assistant_call(&["c3"]), MessageStatus::Cancelled),
            // A failed turn: skipped.
            NewMessage::with_status(Message::assistant("boom"), MessageStatus::Error),
            NewMessage::complete(Message::user("again")),
        ]);
        let h = history_for_api(&rows);
        let roles: Vec<_> = h.iter().map(|m| m.role()).collect();
        assert_eq!(roles, vec!["user", "assistant", "tool", "assistant", "user"], "{h:#?}");
        let Message::Assistant { tool_calls: Some(calls), .. } = &h[1] else { panic!() };
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "c1");
        assert_eq!(h[3], Message::assistant("partial"));

        // Every call has exactly one result, and every result has a call.
        let mut open: HashSet<String> = HashSet::new();
        for m in &h {
            match m {
                Message::Assistant { tool_calls: Some(c), .. } => {
                    assert!(open.is_empty());
                    open = c.iter().map(|c| c.id.clone()).collect();
                }
                Message::Tool { tool_call_id, .. } => assert!(open.remove(tool_call_id)),
                _ => assert!(open.is_empty()),
            }
        }
    }

    fn patch(name: &str) -> ProjectPatch {
        ProjectPatch { name: name.into(), instructions: String::new(), default_model: None, connectors: None, folder: None, auto_run_commands: false }
    }

    #[test]
    fn opening_a_folder_twice_gives_the_same_project() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("SarvamProject");
        std::fs::create_dir_all(&folder).unwrap();
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let a = project_for_folder(c, &folder)?;
            assert_eq!(a.name, "SarvamProject");
            assert_eq!(a.folder.as_deref(), Some(folder.display().to_string().as_str()));
            let with_slash = std::path::PathBuf::from(format!("{}{}", folder.display(), std::path::MAIN_SEPARATOR));
            assert_eq!(project_for_folder(c, &with_slash)?.id, a.id);
            assert_eq!(list_projects(c)?.len(), 1);
            Ok(())
        })
        .unwrap();
        assert!(same_folder("C:\\Code\\App\\", "C:/Code/App") || !cfg!(windows));
    }

    #[test]
    fn projects_crud_and_deleting_keeps_chats() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            assert!(matches!(create_project(c, patch("   ")), Err(DbError::Invalid(_))));
            let p = create_project(c, patch("  Thesis   work "))?;
            assert_eq!(p.name, "Thesis work");
            let p = update_project(
                c,
                &p.id,
                ProjectPatch {
                    name: "Thesis".into(),
                    instructions: " Cite sources. ".into(),
                    default_model: Some(" gemma4 ".into()),
                    connectors: Some(vec!["b".into(), "a".into(), "a".into(), " ".into()]),
                    folder: None,
                    auto_run_commands: true,
                },
            )?;
            assert_eq!(p.instructions, "Cite sources.");
            assert_eq!(p.default_model.as_deref(), Some("gemma4"));
            assert_eq!(p.connectors, Some(vec!["a".to_string(), "b".to_string()]));
            assert!(p.auto_run_commands);
            let bad = ProjectPatch { folder: Some("relative/dir".into()), ..patch("X") };
            assert!(matches!(create_project(c, bad), Err(DbError::Invalid(_))));
            let dir = std::env::temp_dir().display().to_string();
            assert_eq!(create_project(c, ProjectPatch { folder: Some(dir.clone()), ..patch("Y") })?.folder, Some(dir));
            assert_eq!(list_projects(c)?.iter().filter(|x| x.id == p.id).count(), 1);
            assert_eq!(get_project(c, &p.id)?, Some(p.clone()));

            let t = create_thread(c, "T", "m", Some(&p.id))?;
            assert_eq!(get_thread(c, &t.id)?.unwrap().project_id.as_deref(), Some(p.id.as_str()));
            assert!(matches!(create_thread(c, "T", "m", Some("nope")), Err(DbError::NotFound(_))));
            set_thread_project(c, &t.id, None)?;
            assert_eq!(get_thread(c, &t.id)?.unwrap().project_id, None);
            set_thread_project(c, &t.id, Some(&p.id))?;

            assert!(delete_project(c, &p.id)?);
            let t = get_thread(c, &t.id)?.expect("chat survives its project");
            assert_eq!(t.project_id, None);
            Ok(())
        })
        .unwrap();
    }

    fn attachment(name: &str, text: &str) -> Attachment {
        Attachment {
            id: "a1".into(),
            name: name.into(),
            kind: "text".into(),
            size: text.len() as u64,
            chars: text.chars().count(),
            truncated: false,
            path: None,
            text: text.into(),
        }
    }

    #[test]
    fn attachments_are_stored_sent_to_the_model_and_hidden_from_the_ui() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let t = create_thread(c, "T", "m", None)?;
            let mut m = NewMessage::complete(Message::user("summarise this"));
            m.attachments = vec![attachment("notes.txt", "secret plan")];
            append_messages(c, &t.id, &[m])?;
            let rows = get_messages(c, &t.id)?;
            assert_eq!(rows[0].attachments[0].text, "secret plan");
            let wire = serde_json::to_value(&rows[0]).unwrap();
            assert_eq!(wire["attachments"][0]["name"], "notes.txt");
            assert!(wire["attachments"][0].get("text").is_none());
            assert_eq!(wire["content"], "summarise this");

            let h = history_for_api(&rows);
            let Message::User { content } = &h[0] else { panic!() };
            let sent = content.text();
            assert!(sent.contains("<file name=\"notes.txt\">\nsecret plan\n</file>"));
            assert!(sent.ends_with("summarise this"));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn edit_and_regenerate_truncate_the_right_rows() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let t = create_thread(c, "T", "m", None)?;
            let mut first = NewMessage::complete(Message::user("q1"));
            first.attachments = vec![attachment("a.txt", "x")];
            append_messages(
                c,
                &t.id,
                &[
                    first,
                    NewMessage::complete(Message::assistant("a1")),
                    NewMessage::complete(Message::user("q2")),
                    NewMessage::complete(assistant_call(&["c1"])),
                    NewMessage::complete(Message::tool("c1", "r")),
                    NewMessage::complete(Message::assistant("a2")),
                ],
            )?;
            truncate_for_regenerate(c, &t.id)?;
            let contents: Vec<_> = get_messages(c, &t.id)?.into_iter().map(|r| r.content).collect();
            assert_eq!(contents, vec![Some("q1".into()), Some("a1".into()), Some("q2".into())]);

            let rows = get_messages(c, &t.id)?;
            assert!(matches!(truncate_for_edit(c, &t.id, &rows[1].id), Err(DbError::Invalid(_))));
            let kept = truncate_for_edit(c, &t.id, &rows[0].id)?;
            assert_eq!(kept[0].name, "a.txt");
            assert!(get_messages(c, &t.id)?.is_empty());
            assert!(matches!(truncate_for_regenerate(c, &t.id), Err(DbError::Invalid(_))));
            assert!(matches!(truncate_for_edit(c, &t.id, "gone"), Err(DbError::NotFound(_))));
            // seq restarts cleanly after truncation.
            append_messages(c, &t.id, &[NewMessage::complete(Message::user("q1 edited"))])?;
            assert_eq!(get_messages(c, &t.id)?[0].seq, 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn fts_query_quotes_words_and_prefixes_the_last() {
        assert_eq!(fts_query("  "), None);
        assert_eq!(fts_query("rust async").as_deref(), Some("\"rust\" \"async\"*"));
        assert_eq!(fts_query("a\"b OR c*").as_deref(), Some("\"ab\" \"OR\" \"c*\"*"));
    }

    #[test]
    fn search_finds_titles_and_messages_including_hindi_and_skips_tool_output() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let a = create_thread(c, "Monsoon planning", "m", None)?;
            append_messages(c, &a.id, &[NewMessage::complete(Message::user("When does it rain in Kerala?"))])?;
            let b = create_thread(c, "Other", "m", None)?;
            append_messages(
                c,
                &b.id,
                &[
                    NewMessage::complete(Message::user("मानसून कब आता है?")),
                    NewMessage::complete(Message::assistant("The monsoon reaches Kerala in June.")),
                    NewMessage::complete(Message::tool("x", "kerala tool output only")),
                ],
            )?;
            let d = create_thread(c, "Tools", "m", None)?;
            append_messages(c, &d.id, &[NewMessage::complete(Message::tool("y", "kerala"))])?;

            let hits = search(c, "monsoon", 10)?;
            assert_eq!(hits[0].thread_id, a.id, "title match first");
            assert_eq!(hits[1].thread_id, b.id);
            let snip = hits[1].snippet.as_deref().unwrap();
            assert!(snip.contains("\u{1}monsoon\u{2}"), "{snip}");

            let ids: Vec<_> = search(c, "kera", 10)?.into_iter().map(|h| h.thread_id).collect();
            assert!(ids.contains(&a.id) && ids.contains(&b.id));
            assert!(!ids.contains(&d.id), "tool output is not searchable");

            let hindi = search(c, "मानसून", 10)?;
            assert_eq!(hindi.len(), 1);
            assert_eq!(hindi[0].thread_id, b.id);

            // FTS syntax in user text is harmless.
            assert!(search(c, "\"unbalanced OR (", 10).is_ok());

            // Deleting a thread removes its messages from the index.
            delete_thread(c, &b.id)?;
            assert!(search(c, "मानसून", 10)?.is_empty());
            Ok(())
        })
        .unwrap();
    }
}
