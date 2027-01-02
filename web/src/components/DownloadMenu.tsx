import { Download, FileDown, FolderArchive, Loader2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { downloadUrl } from "../lib/engine";

/** Start a browser download without navigating the SPA away from itself. */
export function triggerDownload(url: string, name: string) {
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = name;
  anchor.rel = "noopener";
  anchor.style.display = "none";
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
}

/**
 * Download the open file, or the whole project as a zip. The menu is portalled
 * so the preview panel's own overflow cannot clip it, and every row is a
 * comfortable tap target on a phone.
 */
export function DownloadMenu({ path }: { path: string | null }) {
  const [open, setOpen] = useState(false);
  const [pending, setPending] = useState<"file" | "project" | null>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open]);

  function start(kind: "file" | "project") {
    if (kind === "file" && !path) return;
    setPending(kind);
    const name = kind === "file" ? (path ?? "").split("/").pop() || "axo-file" : "axo-project.zip";
    triggerDownload(downloadUrl(kind, kind === "file" ? (path ?? undefined) : undefined), name);
    // The shell hands the bytes to the system download manager; the sheet has
    // done its job as soon as the transfer starts.
    window.setTimeout(() => {
      setPending(null);
      setOpen(false);
    }, 700);
  }

  return (
    <>
      <button
        type="button"
        className="live-preview-btn live-preview-download"
        aria-label="Unduh"
        aria-haspopup="dialog"
        aria-expanded={open}
        title="Unduh file atau proyek"
        onClick={() => setOpen((value) => !value)}
      >
        <Download size={17} strokeWidth={1.9} />
      </button>
      {open
        ? createPortal(
            <div className="axo-dl-scrim" role="presentation" onClick={() => setOpen(false)}>
              <section
                className="axo-dl-sheet"
                role="dialog"
                aria-modal="true"
                aria-label="Unduh"
                onClick={(event) => event.stopPropagation()}
              >
                <header className="axo-dl-head">
                  <strong>Unduh</strong>
                  <button
                    type="button"
                    className="axo-dl-close"
                    aria-label="Tutup"
                    onClick={() => setOpen(false)}
                  >
                    <X size={16} strokeWidth={2.2} />
                  </button>
                </header>
                <button
                  type="button"
                  className="axo-dl-row"
                  data-action="download-file"
                  disabled={!path || pending !== null}
                  onClick={() => start("file")}
                >
                  <FileDown size={18} strokeWidth={1.9} />
                  <span className="axo-dl-text">
                    <span className="axo-dl-title">File ini</span>
                    <span className="axo-dl-meta">{path ?? "Belum ada file terbuka"}</span>
                  </span>
                  {pending === "file" ? <Loader2 size={15} className="axo-spin" /> : null}
                </button>
                <button
                  type="button"
                  className="axo-dl-row"
                  data-action="download-project"
                  disabled={pending !== null}
                  onClick={() => start("project")}
                >
                  <FolderArchive size={18} strokeWidth={1.9} />
                  <span className="axo-dl-text">
                    <span className="axo-dl-title">Seluruh proyek (.zip)</span>
                    <span className="axo-dl-meta">Folder kerja agen, tanpa node_modules</span>
                  </span>
                  {pending === "project" ? <Loader2 size={15} className="axo-spin" /> : null}
                </button>
              </section>
            </div>,
            document.body,
          )
        : null}
    </>
  );
}
