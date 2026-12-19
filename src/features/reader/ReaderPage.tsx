import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Backend } from "../../lib/backend";
import { FocusTrap } from "../../lib/FocusTrap";
import {
  isSettingsAction,
  normalizeError,
  parseSettingsAction,
  type SettingsSection,
} from "../../lib/errors";
import type { PaperSummary } from "../library/types";
import { useLibraryStore } from "../library/libraryStore";
import { SyncStatusCapsule } from "../obsidian/SyncStatusCapsule";
import { useObsidianStore } from "../obsidian/obsidianStore";
import { PrivacyDisclosureModal } from "../settings/PrivacyDisclosureModal";
import type { ProviderSummary } from "../settings/types";
import { PdfViewer } from "./PdfViewer";
import { ReadingFlow } from "./flow/ReadingFlow";
import {
  adjustReadingFontScale,
  findFlowBlockById,
  findNearestBlockForPageOffset,
  MAX_READING_FONT_SCALE,
  MIN_READING_FONT_SCALE,
  pageOffsetForBlock,
  readingFontScaleFromProgress,
} from "./flow/readingFlowProgress";
import { useReaderPdfDocument } from "./pdfDocument";
import { AiDrawer, type AiPendingModel } from "./ai/AiDrawer";
import type {
  AiAnchorInput,
  AiAnchorSnapshot,
  AiAskRequest,
  AiContextOptions,
  AiEvent,
  AiExcerptView,
  AiPayloadPreview,
  AiPreviewRequest,
  AiRouteInfo,
  AiRunResult,
  AiThreadDetail,
  AiThreadSummary,
} from "./ai/types";
import { HighlightPopover } from "./annotations/HighlightPopover";
import {
  HIGHLIGHT_COLOR_KEYS,
  HIGHLIGHT_COLOR_LABELS,
  type AnnotationSnapshot,
  type Highlight,
  type HighlightColorKey,
} from "./annotations/types";
import type { DocumentTextModel } from "./text/types";
import {
  applyTranslationEvent,
  applyCachedTranslations,
  failPendingBlocks,
  findBlockPageIndex,
  isPageTranslationDone,
  prepareBlocksForRetry,
  preparePageForTranslation,
  summarizePageStates,
  toggleBlockExpanded,
} from "./translation/state";
import type {
  SelectionTranslationResult,
  TranslationEvent,
  TranslationPriority,
  TranslationRouteInfo,
  TranslationStateMap,
  WholePaperEvent,
  WholePaperPlan,
  WholePaperSummary,
} from "./translation/types";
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
export const PREFETCH_DELAY_MS = 300;
const DEFAULT_AI_QUESTION = "请解释这段内容。";

function hasEnabledContextOptions(options?: AiContextOptions | null): boolean {
  return Boolean(
    options &&
      (options.includeAdjacentBlocks ||
        options.includeCurrentPage ||
        options.includeFullPaper),
  );
}

function normalizeContextOptions(
  options?: AiContextOptions | null,
): AiContextOptions {
  return {
    includeAdjacentBlocks: Boolean(options?.includeAdjacentBlocks),
    includeCurrentPage: Boolean(options?.includeCurrentPage),
    includeFullPaper: Boolean(options?.includeFullPaper),
  };
}

const VIEW_MODES: Array<{ key: ViewMode; label: string }> = [
  { key: "original", label: "原文" },
  { key: "bilingual", label: "双语" },
  { key: "translated", label: "译文" },
];

function viewModeLabel(mode: ViewMode): string {
  return VIEW_MODES.find((entry) => entry.key === mode)?.label ?? "双语";
}

interface ActiveRun {
  priority: TranslationPriority;
  jobId: string | null;
  promise: Promise<void>;
}

interface PendingTranslation {
  pageIndex: number;
  priority: TranslationPriority;
  blockIds?: string[];
}

type PendingAfterDisclosure =
  | ({ kind: "page" } & PendingTranslation)
  | { kind: "whole" }
  | { kind: "selection"; text: string }
  | { kind: "ai"; run: () => void };

interface WholePaperRunState {
  jobId: string | null;
  status: "running" | "paused" | "completed";
  summary: WholePaperSummary | null;
}

interface SelectionTranslationState {
  quote: string;
  status: "loading" | "done" | "error";
  result: SelectionTranslationResult | null;
  error: AppErrorEnvelope | null;
}

function findHighlightForSelection(
  snapshot: AnnotationSnapshot | null,
  paperId: string,
  selection: PageTextSelection,
): Highlight | null {
  if (!snapshot) return null;
  const exact = snapshot.highlights.find(
    (highlight) =>
      highlight.paperId === paperId &&
      highlight.pageIndex === selection.pageIndex &&
      highlight.textStart === selection.textStart &&
      highlight.textEnd === selection.textEnd,
  );
  if (exact) return exact;
  // Reading Flow and Original mode compute page-level offsets from different
  // text sources; reuse an existing Highlight for the same source quote.
  return (
    snapshot.highlights.find(
      (highlight) =>
        highlight.paperId === paperId &&
        highlight.pageIndex === selection.pageIndex &&
        highlight.quoteExact === selection.quoteExact,
    ) ?? null
  );
}

function progressSaveRequest(
  paperId: string,
  snapshot: ReadingProgress,
): SaveReadingProgressRequest {
  return {
    paperId,
    pageIndex: snapshot.pageIndex,
    pageOffset: snapshot.pageOffset,
    viewMode: snapshot.viewMode,
    zoom: snapshot.zoom,
    readingFontScale: snapshot.readingFontScale ?? null,
    readingFlowBlockId: snapshot.readingFlowBlockId ?? null,
    readingFlowBlockOffset: snapshot.readingFlowBlockOffset ?? null,
  };
}

function translationSnapshotForSelection(
  selection: PageTextSelection,
  page: { blocks: Array<{ id: string; text: string }> } | null | undefined,
  states: TranslationStateMap,
): string | null {
  if (!page) return null;
  const quote = selection.quoteExact.trim();
  if (!quote) return null;
  for (const block of page.blocks) {
    const state = states[block.id];
    if (state?.status !== "translated" || !state.translatedText) continue;
    const blockText = block.text.trim();
    if (
      blockText.length > 0 &&
      (blockText === quote ||
        blockText.includes(quote) ||
        quote.includes(blockText))
    ) {
      return state.translatedText;
    }
  }
  return null;
}

export interface ReaderPageProps {
  paper: PaperSummary;
  backend: Backend;
  onClose: () => void;
  onOpenSettings?: (section?: SettingsSection) => void;
  autoTranslateCurrentPage?: boolean;
}

