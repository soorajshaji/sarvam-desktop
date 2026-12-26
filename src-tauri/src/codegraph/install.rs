//! One-click install of a pinned codegraph release: download, check the
//! SHA-256 against the release's `SHA256SUMS`, unzip, move into
//! `%LOCALAPPDATA%\codegraph\current` (where the official installer puts it).
//! No remote script runs, and PATH is left alone.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::StreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};

/// The release Sarvam was tested with (junction layout included).
pub const VERSION: &str = "v1.6.7";
pub const RELEASES: &str = "https://github.com/colbymchenry/codegraph/releases/download";
/// Anything bigger is not a codegraph bundle.
const MAX_DOWNLOAD: u64 = 400 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// `checksums`, `downloading`, `verifying`, `unpacking` or `done`.
    pub phase: &'static str,
    pub bytes: u64,
    pub total: Option<u64>,
}

/// Release target for this computer; only Windows bundles are zips.
pub fn target() -> Result<&'static str, String> {
    if !cfg!(windows) {
        return Err("Automatic install is only available on Windows. Install with: npm i -g @colbymchenry/codegraph".into());
    }
    Ok(if cfg!(target_arch = "aarch64") { "win32-arm64" } else { "win32-x64" })
}

/// The expected hash for `file` in a `SHA256SUMS` text.
pub fn expected_hash(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let (hash, name) = (parts.next()?, parts.next()?);
        (name.trim_start_matches('*') == file && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

pub fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("sarvam-desktop/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())
}

async fn get(client: &reqwest::Client, url: &str) -> Result<reqwest::Response, String> {
    let resp = client.get(url).send().await.map_err(|e| format!("Couldn't download {url}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Couldn't download {url}: HTTP {}", resp.status().as_u16()));
    }
    Ok(resp)
}

/// Removes the staging files however `install` ends.
struct Cleanup(Vec<PathBuf>);
impl Drop for Cleanup {
    fn drop(&mut self) {
        for p in &self.0 {
            if p.is_dir() {
                let _ = std::fs::remove_dir_all(p);
            } else {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// Install `VERSION` for `target` from `base_url` into `<root>\current`.
/// Returns the `current` folder.
pub async fn install(
    client: &reqwest::Client,
    base_url: &str,
    target: &str,
    root: &Path,
    on_progress: &(dyn Fn(Progress) + Send + Sync),
) -> Result<PathBuf, String> {
    let base = format!("{}/{VERSION}", base_url.trim_end_matches('/'));
    let file = format!("codegraph-{target}.zip");

    on_progress(Progress { phase: "checksums", bytes: 0, total: None });
    let sums = get(client, &format!("{base}/SHA256SUMS")).await?.text().await.map_err(|e| e.to_string())?;
    let want = expected_hash(&sums, &file).ok_or_else(|| format!("{file} is not listed in the release's SHA256SUMS"))?;

    std::fs::create_dir_all(root).map_err(|e| format!("Can't create {}: {e}", root.display()))?;
    let id = uuid::Uuid::new_v4().simple().to_string();
    let (zip_path, stage) = (root.join(format!(".download-{id}.zip")), root.join(format!(".staging-{id}")));
    let _cleanup = Cleanup(vec![zip_path.clone(), stage.clone()]);

    let resp = get(client, &format!("{base}/{file}")).await?;
    let total = resp.content_length();
    if total.is_some_and(|t| t > MAX_DOWNLOAD) {
        return Err(format!("{file} is unexpectedly large"));
    }
    let mut out = std::fs::File::create(&zip_path).map_err(|e| format!("Can't write {}: {e}", zip_path.display()))?;
    let mut hasher = Sha256::new();
    let (mut bytes, mut last) = (0u64, 0u64);
    let mut stream = resp.bytes_stream();
    on_progress(Progress { phase: "downloading", bytes: 0, total });
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("Download interrupted: {e}"))?;
        bytes += chunk.len() as u64;
        if bytes > MAX_DOWNLOAD {
            return Err(format!("{file} is unexpectedly large"));
        }
        hasher.update(&chunk);
        out.write_all(&chunk).map_err(|e| format!("Can't write {}: {e}", zip_path.display()))?;
        if bytes - last >= 512 * 1024 {
            last = bytes;
            on_progress(Progress { phase: "downloading", bytes, total });
        }
    }
    out.flush().map_err(|e| e.to_string())?;
    drop(out);

    on_progress(Progress { phase: "verifying", bytes, total });
    let got = format!("{:x}", hasher.finalize());
    if got != want {
        return Err(format!("The download failed its checksum (expected {want}, got {got}). Nothing was installed."));
    }

    on_progress(Progress { phase: "unpacking", bytes, total });
    let (zp, st) = (zip_path.clone(), stage.clone());
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let f = std::fs::File::open(&zp).map_err(|e| e.to_string())?;
        let mut z = zip::ZipArchive::new(f).map_err(|e| format!("The download is not a valid zip: {e}"))?;
        // `extract` refuses entries that would land outside `st`.
        z.extract(&st).map_err(|e| format!("Couldn't unpack codegraph: {e}"))
    })
    .await
    .map_err(|e| e.to_string())??;

    let inner = stage.join(format!("codegraph-{target}"));
    let bundle = if inner.is_dir() { inner } else { stage.clone() };
    for need in ["node.exe", "bin/codegraph.cmd"] {
        if !bundle.join(need).is_file() {
            return Err(format!("The codegraph download is incomplete (no {need}). Nothing was installed."));
        }
    }
    let current = root.join("current");
    swap_in(&bundle, &current, &id)?;
    on_progress(Progress { phase: "done", bytes, total });
    Ok(current)
}

/// Move `bundle` to `current`, keeping the old install until the new one
/// is in place.
fn swap_in(bundle: &Path, current: &Path, id: &str) -> Result<(), String> {
    let old = current.with_file_name(format!("current.old-{id}"));
    let had_old = current.exists();
    if had_old {
        std::fs::rename(current, &old).map_err(|e| {
            format!("Couldn't replace the existing codegraph in {} ({e}). Close terminals or editors running codegraph and try again.", current.display())
        })?;
    }
    if let Err(e) = std::fs::rename(bundle, current) {
        if had_old {
            let _ = std::fs::rename(&old, current);
        }
        return Err(format!("Couldn't install codegraph into {}: {e}", current.display()));
    }
    if had_old {
        // A file still in use stays behind; it is harmless.
        let _ = std::fs::remove_dir_all(&old);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn zip_with(files: &[&str]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            for f in files {
                z.start_file(format!("codegraph-win32-x64/{f}"), opts).unwrap();
                z.write_all(b"content").unwrap();
            }
            z.finish().unwrap();
        }
        buf.into_inner()
    }

    fn sha(b: &[u8]) -> String {
        format!("{:x}", Sha256::digest(b))
    }

    async fn serve(zip: Vec<u8>, sums: String) -> MockServer {
        let s = MockServer::start().await;
        Mock::given(path(format!("/{VERSION}/SHA256SUMS"))).respond_with(ResponseTemplate::new(200).set_body_string(sums)).mount(&s).await;
        Mock::given(path(format!("/{VERSION}/codegraph-win32-x64.zip"))).respond_with(ResponseTemplate::new(200).set_body_bytes(zip)).mount(&s).await;
        s
    }

    fn progress() -> (impl Fn(Progress) + Send + Sync, Arc<Mutex<Vec<&'static str>>>) {
        let phases = Arc::new(Mutex::new(Vec::new()));
        let p = phases.clone();
        (move |e: Progress| p.lock().unwrap().push(e.phase), phases)
    }

    fn leftovers(root: &Path) -> Vec<String> {
        std::fs::read_dir(root)
            .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with('.')).collect())
            .unwrap_or_default()
    }

    /// The real pinned release, into a temp folder (~55 MB download).
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "downloads the real release"]
    async fn real_release_installs_and_runs() {
        let dir = tempfile::tempdir().unwrap();
        let (cb, _) = progress();
        let cur = install(&client().unwrap(), RELEASES, target().unwrap(), dir.path(), &cb).await.unwrap();
        let shim = std::fs::read_to_string(cur.join("bin").join("codegraph.cmd")).unwrap();
        let l = crate::codegraph::cli::parse_cmd_shim(&shim, &cur.join("bin")).unwrap();
        let cli = crate::codegraph::cli::Cli::with_launcher(l).await.unwrap();
        assert_eq!(format!("v{}", cli.version), VERSION);
    }

    #[test]
    fn parses_sums() {
        let sums = "abc  other.zip\nB2C7C9D71ECB7616103F50B9592E15CBC21877667D3C4F530A48ED354060AD2C  codegraph-win32-x64.zip\n";
        assert_eq!(expected_hash(sums, "codegraph-win32-x64.zip").unwrap(), "b2c7c9d71ecb7616103f50b9592e15cbc21877667d3c4f530a48ed354060ad2c");
        assert_eq!(expected_hash(sums, "other.zip"), None, "not a sha256");
        assert_eq!(expected_hash(sums, "missing.zip"), None);
    }

    #[tokio::test]
    async fn installs_and_replaces_existing() {
        let zip = zip_with(&["node.exe", "bin/codegraph.cmd", "lib/dist/bin/codegraph.js"]);
        let s = serve(zip.clone(), format!("{}  codegraph-win32-x64.zip\n", sha(&zip))).await;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("codegraph");
        std::fs::create_dir_all(root.join("current")).unwrap();
        std::fs::write(root.join("current/stale.txt"), "old").unwrap();
        let (cb, phases) = progress();
        let cur = install(&client().unwrap(), &s.uri(), "win32-x64", &root, &cb).await.unwrap();
        assert!(cur.join("node.exe").is_file() && cur.join("lib/dist/bin/codegraph.js").is_file());
        assert!(!cur.join("stale.txt").exists());
        assert_eq!(phases.lock().unwrap().last(), Some(&"done"));
        assert!(leftovers(&root).is_empty(), "{:?}", leftovers(&root));
    }

    #[tokio::test]
    async fn bad_checksum_missing_files_and_404_install_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("codegraph");
        let c = client().unwrap();
        let (cb, _) = progress();

        let zip = zip_with(&["node.exe", "bin/codegraph.cmd"]);
        let s = serve(zip, format!("{}  codegraph-win32-x64.zip\n", "0".repeat(64))).await;
        let e = install(&c, &s.uri(), "win32-x64", &root, &cb).await.unwrap_err();
        assert!(e.contains("checksum"), "{e}");
        assert!(!root.join("current").exists());

        let zip = zip_with(&["bin/codegraph.cmd"]);
        let s = serve(zip.clone(), format!("{}  codegraph-win32-x64.zip\n", sha(&zip))).await;
        let e = install(&c, &s.uri(), "win32-x64", &root, &cb).await.unwrap_err();
        assert!(e.contains("incomplete"), "{e}");
        assert!(!root.join("current").exists());
        assert!(leftovers(&root).is_empty(), "{:?}", leftovers(&root));

        let empty = MockServer::start().await;
        let e = install(&c, &empty.uri(), "win32-x64", &root, &cb).await.unwrap_err();
        assert!(e.contains("HTTP 404"), "{e}");
        let e = install(&c, "http://127.0.0.1:9", "win32-x64", &root, &cb).await.unwrap_err();
        assert!(e.contains("Couldn't download"), "{e}");
    }
}
