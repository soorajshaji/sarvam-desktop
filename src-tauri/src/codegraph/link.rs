//! `<project>\.codegraph` as a link to the project's slot, so codegraph
//! (which only writes inside the project) stores its index on the drive's
//! `.sarvam` folder. Windows uses a directory junction: no admin rights needed.

use std::path::{Path, PathBuf};

use super::paths::canonical_key;

/// codegraph's data folder name inside a project.
pub const LINK_NAME: &str = ".codegraph";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkError {
    /// A real folder (not a link) is already there. Never deleted.
    ExistingFolder(PathBuf),
    Io(String),
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LinkError::ExistingFolder(p) => write!(
                f,
                "an existing .codegraph folder was found at {}. Move or delete it so Sarvam can link the code graph",
                p.display()
            ),
            LinkError::Io(e) => f.write_str(e),
        }
    }
}

pub fn link_path(project: &Path) -> PathBuf {
    project.join(LINK_NAME)
}

/// Where the link points, if `path` is a link.
pub fn target(path: &Path) -> Option<PathBuf> {
    let m = std::fs::symlink_metadata(path).ok()?;
    if m.file_type().is_symlink() {
        std::fs::read_link(path).ok()
    } else {
        None
    }
}

/// Whether `<project>\.codegraph` already points at `slot`.
pub fn is_linked(project: &Path, slot: &Path) -> bool {
    target(&link_path(project)).is_some_and(|t| canonical_key(&t) == canonical_key(slot))
}

/// Make `<project>\.codegraph` point at `slot`: create it, keep it, or
/// re-point a link that goes elsewhere. A real folder is an error.
pub fn ensure(project: &Path, slot: &Path) -> Result<(), LinkError> {
    let link = link_path(project);
    match std::fs::symlink_metadata(&link) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(LinkError::Io(format!("can't inspect {}: {e}", link.display()))),
        Ok(m) if m.file_type().is_symlink() => {
            if is_linked(project, slot) {
                return Ok(());
            }
            remove_link(&link).map_err(|e| LinkError::Io(format!("can't replace the link {}: {e}", link.display())))?;
        }
        Ok(_) => return Err(LinkError::ExistingFolder(link)),
    }
    create(&link, slot)?;
    if is_linked(project, slot) {
        Ok(())
    } else {
        Err(LinkError::Io(format!("created {} but it does not point to {}", link.display(), slot.display())))
    }
}

/// Remove the link only (never the slot it points to).
pub fn remove_link(link: &Path) -> std::io::Result<()> {
    // A junction is removed like an empty folder; its target is untouched.
    #[cfg(windows)]
    {
        std::fs::remove_dir(link)
    }
    #[cfg(not(windows))]
    {
        std::fs::remove_file(link)
    }
}

#[cfg(windows)]
fn create(link: &Path, slot: &Path) -> Result<(), LinkError> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // cmd expands %VAR% even inside quotes; such paths are refused rather than mangled.
    for p in [link, slot] {
        if p.to_string_lossy().contains(['%', '"']) {
            return Err(LinkError::Io(format!("can't link {}: the path contains % or \"", p.display())));
        }
    }
    let out = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(link)
        .arg(slot)
        .stdin(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| LinkError::Io(format!("can't run mklink: {e}")))?;
    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let msg = if msg.is_empty() { String::from_utf8_lossy(&out.stdout).trim().to_string() } else { msg };
        Err(LinkError::Io(format!("can't create the link {}: {msg}", link.display())))
    }
}

#[cfg(not(windows))]
fn create(link: &Path, slot: &Path) -> Result<(), LinkError> {
    std::os::unix::fs::symlink(slot, link).map_err(|e| LinkError::Io(format!("can't create the link {}: {e}", link.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_keep_repoint_and_refuse_real_folder() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("my proj");
        let (a, b) = (dir.path().join("slot a"), dir.path().join("slot-b"));
        for d in [&project, &a, &b] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(a.join("codegraph.db"), "a").unwrap();

        ensure(&project, &a).unwrap();
        assert!(is_linked(&project, &a));
        assert_eq!(std::fs::read_to_string(project.join(".codegraph").join("codegraph.db")).unwrap(), "a");
        ensure(&project, &a).unwrap();

        ensure(&project, &b).unwrap();
        assert!(is_linked(&project, &b));
        assert!(a.join("codegraph.db").exists(), "old slot is kept");

        remove_link(&link_path(&project)).unwrap();
        std::fs::create_dir(project.join(".codegraph")).unwrap();
        std::fs::write(project.join(".codegraph").join("mine"), "x").unwrap();
        assert!(matches!(ensure(&project, &a), Err(LinkError::ExistingFolder(_))));
        assert!(project.join(".codegraph").join("mine").exists(), "user data untouched");
    }
}