export function ReaderPage({
  paper,
  backend,
  onClose,
  onOpenSettings,
  autoTranslateCurrentPage = false,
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

  const [translationRoute, setTranslationRoute] =
    useState<TranslationRouteInfo | null>(null);
  const [translationRouteError, setTranslationRouteError] =
    useState<AppErrorEnvelope | null>(null);
  const [translationStates, setTranslationStates] =
    useState<TranslationStateMap>({});
  const [translationError, setTranslationError] =
    useState<AppErrorEnvelope | null>(null);
  const [visibleRun, setVisibleRun] = useState<{
    pageIndex: number;
    jobId: string | null;
  } | null>(null);
  const [disclosureOpen, setDisclosureOpen] = useState(false);
  const [disclosureProvider, setDisclosureProvider] =
    useState<ProviderSummary | null>(null);
  const [disclosureBusy, setDisclosureBusy] = useState(false);
  const [disclosureError, setDisclosureError] =
    useState<AppErrorEnvelope | null>(null);
  const [wholeDialogOpen, setWholeDialogOpen] = useState(false);
  const [wholePlan, setWholePlan] = useState<WholePaperPlan | null>(null);
  const [wholePlanLoading, setWholePlanLoading] = useState(false);
  const [wholePlanError, setWholePlanError] =
    useState<AppErrorEnvelope | null>(null);
  const [wholeRun, setWholeRun] = useState<WholePaperRunState | null>(null);
  const [selectionTranslation, setSelectionTranslation] =
    useState<SelectionTranslationState | null>(null);
  const [switchingProvider, setSwitchingProvider] = useState(false);
  const [annotations, setAnnotations] = useState<AnnotationSnapshot | null>(null);
  const [annotationError, setAnnotationError] =
    useState<AppErrorEnvelope | null>(null);
  const [annotationBusy, setAnnotationBusy] = useState(false);
  const [annotationNotice, setAnnotationNotice] = useState<string | null>(null);
  const [activeHighlightId, setActiveHighlightId] = useState<string | null>(
    null,
  );
  const [autoFocusNote, setAutoFocusNote] = useState(false);
  const [selectionRejected, setSelectionRejected] = useState<string | null>(
    null,
  );
  const [pageRotation, setPageRotation] = useState<0 | 90 | 180 | 270>(0);

  const [aiOpen, setAiOpen] = useState(false);
  const [aiAnchorInput, setAiAnchorInput] = useState<AiAnchorInput | null>(null);
  const [aiAnchor, setAiAnchor] = useState<AiAnchorSnapshot | null>(null);
  const [aiThread, setAiThread] = useState<AiThreadDetail | null>(null);
  const [aiThreads, setAiThreads] = useState<AiThreadSummary[]>([]);
  const [aiRoute, setAiRoute] = useState<AiRouteInfo | null>(null);
  const [aiRouteError, setAiRouteError] =
    useState<AppErrorEnvelope | null>(null);
  const [aiPreview, setAiPreview] = useState<AiPayloadPreview | null>(null);
  const [aiBusy, setAiBusy] = useState(false);
  const [aiStreamingAssistantId, setAiStreamingAssistantId] = useState<
    string | null
  >(null);
  const [aiStreamingJobId, setAiStreamingJobId] = useState<string | null>(null);
  const [aiError, setAiError] = useState<AppErrorEnvelope | null>(null);
  const [aiPendingModel, setAiPendingModel] = useState<AiPendingModel | null>(
    null,
  );
  const [aiProviders, setAiProviders] = useState<ProviderSummary[]>([]);
  const [aiProvidersLoaded, setAiProvidersLoaded] = useState(false);
  const [aiExcerpts, setAiExcerpts] = useState<AiExcerptView[]>([]);
  const [aiExcerptBusy, setAiExcerptBusy] = useState(false);
  const [aiExcerptError, setAiExcerptError] =
    useState<AppErrorEnvelope | null>(null);
  const [textExtractionError, setTextExtractionError] = useState<string | null>(
    null,
  );

  const pdfDocument = useReaderPdfDocument({
    backend,
    paperId: paper.id,
    enabled: status === "ready",
    retryToken: viewerKey,
    onDocumentLoaded: (count) => setPageCount(count),
    onTextModelLoaded: (model) => {
      textModelRef.current = model;
      setTextModel(model);
      setTextExtractionError(null);
    },
    onError: (envelope) => {
      setTextExtractionError(envelope.message);
    },
  });

  const progressRef = useRef<ReadingProgress | null>(null);
  const dirtyRef = useRef(false);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const mountedRef = useRef(true);
  const saveChainRef = useRef<Promise<void>>(Promise.resolve());

  const textModelRef = useRef<DocumentTextModel | null>(null);
  const translationRouteRef = useRef<TranslationRouteInfo | null>(null);
  const translationStatesRef = useRef<TranslationStateMap>({});
  const translationActivatedRef = useRef(false);
  const autoTriggeredRef = useRef(false);
  const cachedLoadedPagesRef = useRef<Set<number>>(new Set());
  const activeRunsRef = useRef<Map<number, ActiveRun>>(new Map());
  const pendingPrefetchPageRef = useRef<number | null>(null);
  const prefetchTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const prefetchReadyRef = useRef(false);
  const pumpPrefetchRef = useRef<() => void>(() => {});
  const pendingAfterDisclosureRef = useRef<PendingAfterDisclosure | null>(null);
  const wholePlanSeqRef = useRef(0);
  const wholeRunEntryRef = useRef<{ jobId: string | null } | null>(null);
  const wholeActiveRef = useRef(false);
  const selectionTranslationSeqRef = useRef(0);
  const selectionTranslationRef = useRef<SelectionTranslationState | null>(null);
  const wholeRunStateRef = useRef<WholePaperRunState | null>(null);
  const annotationsRef = useRef<AnnotationSnapshot | null>(null);
  const annotationChainRef = useRef<Promise<void>>(Promise.resolve());
  const annotationRequestSeqRef = useRef(0);
  const annotationAppliedSeqRef = useRef(0);
  const aiRouteRef = useRef<AiRouteInfo | null>(null);
  const aiThreadRef = useRef<AiThreadDetail | null>(null);
  const aiProvidersRef = useRef<ProviderSummary[]>([]);
  const aiPendingModelRef = useRef<AiPendingModel | null>(null);
  const aiAnchorInputRef = useRef<AiAnchorInput | null>(null);
  const aiRunSeqRef = useRef(0);
  const aiLookupSeqRef = useRef(0);
  const aiActiveJobRef = useRef<string | null>(null);

  textModelRef.current = textModel;
  aiRouteRef.current = aiRoute;
  aiThreadRef.current = aiThread;
  aiProvidersRef.current = aiProviders;
  aiPendingModelRef.current = aiPendingModel;
  aiAnchorInputRef.current = aiAnchorInput;
  translationRouteRef.current = translationRoute;
  translationStatesRef.current = translationStates;
  wholeRunStateRef.current = wholeRun;
  selectionTranslationRef.current = selectionTranslation;
  annotationsRef.current = annotations;

  const applyProgressState = useCallback((next: ReadingProgress | null) => {
    progressRef.current = next;
    if (mountedRef.current) {
      setProgress(next);
    }
  }, []);

  const notifyObsidianChange = useCallback(() => {
    void useObsidianStore.getState().notifyChange(backend, paper.id);
  }, [backend, paper.id]);

  const flushObsidian = useCallback(async () => {
    try {
      await useObsidianStore.getState().flush(backend, paper.id);
    } catch {
      // Closing/switching the reader must not trap the user on a sync error.
    }
  }, [backend, paper.id]);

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
    const request = progressSaveRequest(paper.id, snapshot);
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

  // Load translation route metadata (provider + local/cloud badge + privacy
  // state). This never triggers a Provider request.
  useEffect(() => {
    let cancelled = false;
    setTranslationRoute(null);
    setTranslationRouteError(null);
    backend
      .translationRoute(paper.id)
      .then((route) => {
        if (cancelled) return;
        translationRouteRef.current = route;
        setTranslationRoute(route);
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        setTranslationRouteError(normalizeError(error));
      });
    return () => {
      cancelled = true;
    };
  }, [backend, paper.id]);

  // Load AI explanation route metadata (explanation default provider/model and
  // prompt version). This is read-only and never calls a Provider.
  useEffect(() => {
    let cancelled = false;
    setAiRoute(null);
    setAiRouteError(null);
    backend
      .aiRouteInfo(paper.id)
      .then((route) => {
        if (cancelled) return;
        aiRouteRef.current = route;
        setAiRoute(route);
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        setAiRouteError(normalizeError(error));
      });
    return () => {
      cancelled = true;
    };
  }, [backend, paper.id]);

  const refreshAiProviders = useCallback(async () => {
    try {
      const snapshot = await backend.providersSnapshot();
      if (!mountedRef.current) return;
      aiProvidersRef.current = snapshot.providers;
      setAiProviders(snapshot.providers);
      setAiProvidersLoaded(true);
    } catch {
      // Provider list is only needed for the model switcher; surface errors
      // through the switcher's local state when applying a model.
    }
  }, [backend]);

  useEffect(() => {
    if (!aiOpen || aiProvidersLoaded) return;
    void refreshAiProviders();
  }, [aiOpen, aiProvidersLoaded, refreshAiProviders]);

  // Run a page translation (visible page or low-priority prefetch). State is
  // updated progressively from per-block backend events.
  const runTranslation = useCallback(
    (
      pageIndex: number,
      priority: TranslationPriority,
      blockIds?: string[],
    ): Promise<void> => {
      const model = textModelRef.current;
      const page = model?.pages.find((item) => item.pageIndex === pageIndex);
      if (!page || page.isScanned) {
        return Promise.resolve();
      }
      if (priority === "visible") {
        translationActivatedRef.current = true;
      }
      const existing = activeRunsRef.current.get(pageIndex);
      if (existing) {
        if (priority === "visible" && existing.priority !== "visible") {
          existing.priority = "visible";
          setTranslationStates((previous) =>
            blockIds
              ? prepareBlocksForRetry(blockIds, previous)
              : preparePageForTranslation(page, previous),
          );
          setVisibleRun({ pageIndex, jobId: existing.jobId });
        }
        return existing.promise;
      }

      const route = translationRouteRef.current;
      if (!route) {
        setTranslationError({
          kind: "internal",
          message: "正在读取翻译配置，请稍后重试",
        });
        return Promise.resolve();
      }
      if (!route.configured) {
        setTranslationError({
          kind: "validation",
          message:
            route.message ??
            "尚未配置翻译默认；请在设置中选择 Provider 与模型",
          field: "taskDefaults",
          action: route.action ?? "open_settings:providers",
        });
        return Promise.resolve();
      }
      const provider = route.provider;
      if (
        provider &&
        provider.cloud &&
        provider.privacy.requiresDisclosure &&
        !provider.privacy.acknowledged
      ) {
        pendingAfterDisclosureRef.current = {
          kind: "page",
          pageIndex,
          priority,
          blockIds,
        };
        setDisclosureProvider(provider);
        setDisclosureError(null);
        setDisclosureOpen(true);
        return Promise.resolve();
      }

      if (priority === "visible") {
        setTranslationError(null);
      }
      setTranslationStates((previous) =>
        blockIds
          ? prepareBlocksForRetry(blockIds, previous)
          : preparePageForTranslation(page, previous),
      );

      let resolveDone: () => void = () => {};
      const promise = new Promise<void>((resolve) => {
        resolveDone = resolve;
      });
      const entry: ActiveRun = { priority, jobId: null, promise };
      activeRunsRef.current.set(pageIndex, entry);
      if (priority === "visible") {
        setVisibleRun({ pageIndex, jobId: null });
      }

      void (async () => {
        try {
          await backend.translatePage(
            {
              paperId: paper.id,
              pageIndex,
              priority,
              blockIds: blockIds ?? null,
            },
            (event: TranslationEvent) => {
              if (!mountedRef.current) return;
              if (event.type === "started") {
                entry.jobId = event.jobId;
                setVisibleRun((current) =>
                  current && current.pageIndex === pageIndex
                    ? { ...current, jobId: event.jobId }
                    : current,
                );
              } else if (event.type === "block") {
                setTranslationStates((previous) =>
                  applyTranslationEvent(previous, event),
                );
              }
            },
          );
        } catch (error: unknown) {
          const envelope = normalizeError(error);
          if (!mountedRef.current) return;
          if (
            envelope.action === "show_privacy_disclosure" &&
            translationRouteRef.current?.provider
          ) {
            pendingAfterDisclosureRef.current = {
              kind: "page",
              pageIndex,
              priority,
              blockIds,
            };
            setDisclosureProvider(translationRouteRef.current.provider);
            setDisclosureError(null);
            setDisclosureOpen(true);
          } else {
            setTranslationError(envelope);
            setTranslationStates((previous) =>
              failPendingBlocks(previous, page, envelope),
            );
          }
        } finally {
          activeRunsRef.current.delete(pageIndex);
          if (mountedRef.current && priority === "visible") {
            setVisibleRun((current) =>
              current && current.pageIndex === pageIndex ? null : current,
            );
          }
          resolveDone();
          pumpPrefetchRef.current?.();
        }
      })();

      return promise;
    },
    [backend, paper.id],
  );

  // Low-priority next-page prefetch: debounced, skipped when complete/in-flight,
  // and deferred while a visible-page request is running.
  const pumpPrefetch = useCallback(() => {
    if (!prefetchReadyRef.current || wholeActiveRef.current) return;
    const pageIndex = pendingPrefetchPageRef.current;
    if (pageIndex === null) return;
    const model = textModelRef.current;
    const page = model?.pages.find((item) => item.pageIndex === pageIndex);
    if (!page || page.isScanned) {
      pendingPrefetchPageRef.current = null;
      prefetchReadyRef.current = false;
      return;
    }
    const anyVisible = Array.from(activeRunsRef.current.values()).some(
      (run) => run.priority === "visible",
    );
    if (anyVisible) {
      return;
    }
    if (activeRunsRef.current.has(pageIndex)) {
      pendingPrefetchPageRef.current = null;
      prefetchReadyRef.current = false;
      return;
    }
    if (isPageTranslationDone(page, translationStatesRef.current)) {
      pendingPrefetchPageRef.current = null;
      prefetchReadyRef.current = false;
      return;
    }
    pendingPrefetchPageRef.current = null;
    prefetchReadyRef.current = false;
    void runTranslation(pageIndex, "prefetch");
  }, [runTranslation]);

  useEffect(() => {
    pumpPrefetchRef.current = pumpPrefetch;
  }, [pumpPrefetch]);

  const scheduleNextPage = useCallback((pageIndex: number) => {
    if (wholeActiveRef.current) return;
    const model = textModelRef.current;
    if (!model) return;
    const page = model.pages.find((item) => item.pageIndex === pageIndex);
    if (!page || page.isScanned) return;
    if (activeRunsRef.current.has(pageIndex)) return;
    if (isPageTranslationDone(page, translationStatesRef.current)) return;
    pendingPrefetchPageRef.current = pageIndex;
    prefetchReadyRef.current = false;
    if (prefetchTimerRef.current !== null) {
      clearTimeout(prefetchTimerRef.current);
    }
    prefetchTimerRef.current = setTimeout(() => {
      prefetchTimerRef.current = null;
      prefetchReadyRef.current = true;
      pumpPrefetchRef.current?.();
    }, PREFETCH_DELAY_MS);
  }, []);

  // Open the Paper and restore persisted Reading Progress.
  useEffect(() => {
    let cancelled = false;
    setStatus("opening");
    setOpenError(null);
    setSelection(null);
    setTextModel(null);
    setTranslationStates({});
    setTranslationError(null);
    setVisibleRun(null);
    setWholeDialogOpen(false);
    setWholePlan(null);
    setWholePlanError(null);
    setWholeRun(null);
    setSelectionTranslation(null);
    setSwitchingProvider(false);
    setAnnotations(null);
    annotationsRef.current = null;
    setAnnotationError(null);
    setAnnotationBusy(false);
    setAnnotationNotice(null);
    setActiveHighlightId(null);
    setAutoFocusNote(false);
    setSelectionRejected(null);
    setAiOpen(false);
    setAiAnchorInput(null);
    aiAnchorInputRef.current = null;
    setAiAnchor(null);
    setAiThread(null);
    aiThreadRef.current = null;
    setAiThreads([]);
    setAiPreview(null);
    setAiBusy(false);
    setAiStreamingAssistantId(null);
    setAiStreamingJobId(null);
    setAiError(null);
    setAiPendingModel(null);
    aiPendingModelRef.current = null;
    setAiProviders([]);
    setAiProvidersLoaded(false);
    setAiExcerpts([]);
    setAiExcerptBusy(false);
    setAiExcerptError(null);
    setTextExtractionError(null);
    aiRunSeqRef.current += 1;
    aiLookupSeqRef.current += 1;
    if (aiActiveJobRef.current) {
      void backend.aiCancel(aiActiveJobRef.current).catch(() => {});
      aiActiveJobRef.current = null;
    }
    annotationRequestSeqRef.current = 0;
    annotationAppliedSeqRef.current = 0;
    annotationChainRef.current = Promise.resolve();
    wholePlanSeqRef.current += 1;
    selectionTranslationSeqRef.current += 1;
    wholeActiveRef.current = false;
    pendingAfterDisclosureRef.current = null;
    translationActivatedRef.current = false;
    autoTriggeredRef.current = false;
    cachedLoadedPagesRef.current.clear();
    pendingPrefetchPageRef.current = null;
    prefetchReadyRef.current = false;
    if (wholeRunEntryRef.current?.jobId) {
      void backend
        .translationCancel(wholeRunEntryRef.current.jobId)
        .catch(() => {});
    }
    wholeRunEntryRef.current = null;
    if (prefetchTimerRef.current !== null) {
      clearTimeout(prefetchTimerRef.current);
      prefetchTimerRef.current = null;
    }
    for (const run of activeRunsRef.current.values()) {
      if (run.jobId) {
        void backend.translationCancel(run.jobId).catch(() => {});
      }
    }
    activeRunsRef.current.clear();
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
        const restoredProgress: ReadingProgress = {
          ...opened.progress,
          readingFontScale: opened.progress.readingFontScale ?? null,
          readingFlowBlockId: opened.progress.readingFlowBlockId ?? null,
          readingFlowBlockOffset: opened.progress.readingFlowBlockOffset ?? null,
        };
        progressRef.current = restoredProgress;
        setProgress(restoredProgress);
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

  // Flush progress and cancel active translation jobs on unmount.
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (timerRef.current !== null) {
        clearTimeout(timerRef.current);
        timerRef.current = null;
      }
      if (prefetchTimerRef.current !== null) {
        clearTimeout(prefetchTimerRef.current);
        prefetchTimerRef.current = null;
      }
      for (const run of activeRunsRef.current.values()) {
        if (run.jobId) {
          void backend.translationCancel(run.jobId).catch(() => {});
        }
      }
      activeRunsRef.current.clear();
      if (wholeRunEntryRef.current?.jobId) {
        void backend
          .translationCancel(wholeRunEntryRef.current.jobId)
          .catch(() => {});
      }
      wholeRunEntryRef.current = null;
      wholeActiveRef.current = false;
      if (aiActiveJobRef.current) {
        void backend.aiCancel(aiActiveJobRef.current).catch(() => {});
        aiActiveJobRef.current = null;
      }
      const snapshot = progressRef.current;
      if (snapshot && dirtyRef.current) {
        dirtyRef.current = false;
        void backend
          .saveReadingProgress(progressSaveRequest(paper.id, snapshot))
          .catch(() => {
            // Closing the reader must not trap the user on a failed save.
          });
      }
    };
  }, [backend, paper.id]);

  useEffect(() => {
    const onBlur = () => {
      void flushObsidian();
    };
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("blur", onBlur);
    };
  }, [flushObsidian]);

  useEffect(
    () => () => {
      const paperId = paper.id;
      void (async () => {
        // Let child popover unmount cleanup enqueue its final note save, then
        // wait for the annotation chain before flushing Obsidian.
        await Promise.resolve();
        await annotationChainRef.current.catch(() => {});
        await useObsidianStore.getState().flush(backend, paperId);
      })();
    },
    [backend, paper.id],
  );

  const paperMetaKey = `${paper.title}\u0000${paper.authors.join("\u0000")}\u0000${paper.year ?? ""}\u0000${paper.venue ?? ""}\u0000${paper.doi ?? ""}\u0000${paper.arxiv ?? ""}\u0000${paper.tags.join("\u0000")}`;
  const paperMetaKeyRef = useRef(paperMetaKey);
  useEffect(() => {
    if (paperMetaKeyRef.current === paperMetaKey) return;
    paperMetaKeyRef.current = paperMetaKey;
    notifyObsidianChange();
  }, [paperMetaKey, notifyObsidianChange]);

  const handleBack = async () => {
    await flushProgress();
    await flushObsidian();
    onClose();
  };

  const handleModeChange = (mode: ViewMode) => {
    const current = progressRef.current;
    if (!current || current.viewMode === mode) {
      return;
    }
    // Translation Mode only changes presentation; it never triggers translation.
    let next: ReadingProgress = { ...current, viewMode: mode };
    if (current.viewMode === "original" && mode !== "original") {
      // Original -> Reading Flow: locate current page's nearest Text Block
      // instead of jumping to the page top or a stale flow anchor.
      const page = textModelRef.current?.pages.find(
        (item) => item.pageIndex === current.pageIndex,
      );
      const nearest = findNearestBlockForPageOffset(page, current.pageOffset);
      if (nearest) {
        next = {
          ...next,
          readingFlowBlockId: nearest.id,
          readingFlowBlockOffset: 0,
          pageOffset: pageOffsetForBlock(nearest, 0),
        };
      } else {
        next = {
          ...next,
          readingFlowBlockId: null,
          readingFlowBlockOffset: null,
        };
      }
    } else if (current.viewMode !== "original" && mode === "original") {
      // Reading Flow -> Original: land on the page offset of the current
      // anchor Text Block, not the page top.
      const blockEntry = findFlowBlockById(
        textModelRef.current?.pages ?? [],
        current.readingFlowBlockId,
      );
      if (blockEntry) {
        next = {
          ...next,
          pageIndex: blockEntry.pageIndex,
          pageOffset: pageOffsetForBlock(
            blockEntry.block,
            current.readingFlowBlockOffset ?? 0,
          ),
        };
      }
    }
    scheduleSave(next);
  };

  const handleZoom = (direction: 1 | -1) => {
    const current = progressRef.current;
    if (!current) {
      return;
    }
    if (current.viewMode === "original") {
      const currentZoom = zoomFromProgress(current.zoom);
      const nextZoom = adjustZoom(currentZoom, direction);
      if (nextZoom === currentZoom) {
        return;
      }
      scheduleSave({ ...current, zoom: nextZoom });
      return;
    }
    // Reading Flow uses one shared source+translation font scale persisted
    // separately from Original mode's PDF zoom.
    const currentScale = readingFontScaleFromProgress(current.readingFontScale);
    const nextScale = adjustReadingFontScale(currentScale, direction);
    if (nextScale === currentScale) {
      return;
    }
    scheduleSave({ ...current, readingFontScale: nextScale });
  };

  const handleProgressChange = (reported: ReaderPageProgress) => {
    const current = progressRef.current;
    if (!current) {
      return;
    }
    const nextFlowBlockId =
      reported.flowBlockId !== undefined
        ? reported.flowBlockId
        : current.readingFlowBlockId;
    const nextFlowBlockOffset =
      reported.flowBlockOffset !== undefined
        ? reported.flowBlockOffset
        : current.readingFlowBlockOffset;
    const flowBlockUnchanged =
      nextFlowBlockId === current.readingFlowBlockId &&
      Math.abs(
        (nextFlowBlockOffset ?? 0) - (current.readingFlowBlockOffset ?? 0),
      ) < 0.001;
    if (
      current.pageIndex === reported.pageIndex &&
      Math.abs(current.pageOffset - reported.pageOffset) < 0.001 &&
      flowBlockUnchanged
    ) {
      return;
    }
    scheduleSave({
      ...current,
      pageIndex: reported.pageIndex,
      pageOffset: reported.pageOffset,
      readingFlowBlockId: nextFlowBlockId ?? null,
      readingFlowBlockOffset: nextFlowBlockOffset ?? null,
    });
    if (translationActivatedRef.current) {
      scheduleNextPage(reported.pageIndex + 1);
    }
  };

  const handleSwitchToOriginalAtPage = useCallback((pageIndex: number) => {
    const current = progressRef.current;
    if (!current) return;
    const blockEntry = findFlowBlockById(
      textModelRef.current?.pages ?? [],
      current.readingFlowBlockId,
    );
    scheduleSave({
      ...current,
      viewMode: "original",
      pageIndex,
      pageOffset:
        blockEntry && blockEntry.pageIndex === pageIndex
          ? pageOffsetForBlock(
              blockEntry.block,
              current.readingFlowBlockOffset ?? 0,
            )
          : 0,
    });
  }, [scheduleSave]);

  const handleRetryBlock = useCallback(
    (blockId: string) => {
      const model = textModelRef.current;
      const pageIndex =
        (model ? findBlockPageIndex(model.pages, blockId) : null) ??
        progressRef.current?.pageIndex ??
        0;
      void runTranslation(pageIndex, "visible", [blockId]);
    },
    [runTranslation],
  );

  const handleToggleBlockExpanded = useCallback((blockId: string) => {
    setTranslationStates((previous) =>
      toggleBlockExpanded(previous, blockId),
    );
  }, []);

  const handleCancelTranslation = () => {
    const jobId = visibleRun?.jobId;
    if (!jobId) return;
    void backend.translationCancel(jobId).catch(() => {});
  };

  const openWholePaperDialog = useCallback(() => {
    setWholeDialogOpen(true);
    setWholePlan(null);
    setWholePlanError(null);
    setWholePlanLoading(true);
    const seq = ++wholePlanSeqRef.current;
    backend
      .translationWholePaperPlan(paper.id)
      .then((plan) => {
        if (!mountedRef.current || seq !== wholePlanSeqRef.current) return;
        setWholePlan(plan);
      })
      .catch((error: unknown) => {
        if (!mountedRef.current || seq !== wholePlanSeqRef.current) return;
        setWholePlanError(normalizeError(error));
      })
      .finally(() => {
        if (!mountedRef.current || seq !== wholePlanSeqRef.current) return;
        setWholePlanLoading(false);
      });
  }, [backend, paper.id]);

  const startWholePaper = useCallback(async () => {
    const route = translationRouteRef.current;
    if (!route) {
      setTranslationError({
        kind: "internal",
        message: "正在读取翻译配置，请稍后重试",
      });
      return;
    }
    const pendingBlocks = wholePlan?.pendingBlocks ?? 1;
    if (!route.configured && pendingBlocks > 0) {
      setTranslationError({
        kind: "validation",
        message:
          route.message ??
          "尚未配置翻译默认；请在设置中选择 Provider 与模型",
        field: "taskDefaults",
        action: route.action ?? "open_settings:providers",
      });
      return;
    }
    const provider = route.provider;
    if (
      provider &&
      provider.cloud &&
      provider.privacy.requiresDisclosure &&
      !provider.privacy.acknowledged
    ) {
      pendingAfterDisclosureRef.current = { kind: "whole" };
      setWholeDialogOpen(false);
      setDisclosureProvider(provider);
      setDisclosureError(null);
      setDisclosureOpen(true);
      return;
    }
    setWholeDialogOpen(false);
    setTranslationError(null);
    if (prefetchTimerRef.current !== null) {
      clearTimeout(prefetchTimerRef.current);
      prefetchTimerRef.current = null;
    }
    pendingPrefetchPageRef.current = null;
    prefetchReadyRef.current = false;
    const model = textModelRef.current;
    if (model) {
      setTranslationStates((previous) => {
        let next = previous;
        for (const page of model.pages) {
          if (!page.isScanned) {
            next = preparePageForTranslation(page, next);
          }
        }
        return next;
      });
    }
    wholeActiveRef.current = true;
    const entry = { jobId: null as string | null };
    wholeRunEntryRef.current = entry;
    setWholeRun({ jobId: null, status: "running", summary: null });
    try {
      const summary = await backend.translateWholePaper(
        paper.id,
        (event: WholePaperEvent) => {
          if (!mountedRef.current) return;
          if (event.type === "started") {
            entry.jobId = event.jobId;
            setWholeRun((current) =>
              current && current.status === "running"
                ? { ...current, jobId: event.jobId }
                : current,
            );
          } else if (event.type === "block") {
            if (
              event.status === "error" &&
              event.error?.kind === "cancelled"
            ) {
              // Paused/cancelled work returns to queued so resume reuses
              // completed translations without showing false failures.
              setTranslationStates((previous) => ({
                ...previous,
                [event.blockId]: {
                  status: "queued",
                  translatedText: null,
                  skipReason: null,
                  error: null,
                  cached: false,
                  expanded: previous[event.blockId]?.expanded ?? false,
                },
              }));
            } else {
              setTranslationStates((previous) =>
                applyTranslationEvent(previous, event),
              );
              if (event.status === "error" && event.error) {
                setTranslationError(event.error);
              }
            }
          }
        },
      );
      if (!mountedRef.current) return;
      wholeRunEntryRef.current = null;
      wholeActiveRef.current = false;
      if (summary.cancelled) {
        setWholeRun(null);
        setTranslationError(null);
        return;
      }
      setWholeRun({
        jobId: summary.jobId,
        status: summary.paused ? "paused" : "completed",
        summary,
      });
    } catch (error: unknown) {
      const envelope = normalizeError(error);
      if (!mountedRef.current) return;
      wholeRunEntryRef.current = null;
      wholeActiveRef.current = false;
      setWholeRun(null);
      if (
        envelope.action === "show_privacy_disclosure" &&
        translationRouteRef.current?.provider
      ) {
        pendingAfterDisclosureRef.current = { kind: "whole" };
        setDisclosureProvider(translationRouteRef.current.provider);
        setDisclosureError(null);
        setDisclosureOpen(true);
      } else if (envelope.kind !== "cancelled") {
        setTranslationError(envelope);
        const currentModel = textModelRef.current;
        if (currentModel) {
          setTranslationStates((previous) => {
            let next = previous;
            for (const page of currentModel.pages) {
              next = failPendingBlocks(next, page, envelope);
            }
            return next;
          });
        }
      }
    }
  }, [backend, paper.id, wholePlan]);

  const handlePauseWholePaper = () => {
    const jobId = wholeRunStateRef.current?.jobId;
    if (!jobId) return;
    void backend.translationPause(jobId).catch(() => {});
  };

  const handleCancelWholePaper = () => {
    const jobId = wholeRunStateRef.current?.jobId;
    if (!jobId) return;
    void backend.translationCancel(jobId).catch(() => {});
  };

  const runSelectionTranslation = useCallback(
    async (text: string) => {
      const route = translationRouteRef.current;
      const provider = route?.provider;
      if (
        provider &&
        provider.cloud &&
        provider.privacy.requiresDisclosure &&
        !provider.privacy.acknowledged
      ) {
        pendingAfterDisclosureRef.current = { kind: "selection", text };
        setSelectionTranslation(null);
        setDisclosureProvider(provider);
        setDisclosureError(null);
        setDisclosureOpen(true);
        return;
      }
      const seq = ++selectionTranslationSeqRef.current;
      setSelectionTranslation({
        quote: text,
        status: "loading",
        result: null,
        error: null,
      });
      try {
        const result = await backend.translateSelection({
          paperId: paper.id,
          text,
        });
        if (
          !mountedRef.current ||
          seq !== selectionTranslationSeqRef.current
        ) {
          return;
        }
        setSelectionTranslation({
          quote: text,
          status: "done",
          result,
          error: null,
        });
      } catch (error: unknown) {
        const envelope = normalizeError(error);
        if (
          !mountedRef.current ||
          seq !== selectionTranslationSeqRef.current
        ) {
          return;
        }
        if (
          envelope.action === "show_privacy_disclosure" &&
          translationRouteRef.current?.provider
        ) {
          pendingAfterDisclosureRef.current = { kind: "selection", text };
          setSelectionTranslation(null);
          setDisclosureProvider(translationRouteRef.current.provider);
          setDisclosureError(null);
          setDisclosureOpen(true);
          return;
        }
        setSelectionTranslation({
          quote: text,
          status: "error",
          result: null,
          error: envelope,
        });
      }
    },
    [backend, paper.id],
  );

  const handleRetryTranslationError = () => {
    const whole = wholeRunStateRef.current;
    if (whole?.summary && whole.summary.failedCount > 0) {
      void startWholePaper();
      return;
    }
    void runTranslation(progressRef.current?.pageIndex ?? 0, "visible");
  };

  const handleSwitchToLocalOllama = async (selectionText?: string) => {
    if (switchingProvider) return;
    setSwitchingProvider(true);
    try {
      const refreshed = await backend.translationSwitchToLocalOllama(paper.id);
      if (!mountedRef.current) return;
      translationRouteRef.current = refreshed;
      setTranslationRoute(refreshed);
      setTranslationError(null);
      if (selectionText !== undefined) {
        await runSelectionTranslation(selectionText);
      } else if (
        wholeRunStateRef.current?.status === "paused" ||
        (wholeRunStateRef.current?.summary?.failedCount ?? 0) > 0
      ) {
        await startWholePaper();
      } else {
        await runTranslation(progressRef.current?.pageIndex ?? 0, "visible");
      }
    } catch (error: unknown) {
      const envelope = normalizeError(error);
      if (!mountedRef.current) return;
      if (selectionText !== undefined) {
        setSelectionTranslation((current) =>
          current
            ? { ...current, status: "error", error: envelope }
            : current,
        );
      } else {
        setTranslationError(envelope);
      }
    } finally {
      if (mountedRef.current) {
        setSwitchingProvider(false);
      }
    }
  };

  // ---------------------------------------------------------------------
  // Explicit AI explanation workflow (drawer, threads, streaming, model)
  // ---------------------------------------------------------------------

  const refreshAiThreads = useCallback(
    (anchorInput: AiAnchorInput | null) => {
      if (!anchorInput) return;
      backend
        .aiAnchorThreads(paper.id, anchorInput)
        .then((result) => {
          if (!mountedRef.current) return;
          setAiThreads(result.threads);
        })
        .catch(() => {});
    },
    [backend, paper.id],
  );

  const refreshAiRoute = useCallback(async () => {
    try {
      const route = await backend.aiRouteInfo(paper.id);
      if (!mountedRef.current) return null;
      aiRouteRef.current = route;
      setAiRoute(route);
      setAiRouteError(null);
      return route;
    } catch (error: unknown) {
      if (mountedRef.current) {
        setAiRouteError(normalizeError(error));
      }
      return null;
    }
  }, [backend, paper.id]);

  const refreshAiExcerpts = useCallback(async () => {
    try {
      const list = await backend.aiExcerptsList(paper.id);
      if (!mountedRef.current) return;
      setAiExcerpts(list);
    } catch {
      // Excerpt listing is best-effort; save/edit/delete surface their errors.
    }
  }, [backend, paper.id]);

  useEffect(() => {
    if (!aiOpen) return;
    void refreshAiExcerpts();
  }, [aiOpen, refreshAiExcerpts]);

  const handlePreviewAiContext = useCallback(
    async (
      question: string,
      contextOptions: AiContextOptions,
    ): Promise<AiPayloadPreview | null> => {
      const thread = aiThreadRef.current;
      const anchor = aiAnchorInputRef.current;
      const request: AiPreviewRequest = {
        paperId: paper.id,
        threadId: thread?.id ?? null,
        anchor: thread ? null : anchor,
        question: question.trim() || DEFAULT_AI_QUESTION,
        contextOptions: normalizeContextOptions(contextOptions),
        currentPageIndex: progressRef.current?.pageIndex ?? 0,
      };
      if (!request.threadId && !request.anchor) {
        const fallbackAnchor: AiAnchorInput = {
          kind: "page",
          pageIndex: progressRef.current?.pageIndex ?? 0,
        };
        request.anchor = fallbackAnchor;
      }
      try {
        const preview = await backend.aiPreviewContext(request);
        return mountedRef.current ? preview : null;
      } catch {
        return null;
      }
    },
    [backend, paper.id],
  );

  const handleSaveAiExcerpt = useCallback(
    async (assistantMessageId: string) => {
      if (aiExcerptBusy) return;
      setAiExcerptBusy(true);
      setAiExcerptError(null);
      try {
        const result = await backend.aiExcerptSave({
          paperId: paper.id,
          assistantMessageId,
          pageIndex: progressRef.current?.pageIndex ?? null,
        });
        if (!mountedRef.current) return;
        setAiExcerpts((previous) => {
          const exists = previous.some(
            (item) => item.id === result.excerpt.id,
          );
          return exists
            ? previous.map((item) =>
                item.id === result.excerpt.id ? result.excerpt : item,
              )
            : [...previous, result.excerpt];
        });
        notifyObsidianChange();
      } catch (error: unknown) {
        if (mountedRef.current) {
          setAiExcerptError(normalizeError(error));
        }
      } finally {
        if (mountedRef.current) setAiExcerptBusy(false);
      }
    },
    [aiExcerptBusy, backend, notifyObsidianChange, paper.id],
  );

  const handleUpdateAiExcerpt = useCallback(
    async (excerptId: string, assistantMessageId: string) => {
      if (aiExcerptBusy) return;
      setAiExcerptBusy(true);
      setAiExcerptError(null);
      try {
        const updated = await backend.aiExcerptUpdate({
          paperId: paper.id,
          excerptId,
          assistantMessageId,
        });
        if (!mountedRef.current) return;
        setAiExcerpts((previous) =>
          previous.map((item) => (item.id === updated.id ? updated : item)),
        );
        notifyObsidianChange();
      } catch (error: unknown) {
        if (mountedRef.current) {
          setAiExcerptError(normalizeError(error));
        }
      } finally {
        if (mountedRef.current) setAiExcerptBusy(false);
      }
    },
    [aiExcerptBusy, backend, notifyObsidianChange, paper.id],
  );

  const handleEditAiExcerpt = useCallback(
    async (
      excerptId: string,
      input: { questionMarkdown?: string; answerMarkdown?: string },
    ) => {
      if (aiExcerptBusy) return;
      setAiExcerptBusy(true);
      setAiExcerptError(null);
      try {
        const updated = await backend.aiExcerptEdit({
          paperId: paper.id,
          excerptId,
          questionMarkdown: input.questionMarkdown ?? null,
          answerMarkdown: input.answerMarkdown ?? null,
        });
        if (!mountedRef.current) return;
        setAiExcerpts((previous) =>
          previous.map((item) => (item.id === updated.id ? updated : item)),
        );
        notifyObsidianChange();
      } catch (error: unknown) {
        if (mountedRef.current) {
          setAiExcerptError(normalizeError(error));
        }
        throw error;
      } finally {
        if (mountedRef.current) setAiExcerptBusy(false);
      }
    },
    [aiExcerptBusy, backend, notifyObsidianChange, paper.id],
  );

  const handleDeleteAiExcerpt = useCallback(
    async (excerptId: string) => {
      if (aiExcerptBusy) return;
      setAiExcerptBusy(true);
      setAiExcerptError(null);
      try {
        await backend.aiExcerptDelete({ paperId: paper.id, excerptId });
        if (!mountedRef.current) return;
        setAiExcerpts((previous) =>
          previous.filter((item) => item.id !== excerptId),
        );
        notifyObsidianChange();
      } catch (error: unknown) {
        if (mountedRef.current) {
          setAiExcerptError(normalizeError(error));
        }
      } finally {
        if (mountedRef.current) setAiExcerptBusy(false);
      }
    },
    [aiExcerptBusy, backend, notifyObsidianChange, paper.id],
  );

  const aiDisclosureProvider = useCallback((): ProviderSummary | null => {
    const thread = aiThreadRef.current;
    let provider: ProviderSummary | null = thread?.route.provider ?? null;
    if (!thread) {
      const pending = aiPendingModelRef.current;
      if (pending) {
        provider =
          aiProvidersRef.current.find(
            (item) => item.id === pending.providerId,
          ) ?? null;
      }
      if (!provider) {
        provider = aiRouteRef.current?.provider ?? null;
      }
    }
    if (
      provider &&
      provider.cloud &&
      provider.privacy.requiresDisclosure &&
      !provider.privacy.acknowledged
    ) {
      return provider;
    }
    return null;
  }, []);

  const executeAiStream = useCallback(
    async (
      invokeStream: (
        onEvent: (event: AiEvent) => void,
      ) => Promise<AiRunResult>,
      retry: () => void,
    ) => {
      const seq = ++aiRunSeqRef.current;
      setAiBusy(true);
      setAiError(null);
      setAiPreview(null);
      setAiStreamingAssistantId(null);
      setAiStreamingJobId(null);

      const applyThread = (next: AiThreadDetail) => {
        aiThreadRef.current = next;
        setAiThread(next);
      };

      try {
        const result = await invokeStream((event) => {
          if (!mountedRef.current || seq !== aiRunSeqRef.current) return;
          if (event.type === "started") {
            aiActiveJobRef.current = event.jobId;
            applyThread(event.thread);
            setAiAnchor(event.thread.anchor);
            setAiPreview(event.preview);
            setAiStreamingAssistantId(event.assistantMessageId);
            setAiStreamingJobId(event.jobId);
            setAiPendingModel(null);
            aiPendingModelRef.current = null;
          } else if (event.type === "delta") {
            setAiThread((previous) => {
              if (!previous) return previous;
              const next: AiThreadDetail = {
                ...previous,
                messages: previous.messages.map((message) =>
                  message.id === event.assistantMessageId
                    ? {
                        ...message,
                        contentMarkdown:
                          message.contentMarkdown + event.delta,
                        status:
                          message.status === "superseded"
                            ? message.status
                            : "incomplete",
                      }
                    : message,
                ),
              };
              aiThreadRef.current = next;
              return next;
            });
          } else if (event.type === "finished") {
            applyThread(event.thread);
            setAiStreamingAssistantId(null);
            setAiStreamingJobId(null);
            aiActiveJobRef.current = null;
          }
        });
        if (!mountedRef.current || seq !== aiRunSeqRef.current) return;
        applyThread(result.thread);
        setAiAnchor(result.thread.anchor);
        setAiPreview(result.preview);
        setAiStreamingAssistantId(null);
        setAiStreamingJobId(null);
        setAiBusy(false);
        aiActiveJobRef.current = null;
        refreshAiThreads(aiAnchorInputRef.current);
      } catch (error: unknown) {
        if (!mountedRef.current || seq !== aiRunSeqRef.current) return;
        setAiBusy(false);
        setAiStreamingAssistantId(null);
        setAiStreamingJobId(null);
        aiActiveJobRef.current = null;
        const envelope = normalizeError(error);
        if (envelope.action === "show_privacy_disclosure") {
          const provider = aiDisclosureProvider();
          if (provider) {
            pendingAfterDisclosureRef.current = { kind: "ai", run: retry };
            setDisclosureProvider(provider);
            setDisclosureError(null);
            setDisclosureOpen(true);
            return;
          }
        }
        setAiError(envelope);
      }
    },
    [aiDisclosureProvider, refreshAiThreads],
  );

  const runAiAsk = useCallback(
    async (options: {
      threadId?: string | null;
      anchor?: AiAnchorInput | null;
      question: string;
      providerId?: string | null;
      model?: string | null;
      contextOptions?: AiContextOptions | null;
      currentPageIndex?: number | null;
    }) => {
      const threadId = options.threadId ?? null;
      const anchor = options.anchor ?? null;
      if (!threadId && !anchor) return;
      const thread = aiThreadRef.current;
      if (
        threadId &&
        thread &&
        !thread.route.configured &&
        !aiPendingModelRef.current
      ) {
        setAiError({
          kind: "validation",
          message:
            thread.route.message ??
            "尚未配置 AI 解释模型；请在设置中选择 Provider 与模型",
          field: "taskDefaults",
          action: thread.route.action ?? "open_settings:providers",
        });
        return;
      }
      if (!threadId && !aiPendingModelRef.current) {
        const route = aiRouteRef.current;
        if (route && !route.configured) {
          setAiError({
            kind: "validation",
            message:
              route.message ??
              "尚未配置 AI 解释默认；请在设置中选择 Provider 与模型",
            field: "taskDefaults",
            action: route.action ?? "open_settings:providers",
          });
          return;
        }
      }
      const provider = aiDisclosureProvider();
      if (provider) {
        pendingAfterDisclosureRef.current = {
          kind: "ai",
          run: () => {
            void runAiAsk(options);
          },
        };
        setDisclosureProvider(provider);
        setDisclosureError(null);
        setDisclosureOpen(true);
        return;
      }
      const retry = () => {
        void runAiAsk(options);
      };
      const pending = aiPendingModelRef.current;
      const contextOptions = normalizeContextOptions(options.contextOptions);
      const askRequest: AiAskRequest = {
        paperId: paper.id,
        threadId,
        anchor: threadId ? null : anchor,
        question: options.question,
        providerId: threadId
          ? null
          : (options.providerId ?? pending?.providerId ?? null),
        model: threadId ? null : (options.model ?? pending?.model ?? null),
      };
      if (hasEnabledContextOptions(contextOptions)) {
        askRequest.contextOptions = contextOptions;
      }
      const targetAnchorKind = thread?.anchor.kind ?? anchor?.kind;
      if (
        targetAnchorKind === "paper" &&
        typeof options.currentPageIndex === "number"
      ) {
        askRequest.currentPageIndex = options.currentPageIndex;
      }
      await executeAiStream(
        (onEvent) => backend.aiAsk(askRequest, onEvent),
        retry,
      );
    },
    [aiDisclosureProvider, backend, executeAiStream, paper.id],
  );

  const runAiRegenerate = useCallback(
    async (assistantMessageId: string) => {
      const thread = aiThreadRef.current;
      if (!thread) return;
      if (!thread.route.configured) {
        setAiError({
          kind: "validation",
          message:
            thread.route.message ??
            "尚未配置 AI 解释模型；请在设置中选择 Provider 与模型",
          field: "taskDefaults",
          action: thread.route.action ?? "open_settings:providers",
        });
        return;
      }
      const provider = aiDisclosureProvider();
      if (provider) {
        pendingAfterDisclosureRef.current = {
          kind: "ai",
          run: () => {
            void runAiRegenerate(assistantMessageId);
          },
        };
        setDisclosureProvider(provider);
        setDisclosureError(null);
        setDisclosureOpen(true);
        return;
      }
      const retry = () => {
        void runAiRegenerate(assistantMessageId);
      };
      await executeAiStream(
        (onEvent) =>
          backend.aiRegenerate(
            { paperId: paper.id, assistantMessageId },
            onEvent,
          ),
        retry,
      );
    },
    [aiDisclosureProvider, backend, executeAiStream, paper.id],
  );

  const clearAiAnchorForLookup = useCallback(() => {
    setAiError(null);
    setAiPreview(null);
    setAiThread(null);
    aiThreadRef.current = null;
    setAiThreads([]);
    setAiAnchor(null);
    setAiStreamingAssistantId(null);
    setAiStreamingJobId(null);
  }, []);

  const openAiForAnchor = useCallback(
    async (anchor: AiAnchorInput, askIfEmpty: boolean) => {
      if (aiBusy) return;
      const seq = ++aiLookupSeqRef.current;
      clearAiAnchorForLookup();
      setAiOpen(true);
      setAiAnchorInput(anchor);
      aiAnchorInputRef.current = anchor;
      try {
        const result = await backend.aiAnchorThreads(paper.id, anchor);
        if (!mountedRef.current || seq !== aiLookupSeqRef.current) return;
        setAiAnchor(result.anchor);
        setAiThreads(result.threads);
        if (result.latest) {
          aiThreadRef.current = result.latest;
          setAiThread(result.latest);
          setAiPendingModel(null);
          aiPendingModelRef.current = null;
        } else if (askIfEmpty) {
          await runAiAsk({
            threadId: null,
            anchor,
            question: DEFAULT_AI_QUESTION,
          });
        }
      } catch (error: unknown) {
        if (!mountedRef.current || seq !== aiLookupSeqRef.current) return;
        setAiError(normalizeError(error));
      }
    },
    [aiBusy, backend, clearAiAnchorForLookup, paper.id, runAiAsk],
  );

  const closeAiDrawer = useCallback(() => {
    if (aiActiveJobRef.current) {
      void backend.aiCancel(aiActiveJobRef.current).catch(() => {});
      aiActiveJobRef.current = null;
    }
    aiRunSeqRef.current += 1;
    aiLookupSeqRef.current += 1;
    setAiOpen(false);
    setAiBusy(false);
    setAiStreamingAssistantId(null);
    setAiStreamingJobId(null);
  }, [backend]);

  const handleToggleAiDrawer = useCallback(() => {
    if (aiOpen) {
      closeAiDrawer();
      return;
    }
    const anchor: AiAnchorInput = {
      kind: "page",
      pageIndex: progressRef.current?.pageIndex ?? 0,
    };
    void openAiForAnchor(anchor, false);
  }, [aiOpen, closeAiDrawer, openAiForAnchor]);

  const handleAskAiFromSelection = useCallback(
    (current: PageTextSelection) => {
      if (aiBusy) return;
      setSelection(null);
      setSelectionRejected(null);
      try {
        window.getSelection()?.removeAllRanges();
      } catch {
        // Selection clearing is best-effort.
      }
      const anchor: AiAnchorInput = {
        kind: "selection",
        pageIndex: current.pageIndex,
        quote: current.quoteExact,
        textStart: current.textStart,
        textEnd: current.textEnd,
        quotePrefix: current.quotePrefix ?? null,
        quoteSuffix: current.quoteSuffix ?? null,
        rects: current.rects,
      };
      void openAiForAnchor(anchor, true);
    },
    [aiBusy, openAiForAnchor],
  );

  const handleAskAiFromHighlight = useCallback(
    (highlight: Highlight) => {
      if (aiBusy) return;
      setActiveHighlightId(null);
      setAutoFocusNote(false);
      setAnnotationNotice(null);
      const anchor: AiAnchorInput = {
        kind: "highlight",
        highlightId: highlight.id,
        pageIndex: highlight.pageIndex,
      };
      void openAiForAnchor(anchor, true);
    },
    [aiBusy, openAiForAnchor],
  );

  const handleAskAiFromBlock = useCallback(
    (block: { id: string; pageIndex: number; text: string }) => {
      if (aiBusy) return;
      const anchor: AiAnchorInput = {
        kind: "text_block",
        blockId: block.id,
        pageIndex: block.pageIndex,
        quote: block.text,
      };
      void openAiForAnchor(anchor, true);
    },
    [aiBusy, openAiForAnchor],
  );

  const handleAskAiQuestion = useCallback(
    (question: string, contextOptions?: AiContextOptions) => {
      const thread = aiThreadRef.current;
      const currentPageIndex = progressRef.current?.pageIndex ?? 0;
      const anchor = aiAnchorInputRef.current ?? {
        kind: "page" as const,
        pageIndex: currentPageIndex,
      };
      if (thread) {
        void runAiAsk({
          threadId: thread.id,
          question,
          contextOptions,
          currentPageIndex,
        });
      } else {
        void runAiAsk({
          threadId: null,
          anchor,
          question,
          contextOptions,
          currentPageIndex,
        });
      }
    },
    [runAiAsk],
  );

  const handleNewAiQuestion = useCallback(async () => {
    if (aiBusy) return;
    const anchor = aiAnchorInputRef.current;
    if (!anchor) return;
    const pending = aiPendingModelRef.current;
    if (!pending && aiRouteRef.current && !aiRouteRef.current.configured) {
      setAiError({
        kind: "validation",
        message:
          aiRouteRef.current.message ??
          "尚未配置 AI 解释默认；请在设置中选择 Provider 与模型",
        field: "taskDefaults",
        action: aiRouteRef.current.action ?? "open_settings:providers",
      });
      return;
    }
    setAiBusy(true);
    setAiError(null);
    setAiPreview(null);
    try {
      const detail = await backend.aiCreateThread({
        paperId: paper.id,
        anchor,
        providerId: pending?.providerId ?? null,
        model: pending?.model ?? null,
      });
      if (!mountedRef.current) return;
      aiThreadRef.current = detail;
      setAiThread(detail);
      setAiAnchor(detail.anchor);
      setAiPreview(null);
      setAiThreads((previous) => [
        {
          id: detail.id,
          paperId: detail.paperId,
          anchor: detail.anchor,
          providerId: detail.providerId,
          modelId: detail.modelId,
          messageCount: detail.messages.length,
          lastQuestionPreview: "",
          createdAt: detail.createdAt,
          updatedAt: detail.updatedAt,
        },
        ...previous.filter((entry) => entry.id !== detail.id),
      ]);
      setAiPendingModel(null);
      aiPendingModelRef.current = null;
    } catch (error: unknown) {
      if (mountedRef.current) {
        setAiError(normalizeError(error));
      }
    } finally {
      if (mountedRef.current) {
        setAiBusy(false);
      }
    }
  }, [aiBusy, backend, paper.id]);

  const handleSelectAiThread = useCallback(
    async (threadId: string) => {
      if (aiBusy) return;
      try {
        const detail = await backend.aiThreadDetail(threadId);
        if (!mountedRef.current) return;
        aiThreadRef.current = detail;
        setAiThread(detail);
        setAiAnchor(detail.anchor);
        setAiPreview(null);
        setAiError(null);
        setAiPendingModel(null);
        aiPendingModelRef.current = null;
      } catch (error: unknown) {
        if (mountedRef.current) {
          setAiError(normalizeError(error));
        }
      }
    },
    [aiBusy, backend],
  );

  const handleSwitchAiModel = useCallback(
    async (providerId: string, model: string) => {
      const thread = aiThreadRef.current;
      if (!thread) {
        const pending = { providerId, model };
        aiPendingModelRef.current = pending;
        setAiPendingModel(pending);
        return;
      }
      const detail = await backend.aiSetThreadModel({
        threadId: thread.id,
        providerId,
        model,
      });
      if (!mountedRef.current) return;
      aiThreadRef.current = detail;
      setAiThread(detail);
      setAiPendingModel(null);
      aiPendingModelRef.current = null;
      setAiError(null);
      refreshAiThreads(aiAnchorInputRef.current);
    },
    [backend, refreshAiThreads],
  );

  const handleStopAi = useCallback(() => {
    const jobId = aiActiveJobRef.current;
    if (!jobId) return;
    void backend.aiCancel(jobId).catch(() => {});
  }, [backend]);

  const handleCancelDisclosure = () => {
    if (disclosureBusy) return;
    setDisclosureOpen(false);
    setDisclosureProvider(null);
    setDisclosureError(null);
    pendingAfterDisclosureRef.current = null;
  };

  const handleConfirmDisclosure = async () => {
    const provider = disclosureProvider;
    if (!provider) return;
    setDisclosureBusy(true);
    setDisclosureError(null);
    try {
      await backend.settingsAcknowledgeDisclosure(provider.id);
      let refreshed: TranslationRouteInfo | null = null;
      try {
        refreshed = await backend.translationRoute(paper.id);
      } catch {
        refreshed = null;
      }
      if (!refreshed && translationRouteRef.current) {
        const updatedProvider: ProviderSummary = {
          ...provider,
          privacy: {
            ...provider.privacy,
            acknowledged: true,
            acknowledgedVersion: provider.privacy.disclosure.version,
            acknowledgementOutdated: false,
          },
        };
        refreshed = {
          ...translationRouteRef.current,
          provider: updatedProvider,
        };
      }
      if (refreshed) {
        translationRouteRef.current = refreshed;
        setTranslationRoute(refreshed);
      }
      await refreshAiRoute();
      await refreshAiProviders();
      if (aiThreadRef.current) {
        try {
          const refreshedThread = await backend.aiThreadDetail(
            aiThreadRef.current.id,
          );
          if (mountedRef.current) {
            aiThreadRef.current = refreshedThread;
            setAiThread(refreshedThread);
          }
        } catch {
          // The next run still re-checks privacy server-side.
        }
      }
      const pending = pendingAfterDisclosureRef.current;
      pendingAfterDisclosureRef.current = null;
      setDisclosureOpen(false);
      setDisclosureProvider(null);
      if (pending) {
        if (pending.kind === "page") {
          void runTranslation(
            pending.pageIndex,
            pending.priority,
            pending.blockIds,
          );
        } else if (pending.kind === "whole") {
          void startWholePaper();
        } else if (pending.kind === "selection") {
          void runSelectionTranslation(pending.text);
        } else {
          pending.run();
        }
      }
    } catch (error) {
      setDisclosureError(normalizeError(error));
    } finally {
      setDisclosureBusy(false);
    }
  };

  // Load persisted Highlights and Highlight Notes for this Paper.
  useEffect(() => {
    let cancelled = false;
    backend
      .annotationsSnapshot(paper.id)
      .then((snapshot) => {
        if (
          cancelled ||
          !mountedRef.current ||
          annotationRequestSeqRef.current !== 0
        ) {
          return;
        }
        annotationsRef.current = snapshot;
        setAnnotations(snapshot);
        setAnnotationError(null);
      })
      .catch((error: unknown) => {
        if (cancelled || !mountedRef.current) return;
        setAnnotationError(normalizeError(error));
      });
    return () => {
      cancelled = true;
    };
  }, [backend, paper.id]);

  const enqueueAnnotation = useCallback(
    (task: () => Promise<AnnotationSnapshot>): Promise<AnnotationSnapshot | null> => {
      const seq = ++annotationRequestSeqRef.current;
      const run = annotationChainRef.current.then(async () => {
        try {
          const snapshot = await task();
          // Even if the reader just unmounted, the final persisted mutation
          // (e.g. last debounced Highlight Note save) must notify Obsidian.
          notifyObsidianChange();
          if (!mountedRef.current) return snapshot;
          if (seq >= annotationAppliedSeqRef.current) {
            annotationAppliedSeqRef.current = seq;
            annotationsRef.current = snapshot;
            setAnnotations(snapshot);
            setAnnotationError(null);
          }
          return snapshot;
        } catch (error: unknown) {
          if (mountedRef.current) {
            setAnnotationError(normalizeError(error));
          }
          throw error;
        }
      });
      annotationChainRef.current = run.then(
        () => undefined,
        () => undefined,
      );
      return run;
    },
    [notifyObsidianChange],
  );

  const activeHighlight = useMemo(
    () =>
      annotations?.highlights.find((item) => item.id === activeHighlightId) ??
      null,
    [activeHighlightId, annotations],
  );

  const orphanedHighlightCount = useMemo(
    () =>
      annotations?.highlights.filter(
        (item) => item.anchorStatus === "orphaned",
      ).length ?? 0,
    [annotations],
  );

  useEffect(() => {
    if (
      activeHighlightId &&
      annotations &&
      !annotations.highlights.some((item) => item.id === activeHighlightId)
    ) {
      setActiveHighlightId(null);
      setAutoFocusNote(false);
    }
  }, [activeHighlightId, annotations]);

  useEffect(() => {
    if (
      aiAnchor?.kind === "highlight" &&
      aiAnchor.highlightId &&
      annotations &&
      !annotations.highlights.some((item) => item.id === aiAnchor.highlightId)
    ) {
      closeAiDrawer();
      clearAiAnchorForLookup();
      setAiAnchorInput(null);
      aiAnchorInputRef.current = null;
    }
  }, [aiAnchor, annotations, clearAiAnchorForLookup, closeAiDrawer]);

  const handleCreateHighlight = useCallback(
    async (colorKey: HighlightColorKey, attachNote: boolean) => {
      const targetSelection = selection;
      if (!targetSelection) return;
      setAnnotationNotice(null);
      setAnnotationBusy(true);
      try {
        const existing = findHighlightForSelection(
          annotationsRef.current,
          paper.id,
          targetSelection,
        );
        let targetId: string | null = existing?.id ?? null;
        if (existing) {
          if (existing.colorKey !== colorKey) {
            await enqueueAnnotation(() =>
              backend.updateHighlightColor({
                paperId: paper.id,
                highlightId: existing.id,
                colorKey,
              }),
            );
          }
        } else {
          const pageModel =
            textModelRef.current?.pages.find(
              (page) => page.pageIndex === targetSelection.pageIndex,
            ) ?? null;
          const translationSnapshot = translationSnapshotForSelection(
            targetSelection,
            pageModel,
            translationStatesRef.current,
          );
          const snapshot = await enqueueAnnotation(() =>
            backend.createHighlight({
              paperId: paper.id,
              pageIndex: targetSelection.pageIndex,
              textStart: targetSelection.textStart,
              textEnd: targetSelection.textEnd,
              quoteExact: targetSelection.quoteExact,
              quotePrefix: targetSelection.quotePrefix ?? null,
              quoteSuffix: targetSelection.quoteSuffix ?? null,
              rects: targetSelection.rects,
              colorKey,
              translationSnapshot,
            }),
          );
          const created = findHighlightForSelection(
            snapshot,
            paper.id,
            targetSelection,
          );
          targetId = created?.id ?? targetId;
        }
        if (targetId && mountedRef.current) {
          setActiveHighlightId(targetId);
          setAutoFocusNote(attachNote);
          setSelection(null);
          setSelectionRejected(null);
          try {
            window.getSelection()?.removeAllRanges();
          } catch {
            // Selection clearing is best-effort.
          }
        }
      } catch {
        // Error envelope is surfaced through annotationError.
      } finally {
        if (mountedRef.current) {
          setAnnotationBusy(false);
        }
      }
    },
    [backend, enqueueAnnotation, paper.id, selection],
  );

  const handleHighlightColorChange = useCallback(
    async (highlightId: string, colorKey: HighlightColorKey) => {
      setAnnotationNotice(null);
      setAnnotationBusy(true);
      try {
        await enqueueAnnotation(() =>
          backend.updateHighlightColor({
            paperId: paper.id,
            highlightId,
            colorKey,
          }),
        );
      } catch {
        // Error envelope is surfaced through annotationError.
      } finally {
        if (mountedRef.current) {
          setAnnotationBusy(false);
        }
      }
    },
    [backend, enqueueAnnotation, paper.id],
  );

  const handleHighlightNoteChange = useCallback(
    async (highlightId: string, bodyMarkdown: string) => {
      try {
        await enqueueAnnotation(() =>
          backend.setHighlightNote({
            paperId: paper.id,
            highlightId,
            bodyMarkdown,
          }),
        );
      } catch {
        // Error envelope is surfaced through annotationError.
      }
    },
    [backend, enqueueAnnotation, paper.id],
  );

  const handleDeleteHighlight = useCallback(
    async (highlightId: string) => {
      setAnnotationBusy(true);
      setAnnotationNotice(null);
      try {
        await enqueueAnnotation(() =>
          backend.deleteHighlight({ paperId: paper.id, highlightId }),
        );
        if (mountedRef.current) {
          setActiveHighlightId((current) =>
            current === highlightId ? null : current,
          );
          setAutoFocusNote(false);
        }
      } catch {
        // Error envelope is surfaced through annotationError.
      } finally {
        if (mountedRef.current) {
          setAnnotationBusy(false);
        }
      }
    },
    [backend, enqueueAnnotation, paper.id],
  );

  const handleCopyPageLink = useCallback(
    async (highlight: Highlight) => {
      // MVP uses a plain, usable page reference (no custom URL scheme/deep link).
      const reference = `${paper.title} — p. ${highlight.pageIndex + 1}`;
      try {
        if (!navigator.clipboard?.writeText) {
          throw new Error("clipboard unavailable");
        }
        await navigator.clipboard.writeText(reference);
        if (mountedRef.current) {
          setAnnotationNotice("已复制页引用");
        }
      } catch {
        if (mountedRef.current) {
          setAnnotationNotice(`复制失败，请手动复制：${reference}`);
        }
      }
    },
    [paper.title],
  );

  const runAnnotationHistory = useCallback(
    async (direction: "undo" | "redo") => {
      setAnnotationNotice(null);
      try {
        const snapshot = await enqueueAnnotation(() =>
          direction === "undo"
            ? backend.annotationsUndo(paper.id)
            : backend.annotationsRedo(paper.id),
        );
        if (snapshot && mountedRef.current) {
          setActiveHighlightId((current) =>
            current &&
            !snapshot.highlights.some((item) => item.id === current)
              ? null
              : current,
          );
        }
      } catch {
        // Error envelope is surfaced through annotationError.
      }
    },
    [backend, enqueueAnnotation, paper.id],
  );

  const handleSelectHighlight = useCallback((highlightId: string) => {
    setActiveHighlightId(highlightId);
    setAutoFocusNote(false);
    setAnnotationNotice(null);
    setSelection(null);
  }, []);

  const closeHighlightPopover = useCallback(() => {
    setActiveHighlightId(null);
    setAutoFocusNote(false);
    setAnnotationNotice(null);
  }, []);

  // Global annotation shortcuts: ⌘Z / ⇧⌘Z outside editable inputs. Focused
  // inputs retain native text undo/redo. Escape closes the Highlight popover.
  useEffect(() => {
    const isEditableTarget = (node: EventTarget | null): boolean => {
      if (!(node instanceof HTMLElement)) return false;
      const tag = node.tagName;
      return (
        tag === "INPUT" ||
        tag === "TEXTAREA" ||
        tag === "SELECT" ||
        node.isContentEditable
      );
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && activeHighlightId) {
        setActiveHighlightId(null);
        setAutoFocusNote(false);
        setAnnotationNotice(null);
        return;
      }
      if (event.key === "Escape" && aiOpen) {
        closeAiDrawer();
        return;
      }
      if (!(event.metaKey || event.ctrlKey) || event.altKey) return;
      if (event.key.toLowerCase() !== "z") return;
      if (
        isEditableTarget(event.target) ||
        isEditableTarget(document.activeElement)
      ) {
        return;
      }
      event.preventDefault();
      void runAnnotationHistory(event.shiftKey ? "redo" : "undo");
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [activeHighlightId, aiOpen, closeAiDrawer, runAnnotationHistory]);

  const currentMode = progress?.viewMode ?? "bilingual";
  const currentZoom = zoomFromProgress(progress?.zoom ?? null);
  const currentReadingFontScale = readingFontScaleFromProgress(
    progress?.readingFontScale ?? null,
  );
  const activeScale =
    currentMode === "original" ? currentZoom : currentReadingFontScale;
  const activeScaleMin =
    currentMode === "original" ? MIN_ZOOM : MIN_READING_FONT_SCALE;
  const activeScaleMax =
    currentMode === "original" ? MAX_ZOOM : MAX_READING_FONT_SCALE;
  const currentPage = progress?.pageIndex ?? 0;
  const currentPageModel = useMemo(
    () =>
      textModel?.pages.find((page) => page.pageIndex === currentPage) ?? null,
    [currentPage, textModel],
  );

  // Hydrate cached Translation Entries for the visible page without any
  // Provider request (offline cache viewing).
  useEffect(() => {
    if (!textModel) return;
    const page = textModel.pages.find((item) => item.pageIndex === currentPage);
    if (!page || page.isScanned) return;
    if (cachedLoadedPagesRef.current.has(currentPage)) return;
    cachedLoadedPagesRef.current.add(currentPage);
    let cancelled = false;
    backend
      .translationCachedPage(paper.id, currentPage)
      .then((result) => {
        if (cancelled || !mountedRef.current || result.blocks.length === 0) {
          return;
        }
        setTranslationStates((previous) =>
          applyCachedTranslations(previous, result.blocks),
        );
      })
      .catch(() => {
        cachedLoadedPagesRef.current.delete(currentPage);
      });
    return () => {
      cancelled = true;
    };
  }, [backend, currentPage, paper.id, textModel]);

  // Optional explicit opt-in: translate the current page when opening a Paper.
  // Default off; opening and mode switching never trigger translation.
  useEffect(() => {
    if (!autoTranslateCurrentPage || autoTriggeredRef.current) return;
    if (status !== "ready" || !progressRef.current || !textModel) return;
    const pageIndex = progressRef.current.pageIndex;
    const page = textModel.pages.find((item) => item.pageIndex === pageIndex);
    if (!page || page.isScanned) return;
    autoTriggeredRef.current = true;
    translationActivatedRef.current = true;
    void runTranslation(pageIndex, "visible");
  }, [autoTranslateCurrentPage, status, textModel, runTranslation]);

  const pageSummary = summarizePageStates(currentPageModel, translationStates);
  const hasPageState = Boolean(
    currentPageModel?.blocks.some((block) => translationStates[block.id]),
  );
  const currentPageScanned = Boolean(currentPageModel?.isScanned);
  const routeLabel =
    translationRoute?.providerLabel ??
    translationRoute?.provider?.label ??
    translationRoute?.providerId ??
    "";
  const routeModel = translationRoute?.model ?? "";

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
        <SyncStatusCapsule backend={backend} paperId={paper.id} />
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
                disabled={activeScale <= activeScaleMin}
              >
                A−
              </button>
              <span className="zoom-level" aria-live="polite">
                {Math.round(activeScale * 100)}%
              </span>
              <button
                type="button"
                aria-label="放大"
                onClick={() => handleZoom(1)}
                disabled={activeScale >= activeScaleMax}
              >
                A＋
              </button>
            </div>
            {currentMode === "original" ? (
              <button
                type="button"
                aria-label="旋转页面"
                title="旋转页面"
                onClick={() =>
                  setPageRotation(
                    (current) => ((current + 90) % 360) as 0 | 90 | 180 | 270,
                  )
                }
              >
                旋转
              </button>
            ) : null}
            <button
              type="button"
              className="primary-button translate-page-button"
              onClick={() => void runTranslation(currentPage, "visible")}
              disabled={
                !textModel ||
                !currentPageModel ||
                currentPageScanned ||
                wholeRun?.status === "running"
              }
            >
              翻译本页
            </button>
            <button
              type="button"
              className="secondary-button translate-whole-button"
              onClick={openWholePaperDialog}
              disabled={
                !textModel ||
                wholeRun?.status === "running" ||
                visibleRun !== null
              }
            >
              翻译整篇
            </button>
            {visibleRun ? (
              <button
                type="button"
                onClick={handleCancelTranslation}
                disabled={!visibleRun.jobId}
              >
                取消翻译
              </button>
            ) : null}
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
        <button
          type="button"
          className="secondary-button ai-toggle-button"
          aria-pressed={aiOpen}
          onClick={handleToggleAiDrawer}
        >
          AI 解释
        </button>
        {onOpenSettings ? (
          <button
            type="button"
            className="secondary-button"
            onClick={() => onOpenSettings()}
          >
            设置
          </button>
        ) : null}
      </header>

      <p className="view-mode-note">
        当前视图：{viewModeLabel(currentMode)}（仅切换呈现，不触发翻译）
      </p>

      <div className="translation-bar" aria-label="翻译状态与 Provider">
        {translationRoute?.configured ? (
          <>
            <span className="translation-route-label">
              翻译：{routeLabel} · {routeModel}
            </span>
            <span
              className={
                translationRoute.local
                  ? "badge badge-local"
                  : "badge badge-cloud"
              }
            >
              {translationRoute.local ? "本地" : "云端"}
            </span>
            {translationRoute.cloud &&
            translationRoute.provider &&
            !translationRoute.provider.privacy.acknowledged ? (
              <span className="badge badge-warning">未确认云端披露</span>
            ) : null}
            <span className="translation-target-label">
              目标语言：{translationRoute.targetLanguage}
              {translationRoute.followsGlobal ? "（跟随全局）" : "（单篇覆盖）"}
            </span>
            {translationRoute.provider?.deepseekRisk ? (
              <span className="badge badge-danger">DeepSeek 风险提示</span>
            ) : null}
            <span className="translation-progress" aria-live="polite">
              {!currentPageModel
                ? "尚未提取文本块"
                : currentPageScanned
                  ? "扫描页（无文本层）已跳过翻译"
                  : hasPageState
                    ? `已译 ${pageSummary.translated}/${pageSummary.total} · 跳过 ${pageSummary.skipped} · 失败 ${pageSummary.failed} · 待处理 ${pageSummary.pending}`
                    : "尚未翻译本页"}
            </span>
          </>
        ) : translationRoute ? (
          <>
            <span className="translation-route-missing">
              {translationRoute.message ??
                "尚未配置翻译默认；请在设置中选择 Provider 与模型"}
            </span>
            {onOpenSettings ? (
              <button
                type="button"
                onClick={() =>
                  onOpenSettings(
                    parseSettingsAction(translationRoute.action ?? undefined) ??
                      "providers",
                  )
                }
              >
                打开设置
              </button>
            ) : null}
          </>
        ) : translationRouteError ? (
          <span className="inline-error" role="alert">
            无法读取翻译配置：{translationRouteError.message}
          </span>
        ) : (
          <span>正在读取翻译配置…</span>
        )}
      </div>

      {wholeRun?.status === "running" ? (
        <div className="whole-paper-controls" role="group" aria-label="整篇翻译控制">
          <span role="status">整篇翻译进行中…</span>
          <button
            type="button"
            onClick={handlePauseWholePaper}
            disabled={!wholeRun.jobId}
          >
            暂停
          </button>
          <button
            type="button"
            onClick={handleCancelWholePaper}
            disabled={!wholeRun.jobId}
          >
            取消
          </button>
        </div>
      ) : null}
      {wholeRun?.status === "paused" ? (
        <div className="whole-paper-controls" role="group" aria-label="整篇翻译控制">
          <span role="status">
            整篇翻译已暂停，已完成译文已保留；继续时复用缓存。
          </span>
          <button type="button" onClick={() => void startWholePaper()}>
            继续翻译
          </button>
        </div>
      ) : null}
      {wholeRun?.status === "completed" && wholeRun.summary ? (
        <p className="whole-paper-complete" role="status" aria-live="polite">
          整篇翻译完成：已译 {wholeRun.summary.translatedCount}（缓存{" "}
          {wholeRun.summary.cachedCount}）· 跳过 {wholeRun.summary.skippedCount} ·
          失败 {wholeRun.summary.failedCount}
        </p>
      ) : null}

      {translationError ? (
        <div className="translation-error-banner" role="alert">
          <span>
            {translationError.message}
            <span className="error-kind-inline">
              （{translationError.kind}）
            </span>
          </span>
          {onOpenSettings && isSettingsAction(translationError.action) ? (
            <button
              type="button"
              onClick={() =>
                onOpenSettings(
                  parseSettingsAction(translationError.action) ?? "providers",
                )
              }
            >
              打开设置
            </button>
          ) : null}
          <button type="button" onClick={handleRetryTranslationError}>
            重试
          </button>
          {translationRoute?.cloud &&
          translationRoute.localOllama &&
          translationError.kind !== "cancelled" ? (
            <button
              type="button"
              onClick={() => void handleSwitchToLocalOllama()}
              disabled={switchingProvider}
            >
              切换到本地 Ollama
            </button>
          ) : null}
        </div>
      ) : null}

      {selection ? (
        <>
          <p className="selection-status" role="status" aria-live="polite">
            选区：第 {selection.pageIndex + 1} 页，字符 {selection.textStart}–
            {selection.textEnd}（{selection.quoteExact.length} 字符）
          </p>
          <div className="selection-toolbar" role="toolbar" aria-label="选区工具">
            <span className="selection-toolbar-quote">
              “{selection.quoteExact.slice(0, 80)}
              {selection.quoteExact.length > 80 ? "…" : ""}”
            </span>
            <div className="highlight-color-row" role="group" aria-label="高亮颜色">
              {HIGHLIGHT_COLOR_KEYS.map((color) => (
                <button
                  key={color}
                  type="button"
                  className={`color-swatch color-${color}`}
                  data-color-key={color}
                  aria-label={HIGHLIGHT_COLOR_LABELS[color]}
                  title={HIGHLIGHT_COLOR_LABELS[color]}
                  disabled={annotationBusy}
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => void handleCreateHighlight(color, false)}
                />
              ))}
            </div>
            <button
              type="button"
              onMouseDown={(event) => event.preventDefault()}
              onClick={() =>
                void runSelectionTranslation(selection.quoteExact)
              }
            >
              翻译选区
            </button>
            <button
              type="button"
              disabled={aiBusy}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => handleAskAiFromSelection(selection)}
            >
              问 AI
            </button>
            <button
              type="button"
              disabled={annotationBusy}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => void handleCreateHighlight("yellow", true)}
            >
              附加笔记
            </button>
          </div>
        </>
      ) : null}

      {selectionRejected ? (
        <p className="selection-rejection" role="alert">
          {selectionRejected}
        </p>
      ) : null}

      {orphanedHighlightCount > 0 ? (
        <p className="orphaned-highlight-notice" role="alert">
          有 {orphanedHighlightCount} 条孤立高亮（Orphaned
          Highlight）在替换 PDF 后无法重新定位；它们未被删除，请点击带警告标记的高亮检查或手动删除。
        </p>
      ) : null}

      {annotationError ? (
        <div className="annotation-error-banner" role="alert">
          <span>
            标注操作失败：{annotationError.message}
            <span className="error-kind-inline">
              （{annotationError.kind}）
            </span>
          </span>
        </div>
      ) : null}

      {activeHighlight ? (
        <HighlightPopover
          key={activeHighlight.id}
          highlight={activeHighlight}
          busy={annotationBusy}
          error={annotationError}
          statusMessage={annotationNotice}
          autoFocusNote={autoFocusNote}
          onClose={closeHighlightPopover}
          onColorChange={(highlightId, colorKey) =>
            void handleHighlightColorChange(highlightId, colorKey)
          }
          onNoteChange={(highlightId, bodyMarkdown) =>
            void handleHighlightNoteChange(highlightId, bodyMarkdown)
          }
          onDelete={(highlightId) => void handleDeleteHighlight(highlightId)}
          onCopyPageLink={(highlight) => void handleCopyPageLink(highlight)}
          onAskAi={(highlight) => void handleAskAiFromHighlight(highlight)}
        />
      ) : null}

      {aiOpen ? (
        <AiDrawer
          anchor={aiAnchor}
          thread={aiThread}
          threads={aiThreads}
          routeInfo={aiRoute}
          pendingModel={aiPendingModel}
          providers={aiProviders}
          busy={aiBusy}
          streaming={Boolean(aiStreamingAssistantId)}
          streamingAssistantId={aiStreamingAssistantId}
          streamingJobId={aiStreamingJobId}
          error={aiError ?? aiRouteError}
          preview={aiPreview}
          excerpts={aiExcerpts}
          excerptBusy={aiExcerptBusy}
          excerptError={aiExcerptError}
          onPreviewContext={handlePreviewAiContext}
          onClose={closeAiDrawer}
          onNewQuestion={() => void handleNewAiQuestion()}
          onSelectThread={(threadId) => void handleSelectAiThread(threadId)}
          onAsk={handleAskAiQuestion}
          onStop={handleStopAi}
          onRegenerate={(assistantMessageId) =>
            void runAiRegenerate(assistantMessageId)
          }
          onSaveExcerpt={(assistantMessageId) =>
            void handleSaveAiExcerpt(assistantMessageId)
          }
          onUpdateExcerpt={(excerptId, assistantMessageId) =>
            void handleUpdateAiExcerpt(excerptId, assistantMessageId)
          }
          onEditExcerpt={handleEditAiExcerpt}
          onDeleteExcerpt={(excerptId) =>
            void handleDeleteAiExcerpt(excerptId)
          }
          onSwitchModel={handleSwitchAiModel}
          onOpenSettings={onOpenSettings}
          onOpenModelSwitcher={() => void refreshAiProviders()}
        />
      ) : null}

      {selectionTranslation ? (
        <section
          className="selection-translation-panel"
          role="region"
          aria-label="选区翻译结果"
          aria-live="polite"
        >
          <div className="selection-translation-header">
            <strong>选区翻译（临时展示，不写回、不持久化）</strong>
            <button
              type="button"
              aria-label="关闭选区翻译"
              onClick={() => setSelectionTranslation(null)}
            >
              关闭
            </button>
          </div>
          <p className="selection-translation-quote">
            “{selectionTranslation.quote}”
          </p>
          {selectionTranslation.status === "loading" ? (
            <p role="status">正在翻译选区…</p>
          ) : null}
          {selectionTranslation.status === "done" &&
          selectionTranslation.result ? (
            <p className="selection-translation-text">
              {selectionTranslation.result.translatedText}
            </p>
          ) : null}
          {selectionTranslation.status === "error" &&
          selectionTranslation.error ? (
            <div className="selection-translation-error" role="alert">
              <span>
                {selectionTranslation.error.message}
                <span className="error-kind-inline">
                  （{selectionTranslation.error.kind}）
                </span>
              </span>
              <button
                type="button"
                onClick={() =>
                  void runSelectionTranslation(selectionTranslation.quote)
                }
              >
                重试
              </button>
              {translationRoute?.cloud && translationRoute.localOllama ? (
                <button
                  type="button"
                  disabled={switchingProvider}
                  onClick={() =>
                    void handleSwitchToLocalOllama(
                      selectionTranslation.quote,
                    )
                  }
                >
                  切换到本地 Ollama
                </button>
              ) : null}
            </div>
          ) : null}
        </section>
      ) : null}

      {textModel && textModel.scannedPages.length > 0 ? (
        <p className="scanned-page-notice" role="status" aria-live="polite">
          检测到扫描页（无文本层），已跳过翻译：第{" "}
          {textModel.scannedPages.map((pageIndex) => pageIndex + 1).join("、")}{" "}
          页
        </p>
      ) : null}

      {pdfDocument.status === "error" && pdfDocument.error ? (
        <section role="alert" className="reader-error">
          <p>PDF 加载失败：{pdfDocument.error.message}</p>
          <button
            type="button"
            onClick={() => setViewerKey((key) => key + 1)}
          >
            重试
          </button>
        </section>
      ) : null}

      {textExtractionError ? (
        <p role="alert" className="pdf-viewer-text-error">
          文本块提取失败：{textExtractionError}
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
        <div className="reader-stage">
          {currentMode === "original" ? (
            <PdfViewer
              viewMode={progress.viewMode}
              zoom={currentZoom}
              source={pdfDocument.source}
              documentStatus={pdfDocument.status}
              documentError={pdfDocument.error?.message ?? null}
              pageSizes={pdfDocument.pageSizes}
              initialPageIndex={progress.pageIndex}
              initialPageOffset={progress.pageOffset}
              onProgressChange={handleProgressChange}
              onSelectionChange={setSelection}
              onSelectionRejected={setSelectionRejected}
              onRetry={() => setViewerKey((key) => key + 1)}
              textModel={textModel}
              highlights={annotations?.highlights ?? []}
              onSelectHighlight={handleSelectHighlight}
              rotation={pageRotation}
            />
          ) : (
            <ReadingFlow
              pages={textModel?.pages ?? []}
              pageCount={pageCount}
              viewMode={currentMode}
              fontScale={currentReadingFontScale}
              states={translationStates}
              highlights={annotations?.highlights ?? []}
              pdfSource={pdfDocument.source}
              initialPageIndex={progress.pageIndex}
              initialPageOffset={progress.pageOffset}
              initialBlockId={progress.readingFlowBlockId}
              initialBlockOffset={progress.readingFlowBlockOffset}
              onProgressChange={handleProgressChange}
              onSelectionChange={setSelection}
              onSelectionRejected={setSelectionRejected}
              onRetryBlock={handleRetryBlock}
              onToggleExpanded={handleToggleBlockExpanded}
              onAskAiBlock={(block, pageIndex) =>
                handleAskAiFromBlock({
                  id: block.id,
                  pageIndex,
                  text: block.text,
                })
              }
              onSelectHighlight={handleSelectHighlight}
              onSwitchToOriginalAtPage={handleSwitchToOriginalAtPage}
            />
          )}
        </div>
      ) : null}

      {wholeDialogOpen ? (
        <div
          className="dialog-backdrop"
          role="presentation"
          onMouseDown={(event) => {
            if (event.target === event.currentTarget) {
              setWholeDialogOpen(false);
            }
          }}
        >
          <FocusTrap
            className="metadata-dialog whole-paper-dialog"
            role="dialog"
            aria-modal="true"
            aria-label="整篇翻译确认"
            onEscape={() => setWholeDialogOpen(false)}
          >
            <h2>整篇翻译确认</h2>
            {wholePlanLoading ? (
              <p role="status">正在统计页数与 Text Block…</p>
            ) : null}
            {wholePlanError ? (
              <div role="alert" className="inline-error">
                <p>无法读取整篇翻译计划：{wholePlanError.message}</p>
                <button type="button" onClick={openWholePaperDialog}>
                  重试
                </button>
              </div>
            ) : null}
            {wholePlan ? (
              <>
                <p>
                  共 {wholePlan.totalPages} 页 · {wholePlan.totalBlocks} 个 Text
                  Block
                </p>
                <p>
                  可翻译 {wholePlan.translatableBlocks} · 已有缓存{" "}
                  {wholePlan.cachedBlocks} · 待翻译 {wholePlan.pendingBlocks} ·
                  跳过 {wholePlan.skippedBlocks}
                </p>
                {wholePlan.scannedPages.length > 0 ? (
                  <p>
                    扫描页（无文本层）已跳过：第{" "}
                    {wholePlan.scannedPages
                      .map((pageIndex) => pageIndex + 1)
                      .join("、")}{" "}
                    页
                  </p>
                ) : null}
                {wholePlan.costEstimate ? (
                  <p className="whole-paper-cost">
                    预计费用：$
                    {wholePlan.costEstimate.estimatedCost.toFixed(4)}
                    （输入约 {wholePlan.costEstimate.inputTokens} tokens，输出约{" "}
                    {wholePlan.costEstimate.outputTokens} tokens；USD / 百万
                    token：输入 $
                    {wholePlan.costEstimate.inputPricePerMillion}，输出 $
                    {wholePlan.costEstimate.outputPricePerMillion}）
                  </p>
                ) : null}
                {!wholePlan.routeConfigured &&
                wholePlan.pendingBlocks > 0 ? (
                  <div role="alert" className="inline-error">
                    <span>
                      {wholePlan.message ??
                        "尚未配置翻译默认；请在设置中选择 Provider 与模型"}
                    </span>
                    {onOpenSettings ? (
                      <button
                        type="button"
                        onClick={() =>
                          onOpenSettings(
                            parseSettingsAction(
                              wholePlan.action ?? undefined,
                            ) ?? "providers",
                          )
                        }
                      >
                        打开设置
                      </button>
                    ) : null}
                  </div>
                ) : null}
                <p className="field-hint">
                  确认后才会向 Provider 发起请求；已成功的 Text Block
                  会复用缓存，暂停或取消不会丢失已完成译文。
                </p>
              </>
            ) : null}
            <div className="dialog-actions">
              <button
                type="button"
                onClick={() => setWholeDialogOpen(false)}
              >
                取消
              </button>
              <button
                type="button"
                className="primary-button"
                disabled={
                  !wholePlan ||
                  wholePlanLoading ||
                  (!wholePlan.routeConfigured &&
                    wholePlan.pendingBlocks > 0)
                }
                onClick={() => void startWholePaper()}
              >
                开始翻译
              </button>
            </div>
          </FocusTrap>
        </div>
      ) : null}

      {disclosureOpen && disclosureProvider ? (
        <PrivacyDisclosureModal
          provider={disclosureProvider}
          acknowledge
          busy={disclosureBusy}
          error={disclosureError}
          onCancel={handleCancelDisclosure}
          onConfirm={handleConfirmDisclosure}
        />
      ) : null}
    </main>
  );
}
