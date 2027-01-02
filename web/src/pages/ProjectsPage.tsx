import { Download, FileArchive, FolderClosed, Play, Plus, RefreshCw } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import type { ProjectFile } from "../../shared/types";
import { Markdown } from "../components/Markdown";
import { BinaryPreview } from "../components/BinaryPreview";
import { RunPanel } from "../components/RunPanel";
import { api } from "../lib/api";
import { resolveLanguage, uiCopy } from "../lib/locale";
import { isRunnablePath, pickRunEntry, projectRelative } from "../lib/run-core";
import { readSettings } from "../lib/settings";

type Filter = "all" | "documents" | "code" | "images";

const FILTERS: Array<{ id: Filter; label: string }> = [
  { id: "all", label: "All" },
  { id: "documents", label: "Documents" },
  { id: "code", label: "Code" },
  { id: "images", label: "Images" },
];

const matches = (file: ProjectFile, filter: Filter) => {
  if (filter === "all") return true;
  if (filter === "documents")
    return ["markdown", "document", "sheet", "slides", "html"].includes(file.kind);
  if (filter === "code") return file.kind === "code";
  return file.kind === "image";
};

const KIND_LABELS: Record<ProjectFile["kind"], string> = {
  markdown: "Markdown",
  html: "HTML",
  code: "Code",
  image: "Image",
  document: "Document",
  sheet: "Sheet",
  slides: "Slides",
  other: "File",
};

const size = (bytes: number) => {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
};

function FileRows({
  files,
  previewPath,
  onOpen,
}: {
  files: ProjectFile[];
  previewPath?: string;
  onOpen: (path: string) => void;
}) {
  return (
    <ul className="axo-file-list">
      {files.map((file) => (
        <li key={file.path} data-selected={previewPath === file.path}>
          <button type="button" className="axo-file-main" onClick={() => onOpen(file.path)}>
            <strong>{file.name}</strong>
            <small>
              {KIND_LABELS[file.kind]} · {size(file.size)}
            </small>
          </button>
          <a
            className="axo-icon-btn"
            href={api.downloadFileUrl(file.path)}
            aria-label={`Download ${file.name}`}
            download
          >
            <Download size={14} strokeWidth={1.8} />
          </a>
        </li>
      ))}
      {files.length === 0 ? <li className="axo-file-empty">No files in this filter.</li> : null}
    </ul>
  );
}

function FilePreview({
  path,
  content,
  onRun,
  runLabel,
}: {
  path: string;
  content: string;
  onRun?: () => void;
  runLabel?: string;
}) {
  const extension = path.split(".").pop()?.toLowerCase() ?? "";
  const isMarkdown = extension === "md" || extension === "markdown";
  return (
    <div className="axo-preview">
      <div className="axo-preview-head">
        <code>{path}</code>
        <div className="axo-preview-actions">
          {onRun ? (
            <button type="button" className="axo-btn axo-btn-small" onClick={onRun}>
              <Play size={12} strokeWidth={2} />
              {runLabel ?? "Run"}
            </button>
          ) : null}
          {isMarkdown ? (
            <>
              <a
                className="axo-btn axo-btn-small"
                href={api.exportFileUrl(path, "docx")}
                download
                aria-label={`Download ${path} as DOCX`}
              >
                DOCX
              </a>
              <a
                className="axo-btn axo-btn-small axo-btn-ghost"
                href={api.exportFileUrl(path, "pdf")}
                download
                aria-label={`Download ${path} as PDF`}
              >
                PDF
              </a>
            </>
          ) : (
            <a className="axo-btn axo-btn-small axo-btn-ghost" href={api.downloadFileUrl(path)} download>
              Download
            </a>
          )}
        </div>
      </div>
      {extension === "html" || extension === "htm" ? (
        <iframe
          className="axo-preview-frame"
          title={path}
          sandbox="allow-same-origin"
          srcDoc={content}
        />
      ) : isMarkdown ? (
        <div className="axo-preview-document">
          <Markdown>{content}</Markdown>
        </div>
      ) : ["docx", "xlsx", "pptx", "pdf", "csv"].includes(extension) ? (
        <div className="axo-preview-body axo-preview-binary">
          <BinaryPreview path={path} />
        </div>
      ) : (
        <pre className="axo-preview-code">{content}</pre>
      )}
    </div>
  );
}

