import hljs from "highlight.js/lib/core";
import bash from "highlight.js/lib/languages/bash";
import css from "highlight.js/lib/languages/css";
import diff from "highlight.js/lib/languages/diff";
import java from "highlight.js/lib/languages/java";
import javascript from "highlight.js/lib/languages/javascript";
import json from "highlight.js/lib/languages/json";
import kotlin from "highlight.js/lib/languages/kotlin";
import markdown from "highlight.js/lib/languages/markdown";
import plaintext from "highlight.js/lib/languages/plaintext";
import python from "highlight.js/lib/languages/python";
import rust from "highlight.js/lib/languages/rust";
import sql from "highlight.js/lib/languages/sql";
import swift from "highlight.js/lib/languages/swift";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";
import yaml from "highlight.js/lib/languages/yaml";
import { useMemo } from "react";

// Only the grammars the app can actually meet are registered: the full build is
// several hundred kilobytes and every byte is copied into the release binary.
const GRAMMARS = {
  bash,
  css,
  diff,
  java,
  javascript,
  json,
  kotlin,
  markdown,
  plaintext,
  python,
  rust,
  sql,
  swift,
  typescript,
  xml,
  yaml,
};

for (const [name, grammar] of Object.entries(GRAMMARS)) hljs.registerLanguage(name, grammar);

/** Extensions, shebangs and prism ids all arrive here; normalise to one grammar. */
const ALIASES: Record<string, string> = {
  htm: "xml",
  html: "xml",
  xhtml: "xml",
  svg: "xml",
  vue: "xml",
  markup: "xml",
  xml: "xml",
  js: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  jsx: "javascript",
  node: "javascript",
  ts: "typescript",
  tsx: "typescript",
  py: "python",
  python3: "python",
  rs: "rust",
  sh: "bash",
  shell: "bash",
  zsh: "bash",
  console: "bash",
  terminal: "bash",
  yml: "yaml",
  md: "markdown",
  kt: "kotlin",
  text: "plaintext",
  txt: "plaintext",
  log: "plaintext",
};

export function highlightLanguage(language: string): string {
  const token = (language.trim().toLowerCase().split(/[\s:,]/)[0] ?? "").replace(/^\./, "");
  // Tool targets arrive as paths ("src/app.ts"), so the hint is the extension
  // rather than the whole name.
  const base = token.split(/[\\/]/).pop() ?? token;
  const key = base.includes(".") ? (base.split(".").pop() ?? base) : base;
  if (!key) return "plaintext";
  if (key in GRAMMARS) return key;
  return ALIASES[key] ?? "plaintext";
}

export function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

/** The highlighted markup for a snippet, or escaped text when the grammar fails. */
export function highlightSource(code: string, language: string): string {
  const grammar = highlightLanguage(language);
  const source = code.replace(/\n$/, "");
  if (grammar === "plaintext") return escapeHtml(source);
  try {
    return hljs.highlight(source, { language: grammar, ignoreIllegals: true }).value;
  } catch {
    return escapeHtml(source);
  }
}

/**
 * The one code surface in the app: chat answers, the Live Preview source tab,
 * tool details and workspace file views all render through it, so a snippet
 * looks and behaves the same wherever it shows up.
 */
export function CodeBlock({
  code,
  language,
  showLineNumbers = false,
  wrap = false,
  className,
}: {
  code: string;
  language: string;
  showLineNumbers?: boolean;
  wrap?: boolean;
  className?: string;
}) {
  const html = useMemo(() => highlightSource(code, language), [code, language]);
  const lines = useMemo(() => code.replace(/\n$/, "").split("\n").length, [code]);

  return (
    <div className={`axo-code-body${className ? ` ${className}` : ""}`}>
      <pre className={`axo-code${wrap ? " wrap" : ""}`}>
        {showLineNumbers ? (
          <code className="axo-code-gutter" aria-hidden="true">
            {Array.from({ length: lines }, (_, index) => index + 1).join("\n")}
          </code>
        ) : null}
        <code className="axo-code-src hljs" dangerouslySetInnerHTML={{ __html: html }} />
      </pre>
    </div>
  );
}
