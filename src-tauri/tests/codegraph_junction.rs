//! End to end against a real codegraph, with the index in a separate slot
//! folder behind a `<project>\.codegraph` junction. Needs codegraph installed
//! (Sarvam's install, the official installer or npm), or `CODEGRAPH_BUNDLE`
//! pointing at an unpacked release folder (the one holding `node.exe`):
//!
//! cargo test -p sarvam-desktop --test codegraph_junction -- --ignored

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sarvam_desktop_lib::codegraph::cli::{parse_cmd_shim, Backend, Cli};
use sarvam_desktop_lib::codegraph::manager::Locator;
use sarvam_desktop_lib::codegraph::{link, Manager, Status};

async fn cli() -> Cli {
    if let Some(dir) = std::env::var_os("CODEGRAPH_BUNDLE").map(PathBuf::from) {
        let bin = dir.join("bin");
        let shim = std::fs::read_to_string(bin.join("codegraph.cmd")).expect("bin\\codegraph.cmd");
        let l = parse_cmd_shim(&shim, &bin).expect("readable shim");
        return Cli::with_launcher(l).await.expect("codegraph runs");
    }
    Cli::locate().await.expect("codegraph is not installed; set CODEGRAPH_BUNDLE")
}

fn fixture(root: &Path) -> PathBuf {
    let p = root.join("proj");
    std::fs::create_dir_all(p.join("src")).unwrap();
    std::fs::write(p.join("src/lib.rs"), "pub fn alpha() -> u32 { beta() }\npub fn beta() -> u32 { 1 }\n").unwrap();
    std::fs::write(p.join("src/app.ts"), "export function hello() { return world(); }\nfunction world() { return 1; }\n").unwrap();
    p
}

#[tokio::test]
#[ignore = "needs a real codegraph install"]
async fn index_lives_in_slot_and_stays_fresh() {
    let backend: Arc<dyn Backend> = Arc::new(cli().await);
    let dir = tempfile::tempdir().unwrap();
    let project = fixture(dir.path());
    let graphs = dir.path().join("drive").join(".sarvam").join("codegraph");
    let b = backend.clone();
    let locate: Locator = Arc::new(move || {
        let b = b.clone();
        Box::pin(async move { Some(b) })
    });
    let m = Arc::new(Manager::new(locate, graphs.clone()).with_root(graphs.clone()));

    assert_eq!(m.ensure(&project).await, Status::Ready);
    let slot = m.slot_dir(&project);
    assert!(slot.join("codegraph.db").is_file(), "index is physically in the slot");
    assert!(link::is_linked(&project, &slot));
    assert!(graphs.join("registry.json").is_file());

    // CLI sync through the junction.
    std::fs::write(project.join("src/lib.rs"), "pub fn alpha() -> u32 { beta() }\npub fn beta() -> u32 { 1 }\npub fn gamma_cli() -> u32 { alpha() }\n").unwrap();
    assert!(m.sync_after_changes(&project).await);
    let ctx = backend.context(&project, "what does gamma_cli call", 12_000).await.unwrap();
    assert!(ctx.contains("gamma_cli"), "{ctx}");

    // MCP server's watcher through the junction.
    let tools = m.tools(&project).await.unwrap();
    let explore = tools.iter().find(|t| t.tool.name == "codegraph_explore").expect("codegraph_explore");
    let tool = sarvam_desktop_lib::mcp::adapter::McpTool::new(explore.tool.name.clone(), explore);
    use sarvam_sdk::Tool;
    std::fs::OpenOptions::new()
        .append(true)
        .open(project.join("src/lib.rs"))
        .and_then(|mut f| std::io::Write::write_all(&mut f, b"pub fn delta_watch() -> u32 { beta() }\n"))
        .unwrap();
    let mut seen = false;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let out = tool.execute(serde_json::json!({"query": "delta_watch"})).await.unwrap();
        if out.contains("fn delta_watch") {
            seen = true;
            break;
        }
    }
    assert!(seen, "watcher picked up the edit");
    m.shutdown().await;
}
