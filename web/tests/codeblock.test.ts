import { describe, expect, it } from "vitest";
import { highlightLanguage, highlightSource, escapeHtml } from "../src/components/CodeBlock";

const SAMPLES: Array<[string, string, string]> = [
  ["html", '<section class="card"><h1>Hi</h1></section>', "hljs-tag"],
  ["css", ".card { color: #fff; margin: 0 auto; }", "hljs-attribute"],
  ["js", "const total = items.reduce((a, b) => a + b, 0);", "hljs-keyword"],
  ["ts", "const user: User = { id: 1 };", "hljs-keyword"],
  ["python", "def run(path: str) -> int:\n    return 0", "hljs-keyword"],
  ["rust", "fn main() { let x: u8 = 1; }", "hljs-keyword"],
  ["json", '{"name": "axo", "count": 3}', "hljs-attr"],
  ["bash", "for f in *.rs; do echo $f; done", "hljs-keyword"],
  ["sql", "SELECT id, name FROM users WHERE id = 1;", "hljs-keyword"],
  ["yaml", "name: axo\nport: 8080", "hljs-attr"],
];

describe("highlightSource", () => {
  it.each(SAMPLES)("colours %s", (_label, code, token) => {
    const html = highlightSource(code, _label);
    expect(html).toContain(`class="${token}"`);
  });

  it("maps extensions and prism ids onto one grammar", () => {
    expect(highlightLanguage("markup")).toBe("xml");
    expect(highlightLanguage("html")).toBe("xml");
    expect(highlightLanguage("TSX")).toBe("typescript");
    expect(highlightLanguage("shell")).toBe("bash");
    expect(highlightLanguage("yml")).toBe("yaml");
    expect(highlightLanguage(".css")).toBe("css");
    expect(highlightLanguage("unknown-lang")).toBe("plaintext");
    expect(highlightLanguage("")).toBe("plaintext");
  });

  it("keeps a path such as src/app.ts usable as a language hint", () => {
    expect(highlightSource("const a = 1;", "src/app.ts")).toContain("hljs-keyword");
  });

  it("escapes markup when no grammar applies", () => {
    const html = highlightSource("<script>alert(1)</script>", "plaintext");
    expect(html).toBe("&lt;script&gt;alert(1)&lt;/script&gt;");
    expect(escapeHtml('a "b" & c')).toBe("a &quot;b&quot; &amp; c");
  });

  it("never emits the raw script tag from the source", () => {
    const html = highlightSource("<img src=x onerror=alert(1)>", "html");
    expect(html).not.toContain("<img");
    expect(html).toContain("&lt;");
  });
});
