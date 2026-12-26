import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ARTIFACT_CSP, buildSrcDoc, extractArtifacts } from "../../lib/artifacts";
import { Markdown } from "../chat/Markdown";
import { ArtifactDrawer } from "./ArtifactDrawer";

const PAGE = "<!doctype html>\n<html>\n<head><title>x</title></head>\n<body><script>document.title='ran'</script></body>\n</html>";

const FIXTURE = [
  "Here is a page:",
  "",
  "```html",
  PAGE,
  "```",
  "",
  "And a logo:",
  "",
  "```svg",
  '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><circle cx="5" cy="5" r="4"/></svg>',
  "```",
  "",
  "Not previewable:",
  "",
  "```js",
  "console.log('hi')",
  "```",
  "",
  "```",
  "<html>no language</html>",
  "```",
  "",
  "Inline `<b>html</b>` is not an artifact.",
].join("\n");

describe("artifact detection", () => {
  it("finds only html and svg fenced blocks", () => {
    const found = extractArtifacts(FIXTURE);
    expect(found.map((a) => a.language)).toEqual(["html", "svg"]);
    expect(found[0].code).toBe(PAGE);
  });

  it("the markdown renderer offers preview only for html/svg blocks", () => {
    render(
      <Markdown
        text={FIXTURE}
        renderCodeActions={(b) => (b.language === "html" || b.language === "svg" ? <button type="button">Open preview</button> : null)}
      />,
    );
    expect(screen.getAllByRole("button", { name: "Open preview" })).toHaveLength(2);
    // Raw HTML in markdown is shown as text, never rendered.
    expect(document.querySelector("b")).toBeNull();
  });

  it("raw html outside code fences is not rendered", () => {
    render(<Markdown text={'<img src="x" onerror="alert(1)"> <script>alert(1)</script> hi'} />);
    expect(document.querySelector("img")).toBeNull();
    expect(document.querySelector("script")).toBeNull();
  });
});

describe("buildSrcDoc", () => {
  const meta = `<meta http-equiv="Content-Security-Policy" content="${ARTIFACT_CSP}">`;

  it("injects the CSP meta as the first element of <head>", () => {
    const doc = buildSrcDoc({ language: "html", code: PAGE });
    expect(doc).toContain(`<head>${meta}<title>`);
    expect(doc.indexOf(meta)).toBeLessThan(doc.indexOf("<script"));
  });

  it("adds a head when missing", () => {
    expect(buildSrcDoc({ language: "html", code: "<html><body>x</body></html>" })).toBe(`<html><head>${meta}</head><body>x</body></html>`);
    expect(buildSrcDoc({ language: "html", code: "<p>fragment</p>" })).toContain(`<head>${meta}`);
    expect(buildSrcDoc({ language: "svg", code: "<svg></svg>" })).toContain(`<head>${meta}`);
  });

  it("CSP blocks the network", () => {
    expect(ARTIFACT_CSP).toContain("default-src 'none'");
    expect(ARTIFACT_CSP).not.toMatch(/connect-src|https?:/);
  });
});

describe("ArtifactDrawer", () => {
  it("sandbox is exactly allow-scripts and srcdoc carries the CSP", () => {
    render(<ArtifactDrawer artifact={{ language: "html", code: PAGE }} onClose={vi.fn()} />);
    const frame = screen.getByTestId("artifact-frame");
    expect(frame.getAttribute("sandbox")).toBe("allow-scripts");
    expect(frame.getAttribute("sandbox")).not.toContain("allow-same-origin");
    expect(frame.getAttribute("srcdoc")).toContain('http-equiv="Content-Security-Policy"');
  });

  it("switches to source, copies and closes", async () => {
    const onClose = vi.fn();
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    render(<ArtifactDrawer artifact={{ language: "svg", code: "<svg/>" }} onClose={onClose} />);
    await userEvent.click(screen.getByRole("radio", { name: "Code" }));
    expect(screen.getByTestId("artifact-source")).toHaveTextContent("<svg/>");
    expect(screen.queryByTestId("artifact-frame")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Copy" }));
    expect(writeText).toHaveBeenCalledWith("<svg/>");
    await userEvent.click(screen.getByRole("button", { name: "Close preview" }));
    expect(onClose).toHaveBeenCalled();
  });

  it("with a loader, the frame loads the artifact origin URL and stays sandboxed", async () => {
    const loadDocument = vi.fn().mockResolvedValue("http://artifact.localhost/abc123");
    render(<ArtifactDrawer artifact={{ language: "html", code: PAGE }} onClose={vi.fn()} loadDocument={loadDocument} />);
    const frame = await screen.findByTestId("artifact-frame");
    expect(frame.getAttribute("src")).toBe("http://artifact.localhost/abc123");
    expect(frame.getAttribute("srcdoc")).toBeNull();
    expect(frame.getAttribute("sandbox")).toBe("allow-scripts");
    // The document sent to Rust still carries the CSP meta tag.
    expect(loadDocument.mock.calls[0][0]).toContain('http-equiv="Content-Security-Policy"');
  });

  it("shows an error if the loader fails", async () => {
    const loadDocument = vi.fn().mockRejectedValue(new Error("too large"));
    render(<ArtifactDrawer artifact={{ language: "html", code: PAGE }} onClose={vi.fn()} loadDocument={loadDocument} />);
    expect(await screen.findByRole("alert")).toHaveTextContent("too large");
  });

  it("renders nothing without an artifact", () => {
    const { container } = render(<ArtifactDrawer artifact={null} onClose={vi.fn()} />);
    expect(container).toBeEmptyDOMElement();
  });
});
