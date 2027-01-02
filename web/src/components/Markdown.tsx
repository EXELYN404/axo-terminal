import { MarkdownTextPrimitive, type CodeHeaderProps, type SyntaxHighlighterProps } from "@assistant-ui/react-markdown";
import "katex/dist/katex.min.css";
import { Check, Copy, Play, Square } from "lucide-react";
import { runInBrowser } from "../lib/runner";
import {
  useEffect,
  useMemo,
  useState,
  type ComponentPropsWithoutRef,
  type ComponentType,
} from "react";
import ReactMarkdown from "react-markdown";
import rehypeKatex from "rehype-katex";
import remarkGfm from "remark-gfm";
import remarkMath from "remark-math";

const REMARK_PLUGINS = [remarkGfm, remarkMath];
const REHYPE_PLUGINS: Parameters<typeof MarkdownTextPrimitive>[0]["rehypePlugins"] = [
  [rehypeKatex, { throwOnError: false, strict: "ignore" }],
];

const LANGUAGE_MAP: Record<string, string> = {
  ts: "typescript",
  tsx: "tsx",
  js: "javascript",
  jsx: "jsx",
  sh: "bash",
  shell: "bash",
  zsh: "bash",
  md: "markdown",
  yml: "yaml",
  py: "python",
  rb: "ruby",
  rs: "rust",
  cs: "csharp",
  cpp: "cpp",
  h: "c",
  html: "markup",
  xml: "markup",
  svg: "markup",
  vue: "markup",
  json: "json",
  css: "css",
  scss: "scss",
  sql: "sql",
  go: "go",
  java: "java",
  kt: "kotlin",
  swift: "swift",
  php: "php",
  toml: "toml",
  diff: "diff",
  text: "text",
  txt: "text",
  plaintext: "text",
};

function highlighterLanguage(language: string): string {
  const key = language.trim().toLowerCase().split(/\s+/)[0] ?? "text";
  return LANGUAGE_MAP[key] ?? "text";
}

function languageLabel(language: string): string {
  const value = language.trim();
  if (!value) return "text";
  if (value.startsWith("axo-file")) {
    const path = /path=([^\s]+)/.exec(value)?.[1];
    return path ? `axo-file · ${path}` : "axo-file";
  }
  return value.split(/\s+/)[0];
}

function useTheme(): "dark" | "light" {
  const [theme, setTheme] = useState<"dark" | "light">(() =>
    document.documentElement.dataset.theme === "light" ? "light" : "dark",
  );
  useEffect(() => {
    const root = document.documentElement;
    const observer = new MutationObserver(() =>
      setTheme(root.dataset.theme === "light" ? "light" : "dark"),
    );
    observer.observe(root, { attributes: true, attributeFilter: ["data-theme"] });
    return () => observer.disconnect();
  }, []);
  return theme;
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

type HighlightParts = {
  Highlight: ComponentType<Record<string, unknown>>;
  oneDark: Record<string, unknown>;
  oneLight: Record<string, unknown>;
};

function AxoSyntaxHighlighter({ language, code }: Pick<SyntaxHighlighterProps, "language" | "code">) {
  const theme = useTheme();
  const lang = highlighterLanguage(language);
  const [parts, setParts] = useState<HighlightParts | null>(null);

  // The Prism highlighter and its themes are large; load them only when a
  // code block is actually on screen.
  useEffect(() => {
    let cancelled = false;
    void Promise.all([
      import("react-syntax-highlighter"),
      import("react-syntax-highlighter/dist/esm/styles/prism"),
    ]).then(([highlighter, styles]) => {
      if (cancelled) return;
      setParts({
        Highlight: highlighter.Prism as unknown as ComponentType<Record<string, unknown>>,
        oneDark: styles.oneDark as unknown as Record<string, unknown>,
        oneLight: styles.oneLight as unknown as Record<string, unknown>,
      });
    });
    return () => {
      cancelled = true;
    };
  }, []);

  if (!parts) {
    return (
      <div className="axo-code-body">
        <pre>{code.replace(/\n$/, "")}</pre>
      </div>
    );
  }

  const Highlight = parts.Highlight;
  return (
    <div className="axo-code-body">
      <Highlight
        language={lang}
        style={theme === "dark" ? parts.oneDark : parts.oneLight}
        PreTag="div"
        showLineNumbers
        wrapLongLines={false}
        lineNumberStyle={{
          minWidth: "2.1em",
          paddingRight: "0.9em",
          opacity: 0.38,
          userSelect: "none",
        }}
        customStyle={{
          margin: 0,
          background: "transparent",
          padding: "10px 12px 12px",
          fontSize: "13px",
          lineHeight: "1.6",
          // Long lines scroll sideways inside the block instead of pushing the
          // whole message column wide on a phone.
          overflowX: "auto",
        }}
        codeTagProps={{
          style: {
            fontFamily: "ui-monospace, SFMono-Regular, Menlo, monospace",
            fontSize: "13px",
            background: "transparent",
          },
        }}
      >
        {code.replace(/\n$/, "")}
      </Highlight>
    </div>
  );
}

/** Highlighted source outside the chat runtime (Live Preview's Code tab). */
export function CodeBlock({ language, code }: { language: string; code: string }) {
  return <AxoSyntaxHighlighter language={language} code={code} />;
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
  const theme = useTheme();
  const components = useMemo(
    () => ({
      table: AxoTable,
      a: AxoLink,
      code: AxoInlineCode,
      CodeHeader: AxoCodeHeader,
      SyntaxHighlighter: AxoSyntaxHighlighter,
    }),
    // SyntaxHighlighter reads the active theme, so rebuild components on switch.
    [theme],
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
