import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";

type Props = { path: string; url?: string };

type PptxViewerLike = {
  loadFile: (buffer: ArrayBuffer) => Promise<void>;
  getSlideCount: () => number;
  render: (canvas: HTMLCanvasElement, options: { slideIndex: number }) => Promise<void>;
  destroy: () => void;
};

function useArrayBuffer(url: string) {
  const [buffer, setBuffer] = useState<ArrayBuffer | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let cancelled = false;
    setBuffer(null);
    setError(null);
    fetch(url)
      .then((response) => {
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        return response.arrayBuffer();
      })
      .then((data) => {
        if (!cancelled) setBuffer(data);
      })
      .catch((err: unknown) => {
        if (!cancelled) setError(err instanceof Error ? err.message : String(err));
      });
    return () => {
      cancelled = true;
    };
  }, [url]);
  return { buffer, error };
}

function DocxPreview({ url }: { url: string }) {
  const containerRef = useRef<HTMLDivElement>(null);
  const { buffer, error } = useArrayBuffer(url);
  useEffect(() => {
    if (!buffer || !containerRef.current) return;
    const container = containerRef.current;
    container.innerHTML = "";
    let cancelled = false;
    // docx-preview is heavy and only needed when a Word file is opened.
    void import("docx-preview")
      .then(({ renderAsync }) =>
        renderAsync(buffer, container, undefined, {
          inWrapper: false,
          ignoreWidth: true,
          ignoreHeight: true,
          breakPages: true,
        }),
      )
      .catch(() => {
        if (!cancelled) container.textContent = "Could not render this document.";
      });
    return () => {
      cancelled = true;
    };
  }, [buffer]);
  if (error) return <div className="axo-binary-error">{error}</div>;
  if (!buffer) return <div className="axo-binary-loading">Loading document…</div>;
  return <div ref={containerRef} className="axo-binary-preview axo-docx-preview" />;
}

function PdfPreview({ url }: { url: string }) {
  const containerRef = useRef<HTMLDivElement>(null);
  const { buffer, error } = useArrayBuffer(url);
  useEffect(() => {
    if (!buffer || !containerRef.current) return;
    const container = containerRef.current;
    container.innerHTML = "";
    let cancelled = false;
    // pdf.js draws each page to a canvas so the preview works on mobile
    // WebViews that cannot show a PDF inside an iframe.
    void Promise.all([
      import("pdfjs-dist"),
      import("pdfjs-dist/build/pdf.worker.min.js?url"),
    ])
      .then(async ([pdfjs, worker]) => {
        pdfjs.GlobalWorkerOptions.workerSrc = worker.default;
        const document = await pdfjs.getDocument({ data: buffer.slice(0) }).promise;
        if (cancelled) return;
        const total = document.numPages;
        const limit = Math.min(total, 12);
        for (let number = 1; number <= limit; number += 1) {
          if (cancelled) break;
          const page = await document.getPage(number);
          const viewport = page.getViewport({ scale: 1.7 });
          const canvas = window.document.createElement("canvas");
          canvas.className = "axo-pdf-page";
          canvas.width = Math.floor(viewport.width);
          canvas.height = Math.floor(viewport.height);
          const context = canvas.getContext("2d");
          if (!context) continue;
          await page.render({ canvasContext: context, viewport }).promise;
          if (!cancelled) container.appendChild(canvas);
        }
        if (!cancelled && total > limit) {
          const note = window.document.createElement("div");
          note.className = "axo-pdf-more";
          note.textContent = `Showing ${limit} of ${total} pages. Download the file for all pages.`;
          container.appendChild(note);
        }
      })
      .catch(() => {
        if (!cancelled) container.textContent = "Could not render this PDF.";
      });
    return () => {
      cancelled = true;
    };
  }, [buffer]);
  if (error) return <div className="axo-binary-error">{error}</div>;
  if (!buffer) return <div className="axo-binary-loading">Loading PDF…</div>;
  return <div ref={containerRef} className="axo-binary-preview axo-pdf-preview" />;
}

