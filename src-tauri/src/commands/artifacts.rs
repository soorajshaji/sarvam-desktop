//! Register an artifact document for preview.

use tauri::State;

use crate::artifacts::ArtifactStore;
use crate::error::{CmdError, CmdResult};

/// Store `html` and return its id, served at `artifact://localhost/<id>`
/// (`http://artifact.localhost/<id>` on Windows).
#[tauri::command]
pub fn create_artifact(store: State<'_, ArtifactStore>, html: String) -> CmdResult<String> {
    store.put(html).map_err(CmdError::invalid)
}
