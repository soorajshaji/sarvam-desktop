import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { PendingFile } from "../../hooks/useFileDrop";
import { ChatPane } from "./ChatPane";

const base = {
  items: [],
  live: null,
  streaming: false,
  canSend: true,
  error: null,
  onStop: () => undefined,
  onDismissError: () => undefined,
  onOpenSettings: () => undefined,
};

const ready: PendingFile = {
  key: "f1",
  name: "notes.txt",
  status: "ready",
  info: { id: "a1", name: "notes.txt", kind: "text", size: 12, chars: 12, truncated: false },
};

describe("ChatPane composer attachments", () => {
  it("can send files without text", async () => {
    const onSend = vi.fn();
    render(<ChatPane {...base} onSend={onSend} attachments={[ready]} />);
    const send = screen.getByRole("button", { name: "Send" });
    expect(send).toBeEnabled();
    await userEvent.click(send);
    expect(onSend).toHaveBeenCalledWith("");
  });

  it("waits while a file is being read", async () => {
    render(<ChatPane {...base} onSend={vi.fn()} attachments={[{ key: "f2", name: "big.pdf", status: "reading" }]} />);
    await userEvent.type(screen.getByRole("textbox", { name: "Message" }), "hi");
    expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();
    expect(screen.getByTestId("attachment")).toHaveTextContent("Reading…");
  });

  it("shows failed files and lets them be removed", async () => {
    const onRemove = vi.fn();
    render(
      <ChatPane
        {...base}
        onSend={vi.fn()}
        attachments={[{ key: "f3", name: "photo.png", status: "error", error: "photo.png: images can't be read as text." }]}
        onRemoveAttachment={onRemove}
      />,
    );
    expect(screen.getByTestId("attachment")).toHaveTextContent("images can't be read as text");
    expect(screen.getByRole("button", { name: "Send" })).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "Remove photo.png" }));
    expect(onRemove).toHaveBeenCalledWith("f3");
  });

  it("shows the drop overlay and the project name", () => {
    render(<ChatPane {...base} onSend={vi.fn()} dragging projectName="Thesis" />);
    expect(screen.getByText("Drop files to attach")).toBeInTheDocument();
    expect(screen.getByText("New chat in Thesis")).toBeInTheDocument();
  });

  it("only the last reply gets a retry button, and none while streaming", () => {
    const items = [
      { kind: "user" as const, id: "u1", text: "a" },
      { kind: "assistant" as const, id: "a1", text: "one", reasoning: "", tools: [], status: "complete" as const },
      { kind: "user" as const, id: "u2", text: "b" },
      { kind: "assistant" as const, id: "a2", text: "two", reasoning: "", tools: [], status: "complete" as const },
    ];
    const retry = { models: [], current: "", onRetry: vi.fn() };
    const { rerender } = render(<ChatPane {...base} items={items} onSend={vi.fn()} retry={retry} onEditMessage={vi.fn()} />);
    expect(screen.getAllByRole("button", { name: "Retry" })).toHaveLength(1);
    expect(screen.getAllByRole("button", { name: "Edit message" })).toHaveLength(2);
    rerender(<ChatPane {...base} items={items} streaming onSend={vi.fn()} retry={retry} onEditMessage={vi.fn()} />);
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Edit message" })).toBeNull();
  });
});
