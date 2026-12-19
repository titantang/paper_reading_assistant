import { useCallback, useEffect, useRef, useState } from "react";
import type { Backend } from "../../lib/backend";
import { normalizeError } from "../../lib/errors";
import type { PaperSummary } from "../library/types";
import { useLibraryStore } from "../library/libraryStore";
import { PdfViewer } from "./PdfViewer";
import type { DocumentTextModel } from "./text/types";
import {
  adjustZoom,
  MAX_ZOOM,
  MIN_ZOOM,
  zoomFromProgress,
} from "./pageLayout";
import type {
  AppErrorEnvelope,
  PageTextSelection,
  ReaderPageProgress,
  ReadingProgress,
  SaveReadingProgressRequest,
  ViewMode,
} from "./types";

export const PROGRESS_SAVE_DEBOUNCE_MS = 300;

const VIEW_MODES: Array<{ key: ViewMode; label: string }> = [
  { key: "original", label: "原文" },
  { key: "bilingual", label: "双语" },
  { key: "translated", label: "译文" },
];

function viewModeLabel(mode: ViewMode): string {
  return VIEW_MODES.find((entry) => entry.key === mode)?.label ?? "双语";
}

export interface ReaderPageProps {
  paper: PaperSummary;
  backend: Backend;
  onClose: () => void;
  onOpenSettings?: () => void;
}

