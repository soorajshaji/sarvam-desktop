import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { FileChange } from "../../types/ipc";
import { FilesChanged, rowsFor } from "./FilesChanged";

const change = (id: string, path: string, action: FileChange["action"], undone = false): FileChange => ({
  id,
  userMessageId: "u1",
  path,
  action,
  undone,
  createdAt: 0,
});

describe("FilesChanged", () => {
  it("one row per file, created wins over later edits", () => {
    const rows = rowsFor([change("1", "C:\\p\\a.py", "created"), change("2", "C:\\p\\a.py", "modified"), change("3", "C:\\p\\b.txt", "modified")]);
    expect(rows).toEqual([
      { path: "C:\\p\\a.py", action: "created", undone: false },
      { path: "C:\\p\\b.txt", action: "modified", undone: false },
    ]);
  });

  it("lists files and undoes them", async () => {
    const onUndo = vi.fn(async () => ({ restored: ["C:\\p\\a.py"], conflicts: [] }));
    render(<FilesChanged changes={[change("1", "C:\\p\\a.py", "created"), change("2", "C:\\p\\report.txt", "modified")]} onUndo={onUndo} />);
    const card = screen.getByTestId("files-changed");
    expect(card).toHaveTextContent("2 files changed");
    expect(card).toHaveTextContent("a.pyC:\\pNew");
    expect(card).toHaveTextContent("report.txtC:\\pEdited");
    await userEvent.click(screen.getByRole("button", { name: "Undo changes" }));
    expect(onUndo).toHaveBeenCalledWith(false);
    expect(card).toHaveTextContent("Undid changes to 1 file.");
  });

  it("asks before overwriting files changed since, then forces", async () => {
    const onUndo = vi
      .fn()
      .mockResolvedValueOnce({ restored: [], conflicts: ["C:\\p\\report.txt"] })
      .mockResolvedValueOnce({ restored: ["C:\\p\\report.txt"], conflicts: [] });
    render(<FilesChanged changes={[change("2", "C:\\p\\report.txt", "modified")]} onUndo={onUndo} />);
    await userEvent.click(screen.getByRole("button", { name: "Undo changes" }));
    expect(screen.getByRole("alert")).toHaveTextContent("changed after Sarvam edited it: report.txt");
    await userEvent.click(screen.getByRole("button", { name: "Undo anyway" }));
    expect(onUndo).toHaveBeenLastCalledWith(true);
  });

  it("hides Undo when everything is undone, and while a reply runs it is disabled", () => {
    const { rerender } = render(<FilesChanged changes={[change("1", "C:\\p\\a.txt", "modified", true)]} onUndo={vi.fn()} />);
    expect(screen.queryByRole("button", { name: "Undo changes" })).toBeNull();
    expect(screen.getByTestId("files-changed")).toHaveTextContent("undone");
    rerender(<FilesChanged changes={[change("1", "C:\\p\\a.txt", "modified")]} onUndo={vi.fn()} busy />);
    expect(screen.getByRole("button", { name: "Undo changes" })).toBeDisabled();
  });
});
