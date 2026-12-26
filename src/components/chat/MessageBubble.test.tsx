import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { MOCK_MODELS } from "../../test/fixtures";
import { MessageBubble } from "./MessageBubble";

describe("MessageBubble", () => {
  it("edits a user message and sends the new text", async () => {
    const onEdit = vi.fn();
    render(<MessageBubble item={{ kind: "user", id: "m1", text: "old question" }} onEdit={onEdit} />);
    await userEvent.click(screen.getByRole("button", { name: "Edit message" }));
    const box = screen.getByRole("textbox", { name: "Edit message" });
    await userEvent.clear(box);
    await userEvent.type(box, "new question{Enter}");
    expect(onEdit).toHaveBeenCalledWith("m1", "new question");
    expect(screen.getByText("old question")).toBeInTheDocument();
  });

  it("cancelling an edit keeps the message", async () => {
    const onEdit = vi.fn();
    render(<MessageBubble item={{ kind: "user", id: "m1", text: "q" }} onEdit={onEdit} />);
    await userEvent.click(screen.getByRole("button", { name: "Edit message" }));
    await userEvent.keyboard("{Escape}");
    expect(onEdit).not.toHaveBeenCalled();
    expect(screen.getByText("q")).toBeInTheDocument();
  });

  it("no edit button without onEdit (while streaming)", () => {
    render(<MessageBubble item={{ kind: "user", id: "m1", text: "q" }} />);
    expect(screen.queryByRole("button", { name: "Edit message" })).toBeNull();
  });

  it("shows attachments on a user message", () => {
    render(
      <MessageBubble
        item={{
          kind: "user",
          id: "m1",
          text: "",
          attachments: [{ id: "a", name: "report.pdf", kind: "pdf", size: 2048, chars: 10, truncated: true }],
        }}
      />,
    );
    const chip = screen.getByTestId("attachment");
    expect(chip).toHaveTextContent("report.pdf");
    expect(chip).toHaveTextContent("PDF · 2 KB · first part only");
  });

  it("retry menu lists models and retries with the chosen one", async () => {
    const onRetry = vi.fn();
    render(
      <MessageBubble
        item={{ kind: "assistant", id: "a1", text: "answer", reasoning: "", tools: [], status: "complete" }}
        retry={{ models: MOCK_MODELS, current: "sarvam-105b", onRetry }}
      />,
    );
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    const menu = screen.getByRole("menu", { name: "Retry with" });
    expect(within(menu).getAllByRole("menuitem")).toHaveLength(4);
    expect(within(menu).getByRole("menuitem", { name: /Sarvam 105B\s*Current/ })).toBeInTheDocument();
    await userEvent.click(within(menu).getByRole("menuitem", { name: "GLM 5.3" }));
    expect(onRetry).toHaveBeenCalledWith("glm5.3");
    expect(screen.queryByRole("menu")).toBeNull();
  });
});
