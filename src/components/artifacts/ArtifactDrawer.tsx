import { Check, Code2, Copy, Eye, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { ARTIFACT_SANDBOX, buildSrcDoc, type Artifact } from "../../lib/artifacts";
import { Button, IconButton, Segmented } from "../ui";

interface Props {
  artifact: Artifact | null;
  onClose: () => void;
  /**
   * Registers the document with the Rust side and returns a URL on the
   * separate `artifact:` origin (which has its own strict CSP). Without it
   * the preview uses `srcdoc`, which inherits the app CSP (dev/tests only).
   */
  loadDocument?: (html: string) => Promise<string>;
}

/** Side drawer that previews html/svg artifacts in a sandboxed iframe. */
export function ArtifactDrawer({ artifact, onClose, loadDocument }: Props) {
  const [tab, setTab] = useState<"preview" | "source">("preview");
  const [copied, setCopied] = useState(false);
  const [src, setSrc] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const srcDoc = useMemo(() => (artifact ? buildSrcDoc(artifact) : ""), [artifact]);

  useEffect(() => {
    setSrc(null);
    setLoadError(null);
    if (!artifact || !loadDocument) return;
    let live = true;
    loadDocument(srcDoc)
      .then((url) => live && setSrc(url))
      .catch((e) => live && setLoadError(e?.message ?? String(e)));
    return () => {
      live = false;
    };
  }, [artifact, srcDoc, loadDocument]);

  useEffect(() => {
    setTab("preview");
    setCopied(false);
  }, [artifact]);

  useEffect(() => {
    if (!artifact) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [artifact, onClose]);

  if (!artifact) return null;
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(artifact.code);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  };
  return (
    <aside aria-label="Artifact preview" className="animate-fade flex h-full w-[46%] min-w-[340px] shrink-0 flex-col border-l border-line bg-sidebar">
      <div className="flex h-14 shrink-0 items-center gap-2 px-3">
        <Segmented
          label="Artifact view"
          value={tab}
          onChange={setTab}
          options={[
            { value: "preview", label: "Preview", icon: <Eye className="size-3.5" /> },
            { value: "source", label: "Code", icon: <Code2 className="size-3.5" /> },
          ]}
        />
        <span className="ml-1 text-[12px] text-faint uppercase">{artifact.language}</span>
        <div className="ml-auto flex items-center gap-1">
          <Button variant="ghost" size="sm" icon={copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />} onClick={() => void copy()}>
            {copied ? "Copied" : "Copy"}
          </Button>
          <IconButton label="Close preview" onClick={onClose}>
            <X className="size-[18px]" />
          </IconButton>
        </div>
      </div>
      <div className="min-h-0 flex-1 px-3 pb-3">
        <div className="h-full overflow-hidden rounded-xl border border-line bg-surface">
        {tab === "preview" ? (
          loadError ? (
            <p role="alert" className="p-4 text-[13px] text-danger">Could not open preview: {loadError}</p>
          ) : loadDocument && !src ? (
            <p className="p-4 text-[13px] text-faint">Loading preview…</p>
          ) : (
            <iframe
              title="Artifact preview"
              data-testid="artifact-frame"
              sandbox={ARTIFACT_SANDBOX}
              {...(loadDocument ? { src: src! } : { srcDoc })}
              referrerPolicy="no-referrer"
              className="h-full w-full border-0 bg-white"
            />
          )
        ) : (
          <pre data-testid="artifact-source" className="h-full overflow-auto bg-code p-4 font-mono text-[12px] leading-relaxed whitespace-pre-wrap text-muted">
            {artifact.code}
          </pre>
        )}
        </div>
      </div>
    </aside>
  );
}
