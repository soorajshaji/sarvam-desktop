//! User settings in `~/.sarvam/settings.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub full_name: String,
    /// What Sarvam should call the user.
    pub nickname: String,
    /// Sent with every conversation.
    pub instructions: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Appearance {
    /// `system` | `dark` | `light`
    pub theme: String,
    /// `small` | `default` | `large`
    pub font_size: String,
    /// `sans` | `serif` (reply text)
    pub chat_font: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance { theme: "system".into(), font_size: "default".into(), chat_font: "sans".into() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Defaults {
    pub model: Option<String>,
    /// `default` | `off` | an effort level
    pub reasoning: String,
}

impl Default for Defaults {
    fn default() -> Self {
        Defaults { model: None, reasoning: "default".into() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub profile: Profile,
    pub appearance: Appearance,
    pub defaults: Defaults,
    /// Skill ids the user turned off.
    pub disabled_skills: Vec<String>,
    /// Plugin MCP server keys the user turned on (they start off).
    pub enabled_plugin_servers: Vec<String>,
    /// Auto-approved tools for plugin MCP servers, by server key.
    pub plugin_auto_approve: BTreeMap<String, Vec<String>>,
    /// Turn off desktop notifications (they are on by default).
    pub mute_notifications: bool,
    /// Run commands sandboxed: read anywhere, write only to the scratch folder.
    pub sandbox_commands: bool,
}

pub struct SettingsStore {
    path: PathBuf,
    value: RwLock<AppSettings>,
}

impl SettingsStore {
    /// Load, falling back to defaults when the file is missing or invalid.
    pub fn load(path: &Path) -> Self {
        let value = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default();
        SettingsStore { path: path.to_path_buf(), value: RwLock::new(value) }
    }

    pub fn get(&self) -> AppSettings {
        self.value.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Validate, write atomically, then swap in.
    pub fn set(&self, mut s: AppSettings) -> Result<AppSettings, String> {
        normalize(&mut s);
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let tmp = self.path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())? + "\n";
        std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())?;
        *self.value.write().unwrap_or_else(|p| p.into_inner()) = s.clone();
        Ok(s)
    }

    pub fn update(&self, f: impl FnOnce(&mut AppSettings)) -> Result<AppSettings, String> {
        let mut s = self.get();
        f(&mut s);
        self.set(s)
    }
}

const MAX_NAME: usize = 100;
const MAX_INSTRUCTIONS: usize = 8_000;

fn clip(s: &str, n: usize) -> String {
    s.trim().chars().take(n).collect()
}

fn normalize(s: &mut AppSettings) {
    s.profile.full_name = clip(&s.profile.full_name, MAX_NAME);
    s.profile.nickname = clip(&s.profile.nickname, MAX_NAME);
    s.profile.instructions = s.profile.instructions.chars().take(MAX_INSTRUCTIONS).collect::<String>().trim().to_string();
    if !["system", "dark", "light"].contains(&s.appearance.theme.as_str()) {
        s.appearance.theme = "system".into();
    }
    if !["small", "default", "large"].contains(&s.appearance.font_size.as_str()) {
        s.appearance.font_size = "default".into();
    }
    if !["sans", "serif"].contains(&s.appearance.chat_font.as_str()) {
        s.appearance.chat_font = "sans".into();
    }
    if s.defaults.reasoning.parse::<sarvam_sdk::ReasoningSetting>().is_err() {
        s.defaults.reasoning = "default".into();
    }
    s.defaults.model = s.defaults.model.take().map(|m| m.trim().to_string()).filter(|m| !m.is_empty());
    s.disabled_skills.sort();
    s.disabled_skills.dedup();
    s.enabled_plugin_servers.sort();
    s.enabled_plugin_servers.dedup();
}

/// A chat's project, as it appears in the system prompt.
pub struct ProjectContext<'a> {
    pub name: &'a str,
    pub instructions: &'a str,
}

/// Reply style for every chat: short, no fluff, no thinking out loud.
pub const STYLE: &str = "Reply style: terse. Keep all technical substance; cut the fluff. Drop filler, pleasantries, \
     hedging and restating the question. Short sentences or fragments are fine. Answer only what was asked; explain \
     how or why only when asked. Never think out loud, draft or second-guess in the reply (no \"Actually\", \"No, \
     wait\"): decide first, then give only the final answer. No summary of what you just did. Code: write only what the task \
     needs, the way a lazy senior developer would. Reuse what already exists (the language, the platform, the project's \
     own code) before adding code or libraries; no needless abstractions, comments or features. Never cut validation, \
     error handling, security or accessibility to make code shorter. User instructions below override this.";

/// System prompt from the profile, the chat's project, and the skills catalogue.
pub fn system_prompt(profile: &Profile, project: Option<ProjectContext<'_>>, skills: &[(String, String)]) -> Option<String> {
    let mut parts = vec![STYLE.to_string()];
    let call = if profile.nickname.is_empty() { &profile.full_name } else { &profile.nickname };
    if !call.is_empty() {
        let mut p = format!("The user's preferred name is {call}.");
        if !profile.full_name.is_empty() && profile.full_name != *call {
            p.push_str(&format!(" Their full name is {}.", profile.full_name));
        }
        parts.push(p);
    }
    if !profile.instructions.is_empty() {
        parts.push(format!("The user's instructions for every conversation:\n{}", profile.instructions));
    }
    if let Some(p) = project.filter(|p| !p.instructions.trim().is_empty()) {
        parts.push(format!(
            "This conversation belongs to the user's project \"{}\". Project instructions:\n{}",
            p.name,
            p.instructions.trim()
        ));
    }
    if !skills.is_empty() {
        let list = skills.iter().map(|(n, d)| format!("- {n}: {d}")).collect::<Vec<_>>().join("\n");
        parts.push(format!(
            "You have skills: packaged instructions for specific tasks. When a request matches a skill's \
             description, call `load_skill` with its name before answering and follow what it says. \
             Use `read_skill_file` for files a skill refers to.\n\nAvailable skills:\n{list}"
        ));
    }
    Some(parts.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_invalid_file_gives_defaults_and_set_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.json");
        std::fs::write(&p, "{ nope").unwrap();
        let s = SettingsStore::load(&p);
        assert_eq!(s.get(), AppSettings::default());
        let saved = s
            .update(|v| {
                v.profile.nickname = "  Sooraj ".into();
                v.appearance.theme = "neon".into();
                v.defaults.reasoning = "ultra".into();
                v.defaults.model = Some(" ".into());
            })
            .unwrap();
        assert_eq!(saved.profile.nickname, "Sooraj");
        assert_eq!(saved.appearance.theme, "system");
        assert_eq!(saved.defaults.reasoning, "default");
        assert_eq!(saved.defaults.model, None);
        assert_eq!(SettingsStore::load(&p).get(), saved);
        // Unknown and missing fields are tolerated.
        std::fs::write(&p, r#"{"profile":{"nickname":"A"},"future":1}"#).unwrap();
        assert_eq!(SettingsStore::load(&p).get().profile.nickname, "A");
    }

    #[test]
    fn system_prompt_parts() {
        assert_eq!(system_prompt(&Profile::default(), None, &[]).as_deref(), Some(STYLE));
        assert_eq!(system_prompt(&Profile::default(), Some(ProjectContext { name: "X", instructions: "  " }), &[]).as_deref(), Some(STYLE));
        let only_project = system_prompt(&Profile::default(), Some(ProjectContext { name: "Thesis", instructions: "Cite sources." }), &[]).unwrap();
        assert!(only_project.contains("project \"Thesis\""));
        assert!(only_project.contains("Cite sources."));
        let p = Profile { full_name: "Sooraj K".into(), nickname: "Sooraj".into(), instructions: "Be brief.".into() };
        let s = system_prompt(&p, None, &[("pdf".into(), "Work with PDFs".into())]).unwrap();
        assert!(s.contains("preferred name is Sooraj. Their full name is Sooraj K."));
        assert!(s.contains("Be brief."));
        assert!(s.contains("- pdf: Work with PDFs"));
        assert!(s.contains("load_skill"));
    }
}