type ProjectsState =
  | { status: "loading" }
  | { status: "error"; message: string }
  | {
      status: "ready";
      root: string;
      files: ProjectFile[];
      projects: Array<{ name: string; files: ProjectFile[]; updated: number }>;
    };

export function ProjectsPage() {
  const [state, setState] = useState<ProjectsState>({ status: "loading" });
  const [active, setActive] = useState<string | null>(null);
  const [filter, setFilter] = useState<Filter>("all");
  const [preview, setPreview] = useState<{ path: string; content: string } | null>(null);
  const [runRequest, setRunRequest] = useState<{
    id: number;
    project: string;
    entry: string;
  } | null>(null);
  const copy = useMemo(() => uiCopy(resolveLanguage(readSettings().language)), []);

  const load = useCallback(async (quiet = false) => {
    if (!quiet) setState({ status: "loading" });
    try {
      const { root, projects, files } = await api.projects();
      // Hide dot folders such as .browser-profile and .git, and only list
      // visible files inside each project.
      const visible = projects
        .filter((item) => item.name && !item.name.startsWith("."))
        .map((item) => ({
          ...item,
          files: item.files.filter(
            (file) => !file.path.split("/").some((part) => part.startsWith(".")),
          ),
        }));
      setState({ status: "ready", root, files: files ?? [], projects: visible });
      setActive((current) => current ?? visible[0]?.name ?? null);
    } catch (error) {
      setState({ status: "error", message: (error as Error).message });
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const project = useMemo(
    () => (state.status === "ready" ? state.projects.find((item) => item.name === active) : undefined),
    [state, active],
  );

  const visible = useMemo(
    () => (project ? project.files.filter((file) => matches(file, filter)) : []),
    [project, filter],
  );

  useEffect(() => {
    setPreview(null);
    setRunRequest(null);
  }, [active]);

  const openFile = useCallback(async (path: string) => {
    const ext = path.split(".").pop()?.toLowerCase() ?? "";
    const binary = ["docx", "xlsx", "pptx", "pdf", "csv"].includes(ext);
    if (binary) {
      setPreview({ path, content: "" });
      return;
    }
    try {
      const file = await api.fileText(path);
      setPreview({ path: file.path, content: file.content });
    } catch (error) {
      setPreview({ path, content: (error as Error).message });
    }
  }, []);

  return (
    <section className="axo-page axo-projects">
      <div className="axo-page-head">
        <div>
          <h1>Projects</h1>
          <p>Everything Axo writes lands in one workspace.</p>
        </div>
        <button
          type="button"
          className="axo-icon-btn"
          aria-label="Refresh projects"
          onClick={() => void load()}
        >
          <RefreshCw size={16} strokeWidth={1.8} />
        </button>
        <button
          type="button"
          className="axo-icon-btn"
          aria-label="New project from template"
          onClick={() => {
            const name = window.prompt("Project name:");
            if (!name) return;
            const template = window.prompt("Template (web/python/docs):", "web") || "web";
            void api
              .createTemplate(name.trim(), template.trim())
              .then(() => load())
              .catch((err) => alert((err as Error).message));
          }}
        >
          <Plus size={16} strokeWidth={1.8} />
        </button>
      </div>

      {state.status === "loading" ? (
        <div className="axo-project-skeleton">
          <span />
          <span />
          <span />
        </div>
      ) : state.status === "error" ? (
        <div className="axo-empty">
          <FolderClosed size={22} strokeWidth={1.6} />
          <p>{state.message}</p>
          <button type="button" className="axo-btn axo-btn-small" onClick={() => void load()}>
            Try again
          </button>
        </div>
      ) : (
        <>
          {state.files.length > 0 ? (
            <div className="axo-card axo-project-card">
              <header className="axo-project-head">
                <div>
                  <strong>Workspace</strong>
                  <span>{state.files.length} files Axo wrote outside a folder</span>
                </div>
              </header>
              <FileRows
                files={state.files}
                previewPath={preview?.path}
                onOpen={(path) => void openFile(path)}
              />
            </div>
          ) : null}

          {state.projects.length === 0 ? (
            state.files.length === 0 ? (
              <div className="axo-empty">
                <FolderClosed size={22} strokeWidth={1.6} />
                <p>No projects yet. Ask Axo in Coding or Document mode and approve the write.</p>
              </div>
            ) : null
          ) : (
            <>
              <div className="axo-project-strip" role="tablist" aria-label="Projects">
                {state.projects.map((item) => (
                  <button
                    key={item.name}
                    type="button"
                    role="tab"
                    aria-selected={item.name === active}
                    className="axo-project-chip"
                    data-active={item.name === active}
                    onClick={() => setActive(item.name)}
                  >
                    <FolderClosed size={14} strokeWidth={1.8} />
                    {item.name}
                    <small>{item.files.length}</small>
                  </button>
                ))}
              </div>

              {project ? (
                <div className="axo-card axo-project-card">
                  <header className="axo-project-head">
                    <div>
                      <strong>{project.name}</strong>
                      <span>
                        {project.files.length} files · updated{" "}
                        {new Date(project.updated).toLocaleDateString(undefined, {
                          month: "short",
                          day: "numeric",
                        })}
                      </span>
                    </div>
                    <div className="axo-project-actions">
                      {pickRunEntry(
                        project.files.map((file) => projectRelative(project.name, file.path)),
                        preview ? projectRelative(project.name, preview.path) : null,
                      ) ? (
                        <button
                          type="button"
                          className="axo-btn axo-btn-small axo-btn-primary"
                          onClick={() => {
                            const entry = pickRunEntry(
                              project.files.map((file) => projectRelative(project.name, file.path)),
                              preview ? projectRelative(project.name, preview.path) : null,
                            );
                            if (entry) {
                              setRunRequest({ id: Date.now(), project: project.name, entry });
                            }
                          }}
                        >
                          <Play size={12} strokeWidth={2} />
                          {copy.run}
                        </button>
                      ) : null}
                      <a
                        className="axo-btn axo-btn-small"
                        href={api.zipUrl(project.name)}
                        download
                      >
                        <FileArchive size={13} strokeWidth={1.9} />
                        ZIP
                      </a>
                    </div>
                  </header>

                  <div className="axo-filter-row" role="tablist" aria-label="File filters">
                    {FILTERS.map((item) => (
                      <button
                        key={item.id}
                        type="button"
                        role="tab"
                        aria-selected={filter === item.id}
                        className="axo-filter-pill"
                        data-active={filter === item.id}
                        onClick={() => setFilter(item.id)}
                      >
                        {item.label}
                      </button>
                    ))}
                  </div>

                  <FileRows files={visible} previewPath={preview?.path} onOpen={(path) => void openFile(path)} />

                </div>
              ) : null}
            </>
          )}

          {preview ? (
            <FilePreview
              path={preview.path}
              content={preview.content}
              runLabel={copy.run}
              onRun={
                project && isRunnablePath(projectRelative(project.name, preview.path))
                  ? () =>
                      setRunRequest({
                        id: Date.now(),
                        project: project.name,
                        entry: projectRelative(project.name, preview.path),
                      })
                  : undefined
              }
            />
          ) : null}

          {runRequest && project && runRequest.project === project.name ? (
            <RunPanel
              key={runRequest.id}
              project={runRequest.project}
              entry={runRequest.entry}
              onClose={() => setRunRequest(null)}
              onSaved={() => void load(true)}
            />
          ) : null}
        </>
      )}
    </section>
  );
}
