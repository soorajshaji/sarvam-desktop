/** A previewable code block from an assistant message. */
export interface Artifact {
  language: "html" | "svg";
  code: string;
}

/**
 * CSP injected into every preview. The iframe is sandboxed without
 * `allow-same-origin`, so it already cannot reach the app; this also blocks
 * all network access (no fetch, no remote images/scripts/styles).
 */
export const ARTIFACT_CSP =
  "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; media-src data:";

/** The only sandbox token previews get. Never add allow-same-origin. */
export const ARTIFACT_SANDBOX = "allow-scripts";

export function asArtifact(language: string | null, code: string): Artifact | null {
  const lang = language?.toLowerCase();
  if ((lang === "html" || lang === "svg") && code.trim()) return { language: lang, code };
  return null;
}

/** All html/svg fenced blocks in a markdown string (for detection and tests). */
export function extractArtifacts(markdown: string): Artifact[] {
  const out: Artifact[] = [];
  const re = /^(`{3,}|~{3,})[ \t]*([A-Za-z0-9_-]+)?[^\n]*\n([\s\S]*?)^\1[ \t]*$/gm;
  for (const m of markdown.matchAll(re)) {
    const a = asArtifact(m[2] ?? null, m[3].replace(/\n$/, ""));
    if (a) out.push(a);
  }
  return out;
}

const META = `<meta http-equiv="Content-Security-Policy" content="${ARTIFACT_CSP}">`;

/** Build the iframe `srcdoc`: the CSP meta tag goes first in <head>. */
export function buildSrcDoc(a: Artifact): string {
  if (a.language === "svg") {
    return `<!doctype html><html><head>${META}<meta charset="utf-8"><style>html,body{margin:0;height:100%;display:flex;align-items:center;justify-content:center;background:#fff}svg{max-width:100%;max-height:100%}</style></head><body>${a.code}</body></html>`;
  }
  const code = a.code;
  const head = /<head(\s[^>]*)?>/i.exec(code);
  if (head) {
    const i = head.index + head[0].length;
    return code.slice(0, i) + META + code.slice(i);
  }
  const html = /<html(\s[^>]*)?>/i.exec(code);
  if (html) {
    const i = html.index + html[0].length;
    return `${code.slice(0, i)}<head>${META}</head>${code.slice(i)}`;
  }
  const doctype = /^\s*<!doctype[^>]*>/i.exec(code);
  if (doctype) {
    const i = doctype[0].length;
    return `${code.slice(0, i)}<head>${META}</head>${code.slice(i)}`;
  }
  return `<!doctype html><html><head>${META}<meta charset="utf-8"></head><body>${code}</body></html>`;
}
