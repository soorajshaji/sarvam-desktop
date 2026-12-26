import { Download, FolderOpen, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import type { Api } from "../../lib/api";
import { toCmdError, type AppInfo } from "../../types/ipc";
import { Button, Row, Section } from "../ui";

type DataApi = Pick<Api, "getAppInfo" | "exportChats" | "deleteAllChats" | "openFolder">;

export function DataSection({ api, onChatsChanged }: { api: DataApi; onChatsChanged: () => void }) {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [note, setNote] = useState<{ text: string; error?: boolean } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);

  useEffect(() => {
    api.getAppInfo().then(setInfo).catch(() => undefined);
  }, [api]);

  const run = async (key: string, f: () => Promise<string>) => {
    setBusy(key);
    setNote(null);
    try {
      setNote({ text: await f() });
    } catch (e) {
      setNote({ text: toCmdError(e).message, error: true });
    } finally {
      setBusy(null);
    }
  };

  return (
    <>
      <Section title="Storage" help="Everything stays on this computer.">
        <Row label="Sarvam folder" help={<span className="font-mono">{info?.home ?? "…"}</span>}>
          <Button icon={<FolderOpen className="size-3.5" />} onClick={() => void api.openFolder("root")}>
            Open
          </Button>
        </Row>
        <Row label="Version">
          <span className="text-[13px] text-muted tabular-nums">{info?.version ?? "…"}</span>
        </Row>
      </Section>
      <Section title="Chats">
        <Row label="Export chats" help="Saves every chat and its messages as JSON in ~/.sarvam/exports.">
          <Button
            icon={<Download className="size-3.5" />}
            loading={busy === "export"}
            onClick={() =>
              void run("export", async () => {
                const r = await api.exportChats();
                return `Exported ${r.threads} chat${r.threads === 1 ? "" : "s"} to ${r.path}`;
              })
            }
          >
            Export
          </Button>
        </Row>
        <Row label="Delete all chats" help="Removes every chat from this computer. This cannot be undone.">
          {confirm ? (
            <>
              <Button variant="ghost" onClick={() => setConfirm(false)}>
                Cancel
              </Button>
              <Button
                variant="danger"
                loading={busy === "delete"}
                onClick={() =>
                  void run("delete", async () => {
                    const n = await api.deleteAllChats();
                    setConfirm(false);
                    onChatsChanged();
                    return `Deleted ${n} chat${n === 1 ? "" : "s"}.`;
                  })
                }
              >
                Delete everything
              </Button>
            </>
          ) : (
            <Button variant="danger" icon={<Trash2 className="size-3.5" />} onClick={() => setConfirm(true)}>
              Delete all
            </Button>
          )}
        </Row>
      </Section>
      {note && <p className={note.error ? "text-[13px] text-danger" : "text-[13px] break-all text-muted"}>{note.text}</p>}
    </>
  );
}
