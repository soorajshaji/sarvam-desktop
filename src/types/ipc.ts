// Hand-written TypeScript mirrors of the Rust IPC types.
// Keep in sync with:
//   sarvam-sdk: crates/sarvam-sdk/src/models/stream.rs (StreamEvent)
//   src-tauri/src/events.rs (AppEvent)
//   src-tauri/src/error.rs  (CmdError)

/** `sarvam_sdk::ErrorKind` plus app-level kinds from `CmdError`. */
export type ErrorKind =
  | "auth"
  | "quota"
  | "rateLimited"
  | "overloaded"
  | "notFound"
  | "api"
  | "http"
  | "decode"
  | "cancelled"
  | "config"
  | "noApiKey"
  | "invalidInput"
  | "internal"
  | (string & {});

export interface Usage {
  promptTokens: number;
  completionTokens: number;
  totalTokens: number;
  completionTokensDetails?: { reasoningTokens?: number | null } | null;
  promptTokensDetails?: { cachedTokens?: number | null } | null;
}

export type StreamEvent =
  | { type: "thinkingDelta"; payload: string }
  | { type: "textDelta"; payload: string }
  | { type: "toolCallStart"; payload: { id: string; name: string; args: unknown } }
  | { type: "toolCallResult"; payload: { id: string; output: string; isError: boolean } }
  | { type: "done"; payload: { usage: Usage | null; finishReason: string | null } }
  | { type: "error"; payload: { kind: ErrorKind; message: string } };

export type RunStop = "finished" | "cancelled" | "maxIterations" | "failed";

export type AppEvent =
  | { type: "runFinished"; payload: { runId: string; threadId: string | null; stop: RunStop } }
  | {
      type: "toolApprovalRequired";
      payload: { approvalId: string; callId: string; name: string; server: string; tool: string; args: unknown; reason?: string };
    }
  | { type: "toolApprovalResolved"; payload: { approvalId: string; callId: string; allowed: boolean } }
  /** Live output from a running command. */
  | { type: "toolOutput"; payload: { callId: string; chunk: string } };

/** Everything sent over the per-request Channel. */
export type UiEvent = StreamEvent | AppEvent;

/** Error shape returned by every command. */
export interface CmdError {
  kind: ErrorKind;
  message: string;
}

// ---- Threads & messages (src-tauri/src/storage/repo.rs) --------------------

export interface ThreadRow {
  id: string;
  title: string;
  model: string;
  createdAt: number;
  updatedAt: number;
  projectId: string | null;
}

/** A file attached to a user message. The extracted text stays in the backend. */
export interface AttachmentInfo {
  id: string;
  name: string;
  kind: "text" | "pdf" | "document" | "spreadsheet" | "presentation" | string;
  size: number;
  chars: number;
  truncated: boolean;
  path?: string | null;
}

/** One path from `read_dropped_files`. */
export interface DroppedFile {
  path: string;
  attachment: AttachmentInfo | null;
  error: string | null;
}

// ---- Projects and search (src-tauri/src/storage/repo.rs) --------------------

export interface Project {
  id: string;
  name: string;
  instructions: string;
  defaultModel: string | null;
  /** MCP server names the project may use; null means all connected servers. */
  connectors: string[] | null;
  /** Default folder for commands in this project's chats. */
  folder: string | null;
  /** Run every command and file change without asking. */
  autoRunCommands: boolean;
  createdAt: number;
  updatedAt: number;
}

export type ProjectPatch = Pick<Project, "name" | "instructions" | "defaultModel" | "connectors" | "folder" | "autoRunCommands">;

/** Highlight markers inside `SearchHit.snippet`. */
export const MARK_START = "\u0001";
export const MARK_END = "\u0002";

export interface SearchHit {
  threadId: string;
  title: string;
  projectId: string | null;
  updatedAt: number;
  messageId: string | null;
  snippet: string | null;
}

export interface ToolCall {
  id: string;
  type: "function";
  function: { name: string; arguments: string };
}

export type MessageStatus = "complete" | "cancelled" | "error";

export interface MessageRow {
  id: string;
  threadId: string;
  seq: number;
  role: "system" | "developer" | "user" | "assistant" | "tool";
  content: string | null;
  reasoning: string | null;
  toolCalls: ToolCall[] | null;
  toolCallId: string | null;
  status: MessageStatus;
  createdAt: number;
  attachments?: AttachmentInfo[];
}

export interface SendResult {
  runId: string;
  threadId: string;
}

// ---- Models (sarvam-sdk: crates/sarvam-sdk/src/models/catalog.rs) -----------------------

export interface ReasoningInfo {
  canDisable: boolean;
  defaultOn: boolean;
  efforts: string[];
  defaultEffort: string | null;
}

export interface ModelInfo {
  id: string;
  displayName: string;
  supportsTools: boolean;
  contextLength: number | null;
  kind: string | null;
  status: string | null;
  endpoints: string[];
  reasoning: ReasoningInfo | null;
  defaultMaxTokens: number | null;
}

