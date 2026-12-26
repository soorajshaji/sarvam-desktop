import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { ThinkingBlock } from "./ThinkingBlock";

describe("ThinkingBlock", () => {
  it("is open while streaming and collapses when the reply finishes", () => {
    const { rerender } = render(<ThinkingBlock text="step 1" streaming />);
    expect(screen.getByTestId("thinking-text")).toHaveTextContent("step 1");
    expect(screen.getByRole("button")).toHaveTextContent("Thinking…");

    rerender(<ThinkingBlock text="step 1, step 2" streaming={false} />);
    expect(screen.queryByTestId("thinking-text")).not.toBeInTheDocument();
    expect(screen.getByRole("button")).toHaveAttribute("aria-expanded", "false");
    expect(screen.getByRole("button")).toHaveTextContent("Thought process");
  });

  it("toggles on click", async () => {
    render(<ThinkingBlock text="reasoning trace" streaming={false} />);
    const btn = screen.getByRole("button");
    expect(screen.queryByTestId("thinking-text")).toBeNull();
    await userEvent.click(btn);
    expect(screen.getByTestId("thinking-text")).toHaveTextContent("reasoning trace");
    await userEvent.click(btn);
    expect(screen.queryByTestId("thinking-text")).toBeNull();
  });

  it("renders nothing without text", () => {
    const { container } = render(<ThinkingBlock text="" streaming />);
    expect(container).toBeEmptyDOMElement();
  });
});
