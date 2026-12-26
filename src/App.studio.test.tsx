import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { DEFAULT_SETTINGS } from "./types/ipc";

const answers: Record<string, unknown> = {
  get_key_source: { hasKey: true, source: "keychain" },
  get_settings: DEFAULT_SETTINGS,
  list_threads: [],
  list_projects: [],
  list_models: [],
  get_mcp_status: { configPath: "", configError: null, servers: [] },
  studio_list: [],
  studio_resources: { mcpServers: [], skills: [], models: [] },
  studio_has_api_key: true,
};

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string) => answers[cmd] ?? null),
  convertFileSrc: (s: string) => s,
  Channel: class {
    onmessage = () => {};
  },
}));

class RO {
  observe() {}
  unobserve() {}
  disconnect() {}
}
globalThis.ResizeObserver ??= RO as unknown as typeof ResizeObserver;

it("the Chat | Studio switch opens Studio", async () => {
  localStorage.clear();
  const { default: App } = await import("./App");
  render(<App />);
  await userEvent.click(await screen.findByRole("button", { name: "Studio" }));
  expect(await screen.findByText("Build a team of agents")).toBeInTheDocument();
  await userEvent.click(screen.getByRole("button", { name: "Chat" }));
  expect(screen.queryByText("Build a team of agents")).toBeNull();
}, 30000);
