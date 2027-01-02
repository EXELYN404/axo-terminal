import { MarkdownTextPrimitive, type CodeHeaderProps, type SyntaxHighlighterProps } from "@assistant-ui/react-markdown";
import "katex/dist/katex.min.css";
import { Check, Copy, Play, Square } from "lucide-react";
import { runInBrowser } from "../lib/runner";
import { CodeBlock } from "./CodeBlock";
import { useMemo, useState, type ComponentPropsWithoutRef } from "react";
import ReactMarkdown from "react-markdown";
import rehypeKatex from "rehype-katex";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";

const REMARK_PLUGINS = [remarkGfm, remarkMath];
const REHYPE_PLUGINS: Parameters<typeof MarkdownTextPrimitive>[0]["rehypePlugins"] = [
  [rehypeKatex, { throwOnError: false, strict: "ignore" }],
];

function languageLabel(language: string): string {
  const value = language.trim();
  if (!value) return "text";
  if (value.startsWith("axo-file")) {
    const path = /path=([^\s]+)/.exec(value)?.[1];
    return path ? `axo-file · ${path}` : "axo-file";
  }
  return value.split(/\s+/)[0];
}

async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const area = document.createElement("textarea");
    area.value = text;
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand("copy");
    area.remove();
    return ok;
  }
}

function runnableEngine(language: string): "quickjs" | "pyodide" | null {
  const key = language.trim().toLowerCase().split(/\s+/)[0] ?? "";
  if (key === "js" || key === "javascript" || key === "ts" || key === "typescript") return "quickjs";
  if (key === "py" || key === "python") return "pyodide";
  return null;
}

function AxoCodeHeader({ language, code }: CodeHeaderProps) {
  const [copied, setCopied] = useState(false);
  const [running, setRunning] = useState(false);
  const [output, setOutput] = useState<string>("");
  const [exitCode, setExitCode] = useState<number | null>(null);
  const [phase, setPhase] = useState<string>("");
  const engine = runnableEngine(language ?? "");

  async function run() {
    if (!engine) return;
    setRunning(true);
    setOutput("");
    setExitCode(null);
    setPhase("starting");
    const entry = engine === "pyodide" ? "main.py" : "main.js";
    const files = [{ path: entry, content: code.replace(/\n$/, "") }];
    try {
      const result = await runInBrowser(engine, files, entry, {
        sink: (stream, text) => setOutput((prev) => prev + (stream === "stderr" ? `[stderr] ${text}` : text)),
        onPhase: (p) => setPhase(p),
        timeoutMs: 30000,
      });
      setExitCode(result.exitCode);
      if (result.terminated === "timeout") setOutput((prev) => prev + "\n[timeout]");
      if (result.terminated === "stopped") setOutput((prev) => prev + "\n[stopped]");
    } catch (err) {
      setOutput((prev) => prev + `\n[error] ${(err as Error).message}`);
    } finally {
      setRunning(false);
      setPhase("");
    }
  }

  return (
    <div className="axo-code-head-wrap">
      <div className="axo-code-head">
        <span className="axo-code-lang">{languageLabel(language ?? "")}</span>
        <div className="axo-code-actions">
          {engine && (
            <button
              type="button"
              className="axo-code-run"
              aria-label="Run code"
              disabled={running}
              onClick={() => void run()}
            >
              {running ? <Square size={13} strokeWidth={2.4} /> : <Play size={13} strokeWidth={2.4} />}
              <span>{running ? (phase || "Running…") : "Run"}</span>
            </button>
          )}
          <button
            type="button"
            className="axo-code-copy"
            aria-label="Copy code"
            data-copied={copied}
            onClick={async () => {
              if (await copyText(code.replace(/\n$/, ""))) {
                setCopied(true);
                window.setTimeout(() => setCopied(false), 1600);
              }
            }}
          >
            {copied ? <Check size={13} strokeWidth={2.4} /> : <Copy size={13} strokeWidth={1.9} />}
            <span>{copied ? "Copied!" : "Copy"}</span>
          </button>
        </div>
      </div>
      {(running || output) && (
        <pre className="axo-code-output">
          {output || "(no output)"}
          {exitCode !== null && `\n[exit ${exitCode}]`}
        </pre>
      )}
    </div>
  );
}

function AxoInlineCode({
  node: _node,
  className,
  children,
  ...props
}: ComponentPropsWithoutRef<"code"> & { node?: unknown }) {
  return (
    <code className={`axo-inline-code${className ? ` ${className}` : ""}`} {...props}>
      {children}
    </code>
  );
}

function AxoTable({
  node: _node,
  children,
  ...props
}: ComponentPropsWithoutRef<"table"> & { node?: unknown }) {
  return (
    <div className="axo-table-wrap">
      <table {...props}>{children}</table>
    </div>
  );
}

function AxoLink({
  node: _node,
  children,
  ...props
}: ComponentPropsWithoutRef<"a"> & { node?: unknown }) {
  return (
    <a {...props} target="_blank" rel="noreferrer noopener">
      {children}
    </a>
  );
}

function AxoChatCode({ language, code }: Pick<SyntaxHighlighterProps, "language" | "code">) {
  return <CodeBlock code={code} language={language ?? "text"} showLineNumbers />;
}

/** Static markdown for project file previews (outside the chat runtime). */
export function Markdown({ children }: { children: string }) {
  const components = useMemo(
    () => ({
      table: AxoTable,
      a: AxoLink,
      code: AxoInlineCode,
    }),
    [],
  );
  return (
    <div className="axo-prose markdown">
      <ReactMarkdown
        remarkPlugins={REMARK_PLUGINS}
        rehypePlugins={REHYPE_PLUGINS}
        components={components}
      >
        {children}
      </ReactMarkdown>
    </div>
  );
}

export function AssistantMarkdown() {
  const components = useMemo(
    () => ({
      table: AxoTable,
      a: AxoLink,
      code: AxoInlineCode,
      CodeHeader: AxoCodeHeader,
      SyntaxHighlighter: AxoChatCode,
    }),
    [],
  );

  return (
    <MarkdownTextPrimitive
      className="axo-prose markdown"
      components={components}
      remarkPlugins={REMARK_PLUGINS}
      rehypePlugins={REHYPE_PLUGINS}
      smooth={false}
    />
  );
}
