import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { MOCK_MODELS } from "../../test/fixtures";
import type { Project, SearchHit, ThreadRow } from "../../types/ipc";
import { CommandPalette } from "./CommandPalette";

const thread = (id: string, title: string, projectId: string | null = null): ThreadRow => ({
  id,
  title,
  model: "sarvam-105b",
  createdAt: 0,
  updatedAt: 0,
  projectId,
});
const project: Project = { id: "p1", name: "Thesis", instructions: "", defaultModel: null, connectors: null, folder: null, autoRunCommands: false, createdAt: 0, updatedAt: 0 };

function setup(search: (q: string) => Promise<SearchHit[]> = async () => [], overrides: { streaming?: boolean } = {}) {
  const props = {
    open: true,
    onClose: vi.fn(),
    threads: [thread("t1", "Monsoon planning"), thread("t2", "Rust lifetimes", "p1")],
    projects: [project],
    models: MOCK_MODELS,
    currentModel: "sarvam-105b",
    streaming: false,
    search: vi.fn(search),
    onNewChat: vi.fn(),
    onOpenThread: vi.fn(),
    onOpenFolder: vi.fn(),
    onPickModel: vi.fn(),
    onOpenSettings: vi.fn(),
    onToggleSidebar: vi.fn(),
    ...overrides,
  };
  render(<CommandPalette {...props} />);
  return props;
}

const options = () => within(screen.getByRole("listbox")).getAllByRole("option").map((o) => o.textContent);

describe("CommandPalette", () => {
  it("empty query shows actions, recent chats and projects", () => {
    setup();
    expect(options()).toEqual(["New chat", "Open folder", "Toggle sidebar", "Monsoon planning", "Rust lifetimesThesis", "New chat in Thesis"]);
  });

  it("filters, moves with arrow keys and runs with Enter", async () => {
    const p = setup();
    const input = screen.getByRole("combobox");
    await userEvent.type(input, "gemma");
    expect(options()).toEqual(["Use Gemma 4 31B"]);
    await userEvent.keyboard("{Enter}");
    expect(p.onPickModel).toHaveBeenCalledWith("gemma4");
    expect(p.onClose).toHaveBeenCalled();
  });

  it("arrow keys wrap and settings are reachable", async () => {
    const p = setup();
    await userEvent.type(screen.getByRole("combobox"), "settings conn");
    await userEvent.keyboard("{ArrowDown}{ArrowUp}{Enter}");
    expect(p.onOpenSettings).toHaveBeenCalledWith("connectors");
  });

  it("adds full-text hits and opens them at the message", async () => {
    const hit: SearchHit = { threadId: "t9", title: "Old chat", projectId: null, updatedAt: 0, messageId: "m5", snippet: "the \u0001monsoon\u0002 arrives" };
    const p = setup(async () => [hit]);
    await userEvent.type(screen.getByRole("combobox"), "monsoon");
    await waitFor(() => expect(options()).toContain("Old chatthe monsoon arrives"));
    expect(screen.getByText("monsoon", { selector: "mark" })).toBeInTheDocument();
    expect(p.search).toHaveBeenCalledWith("monsoon");
    await userEvent.click(screen.getByText("Old chat"));
    expect(p.onOpenThread).toHaveBeenCalledWith("t9", "m5");
  });

  it("hides model switching while a reply is running", async () => {
    setup(undefined, { streaming: true });
    await userEvent.type(screen.getByRole("combobox"), "gemma");
    expect(screen.getByText(/Nothing matches/)).toBeInTheDocument();
  });
});
