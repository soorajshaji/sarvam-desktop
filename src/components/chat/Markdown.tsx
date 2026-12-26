import { Check, Copy } from "lucide-react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import rehypeHighlight from "rehype-highlight";
import { memo, useMemo, useState } from "react";

/** Minimal hast node shape used to recover raw code text. */
interface HastNode {
  type: string;
  value?: string;
  tagName?: string;
  properties?: { className?: unknown };
  children?: HastNode[];
}

export function hastText(node: HastNode | undefined): string {
  if (!node) return "";
  if (node.type === "text") return node.value ?? "";
  return (node.children ?? []).map(hastText).join("");
}

function codeLanguage(code: HastNode | undefined): string | null {
  const cls = code?.properties?.className;
  const list = Array.isArray(cls) ? cls.map(String) : typeof cls === "string" ? cls.split(" ") : [];
  const lang = list.find((c) => c.startsWith("language-"));
  return lang ? lang.slice("language-".length).toLowerCase() : null;
}

export interface CodeBlockInfo {
  language: string | null;
  code: string;
}

function CopyCode({ code }: { code: string }) {
  const [done, setDone] = useState(false);
  return (
    <button
      type="button"
      onClick={() => {
        void navigator.clipboard?.writeText(code).then(() => {
          setDone(true);
          setTimeout(() => setDone(false), 1400);
        });
      }}
      className="inline-flex h-6 items-center gap-1 rounded-md px-1.5 text-[12px] text-faint transition-colors hover:bg-raised hover:text-fg"
    >
      {done ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
      {done ? "Copied" : "Copy"}
    </button>
  );
}

interface Props {
  text: string;
  /** Rendered in the code block header (e.g. "Preview" for html). */
  renderCodeActions?: (block: CodeBlockInfo) => React.ReactNode;
}

/**
 * Markdown renderer. Raw HTML in the model output is NOT rendered (no
 * rehype-raw); it shows as text. Code is highlighted with highlight.js.
 */
export const Markdown = memo(function Markdown({ text, renderCodeActions }: Props) {
  const components = useMemo<Components>(
    () => ({
      pre({ node, children, ...rest }) {
        const code = (node as HastNode | undefined)?.children?.find((c) => c.tagName === "code");
        const info: CodeBlockInfo = { language: codeLanguage(code), code: hastText(code).replace(/\n$/, "") };
        return (
          <div className="my-4 overflow-hidden rounded-xl border border-line bg-code">
            <div className="flex h-9 items-center gap-1 border-b border-line pr-1.5 pl-3.5">
              <span className="flex-1 font-sans text-[12px] text-faint">{info.language ?? "text"}</span>
              {renderCodeActions?.(info)}
              <CopyCode code={info.code} />
            </div>
            <pre {...rest} className="overflow-x-auto px-4 py-3.5">
              {children}
            </pre>
          </div>
        );
      },
      a({ node: _node, ...props }) {
        return <a {...props} target="_blank" rel="noreferrer noopener" />;
      },
    }),
    [renderCodeActions],
  );
  return (
    <div className="prose-chat">
      <ReactMarkdown remarkPlugins={[remarkGfm]} rehypePlugins={[rehypeHighlight]} components={components}>
        {text}
      </ReactMarkdown>
    </div>
  );
});
