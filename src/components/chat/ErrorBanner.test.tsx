import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ErrorBanner } from "./ErrorBanner";

const cases: [string, string][] = [
  ["auth", "Invalid API key"],
  ["noApiKey", "No API key configured"],
  ["quota", "Out of credits"],
  ["overloaded", "Model busy, try again"],
  ["rateLimited", "Rate limited"],
  ["notFound", "Model not found"],
  ["http", "Network error"],
  ["decode", "Something went wrong"],
];

describe("ErrorBanner", () => {
  it.each(cases)("kind %s shows '%s'", (kind, title) => {
    render(<ErrorBanner error={{ kind, message: "raw message" }} />);
    expect(screen.getByRole("alert")).toHaveTextContent(title);
  });

  it("auth links to Settings", async () => {
    const open = vi.fn();
    render(<ErrorBanner error={{ kind: "auth", message: "x" }} onOpenSettings={open} />);
    await userEvent.click(screen.getByRole("button", { name: "Open Settings" }));
    expect(open).toHaveBeenCalledOnce();
  });

  it("quota offers no retry, overloaded does", () => {
    const retry = vi.fn();
    const { rerender } = render(<ErrorBanner error={{ kind: "quota", message: "x" }} onRetry={retry} />);
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
    rerender(<ErrorBanner error={{ kind: "overloaded", message: "x" }} onRetry={retry} />);
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });
});