function XlsxPreview({ url }: { url: string }) {
  const { buffer, error } = useArrayBuffer(url);
  const [html, setHtml] = useState<string>("");
  useEffect(() => {
    if (!buffer) return;
    let cancelled = false;
    // xlsx is loaded on demand so chat boot stays light.
    void import("xlsx")
      .then((XLSX) => {
        if (cancelled) return;
        const workbook = XLSX.read(buffer, { type: "array" });
        const firstSheet = workbook.SheetNames[0];
        const sheet = workbook.Sheets[firstSheet];
        setHtml(XLSX.utils.sheet_to_html(sheet));
      })
      .catch(() => {
        if (!cancelled) setHtml("");
      });
    return () => {
      cancelled = true;
    };
  }, [buffer]);
  if (error) return <div className="axo-binary-error">{error}</div>;
  if (!buffer) return <div className="axo-binary-loading">Loading sheet…</div>;
  if (!html) return <div className="axo-binary-loading">Rendering sheet…</div>;
  return (
    <div
      className="axo-binary-preview axo-xlsx-preview"
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
}

function PptxPreview({ url }: { url: string }) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const viewerRef = useRef<PptxViewerLike | null>(null);
  const { buffer, error } = useArrayBuffer(url);
  const [slideCount, setSlideCount] = useState(0);
  const [current, setCurrent] = useState(0);

  useEffect(() => {
    if (!buffer || !canvasRef.current) return;
    let cancelled = false;
    let viewer: PptxViewerLike | null = null;
    // pptxviewjs is loaded on demand for the same reason as xlsx.
    void import("pptxviewjs")
      .then(async ({ PPTXViewer }) => {
        if (cancelled || !canvasRef.current) return;
        viewer = new PPTXViewer({ canvas: canvasRef.current }) as unknown as PptxViewerLike;
        viewerRef.current = viewer;
        await viewer.loadFile(buffer);
        if (cancelled) return;
        setSlideCount(viewer.getSlideCount());
        setCurrent(0);
        await viewer.render(canvasRef.current, { slideIndex: 0 });
      })
      .catch(() => {
        if (!cancelled && canvasRef.current) {
          const ctx = canvasRef.current.getContext("2d");
          ctx?.clearRect(0, 0, canvasRef.current.width, canvasRef.current.height);
        }
      });
    return () => {
      cancelled = true;
      viewer?.destroy();
      viewerRef.current = null;
    };
  }, [buffer]);

  const go = async (index: number) => {
    const viewer = viewerRef.current;
    const canvas = canvasRef.current;
    if (!viewer || !canvas) return;
    const next = Math.max(0, Math.min(slideCount - 1, index));
    await viewer.render(canvas, { slideIndex: next });
    setCurrent(next);
  };

  if (error) return <div className="axo-binary-error">{error}</div>;
  if (!buffer) return <div className="axo-binary-loading">Loading slides…</div>;
  return (
    <div className="axo-binary-preview axo-pptx-preview">
      <canvas ref={canvasRef} width={960} height={540} />
      {slideCount > 1 ? (
        <div className="axo-pptx-nav">
          <button type="button" className="axo-btn axo-btn-small axo-btn-ghost" onClick={() => void go(current - 1)} disabled={current <= 0}>
            Prev
          </button>
          <span>
            {current + 1} / {slideCount}
          </span>
          <button
            type="button"
            className="axo-btn axo-btn-small axo-btn-ghost"
            onClick={() => void go(current + 1)}
            disabled={current >= slideCount - 1}
          >
            Next
          </button>
        </div>
      ) : null}
    </div>
  );
}

export function BinaryPreview({ path, url }: Props) {
  const resolvedUrl = url || api.fileUrl(path);
  const ext = path.split(".").pop()?.toLowerCase();
  if (ext === "pdf") return <PdfPreview url={resolvedUrl} />;
  if (ext === "docx") return <DocxPreview url={resolvedUrl} />;
  if (ext === "xlsx" || ext === "csv") return <XlsxPreview url={resolvedUrl} />;
  if (ext === "pptx") return <PptxPreview url={resolvedUrl} />;
  return <div className="axo-binary-loading">No preview available.</div>;
}