export function ReaderPage({
  paper,
  backend,
  onClose,
  onOpenSettings,
}: ReaderPageProps) {
  const applyPaperUpdate = useLibraryStore((state) => state.applyPaperUpdate);
  const beginEditMetadata = useLibraryStore((state) => state.beginEditMetadata);
  const [status, setStatus] = useState<"opening" | "ready" | "error">("opening");
  const [openError, setOpenError] = useState<AppErrorEnvelope | null>(null);
  const [saveError, setSaveError] = useState<AppErrorEnvelope | null>(null);
  const [progress, setProgress] = useState<ReadingProgress | null>(null);
  const [pageCount, setPageCount] = useState<number>(paper.pageCount ?? 0);
  const [selection, setSelection] = useState<PageTextSelection | null>(null);
  const [textModel, setTextModel] = useState<DocumentTextModel | null>(null);
  const [openAttempt, setOpenAttempt] = useState(0);
  const [viewerKey, setViewerKey] = useState(0);

  const progressRef = useRef<ReadingProgress | null>(null);
  const dirtyRef = useRef(false);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const mountedRef = useRef(true);
  const saveChainRef = useRef<Promise<void>>(Promise.resolve());

  const applyProgressState = useCallback((next: ReadingProgress | null) => {
    progressRef.current = next;
    if (mountedRef.current) {
      setProgress(next);
    }
  }, []);

  const flushProgress = useCallback(async () => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    const snapshot = progressRef.current;
    if (!snapshot || !dirtyRef.current) {
      await saveChainRef.current.catch(() => {});
      return;
    }
    dirtyRef.current = false;
    const request: SaveReadingProgressRequest = {
      paperId: paper.id,
      pageIndex: snapshot.pageIndex,
      pageOffset: snapshot.pageOffset,
      viewMode: snapshot.viewMode,
      zoom: snapshot.zoom,
    };
    const save = saveChainRef.current.then(async () => {
      try {
        const saved = await backend.saveReadingProgress(request);
        if (mountedRef.current) {
          const current = progressRef.current;
          if (current) {
            progressRef.current = {
              ...current,
              lastOpenedAt: saved.lastOpenedAt,
              updatedAt: saved.updatedAt,
            };
            setProgress(progressRef.current);
          }
          setSaveError(null);
        }
      } catch (error) {
        dirtyRef.current = true;
        if (mountedRef.current) {
          setSaveError(normalizeError(error));
        }
      }
    });
    saveChainRef.current = save;
    await save;
    if (dirtyRef.current && timerRef.current === null && mountedRef.current) {
      timerRef.current = setTimeout(() => {
        timerRef.current = null;
        void flushProgress();
      }, PROGRESS_SAVE_DEBOUNCE_MS);
    }
  }, [backend, paper.id]);

  const scheduleSave = useCallback(
    (next: ReadingProgress) => {
      applyProgressState(next);
      dirtyRef.current = true;
      if (timerRef.current !== null) {
        clearTimeout(timerRef.current);
      }
      timerRef.current = setTimeout(() => {
        timerRef.current = null;
        void flushProgress();
      }, PROGRESS_SAVE_DEBOUNCE_MS);
    },
    [applyProgressState, flushProgress],
  );

  // Open the Paper and restore persisted Reading Progress.
  useEffect(() => {
    let cancelled = false;
    setStatus("opening");
    setOpenError(null);
    setSelection(null);
    setTextModel(null);
    progressRef.current = null;
    dirtyRef.current = false;
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    backend
      .openPaper(paper.id)
      .then((opened) => {
        if (cancelled) {
          return;
        }
        progressRef.current = opened.progress;
        setProgress(opened.progress);
        setPageCount(opened.paper.pageCount ?? 0);
        applyPaperUpdate(opened.paper);
        setStatus("ready");
      })
      .catch((error: unknown) => {
        if (cancelled) {
          return;
        }
        setOpenError(normalizeError(error));
        setStatus("error");
      });
    return () => {
      cancelled = true;
    };
  }, [applyPaperUpdate, backend, openAttempt, paper.id]);

  // Flush progress on unmount if it was not already flushed by the back button.
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (timerRef.current !== null) {
        clearTimeout(timerRef.current);
        timerRef.current = null;
      }
      const snapshot = progressRef.current;
      if (snapshot && dirtyRef.current) {
        dirtyRef.current = false;
        void backend
          .saveReadingProgress({
            paperId: paper.id,
            pageIndex: snapshot.pageIndex,
            pageOffset: snapshot.pageOffset,
            viewMode: snapshot.viewMode,
            zoom: snapshot.zoom,
          })
          .catch(() => {
            // Closing the reader must not trap the user on a failed save.
          });
      }
    };
  }, [backend, paper.id]);

  const handleBack = async () => {
    await flushProgress();
    onClose();
  };

  const handleModeChange = (mode: ViewMode) => {
    const current = progressRef.current;
    if (!current || current.viewMode === mode) {
      return;
    }
    // Translation Mode only changes presentation; it never triggers translation.
    scheduleSave({ ...current, viewMode: mode });
  };

  const handleZoom = (direction: 1 | -1) => {
    const current = progressRef.current;
    if (!current) {
      return;
    }
    const currentZoom = zoomFromProgress(current.zoom);
    const nextZoom = adjustZoom(currentZoom, direction);
    if (nextZoom === currentZoom) {
      return;
    }
    scheduleSave({ ...current, zoom: nextZoom });
  };

  const handleProgressChange = (reported: ReaderPageProgress) => {
    const current = progressRef.current;
    if (!current) {
      return;
    }
    if (
      current.pageIndex === reported.pageIndex &&
      Math.abs(current.pageOffset - reported.pageOffset) < 0.001
    ) {
      return;
    }
    scheduleSave({
      ...current,
      pageIndex: reported.pageIndex,
      pageOffset: reported.pageOffset,
    });
  };

  const currentMode = progress?.viewMode ?? "bilingual";
  const currentZoom = zoomFromProgress(progress?.zoom ?? null);
  const currentPage = progress?.pageIndex ?? 0;

  return (
    <main className="reader-view" data-view-mode={currentMode}>
      <header className="reader-header">
        <button
          type="button"
          className="secondary-button reader-back"
          onClick={() => void handleBack()}
        >
          文库
        </button>
        <h1 className="reader-title">{paper.title}</h1>
        {status === "ready" && progress ? (
          <div className="reader-controls">
            <div className="mode-seg" role="group" aria-label="阅读模式">
              {VIEW_MODES.map((mode) => (
                <button
                  key={mode.key}
                  type="button"
                  className={currentMode === mode.key ? "on" : undefined}
                  aria-pressed={currentMode === mode.key}
                  data-mode={mode.key}
                  onClick={() => handleModeChange(mode.key)}
                >
                  {mode.label}
                </button>
              ))}
            </div>
            <div className="zoom-controls" role="group" aria-label="缩放">
              <button
                type="button"
                aria-label="缩小"
                onClick={() => handleZoom(-1)}
                disabled={currentZoom <= MIN_ZOOM}
              >
                A−
              </button>
              <span className="zoom-level" aria-live="polite">
                {Math.round(currentZoom * 100)}%
              </span>
              <button
                type="button"
                aria-label="放大"
                onClick={() => handleZoom(1)}
                disabled={currentZoom >= MAX_ZOOM}
              >
                A＋
              </button>
            </div>
            <span className="page-indicator" aria-live="polite">
              第 {currentPage + 1}
              {pageCount > 0 ? ` / ${pageCount}` : ""} 页
            </span>
          </div>
        ) : null}
        <button
          type="button"
          className="secondary-button"
          aria-label="论文信息：编辑元数据"
          onClick={() => beginEditMetadata(paper)}
        >
          论文信息
        </button>
        {onOpenSettings ? (
          <button
            type="button"
            className="secondary-button"
            onClick={onOpenSettings}
          >
            设置
          </button>
        ) : null}
      </header>

      <p className="view-mode-note">
        当前视图：{viewModeLabel(currentMode)}（仅切换呈现，不触发翻译）
      </p>

      {selection ? (
        <p className="selection-status" role="status" aria-live="polite">
          选区：第 {selection.pageIndex + 1} 页，字符 {selection.textStart}–
          {selection.textEnd}（{selection.quoteExact.length} 字符）
        </p>
      ) : null}

      {textModel && textModel.scannedPages.length > 0 ? (
        <p className="scanned-page-notice" role="status" aria-live="polite">
          检测到扫描页（无文本层），已跳过翻译：第{" "}
          {textModel.scannedPages.map((pageIndex) => pageIndex + 1).join("、")}{" "}
          页
        </p>
      ) : null}

      {saveError ? (
        <p role="alert" className="reader-save-error">
          阅读进度保存失败：{saveError.message}
        </p>
      ) : null}

      {status === "opening" ? (
        <p role="status" className="reader-status">
          正在打开论文…
        </p>
      ) : null}

      {status === "error" && openError ? (
        <section role="alert" className="reader-error">
          <p>{openError.message}</p>
          <p className="error-kind">
            错误类型：<span>{openError.kind}</span>
          </p>
          <button
            type="button"
            onClick={() => setOpenAttempt((attempt) => attempt + 1)}
          >
            重试
          </button>
        </section>
      ) : null}

      {status === "ready" && progress ? (
        <PdfViewer
          key={viewerKey}
          backend={backend}
          paperId={paper.id}
          viewMode={progress.viewMode}
          zoom={currentZoom}
          initialPageIndex={progress.pageIndex}
          initialPageOffset={progress.pageOffset}
          onProgressChange={handleProgressChange}
          onDocumentLoaded={setPageCount}
          onSelectionChange={setSelection}
          onTextModelLoaded={setTextModel}
          onRetry={() => setViewerKey((key) => key + 1)}
        />
      ) : null}
    </main>
  );
}
