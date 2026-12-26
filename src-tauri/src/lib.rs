//! Sarvam Desktop runtime: app setup and command registration.

pub mod artifacts;
pub mod attachments;
pub mod codegraph;
pub mod commands;
pub use sarvam_agent_kit::{compress, skills};
pub mod error;
pub mod events;
pub mod mcp;
pub mod paths;
pub mod plugins;
pub mod runtime;
pub mod settings;
pub mod shell;
pub mod state;
pub mod storage;

use std::sync::Arc;

use tauri::Manager;

use crate::paths::SarvamPaths;
use crate::state::AppState;
use crate::storage::keyring::KeyringStore;
use crate::storage::Db;

pub fn run() {
    // GUI apps on macOS/Linux don't get the login shell's PATH (npx, uvx).
    mcp::manager::fix_path_env();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .manage(artifacts::ArtifactStore::default())
        // Artifact previews get their own origin and CSP (see artifacts.rs).
        .register_uri_scheme_protocol(artifacts::SCHEME, |ctx, request| {
            ctx.app_handle().state::<artifacts::ArtifactStore>().respond(request.uri().path())
        })
        // Remember dropped paths so `read_dropped_files` only reads what the
        // user actually dropped. Both hooks are used: which one fires depends
        // on the window/webview setup.
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                if let Some(state) = window.try_state::<AppState>() {
                    state.allow_dropped(paths);
                }
            }
        })
        .on_webview_event(|webview, event| {
            if let tauri::WebviewEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                if let Some(state) = webview.try_state::<AppState>() {
                    state.allow_dropped(paths);
                }
            }
        })
        .setup(|app| {
            // Everything lives in ~/.sarvam (or $SARVAM_HOME).
            let home = SarvamPaths::resolve(&app.path().home_dir()?);
            home.ensure()?;
            let db = Db::open(&home.db())?;
            app.manage(sarvam_studio_tauri::StudioHost::new(home.root().to_path_buf()));
            // Key order: OS keychain, then SARVAM_API_KEY (dev fallback).
            let env_key = std::env::var(sarvam_sdk::client::API_KEY_ENV).ok();
            let state = AppState::from_secrets(db, Arc::new(KeyringStore::default()), env_key).with_home(home);
            state.sync_plugin_servers();
            let mcp = state.mcp.clone();
            let codegraph = state.codegraph.clone();
            app.manage(state);
            // Find codegraph early; graphs are checked when projects are used.
            tauri::async_runtime::spawn(async move {
                codegraph.recheck().await;
            });
            // Find the shell and languages early so the first reply doesn't wait.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                handle.state::<AppState>().shell_info().await;
            });
            // Start MCP servers in the background; the UI polls status.
            tauri::async_runtime::spawn(async move {
                mcp.reload().await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::chat::send_message,
            commands::chat::regenerate_reply,
            commands::chat::stop_stream,
            commands::files::read_dropped_files,
            commands::files::discard_attachment,
            commands::files::open_in_editor,
            commands::files::list_file_changes,
            commands::files::undo_file_changes,
            commands::files::reveal_path,
            commands::chat::approve_tool_call,
            commands::artifacts::create_artifact,
            commands::mcp::get_mcp_status,
            commands::mcp::reload_mcp,
            commands::mcp::open_mcp_config,
            commands::mcp::import_claude_config,
            commands::mcp::add_mcp_server,
            commands::mcp::remove_mcp_server,
            commands::mcp::set_mcp_server_enabled,
            commands::mcp::set_mcp_tool_auto_approve,
            commands::plugins::list_plugins,
            commands::plugins::add_marketplace,
            commands::plugins::update_marketplace,
            commands::plugins::remove_marketplace,
            commands::plugins::install_plugin,
            commands::plugins::uninstall_plugin,
            commands::plugins::update_plugin,
            commands::plugins::set_plugin_enabled,
            commands::prefs::get_app_info,
            commands::prefs::get_settings,
            commands::prefs::save_settings,
            commands::prefs::list_skills,
            commands::prefs::set_skill_enabled,
            commands::prefs::open_sarvam_folder,
            commands::prefs::export_chats,
            commands::prefs::delete_all_chats,
            commands::models::list_models,
            commands::settings::save_api_key,
            commands::settings::has_api_key,
            commands::settings::get_key_source,
            commands::settings::delete_api_key,
            commands::threads::list_threads,
            commands::threads::get_messages,
            commands::threads::delete_thread,
            commands::threads::rename_thread,
            commands::threads::set_thread_project,
            commands::threads::search_chats,
            commands::threads::list_projects,
            commands::threads::pick_folder,
            commands::threads::open_project_folder,
            commands::threads::create_project,
            commands::threads::update_project,
            commands::threads::delete_project,
            commands::codegraph::get_codegraph_status,
            commands::codegraph::recheck_codegraph,
            commands::codegraph::install_codegraph,
            sarvam_studio_tauri::commands::studio_list,
            sarvam_studio_tauri::commands::studio_load,
            sarvam_studio_tauri::commands::studio_save,
            sarvam_studio_tauri::commands::studio_create,
            sarvam_studio_tauri::commands::studio_delete,
            sarvam_studio_tauri::commands::studio_resources,
            sarvam_studio_tauri::commands::studio_create_skill,
            sarvam_studio_tauri::commands::studio_get_skill,
            sarvam_studio_tauri::commands::studio_update_skill,
            sarvam_studio_tauri::commands::studio_skill_usage,
            sarvam_studio_tauri::commands::studio_delete_skill,
            sarvam_studio_tauri::commands::studio_set_token,
            sarvam_studio_tauri::commands::studio_has_token,
            sarvam_studio_tauri::commands::studio_has_api_key,
            sarvam_studio_tauri::commands::studio_set_api_key,
            sarvam_studio_tauri::commands::studio_deploy,
            sarvam_studio_tauri::commands::studio_undeploy,
            sarvam_studio_tauri::commands::studio_status,
            sarvam_studio_tauri::commands::studio_open_url,
            sarvam_studio_tauri::commands::studio_import,
            sarvam_studio_tauri::commands::studio_export,
            sarvam_studio_tauri::commands::studio_export_runnable,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Sarvam Desktop")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(state) = app.try_state::<AppState>() {
                    state.cancel_all();
                    // Child processes are also killed when their Windows job
                    // object closes, but shut down cleanly when possible.
                    let (mcp, codegraph) = (state.mcp.clone(), state.codegraph.clone());
                    tauri::async_runtime::block_on(async move {
                        let both = futures::future::join(mcp.shutdown(), codegraph.shutdown());
                        let _ = tokio::time::timeout(std::time::Duration::from_secs(3), both).await;
                    });
                }
            }
        });
}
