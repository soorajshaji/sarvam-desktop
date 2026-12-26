import { CircleCheck, KeyRound } from "lucide-react";
import { useState } from "react";
import type { Api } from "../../lib/api";
import { errorCopy } from "../../lib/errors";
import { toCmdError, type CmdError, type KeyStatus } from "../../types/ipc";
import { Badge, Button, Row, Section, inputClass } from "../ui";

type KeyApi = Pick<Api, "saveApiKey" | "deleteApiKey">;

const SOURCE_TEXT: Record<KeyStatus["source"], string> = {
  keychain: "Using the key stored in Windows Credential Manager.",
  env: "Using SARVAM_API_KEY from the environment (development fallback).",
  none: "No API key configured.",
};

export function ApiKeySection({ status, api, onKeyChanged }: { status: KeyStatus | null; api: KeyApi; onKeyChanged: (s: KeyStatus) => void }) {
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<CmdError | null>(null);
  const [saved, setSaved] = useState(false);

  const save = async () => {
    setBusy(true);
    setError(null);
    setSaved(false);
    try {
      const s = await api.saveApiKey(key);
      setKey("");
      setSaved(true);
      onKeyChanged(s);
    } catch (e) {
      setError(toCmdError(e));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    setBusy(true);
    setError(null);
    try {
      onKeyChanged(await api.deleteApiKey());
      setSaved(false);
    } catch (e) {
      setError(toCmdError(e));
    } finally {
      setBusy(false);
    }
  };

  const source = status?.source ?? "none";
  return (
    <Section title="Sarvam API key" help="Get a key from the Sarvam dashboard. It is checked with a 1-token request, stored in your OS keychain, and never shown in this window again.">
      <Row label="Status" help={<span data-testid="key-status">{SOURCE_TEXT[source]}</span>}>
        {status?.hasKey ? <Badge tone="success">Connected</Badge> : <Badge tone="warning">Not set</Badge>}
      </Row>
      <div className="py-4">
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (key.trim() && !busy) void save();
          }}
        >
          <div className="relative flex-1">
            <KeyRound className="pointer-events-none absolute top-2 left-2.5 size-4 text-faint" />
            <input
              type="password"
              autoComplete="off"
              aria-label="API key"
              placeholder={status?.hasKey ? "Paste a new key to replace it" : "sk_..."}
              className={`${inputClass} pl-8 font-mono`}
              value={key}
              onChange={(e) => setKey(e.target.value)}
            />
          </div>
          <Button type="submit" variant="primary" disabled={!key.trim()} loading={busy}>
            {busy ? "Checking…" : "Save"}
          </Button>
        </form>
        {error && (
          <p role="alert" className="mt-2 text-[13px] text-danger">
            {errorCopy(error).title}: {error.message}
          </p>
        )}
        {saved && (
          <p className="mt-2 inline-flex items-center gap-1.5 text-[13px] text-success">
            <CircleCheck className="size-4" /> Key verified and saved.
          </p>
        )}
      </div>
      {source === "keychain" && (
        <Row label="Remove key" help="Deletes it from the keychain. The app falls back to SARVAM_API_KEY if set.">
          <Button variant="danger" onClick={() => void remove()} disabled={busy}>
            Remove
          </Button>
        </Row>
      )}
    </Section>
  );
}
