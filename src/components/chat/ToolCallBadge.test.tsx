import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ToolView } from "../../lib/transcript";
import { ToolCallBadge } from "./ToolCallBadge";

const base: ToolView = { id: "c1", name: "mcp-echo__echo", args: { text: "hi" }, status: "running" };

describe("ToolCallBadge", () => {
  it.each([
    ["awaitingApproval", "Waiting for approval"],
    ["running", "Running"],
    ["success", "Done"],
    ["error", "Failed"],
  ] as const)("state %s shows '%s'", (status, label) => {
    render(<ToolCallBadge tool={{ ...base, status, approvalId: status === "awaitingApproval" ? "a1" : undefined }} />);
    const badge = screen.getByTestId("tool-badge");
    expect(badge).toHaveAttribute("data-status", status);
    expect(badge).toHaveTextContent(label);
    expect(badge).toHaveTextContent("echo · mcp-echo");
  });

  it("Allow and Deny report the decision", async () => {
    const onDecision = vi.fn();
    render(<ToolCallBadge tool={{ ...base, status: "awaitingApproval", approvalId: "a1", server: "mcp-echo" }} onDecision={onDecision} />);
    expect(screen.getByTestId("tool-badge")).toHaveTextContent("echo · mcp-echo");
    await userEvent.click(screen.getByRole("button", { name: "Allow" }));
    await userEvent.click(screen.getByRole("button", { name: "Deny" }));
    expect(onDecision.mock.calls).toEqual([
      ["a1", true],
      ["a1", false],
    ]);
  });

  it("no Allow/Deny unless awaiting approval", () => {
    render(<ToolCallBadge tool={{ ...base, status: "running" }} onDecision={vi.fn()} />);
    expect(screen.queryByRole("button", { name: "Allow" })).toBeNull();
  });

  it("a risky command opens to show the command and the reason before approval", () => {
    render(
      <ToolCallBadge
        tool={{
          id: "c2",
          name: "run_command",
          args: { command: "Remove-Item old -Recurse", description: "Delete the old folder" },
          status: "awaitingApproval",
          approvalId: "a2",
          reason: "Deletes files or folders",
        }}
        onDecision={vi.fn()}
      />,
    );
    const badge = screen.getByTestId("tool-badge");
    expect(badge).toHaveTextContent("Delete the old folder · Computer");
    expect(badge).toHaveTextContent("Remove-Item old -Recurse");
    expect(badge).toHaveTextContent("Deletes files or folders. Allow Sarvam to run this command?");
  });

  it("shows live output while a command runs, then the full-output actions", () => {
    const running: ToolView = { id: "c3", name: "run_command", args: { command: "1..100000" }, status: "running", liveOutput: "1\n2\n3" };
    const { rerender } = render(<ToolCallBadge tool={running} />);
    expect(screen.getByText("Output (live)")).toBeInTheDocument();
    expect(screen.getByTestId("tool-output")).toHaveTextContent("1 2 3");
    rerender(
      <ToolCallBadge
        tool={{ ...running, status: "success", output: "Exit code: 0\nOutput: 100000 lines, 588895 bytes. Full output saved to: C:\\w\\outputs\\c3.log\n1" }}
      />,
    );
    // Finished commands collapse unless the user opened them.
    expect(screen.queryByTestId("tool-output")).toBeNull();
  });

  it("finds the full output path", async () => {
    const { fullOutputPath } = await import("./ToolCallBadge");
    expect(fullOutputPath("Exit code: 0\nOutput: 5 lines. Full output saved to: /tmp/x.log\n--- first")).toBe("/tmp/x.log");
    expect(fullOutputPath("Exit code: 0\nhi")).toBeNull();
  });

  it("a written script is shown as code with file actions", async () => {
    render(
      <ToolCallBadge
        tool={{ id: "c4", name: "write_file", args: { path: "C:\\w\\count.py", content: "for i in range(5):\n    print(i)" }, status: "success", output: "Created C:\\w\\count.py" }}
      />,
    );
    expect(screen.getByTestId("tool-badge")).toHaveTextContent("Write count.py · Computer");
    await userEvent.click(screen.getByRole("button", { expanded: false }));
    expect(screen.getByText("python")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Open in editor" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show in folder" })).toBeInTheDocument();
  });

  it("expands to show args and output", async () => {
    render(<ToolCallBadge tool={{ ...base, status: "success", output: "hello back" }} />);
    expect(screen.queryByTestId("tool-output")).toBeNull();
    await userEvent.click(screen.getByRole("button", { expanded: false }));
    expect(screen.getByTestId("tool-output")).toHaveTextContent("hello back");
    expect(screen.getByTestId("tool-badge")).toHaveTextContent('"text": "hi"');
  });
});
