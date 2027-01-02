import { Download, ExternalLink, FileCode2, LayoutTemplate } from "lucide-react";
import { useEffect, useState } from "react";
import type { Artifact } from "../../shared/types";
import { api } from "../lib/api";
import { BinaryPreview } from "./BinaryPreview";
import { CanvasPanel } from "./CanvasPanel";
import { Markdown } from "./Markdown";

const BINARY_EXTENSIONS = new Set(["docx", "xlsx", "pptx", "pdf", "csv"]);

function MarkdownArtifactPreview({ path }: { path: string }) {
  const [content, setContent] = useState<string | null>(null);
  useEffect(() => {
    let cancelled = false;
    setContent(null);
    api
      .fileText(path)
      .then((file) => {
        if (!cancelled) setContent(file.content);
      })
      .catch(() => {
        if (!cancelled) setContent("");
      });
    return () => {
      cancelled = true;
    };
  }, [path]);
  if (content === null) {
    return <span className="axo-artifact-pending">Loading preview…</span>;
  }
  if (!content.trim()) {
    return <span className="axo-artifact-pending">Preview unavailable</span>;
  }
  return (
    <div className="axo-artifact-doc">
      <Markdown>{content}</Markdown>
    </div>
  );
}

export function ArtifactScreenshotCard({ artifact }: { artifact: Artifact }) {
  const ext = artifact.path.split(".").pop()?.toLowerCase() ?? "";
  const isBinary = BINARY_EXTENSIONS.has(ext);
  const isMarkdown = ext === "md" || ext === "markdown";
  const isPdf = ext === "pdf";
  const isPptx = ext === "pptx";
  const isPage = ext === "html" || ext === "htm";
  const showClientPreview = Boolean(artifact.clientRender) || (isBinary && !artifact.frame) || isMarkdown;
  const [canvasOpen, setCanvasOpen] = useState(false);

  // Nothing to draw means no frame: a tall empty box pushes the rest of the
  // conversation off the screen for no information.
  const hasFrame = Boolean(artifact.frame) || isMarkdown || showClientPreview;

  if (!hasFrame) {
    return (
      <div className="axo-artifact-file">
        <span className="axo-artifact-file-icon">
          <FileCode2 size={16} strokeWidth={1.9} />
        </span>
        <span className="axo-artifact-file-text">
          <strong>{artifact.title}</strong>
          {artifact.path && artifact.path !== artifact.title ? <small>{artifact.path}</small> : null}
        </span>
        <span className="axo-artifact-actions">
          {isPage ? (
            <button type="button" className="axo-artifact-open" onClick={() => setCanvasOpen(true)}>
              <LayoutTemplate size={13} strokeWidth={1.9} />
              Preview
            </button>
          ) : null}
          <a
            className="axo-icon-btn"
            href={api.fileUrl(artifact.path)}
            target="_blank"
            rel="noreferrer noopener"
            aria-label={`Open ${artifact.title}`}
          >
            <ExternalLink size={14} strokeWidth={1.8} />
          </a>
          <a
            className="axo-icon-btn"
            href={api.downloadFileUrl(artifact.path)}
            download
            aria-label={`Download ${artifact.title}`}
          >
            <Download size={14} strokeWidth={1.8} />
          </a>
        </span>
        {canvasOpen && isPage ? (
          <CanvasPanel path={artifact.path} title={artifact.title} onClose={() => setCanvasOpen(false)} />
        ) : null}
      </div>
    );
  }

  return (
    <div className="axo-artifact">
      <div
        className="axo-artifact-frame"
        data-pdf={isPdf ? "true" : undefined}
        data-pptx={isPptx ? "true" : undefined}
      >
        {artifact.frame ? (
          <img src={artifact.frame} alt={`Preview of ${artifact.title}`} />
        ) : isMarkdown ? (
          <MarkdownArtifactPreview path={artifact.path} />
        ) : showClientPreview ? (
          <BinaryPreview path={artifact.path} url={artifact.url} />
        ) : (
          <span className="axo-artifact-pending">Open the file to preview it</span>
        )}
      </div>
      <div className="axo-artifact-meta">
        <div>
          <strong>{artifact.title}</strong>
          {artifact.path && artifact.path !== artifact.title ? <small>{artifact.path}</small> : null}
          {isMarkdown ? <small>Exported as a formatted document</small> : null}
        </div>
        <span className="axo-artifact-actions">
          {isPage ? (
            <button
              type="button"
              className="axo-icon-btn"
              onClick={() => setCanvasOpen(true)}
              aria-label={`Open ${artifact.title} in Canvas`}
            >
              <LayoutTemplate size={14} strokeWidth={1.8} />
            </button>
          ) : null}
          {!isMarkdown ? (
            <a
              className="axo-icon-btn"
              href={api.fileUrl(artifact.path)}
              target="_blank"
              rel="noreferrer noopener"
              aria-label={`Open ${artifact.title}`}
            >
              <ExternalLink size={14} strokeWidth={1.8} />
            </a>
          ) : null}
          {isMarkdown ? (
            <>
              <a
                className="axo-icon-btn"
                href={api.exportFileUrl(artifact.path, "docx")}
                download
                aria-label={`Download ${artifact.title} as DOCX`}
                title="Download DOCX"
              >
                <Download size={14} strokeWidth={1.8} />
              </a>
              <a
                className="axo-icon-btn"
                href={api.exportFileUrl(artifact.path, "pdf")}
                download
                aria-label={`Download ${artifact.title} as PDF`}
                title="Download PDF"
              >
                <span className="axo-artifact-ext">PDF</span>
              </a>
            </>
          ) : (
            <a
              className="axo-icon-btn"
              href={api.downloadFileUrl(artifact.path)}
              download
              aria-label={`Download ${artifact.title}`}
            >
              <Download size={14} strokeWidth={1.8} />
            </a>
          )}
        </span>
      </div>
      {canvasOpen && isPage ? (
        <CanvasPanel
          path={artifact.path}
          title={artifact.title}
          onClose={() => setCanvasOpen(false)}
        />
      ) : null}
    </div>
  );
}
