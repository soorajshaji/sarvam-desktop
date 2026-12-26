// Typed wrappers around Tauri commands. The UI never talks HTTP itself.
import { Channel, convertFileSrc, invoke } from "@tauri-apps/api/core";
import type {
  AppInfo,
  AppSettings,
  CodeGraphInfo,
  CodeGraphInstall,
  CodeGraphInstallProgress,
  DroppedFile,
  ExportResult,
  FileChange,
  UndoResult,
  ImportResult,
  KeyStatus,
  McpStatus,
  MessageRow,
  ModelInfo,
  NewMcpServer,
  PluginsOverview,
  Project,
  ProjectPatch,
  SearchHit,
  SkillInfo,
  ThreadRow,
} from "../types/ipc";

export const api = {
  // Threads
  listThreads: () => invoke<ThreadRow[]>("list_threads"),
  getMessages: (threadId: string) => invoke<MessageRow[]>("get_messages", { threadId }),
  deleteThread: (threadId: string) => invoke<boolean>("delete_thread", { threadId }),
  renameThread: (threadId: string, title: string) => invoke<void>("rename_thread", { threadId, title }),
  setThreadProject: (threadId: string, projectId: string | null) => invoke<void>("set_thread_project", { threadId, projectId }),
  searchChats: (query: string) => invoke<SearchHit[]>("search_chats", { query }),
  listModels: (refresh = false) => invoke<ModelInfo[]>("list_models", { refresh }),

  // Projects
  listProjects: () => invoke<Project[]>("list_projects"),
  /** Pick a folder and open it as a project (existing or new). Null when cancelled. */
  openProjectFolder: () => invoke<Project | null>("open_project_folder"),
  pickFolder: () => invoke<string | null>("pick_folder"),
  createProject: (project: ProjectPatch) => invoke<Project>("create_project", { project }),
  updateProject: (id: string, project: ProjectPatch) => invoke<Project>("update_project", { id, project }),
  deleteProject: (id: string) => invoke<boolean>("delete_project", { id }),

  // Code graph
  /** Null when the project has no folder. */
  getCodeGraphStatus: (projectId: string) => invoke<CodeGraphInfo | null>("get_codegraph_status", { projectId }),
  recheckCodeGraph: () => invoke<CodeGraphInstall>("recheck_codegraph"),
  installCodeGraph: (onProgress: (p: CodeGraphInstallProgress) => void) => {
    const channel = new Channel<CodeGraphInstallProgress>();
    channel.onmessage = onProgress;
    return invoke<CodeGraphInstall>("install_codegraph", { onProgress: channel });
  },

  // Dropped files
  readDroppedFiles: (paths: string[]) => invoke<DroppedFile[]>("read_dropped_files", { paths }),
  discardAttachment: (id: string) => invoke<void>("discard_attachment", { id }),

  // Files the computer tools touched
  openInEditor: (path: string) => invoke<void>("open_in_editor", { path }),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  listFileChanges: (threadId: string) => invoke<FileChange[]>("list_file_changes", { threadId }),
  undoFileChanges: (threadId: string, userMessageId: string, force: boolean) =>
    invoke<UndoResult>("undo_file_changes", { threadId, userMessageId, force }),

  // API key
  getKeySource: () => invoke<KeyStatus>("get_key_source"),
  saveApiKey: (key: string) => invoke<KeyStatus>("save_api_key", { key }),
  deleteApiKey: () => invoke<KeyStatus>("delete_api_key"),

  // Settings and data
  getAppInfo: () => invoke<AppInfo>("get_app_info"),
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) => invoke<AppSettings>("save_settings", { settings }),
  openFolder: (which: "root" | "skills" | "plugins" | "exports") => invoke<void>("open_sarvam_folder", { which }),
  exportChats: () => invoke<ExportResult>("export_chats"),
  deleteAllChats: () => invoke<number>("delete_all_chats"),

  // Skills
  listSkills: () => invoke<SkillInfo[]>("list_skills"),
  setSkillEnabled: (id: string, enabled: boolean) => invoke<SkillInfo[]>("set_skill_enabled", { id, enabled }),

  // MCP
  getMcpStatus: () => invoke<McpStatus>("get_mcp_status"),
  reloadMcp: () => invoke<McpStatus>("reload_mcp"),
  openMcpConfig: () => invoke<void>("open_mcp_config"),
  importClaudeConfig: () => invoke<ImportResult>("import_claude_config"),
  addMcpServer: (server: NewMcpServer) => invoke<McpStatus>("add_mcp_server", { server }),
  removeMcpServer: (name: string) => invoke<McpStatus>("remove_mcp_server", { name }),
  setMcpServerEnabled: (name: string, enabled: boolean) => invoke<McpStatus>("set_mcp_server_enabled", { name, enabled }),
  setToolAutoApprove: (server: string, tool: string, allow: boolean) =>
    invoke<McpStatus>("set_mcp_tool_auto_approve", { server, tool, allow }),

  // Plugins
  listPlugins: () => invoke<PluginsOverview>("list_plugins"),
  addMarketplace: (spec: string) => invoke<PluginsOverview>("add_marketplace", { spec }),
  updateMarketplace: (name: string) => invoke<PluginsOverview>("update_marketplace", { name }),
  removeMarketplace: (name: string) => invoke<PluginsOverview>("remove_marketplace", { name }),
  installPlugin: (plugin: string, marketplace: string) => invoke<PluginsOverview>("install_plugin", { plugin, marketplace }),
  uninstallPlugin: (id: string) => invoke<PluginsOverview>("uninstall_plugin", { id }),
  updatePlugin: (id: string) => invoke<PluginsOverview>("update_plugin", { id }),
  setPluginEnabled: (id: string, enabled: boolean) => invoke<PluginsOverview>("set_plugin_enabled", { id, enabled }),

  /** Register a preview document; returns its URL on the `artifact:` origin. */
  loadArtifact: async (html: string) => convertFileSrc(await invoke<string>("create_artifact", { html }), "artifact"),
};

export type Api = typeof api;
