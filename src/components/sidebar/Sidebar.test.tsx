import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { Project, SearchHit, ThreadRow } from "../../types/ipc";
import { Sidebar } from "./Sidebar";

const t = (id: string, title: string, projectId: string | null = null): ThreadRow => ({
  id,
  title,
  model: "m",
  createdAt: 0,
  updatedAt: 0,
  projectId,
});
const project: Project = { id: "p1", name: "Thesis", instructions: "", defaultModel: null, connectors: null, folder: null, autoRunCommands: false, createdAt: 0, updatedAt: 0 };

function setup(over: Partial<React.ComponentProps<typeof Sidebar>> = {}) {
  const props: React.ComponentProps<typeof Sidebar> = {
    threads: [t("a", "Loose chat"), t("b", "Chapter 2", "p1")],
    projects: [project],
    activeId: null,
    collapsed: false,
    profileName: "Sooraj",
    onToggle: vi.fn(),
    onSelect: vi.fn(),
    onNew: vi.fn(),
    onDelete: vi.fn(),
    onRename: vi.fn(),
    onMoveThread: vi.fn(),
    onOpenFolder: vi.fn(),
    onEditProject: vi.fn(),
    onDeleteProject: vi.fn(),
    onOpenSettings: vi.fn(),
    onSearch: vi.fn(async () => []),
    ...over,
  };
  render(<Sidebar {...props} />);
  return props;
}

describe("Sidebar projects", () => {
  it("keeps project chats under their project, out of Recents", async () => {
    setup();
    const recents = screen.getByRole("list", { name: "Chats" });
    expect(within(recents).getAllByTestId("thread-item").map((e) => e.textContent)).toEqual(["Loose chat"]);
    const folder = screen.getByRole("button", { name: /^Thesis/, expanded: false });
    await userEvent.click(folder);
    expect(folder).toHaveAttribute("aria-expanded", "true");
    const inProject = screen.getByRole("list", { name: "Chats in Thesis" });
    expect(within(inProject).getByText("Chapter 2")).toBeInTheDocument();
  });

  it("opens the active chat's project automatically", () => {
    setup({ activeId: "b" });
    expect(screen.getByRole("list", { name: "Chats in Thesis" })).toBeInTheDocument();
  });

  it("moves a chat into a project", async () => {
    const p = setup();
    const row = within(screen.getByRole("list", { name: "Chats" })).getByTestId("thread-item");
    await userEvent.click(within(row).getByRole("button", { name: "Chat options" }));
    await userEvent.click(screen.getByRole("menuitem", { name: /Move to project/ }));
    await userEvent.click(screen.getByRole("menuitemradio", { name: /Thesis/ }));
    expect(p.onMoveThread).toHaveBeenCalledWith("a", "p1");
  });

  it("starts a chat in a project and deletes with confirmation", async () => {
    const p = setup();
    await userEvent.click(screen.getByRole("button", { name: "New chat in Thesis" }));
    expect(p.onNew).toHaveBeenCalledWith("p1");
    await userEvent.click(screen.getByRole("button", { name: "Project options" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "Delete project" }));
    expect(p.onDeleteProject).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("menuitem", { name: "Click again to delete" }));
    expect(p.onDeleteProject).toHaveBeenCalledWith("p1");
  });
});

describe("Sidebar search", () => {
  it("shows full-text hits with highlighted snippets and opens the message", async () => {
    const hit: SearchHit = { threadId: "b", title: "Chapter 2", projectId: "p1", updatedAt: 0, messageId: "m7", snippet: "rain in \u0001Kerala\u0002 starts" };
    const p = setup({ onSearch: vi.fn(async () => [hit]) });
    await userEvent.click(screen.getByRole("button", { name: "Search" }));
    await userEvent.type(screen.getByRole("textbox", { name: "Search chats" }), "kerala");
    const results = await screen.findByRole("list", { name: "Search results" });
    await waitFor(() => expect(within(results).getByText("Kerala", { selector: "mark" })).toBeInTheDocument());
    expect(within(results).getByText("Thesis")).toBeInTheDocument();
    expect(p.onSearch).toHaveBeenLastCalledWith("kerala");
    await userEvent.click(within(results).getByRole("listitem"));
    expect(p.onSelect).toHaveBeenCalledWith("b", "m7");
  });

  it("says when nothing matches", async () => {
    setup();
    await userEvent.click(screen.getByRole("button", { name: "Search" }));
    await userEvent.type(screen.getByRole("textbox", { name: "Search chats" }), "zzz");
    expect(await screen.findByText(/No chats match/)).toBeInTheDocument();
  });
});
