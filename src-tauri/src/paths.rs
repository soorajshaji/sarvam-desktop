//! Where Sarvam Desktop keeps its files: `~/.sarvam/` (override with
//! `SARVAM_HOME`), the way Claude Code uses `~/.claude/`.

use std::path::{Path, PathBuf};

pub const HOME_ENV: &str = "SARVAM_HOME";

#[derive(Debug, Clone)]
pub struct SarvamPaths {
    root: PathBuf,
}

impl SarvamPaths {
    /// `$SARVAM_HOME`, else `<home>/.sarvam`.
    pub fn resolve(home: &Path) -> Self {
        let root = std::env::var_os(HOME_ENV)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".sarvam"));
        SarvamPaths { root }
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        SarvamPaths { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn db(&self) -> PathBuf {
        self.root.join("sarvam.db")
    }
    pub fn mcp_config(&self) -> PathBuf {
        self.root.join("mcp.json")
    }
    pub fn settings(&self) -> PathBuf {
        self.root.join("settings.json")
    }
    pub fn skills(&self) -> PathBuf {
        self.root.join("skills")
    }
    pub fn plugins(&self) -> PathBuf {
        self.root.join("plugins")
    }
    pub fn exports(&self) -> PathBuf {
        self.root.join("exports")
    }
    /// Scratch folders for commands, one per chat.
    pub fn work(&self) -> PathBuf {
        self.root.join("work")
    }

    /// Create the folder layout.
    pub fn ensure(&self) -> std::io::Result<()> {
        for d in [self.root.clone(), self.skills(), self.plugins(), self.exports()] {
            std::fs::create_dir_all(d)?;
        }
        Ok(())
    }
}
