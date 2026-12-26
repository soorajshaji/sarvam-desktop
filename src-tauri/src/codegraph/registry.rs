//! `<drive>:\.sarvam\codegraph\registry.json`: every indexed project on
//! that drive, so the folder explains itself and versions can be compared.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub project_path: String,
    /// Folder name under `codegraph/` holding this project's index.
    pub slot: String,
    /// `indexing`, `ready` or `error`.
    pub status: String,
    #[serde(default)]
    pub last_indexed_at: Option<i64>,
    /// codegraph version that built the index.
    #[serde(default)]
    pub codegraph_version: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Registry {
    #[serde(default)]
    pub projects: Vec<Entry>,
}

impl Registry {
    /// Missing or unreadable files give an empty registry.
    pub fn load(path: &Path) -> Registry {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
    }

    pub fn get(&self, slot: &str) -> Option<&Entry> {
        self.projects.iter().find(|e| e.slot == slot)
    }

    pub fn upsert(&mut self, entry: Entry) {
        match self.projects.iter_mut().find(|e| e.slot == entry.slot) {
            Some(e) => *e = entry,
            None => self.projects.push(entry),
        }
    }

    /// Write atomically (temp file, then rename).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)? + "\n";
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(slot: &str, status: &str) -> Entry {
        Entry {
            project_path: format!("E:\\{slot}"),
            slot: slot.into(),
            status: status.into(),
            last_indexed_at: Some(1),
            codegraph_version: Some("1.6.7".into()),
            error: None,
        }
    }

    #[test]
    fn roundtrip_upsert_and_corrupt_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("registry.json");
        assert_eq!(Registry::load(&p), Registry::default());
        let mut r = Registry::default();
        r.upsert(entry("a-1", "indexing"));
        r.upsert(entry("b-2", "ready"));
        r.upsert(entry("a-1", "ready"));
        r.save(&p).unwrap();
        let back = Registry::load(&p);
        assert_eq!(back.projects.len(), 2);
        assert_eq!(back.get("a-1").unwrap().status, "ready");
        assert!(std::fs::read_to_string(&p).unwrap().contains("\"projectPath\""));
        std::fs::write(&p, "{ broken").unwrap();
        assert_eq!(Registry::load(&p), Registry::default());
    }
}
