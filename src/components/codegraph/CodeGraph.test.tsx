import { act, render, renderHook, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { useCodeGraph } from "../../hooks/useCodeGraph";
import type { CodeGraphInfo, CodeGraphInstallProgress } from "../../types/ipc";
import { CodeGraphBadge, CodeGraphSetup, INSTALL_COMMANDS, progressText } from "./CodeGraph";

const info = (state: CodeGraphInfo["state"], message?: string): CodeGraphInfo => ({
  state,
  message,
  slotDir: "E:\\.sarvam\\codegraph\\app-0123",
  version: "1.6.7",
});

const setupProps = {
  installing: false,
  checking: false,
  progress: null,
  error: null,
  onInstall: vi.fn(),
  onRecheck: vi.fn(),
  onDismiss: vi.fn(),
};

describe("CodeGraphBadge", () => {
  it("shows each state", async () => {
    const onOpen = vi.fn();
    const { rerender } = render(<CodeGraphBadge info={info("ready")} onOpen={onOpen} />);
    expect(screen.getByTestId("codegraph-badge")).toHaveTextContent("Code graph");
    expect(screen.getByTestId("codegraph-badge")).toHaveAttribute("title", expect.stringContaining("E:\\.sarvam\\codegraph"));
    rerender(<CodeGraphBadge info={info("indexing")} onOpen={onOpen} />);
    expect(screen.getByRole("status")).toHaveTextContent("Indexing code graph…");
    rerender(<CodeGraphBadge info={info("notInstalled")} onOpen={onOpen} />);
    await userEvent.click(screen.getByRole("button", { name: "Set up code graph" }));
    rerender(<CodeGraphBadge info={info("error", "Can't write")} onOpen={onOpen} />);
    await userEvent.click(screen.getByRole("button", { name: "Code graph unavailable" }));
    expect(onOpen).toHaveBeenCalledTimes(2);
    rerender(<CodeGraphBadge info={null} onOpen={onOpen} />);
    expect(screen.queryByTestId("codegraph-badge")).toBeNull();
  });
});

describe("CodeGraphSetup", () => {
  it("offers install, check again and manual commands when not installed", async () => {
    const onInstall = vi.fn();
    const onRecheck = vi.fn();
    const writeText = vi.fn(async () => undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    render(<CodeGraphSetup {...setupProps} info={info("notInstalled")} onInstall={onInstall} onRecheck={onRecheck} />);
    expect(screen.getByRole("heading", { name: "Add a code graph to this project" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Install CodeGraph" }));
    await userEvent.click(screen.getByRole("button", { name: "Check again" }));
    expect(onInstall).toHaveBeenCalled();
    expect(onRecheck).toHaveBeenCalled();

    expect(screen.queryByText(INSTALL_COMMANDS[0].command)).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Install it yourself" }));
    expect(screen.getByText(INSTALL_COMMANDS[1].command)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Copy npm command" }));
    expect(writeText).toHaveBeenCalledWith("npm i -g @colbymchenry/codegraph");
    expect(screen.getByRole("button", { name: "Copied npm command" })).toBeInTheDocument();
  });

  it("shows install progress and errors", () => {
    const progress: CodeGraphInstallProgress = { phase: "downloading", bytes: 10 * 1_048_576, total: 50 * 1_048_576 };
    render(
      <CodeGraphSetup {...setupProps} info={info("notInstalled")} installing progress={progress} error={{ kind: "install", message: "The download failed its checksum" }} />,
    );
    expect(screen.getByRole("status")).toHaveTextContent("Downloading 10.0 of 50.0 MB");
    expect(screen.getByRole("button", { name: /Installing/ })).toBeDisabled();
    expect(screen.getByRole("alert")).toHaveTextContent("checksum");
    expect(progressText(null)).toBe("Starting…");
    expect(progressText({ phase: "verifying", bytes: 1, total: 1 })).toBe("Checking the download…");
  });

  it("explains a failed graph and retries; nothing when ready", async () => {
    const onRecheck = vi.fn();
    const onDismiss = vi.fn();
    const { rerender } = render(
      <CodeGraphSetup {...setupProps} info={info("error", "Can't write the code graph to C:\\.sarvam\\codegraph")} onRecheck={onRecheck} onDismiss={onDismiss} />,
    );
    expect(screen.getByText(/C:\\.sarvam\\codegraph/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    await userEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(onRecheck).toHaveBeenCalled();
    expect(onDismiss).toHaveBeenCalled();
    rerender(<CodeGraphSetup {...setupProps} info={info("ready")} />);
    expect(screen.queryByTestId("codegraph-setup")).toBeNull();
  });
});

describe("useCodeGraph", () => {
  const api = () => ({
    getCodeGraphStatus: vi.fn(async () => info("ready")),
    recheckCodeGraph: vi.fn(async () => ({ installed: false, version: null, location: null })),
    installCodeGraph: vi.fn(async (cb: (p: CodeGraphInstallProgress) => void) => {
      cb({ phase: "done", bytes: 1, total: 1 });
      return { installed: true, version: "1.6.7", location: "x" };
    }),
  });

  it("loads per project and does nothing without one", async () => {
    const a = api();
    const { result, rerender } = renderHook(({ id }) => useCodeGraph(id, "E:\\p", a), { initialProps: { id: null as string | null } });
    expect(a.getCodeGraphStatus).not.toHaveBeenCalled();
    rerender({ id: "p1" });
    await waitFor(() => expect(result.current.info?.state).toBe("ready"));
    expect(a.getCodeGraphStatus).toHaveBeenCalledWith("p1");
  });

  it("polls while indexing", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const a = api();
    a.getCodeGraphStatus.mockResolvedValueOnce(info("indexing")).mockResolvedValueOnce(info("indexing"));
    const { result } = renderHook(() => useCodeGraph("p1", "E:\\p", a));
    await waitFor(() => expect(result.current.info?.state).toBe("indexing"));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(4_500);
    });
    await waitFor(() => expect(result.current.info?.state).toBe("ready"));
    vi.useRealTimers();
  });

  it("install reports progress; check again explains when still missing", async () => {
    const a = api();
    const { result } = renderHook(() => useCodeGraph("p1", "E:\\p", a));
    await act(async () => {
      await result.current.install();
    });
    expect(result.current.progress?.phase).toBe("done");
    expect(result.current.installing).toBe(false);
    await act(async () => {
      await result.current.recheck();
    });
    expect(result.current.error?.message).toContain("wasn't found");
  });
});
