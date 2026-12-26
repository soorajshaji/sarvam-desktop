import { AlertCircle, File, FileSpreadsheet, FileText, Loader2, Presentation, X } from "lucide-react";
import type { AttachmentInfo } from "../../types/ipc";
import { cx } from "../ui";

function KindIcon({ kind }: { kind: string }) {
  const c = "size-4 shrink-0";
  if (kind === "spreadsheet") return <FileSpreadsheet className={c} />;
  if (kind === "presentation") return <Presentation className={c} />;
  if (kind === "pdf" || kind === "document") return <FileText className={c} />;
  return <File className={c} />;
}

export function formatSize(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

const KIND_LABEL: Record<string, string> = {
  pdf: "PDF",
  document: "Document",
  spreadsheet: "Spreadsheet",
  presentation: "Slides",
  text: "Text",
};

interface Props {
  name: string;
  info?: AttachmentInfo;
  status?: "reading" | "ready" | "error";
  error?: string;
  onRemove?: () => void;
}

/** A file in the composer or on a sent message. */
export function AttachmentChip({ name, info, status = "ready", error, onRemove }: Props) {
  const detail =
    status === "reading"
      ? "Reading…"
      : status === "error"
        ? (error ?? "Couldn't read this file")
        : info
          ? [KIND_LABEL[info.kind] ?? "File", formatSize(info.size), info.truncated ? "first part only" : null].filter(Boolean).join(" · ")
          : null;
  return (
    <div
      data-testid="attachment"
      title={status === "error" ? error : name}
      className={cx(
        "flex h-11 max-w-[260px] min-w-0 items-center gap-2.5 rounded-xl border px-2.5",
        status === "error" ? "border-danger/40 bg-danger-soft text-danger" : "border-line bg-surface text-muted",
      )}
    >
      {status === "reading" ? (
        <Loader2 className="size-4 shrink-0 animate-spin" aria-hidden />
      ) : status === "error" ? (
        <AlertCircle className="size-4 shrink-0" aria-hidden />
      ) : (
        <KindIcon kind={info?.kind ?? "text"} />
      )}
      <span className="min-w-0 flex-1 leading-tight">
        <span className={cx("block truncate text-[13px]", status === "error" ? "text-danger" : "text-fg")}>{name}</span>
        {detail && <span className="block truncate text-[11.5px] opacity-80">{detail}</span>}
      </span>
      {onRemove && (
        <button
          type="button"
          aria-label={`Remove ${name}`}
          title="Remove"
          onClick={onRemove}
          className="-mr-1 inline-flex size-6 shrink-0 items-center justify-center rounded-md text-faint transition-colors hover:bg-raised hover:text-fg"
        >
          <X className="size-3.5" />
        </button>
      )}
    </div>
  );
}