// ---- MCP (src-tauri/src/mcp/manager.rs, commands/mcp.rs) -------------------

export interface McpToolMeta {
  name: string;
  description: string;
  inputSchema: unknown;
}

export type McpServerStatus =
  | { state: "starting" }
  | { state: "connected"; tools: McpToolMeta[] }
  | { state: "failed"; error: string }
  | { state: "disabled" };

export interface McpServerInfo {
  name: string;
  command: string;
  status: McpServerStatus;
  autoApprove: string[];
  /** Plugin id when the server comes from a plugin. */
  plugin: string | null;
}

export interface NewMcpServer {
  name: string;
  command: string;
  args: string[];
  env: Record<string, string>;
}

// ---- Settings, skills, plugins (src-tauri/src/settings.rs, skills.rs, plugins.rs)

export type Theme = "system" | "dark" | "light";
export type FontSize = "small" | "default" | "large";
export type ChatFont = "sans" | "serif";

export interface AppSettings {
  profile: { fullName: string; nickname: string; instructions: string };
  appearance: { theme: Theme; fontSize: FontSize; chatFont: ChatFont };
  defaults: { model: string | null; reasoning: string };
  disabledSkills: string[];
  enabledPluginServers: string[];
  pluginAutoApprove: Record<string, string[]>;
  /** Desktop notifications are on unless this is true. */
  muteNotifications: boolean;
  /** Commands can read anything but write only to the scratch folder (Windows). */
  sandboxCommands: boolean;
}

/** A file changed by write_file / edit_file, filed under the user message the reply answers. */
export interface FileChange {
  id: string;
  userMessageId: string;
  path: string;
  action: "created" | "modified";
  undone: boolean;
  createdAt: number;
}

export interface UndoResult {
  restored: string[];
  /** Files changed again since; nothing was undone when this is not empty. */
  conflicts: string[];
}

export const DEFAULT_SETTINGS: AppSettings = {
  profile: { fullName: "", nickname: "", instructions: "" },
  appearance: { theme: "system", fontSize: "default", chatFont: "sans" },
  defaults: { model: null, reasoning: "default" },
  disabledSkills: [],
  enabledPluginServers: [],
  pluginAutoApprove: {},
  muteNotifications: false,
  sandboxCommands: false,
};

export interface AppInfo {
  version: string;
  home: string;
}

export interface SkillInfo {
  id: string;
  name: string;
  description: string;
  source: string;
  dir: string;
  enabled: boolean;
}

export interface PluginListing {
  name: string;
  description: string | null;
  version: string | null;
  author: string | null;
  category: string | null;
  sourceKind: "local" | "git" | "git-subdir" | "unsupported";
  unsupported: string | null;
  installed: boolean;
}

export interface MarketplaceView {
  name: string;
  source: string;
  description: string | null;
  owner: string | null;
  lastUpdated: number;
  plugins: PluginListing[];
  error: string | null;
}

export interface PluginComponents {
  skills: string[];
  commands: string[];
  agents: string[];
  hooks: boolean;
  mcpServers: string[];
}

export interface InstalledPlugin {
  id: string;
  name: string;
  marketplace: string;
  version: string | null;
  description: string | null;
  enabled: boolean;
  installPath: string;
  installedAt: number;
  components: PluginComponents;
}

export interface PluginsOverview {
  marketplaces: MarketplaceView[];
  installed: InstalledPlugin[];
}

export interface ExportResult {
  path: string;
  threads: number;
}

export interface McpStatus {
  configPath: string;
  configError: string | null;
  servers: McpServerInfo[];
}

export interface ImportResult {
  imported: string[];
  source: string;
  status: McpStatus;
}

// ---- Code graph (src-tauri/src/codegraph/manager.rs, commands/codegraph.rs)

export type CodeGraphState = "notInstalled" | "unknown" | "indexing" | "ready" | "error";

/** A project folder's code graph. */
export interface CodeGraphInfo {
  state: CodeGraphState;
  /** Set when `state` is "error". */
  message?: string;
  /** Where the index lives, e.g. E:\.sarvam\codegraph\<name>-<hash>. */
  slotDir: string | null;
  version: string | null;
}

export interface CodeGraphInstall {
  installed: boolean;
  version: string | null;
  location: string | null;
}

export interface CodeGraphInstallProgress {
  phase: "checksums" | "downloading" | "verifying" | "unpacking" | "done";
  bytes: number;
  total: number | null;
}

// ---- Settings (src-tauri/src/commands/settings.rs) -------------------------

export type KeySource = "keychain" | "env" | "none";

export interface KeyStatus {
  hasKey: boolean;
  source: KeySource;
}

export function toCmdError(e: unknown): CmdError {
  if (e && typeof e === "object" && "kind" in e && "message" in e) {
    return { kind: String((e as CmdError).kind), message: String((e as CmdError).message) };
  }
  return { kind: "internal", message: e instanceof Error ? e.message : String(e) };
}
