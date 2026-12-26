//! Where code graphs live: `<drive>:\.sarvam\codegraph\<slot>\` on the
//! project's own drive. This is not `~/.sarvam` (app data, `crate::paths`).

use std::path::{Component, Path, PathBuf, Prefix};

/// Folder created at the root of the project's drive.
pub const DRIVE_DIR: &str = ".sarvam";
pub const GRAPHS_DIR: &str = "codegraph";
pub const REGISTRY_FILE: &str = "registry.json";
/// codegraph's index file inside a slot.
pub const DB_FILE: &str = "codegraph.db";

/// The root of the drive `project` is on: `E:\` for `E:\a\b` or `e:/a/b`,
/// `\\server\share\` for UNC paths. `None` without a drive prefix (non-Windows).
pub fn drive_root(project: &Path) -> Option<PathBuf> {
    match project.components().next()? {
        Component::Prefix(p) => Some(match p.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => PathBuf::from(format!("{}:\\", (d as char).to_ascii_uppercase())),
            Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                PathBuf::from(format!(r"\\{}\{}\", server.to_string_lossy(), share.to_string_lossy()))
            }
            _ => PathBuf::from(format!("{}\\", p.as_os_str().to_string_lossy())),
        }),
        _ => None,
    }
}

/// `<drive>:\.sarvam\codegraph`, or `fallback` where paths have no drive.
pub fn graphs_root(project: &Path, fallback: &Path) -> PathBuf {
    match drive_root(project) {
        Some(d) => d.join(DRIVE_DIR).join(GRAPHS_DIR),
        None => fallback.to_path_buf(),
    }
}

/// One spelling per folder: `/` separators, no trailing separator, and
/// lowercase where the file system ignores case. Matches `repo::same_folder`.
pub fn canonical_key(project: &Path) -> String {
    let s = project.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let s = s.trim().replace('\\', "/");
    let s = s.trim_end_matches('/');
    // Keep `E:/` for a drive root rather than `E:`.
    let s = if s.ends_with(':') { format!("{s}/") } else { s.to_string() };
    if cfg!(windows) || cfg!(target_os = "macos") {
        s.to_lowercase()
    } else {
        s
    }
}

/// FNV-1a 64. Hand-written so slot names never change between Rust versions.
pub fn fnv1a64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// `<name>-<hash>`: readable, and unique per folder.
pub fn slot_name(project: &Path) -> String {
    let name: String = project
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '_' })
        .take(40)
        .collect();
    let name = if name.trim_matches('_').is_empty() { "project".to_string() } else { name };
    format!("{name}-{:016x}", fnv1a64(&canonical_key(project)))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotWritable {
    pub path: PathBuf,
    pub reason: String,
}

impl std::fmt::Display for NotWritable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "can't write to {}: {}", self.path.display(), self.reason)
    }
}

/// Create `dir` and check a file can be written there (an existing folder
/// may still be read-only for this user).
pub fn ensure_writable(dir: &Path) -> Result<(), NotWritable> {
    let fail = |e: std::io::Error| NotWritable { path: dir.to_path_buf(), reason: e.to_string() };
    std::fs::create_dir_all(dir).map_err(fail)?;
    let probe = dir.join(format!(".write-test-{}", std::process::id()));
    std::fs::write(&probe, b"ok").map_err(fail)?;
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn drive_roots() {
        assert_eq!(drive_root(Path::new(r"E:\a\b")), Some(PathBuf::from(r"E:\")));
        assert_eq!(drive_root(Path::new("e:/a/b")), Some(PathBuf::from(r"E:\")));
        assert_eq!(drive_root(Path::new(r"\\?\D:\x")), Some(PathBuf::from(r"D:\")));
        assert_eq!(drive_root(Path::new(r"\\srv\share\proj")), Some(PathBuf::from(r"\\srv\share\")));
        assert_eq!(drive_root(Path::new("relative")), None);
        assert_eq!(graphs_root(Path::new(r"E:\sarvamCode"), Path::new("F")), PathBuf::from(r"E:\.sarvam\codegraph"));
    }

    #[cfg(not(windows))]
    #[test]
    fn no_drive_uses_fallback() {
        assert_eq!(graphs_root(Path::new("/home/u/p"), Path::new("/home/u/.sarvam/codegraph")), PathBuf::from("/home/u/.sarvam/codegraph"));
    }

    #[test]
    fn slots_are_stable_per_folder() {
        let a = slot_name(Path::new("E:/Work/My App"));
        assert!(a.starts_with("my_app-"), "{a}");
        assert_eq!(a.len(), "my_app-".len() + 16);
        assert_ne!(a, slot_name(Path::new("E:/Work/Other/My App")));
        if cfg!(windows) {
            assert_eq!(a, slot_name(Path::new(r"e:\work\my app\")));
            assert_eq!(a, slot_name(Path::new(r"E:\Work\My App")));
        }
        // Known value: changing it would orphan every existing index.
        assert_eq!(fnv1a64(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64("a"), 0xaf63_dc4c_8601_ec8c);
        assert!(slot_name(Path::new("/")).starts_with("project-"));
    }

    #[test]
    fn not_writable_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        std::fs::write(&file, "x").unwrap();
        let e = ensure_writable(&file.join("sub")).unwrap_err();
        assert_eq!(e.path, file.join("sub"));
        assert!(ensure_writable(&dir.path().join("ok").join("deep")).is_ok());
        assert!(std::fs::read_dir(dir.path().join("ok").join("deep")).unwrap().next().is_none(), "probe removed");
    }
}
