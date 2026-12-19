import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  type RefObject,
} from "react";
import type { Highlight } from "../annotations/types";
import type { ReaderPdfSource } from "../pdfDocument";
import type { PageTextModel, TextBlock, TextBlockKind } from "../text/types";
import { translationPolicyForKind } from "../text/policy";
import type {
  BlockTranslationState,
  TranslationStateMap,
} from "../translation/types";
import type {
  NormalizedRect,
  PageTextSelection,
  ReaderPageProgress,
  ViewMode,
} from "../types";
import {
  buildHighlightSegments,
  mapDomRangeToFlowSelection,
  mapHighlightsToFlow,
  type FlowHighlightRange,
} from "./flowText";
import {
  anchorAtReference,
  findFlowBlockById,
  pageIndexAtReference,
  pageOffsetForBlock,
  READING_REFERENCE_RATIO,
  resolveReadingFlowRestoreTarget,
} from "./readingFlowProgress";

export const LONG_TRANSLATION_CHARS = 140;

const KIND_LABELS: Record<TextBlockKind, string> = {
  title: "标题",
  abstract: "摘要",
  body: "正文",
  section_heading: "章节标题",
  caption: "图表 caption",
  footnote: "脚注",
  formula: "公式",
  figure_table_internal: "图/表内部",
  code: "代码",
  reference_entry: "参考文献",
  header: "页眉",
  footer: "页脚",
  numeric_citation: "纯数字/引用",
};

const VISUAL_SKIP_KINDS: ReadonlySet<TextBlockKind> = new Set([
  "formula",
  "figure_table_internal",
]);

type EffectiveStatus =
  | "untranslated"
  | "queued"
  | "loading"
  | "translated"
  | "error"
  | "skipped";

interface EffectiveBlockState {
  status: EffectiveStatus;
  state?: BlockTranslationState;
  skipReason: string | null;
}

function effectiveBlockState(
  block: TextBlock,
  states: TranslationStateMap,
): EffectiveBlockState {
  const policy = translationPolicyForKind(block.kind);
  const state = states[block.id];
  if (state) {
    if (state.status === "skipped") {
      return {
        status: "skipped",
        state,
        skipReason:
          state.skipReason ?? policy.skipReason ?? block.skipReason ?? "已跳过翻译",
      };
    }
    if (state.status === "translated" && state.translatedText != null) {
      return { status: "translated", state, skipReason: null };
    }
    if (state.status === "translated") {
      return {
        status: "untranslated",
        state,
        skipReason: null,
      };
    }
    return { status: state.status, state, skipReason: null };
  }
  if (!policy.translatable) {
    return {
      status: "skipped",
      skipReason: policy.skipReason ?? block.skipReason ?? "已跳过翻译",
    };
  }
  return { status: "untranslated", skipReason: null };
}

function statusLabel(status: EffectiveStatus): string {
  switch (status) {
    case "untranslated":
      return "未翻译";
    case "queued":
      return "排队中…";
    case "loading":
      return "翻译中…";
    case "translated":
      return "已翻译";
    case "error":
      return "翻译失败";
    case "skipped":
      return "已跳过";
  }
}

interface FlowAnchorTarget {
  pageIndex: number;
  blockId: string | null;
  blockOffset: number | null;
  pageOffset: number;
}

function findWithData(
  container: HTMLElement,
  selector: string,
  datasetKey: string,
  value: string,
): HTMLElement | null {
  for (const element of Array.from(
    container.querySelectorAll<HTMLElement>(selector),
  )) {
    if (element.dataset[datasetKey] === value) {
      return element;
    }
  }
  return null;
}

function uniqueHighlights(
  ranges: readonly FlowHighlightRange[] | undefined,
): Highlight[] {
  if (!ranges || ranges.length === 0) return [];
  const seen = new Set<string>();
  const result: Highlight[] = [];
  for (const range of ranges) {
    if (!seen.has(range.highlight.id)) {
      seen.add(range.highlight.id);
      result.push(range.highlight);
    }
  }
  return result;
}

function FlowSkippedRegion({
  pageIndex,
  blockId,
  bbox,
  kindLabel,
  reason,
  pdfSource,
  scrollRootRef,
  onSwitchToOriginalAtPage,
}: {
  pageIndex: number;
  blockId: string | null;
  bbox: NormalizedRect;
  kindLabel: string;
  reason: string;
  pdfSource: ReaderPdfSource | null;
  scrollRootRef: RefObject<HTMLDivElement | null>;
  onSwitchToOriginalAtPage: (pageIndex: number) => void;
}) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [cropState, setCropState] = useState<"unavailable" | "pending" | "ready">(
    "unavailable",
  );

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!pdfSource || !canvas) {
      setCropState("unavailable");
      return;
    }
    let cancelled = false;
    let observer: IntersectionObserver | null = null;
    const renderCrop = () => {
      if (cancelled) return;
      setCropState("pending");
      pdfSource
        .renderRegion(pageIndex, bbox, canvas)
        .then(() => {
          if (!cancelled) setCropState("ready");
        })
        .catch(() => {
          if (!cancelled) setCropState("unavailable");
        });
    };
    if (
      typeof IntersectionObserver !== "undefined" &&
      scrollRootRef.current
    ) {
      observer = new IntersectionObserver(
        (entries) => {
          if (entries.some((entry) => entry.isIntersecting)) {
            observer?.disconnect();
            observer = null;
            renderCrop();
          }
        },
        { root: scrollRootRef.current, rootMargin: "240px" },
      );
      observer.observe(canvas);
    } else {
      renderCrop();
    }
    return () => {
      cancelled = true;
      observer?.disconnect();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    pdfSource,
    pageIndex,
    bbox[0],
    bbox[1],
    bbox[2],
    bbox[3],
    scrollRootRef,
  ]);

  return (
    <button
      type="button"
      className="flow-skipped-region"
      data-testid={`flow-skipped-${blockId ?? `page-${pageIndex}`}`}
      data-kind={blockId ? "visual-skip" : "scanned-page"}
      title="查看原版面"
      onClick={() => onSwitchToOriginalAtPage(pageIndex)}
    >
      <canvas
        ref={canvasRef}
        className="flow-crop-canvas"
        hidden={cropState !== "ready"}
        aria-hidden="true"
      />
      {cropState !== "ready" ? (
        <span className="flow-crop-placeholder" aria-hidden="true">
          原版面
        </span>
      ) : null}
      <span className="flow-skipped-meta">
        <span className="flow-state-badge state-skipped">已跳过</span>
        <span className="flow-skipped-reason">
          {kindLabel} · {reason}
        </span>
        <span className="flow-view-original">查看原版面</span>
      </span>
    </button>
  );
}

interface FlowBlockViewProps {
  page: PageTextModel;
  block: TextBlock;
  viewMode: ViewMode;
  states: TranslationStateMap;
  highlightRanges: readonly FlowHighlightRange[] | undefined;
  pdfSource: ReaderPdfSource | null;
  scrollRootRef: RefObject<HTMLDivElement | null>;
  onRetryBlock: (blockId: string) => void;
  onToggleExpanded: (blockId: string) => void;
  onAskAiBlock: (block: TextBlock, pageIndex: number) => void;
  onSelectHighlight: (highlightId: string) => void;
  onSwitchToOriginalAtPage: (pageIndex: number) => void;
}

function FlowBlockView({
  page,
  block,
  viewMode,
  states,
  highlightRanges,
  pdfSource,
  scrollRootRef,
  onRetryBlock,
  onToggleExpanded,
  onAskAiBlock,
  onSelectHighlight,
  onSwitchToOriginalAtPage,
}: FlowBlockViewProps) {
  const effective = effectiveBlockState(block, states);
  const policy = translationPolicyForKind(block.kind);
  const isVisualSkip = !policy.translatable && VISUAL_SKIP_KINDS.has(block.kind);

  if (isVisualSkip) {
    return (
      <div
        className="flow-block flow-block-visual-skip"
        data-flow-block={block.id}
        data-block-id={block.id}
        data-page-index={page.pageIndex}
        data-kind={block.kind}
        data-status="skipped"
        data-testid={`flow-block-${block.id}`}
      >
        <FlowSkippedRegion
          pageIndex={page.pageIndex}
          blockId={block.id}
          bbox={block.bbox}
          kindLabel={KIND_LABELS[block.kind]}
          reason={effective.skipReason ?? "已跳过翻译"}
          pdfSource={pdfSource}
          scrollRootRef={scrollRootRef}
          onSwitchToOriginalAtPage={onSwitchToOriginalAtPage}
        />
      </div>
    );
  }

  const state = effective.state;
  const translatedText = state?.translatedText ?? "";
  const isTranslated = effective.status === "translated";
  const longTranslation =
    isTranslated && translatedText.length > LONG_TRANSLATION_CHARS;
  const expanded = Boolean(state?.expanded);
  const showSource = viewMode !== "translated" || !isTranslated;
  const mutedSource = viewMode === "translated" && !isTranslated;
  const segments = buildHighlightSegments(block.text, highlightRanges ?? []);
  const firstSegmentForHighlight = new Map<string, number>();
  segments.forEach((segment, index) => {
    if (segment.highlight && !firstSegmentForHighlight.has(segment.highlight.id)) {
      firstSegmentForHighlight.set(segment.highlight.id, index);
    }
  });
  const blockHighlights = uniqueHighlights(highlightRanges);

  const handleHighlightKeyDown = (
    event: KeyboardEvent<HTMLSpanElement>,
    highlightId: string,
  ) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      event.stopPropagation();
      onSelectHighlight(highlightId);
    }
  };
  const handleHighlightClick = (
    event: MouseEvent<HTMLSpanElement>,
    highlightId: string,
  ) => {
    event.stopPropagation();
    onSelectHighlight(highlightId);
  };

  return (
    <div
      className={`flow-block flow-block-${block.kind}${
        viewMode === "translated" ? " mode-translated" : " mode-bilingual"
      }`}
      data-flow-block={block.id}
      data-block-id={block.id}
      data-page-index={page.pageIndex}
      data-kind={block.kind}
      data-status={effective.status}
      data-expanded={expanded ? "true" : "false"}
      data-testid={`flow-block-${block.id}`}
      aria-label={`${statusLabel(effective.status)}：${block.text.slice(0, 48)}`}
    >
      {showSource ? (
        <div
          className={`flow-source${mutedSource ? " flow-source-muted" : ""}`}
          data-flow-source-block={block.id}
          data-page-index={page.pageIndex}
          data-testid={`flow-source-${block.id}`}
        >
          {segments.map((segment, index) => {
            if (!segment.highlight) {
              return <span key={`plain-${segment.start}-${index}`}>{segment.text}</span>;
            }
            const highlight = segment.highlight;
            const orphaned = highlight.anchorStatus === "orphaned";
            const isFirst =
              firstSegmentForHighlight.get(highlight.id) === index;
            return (
              <span
                key={`${highlight.id}-${segment.start}-${index}`}
                role="button"
                tabIndex={0}
                className={`flow-highlight flow-highlight-${highlight.colorKey}${
                  orphaned ? " flow-highlight-orphaned" : ""
                }`}
                data-highlight-id={highlight.id}
                data-color-key={highlight.colorKey}
                data-anchor-status={highlight.anchorStatus}
                data-testid={isFirst ? `highlight-${highlight.id}` : undefined}
                aria-label={
                  orphaned
                    ? `孤立高亮（Orphaned Highlight，无法重锚，请检查）：${highlight.quoteExact.slice(0, 48)}`
                    : `高亮：${highlight.quoteExact.slice(0, 48)}`
                }
                title={
                  orphaned
                    ? `孤立高亮（Orphaned Highlight）：${highlight.quoteExact}`
                    : highlight.quoteExact
                }
                onClick={(event) => handleHighlightClick(event, highlight.id)}
                onKeyDown={(event) =>
                  handleHighlightKeyDown(event, highlight.id)
                }
              >
                {segment.text}
                {orphaned && isFirst ? (
                  <span className="flow-highlight-orphan-badge" aria-hidden="true">
                    !
                  </span>
                ) : null}
              </span>
            );
          })}
        </div>
      ) : null}

      {isTranslated ? (
        <div
          className="flow-translation"
          data-flow-translation-block={block.id}
          data-page-index={page.pageIndex}
          data-testid={`flow-translation-${block.id}`}
        >
          <div className="flow-translation-meta">
            <span className="flow-state-badge state-translated">已翻译</span>
            {viewMode === "translated" && blockHighlights.length > 0 ? (
              <span className="flow-translation-highlights">
                {blockHighlights.map((highlight) => {
                  const orphaned = highlight.anchorStatus === "orphaned";
                  return (
                    <button
                      key={highlight.id}
                      type="button"
                      className={`flow-highlight-chip flow-highlight-chip-${highlight.colorKey}`}
                      data-highlight-id={highlight.id}
                      data-color-key={highlight.colorKey}
                      data-anchor-status={highlight.anchorStatus}
                      title={highlight.quoteExact}
                      aria-label={
                        orphaned
                          ? `孤立高亮（Orphaned Highlight）：${highlight.quoteExact.slice(0, 48)}`
                          : `高亮：${highlight.quoteExact.slice(0, 48)}`
                      }
                      onClick={(event) => {
                        event.stopPropagation();
                        onSelectHighlight(highlight.id);
                      }}
                    >
                      {orphaned ? "! " : ""}
                      高亮
                    </button>
                  );
                })}
              </span>
            ) : null}
            <button
              type="button"
              className="flow-ask-ai"
              onClick={() => onAskAiBlock(block, page.pageIndex)}
            >
              问 AI
            </button>
          </div>
          <div
            className={`flow-translation-text${
              longTranslation ? " clippable" : ""
            }${longTranslation && !expanded ? " clipped" : ""}${
              longTranslation && expanded ? " expanded" : ""
            }`}
            data-testid={`translation-text-${block.id}`}
          >
            {translatedText}
          </div>
          {longTranslation ? (
            <button
              type="button"
              className="flow-expand"
              aria-expanded={expanded}
              onClick={() => onToggleExpanded(block.id)}
            >
              {expanded ? "收起译文" : "展开译文"}
            </button>
          ) : null}
        </div>
      ) : (
        <div className="flow-translation-status" data-status={effective.status}>
          {effective.status === "untranslated" ? (
            <div className="flow-status flow-status-untranslated" role="status">
              <span className="flow-state-badge state-untranslated">未翻译</span>
              <button
                type="button"
                className="flow-ask-ai"
                onClick={() => onAskAiBlock(block, page.pageIndex)}
              >
                问 AI
              </button>
            </div>
          ) : null}
          {effective.status === "queued" || effective.status === "loading" ? (
            <div
              className={`flow-status flow-status-${effective.status}`}
              role="status"
            >
              <span className="flow-status-dot" aria-hidden="true" />
              <span className="flow-state-badge state-pending">
                {statusLabel(effective.status)}
              </span>
              <button
                type="button"
                className="flow-ask-ai"
                onClick={() => onAskAiBlock(block, page.pageIndex)}
              >
                问 AI
              </button>
            </div>
          ) : null}
          {effective.status === "error" ? (
            <div className="flow-status flow-status-error" role="alert">
              <span className="flow-state-badge state-error">翻译失败</span>
              <span>失败：{state?.error?.message ?? "翻译失败"}</span>
              <button
                type="button"
                className="flow-retry"
                onClick={() => onRetryBlock(block.id)}
              >
                重试
              </button>
              <button
                type="button"
                className="flow-ask-ai"
                onClick={() => onAskAiBlock(block, page.pageIndex)}
              >
                问 AI
              </button>
            </div>
          ) : null}
          {effective.status === "skipped" ? (
            <div className="flow-status flow-status-skipped" role="status">
              <span className="flow-state-badge state-skipped">已跳过</span>
              <span>已跳过 · {effective.skipReason ?? "不翻译"}</span>
              <button
                type="button"
                className="flow-ask-ai"
                onClick={() => onAskAiBlock(block, page.pageIndex)}
              >
                问 AI
              </button>
            </div>
          ) : null}
        </div>
      )}
    </div>
  );
}

export interface ReadingFlowProps {
  pages: readonly PageTextModel[];
  pageCount?: number;
  viewMode: ViewMode;
  fontScale: number;
  states: TranslationStateMap;
  highlights: readonly Highlight[];
  pdfSource: ReaderPdfSource | null;
  initialPageIndex: number;
  initialPageOffset: number;
  initialBlockId: string | null;
  initialBlockOffset: number | null;
  onProgressChange: (progress: ReaderPageProgress) => void;
  onSelectionChange: (selection: PageTextSelection | null) => void;
  onSelectionRejected: (message: string | null) => void;
  onRetryBlock: (blockId: string) => void;
  onToggleExpanded: (blockId: string) => void;
  onAskAiBlock: (block: TextBlock, pageIndex: number) => void;
  onSelectHighlight: (highlightId: string) => void;
  onSwitchToOriginalAtPage: (pageIndex: number) => void;
}

/**
 * Reading Flow（重排阅读流）: single-column centered reflowed HTML surface for
 * Bilingual and Translated Translation Modes. Original Text Blocks are full
 * selectable HTML text; translations stack beneath (Bilingual) or replace the
 * display (Translated). Page height is dynamic; long translations expand in
 * place instead of scrolling inside a fixed bbox.
 */
export function ReadingFlow({
  pages,
  viewMode,
  fontScale,
  states,
  highlights,
  pdfSource,
  initialPageIndex,
  initialPageOffset,
  initialBlockId,
  initialBlockOffset,
  onProgressChange,
  onSelectionChange,
  onSelectionRejected,
  onRetryBlock,
  onToggleExpanded,
  onAskAiBlock,
  onSelectHighlight,
  onSwitchToOriginalAtPage,
}: ReadingFlowProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const pagesRef = useRef(pages);
  pagesRef.current = pages;
  const callbacksRef = useRef({
    onProgressChange,
    onSelectionChange,
    onSelectionRejected,
  });
  callbacksRef.current = {
    onProgressChange,
    onSelectionChange,
    onSelectionRejected,
  };

  const restoredRef = useRef(false);
  const pendingRestoreRef = useRef<FlowAnchorTarget | null>(null);
  const lastAnchorRef = useRef<FlowAnchorTarget>({
    pageIndex: initialPageIndex,
    blockId: initialBlockId,
    blockOffset: initialBlockOffset,
    pageOffset: initialPageOffset,
  });
  const lastReportedRef = useRef<ReaderPageProgress | null>(null);
  const lastSelectionKeyRef = useRef("");
  const lastRejectionRef = useRef<string | null>(null);
  const lastViewModeRef = useRef<ViewMode>(viewMode);
  const suppressScrollRef = useRef(false);
  const programmaticScrollTopRef = useRef<number | null>(null);

  const pagesByIndex = useMemo(
    () => new Map(pages.map((page) => [page.pageIndex, page])),
    [pages],
  );
  const highlightMapping = useMemo(
    () => mapHighlightsToFlow(highlights, pagesByIndex),
    [highlights, pagesByIndex],
  );

  const scrollToAnchor = useCallback((target: FlowAnchorTarget) => {
    const container = scrollRef.current;
    if (!container) return;
    const containerRect = container.getBoundingClientRect();
    const viewportHeight = container.clientHeight;
    if (viewportHeight <= 0 || containerRect.height <= 0) return;
    let nextScrollTop: number | null = null;
    if (target.blockId) {
      const blockElement = findWithData(
        container,
        "[data-flow-block]",
        "flowBlock",
        target.blockId,
      );
      if (blockElement) {
        const blockRect = blockElement.getBoundingClientRect();
        if (blockRect.height > 0) {
          const blockTop =
            blockRect.top - containerRect.top + container.scrollTop;
          nextScrollTop =
            blockTop +
            (target.blockOffset ?? 0) * blockRect.height -
            viewportHeight * READING_REFERENCE_RATIO;
        }
      }
    }
    if (nextScrollTop === null) {
      const pageElement = findWithData(
        container,
        "[data-flow-page]",
        "flowPage",
        String(target.pageIndex),
      );
      if (pageElement) {
        const pageRect = pageElement.getBoundingClientRect();
        const pageTop =
          pageRect.top - containerRect.top + container.scrollTop;
        nextScrollTop =
          pageTop +
          Math.max(0, Math.min(1, target.pageOffset)) * pageRect.height -
          viewportHeight * READING_REFERENCE_RATIO;
      }
    }
    if (nextScrollTop === null) return;
    const clamped = Math.max(
      0,
      Math.min(
        nextScrollTop,
        Math.max(0, container.scrollHeight - viewportHeight),
      ),
    );
    suppressScrollRef.current = true;
    programmaticScrollTopRef.current = clamped;
    container.scrollTop = clamped;
  }, []);

  const measureAndReport = useCallback(() => {
    const container = scrollRef.current;
    if (!container) return;
    const viewportHeight = container.clientHeight;
    const containerRect = container.getBoundingClientRect();
    if (viewportHeight <= 0 || containerRect.height <= 0) return;
    const referenceY =
      containerRect.top +
      Math.min(viewportHeight, containerRect.height) * READING_REFERENCE_RATIO;
    const pageElements = Array.from(
      container.querySelectorAll<HTMLElement>("[data-flow-page]"),
    );
    const pageRects = pageElements
      .map((element) => {
        const rect = element.getBoundingClientRect();
        return {
          pageIndex: Number(element.dataset.flowPage),
          top: rect.top,
          bottom: rect.bottom,
        };
      })
      .filter((rect) => Number.isFinite(rect.pageIndex) && rect.bottom > rect.top);
    if (pageRects.length === 0) return;
    const pageIndex = pageIndexAtReference(referenceY, pageRects);
    if (pageIndex === null) return;
    const currentPageElement = pageElements.find(
      (element) => Number(element.dataset.flowPage) === pageIndex,
    );
    const blockRects = currentPageElement
      ? Array.from(
          currentPageElement.querySelectorAll<HTMLElement>("[data-flow-block]"),
        )
          .map((element) => {
            const rect = element.getBoundingClientRect();
            return {
              blockId: element.dataset.flowBlock ?? "",
              top: rect.top,
              bottom: rect.bottom,
            };
          })
          .filter((rect) => rect.blockId && rect.bottom > rect.top)
      : [];
    const anchor = anchorAtReference(referenceY, blockRects);
    const pageRect = pageRects.find((rect) => rect.pageIndex === pageIndex);
    const pageModel = pagesRef.current.find(
      (page) => page.pageIndex === pageIndex,
    );
    let pageOffset: number;
    if (anchor) {
      const block = pageModel?.blocks.find((item) => item.id === anchor.blockId);
      pageOffset = block
        ? pageOffsetForBlock(block, anchor.blockOffset)
        : Math.min(
            1,
            Math.max(
              0,
              (referenceY - (pageRect?.top ?? referenceY)) /
                Math.max(1, (pageRect?.bottom ?? referenceY) - (pageRect?.top ?? referenceY)),
            ),
          );
    } else {
      pageOffset = pageRect
        ? Math.min(
            1,
            Math.max(
              0,
              (referenceY - pageRect.top) /
                Math.max(1, pageRect.bottom - pageRect.top),
            ),
          )
        : lastAnchorRef.current.pageOffset;
    }
    const nextAnchor: FlowAnchorTarget = {
      pageIndex,
      blockId: anchor?.blockId ?? null,
      blockOffset: anchor?.blockOffset ?? null,
      pageOffset,
    };
    lastAnchorRef.current = nextAnchor;
    const reported = lastReportedRef.current;
    if (
      reported &&
      reported.pageIndex === pageIndex &&
      Math.abs(reported.pageOffset - pageOffset) < 0.001 &&
      (reported.flowBlockId ?? null) === nextAnchor.blockId &&
      Math.abs(
        (reported.flowBlockOffset ?? 0) - (nextAnchor.blockOffset ?? 0),
      ) < 0.001
    ) {
      return;
    }
    lastReportedRef.current = {
      pageIndex,
      pageOffset,
      flowBlockId: nextAnchor.blockId,
      flowBlockOffset: nextAnchor.blockOffset,
    };
    callbacksRef.current.onProgressChange({
      pageIndex,
      pageOffset,
      flowBlockId: nextAnchor.blockId,
      flowBlockOffset: nextAnchor.blockOffset,
    });
  }, []);

  // Restore the saved Reading Flow anchor (or current page nearest block)
  // once the Text Block model is available.
  useEffect(() => {
    if (restoredRef.current || pages.length === 0) return;
    const target = resolveReadingFlowRestoreTarget(pages, {
      pageIndex: initialPageIndex,
      pageOffset: initialPageOffset,
      flowBlockId: initialBlockId,
      flowBlockOffset: initialBlockOffset,
      preferSavedFlowAnchor: true,
    });
    const blockEntry = findFlowBlockById(pages, target.blockId);
    const restored: FlowAnchorTarget = {
      pageIndex: target.pageIndex,
      blockId: target.blockId,
      blockOffset: target.blockOffset,
      pageOffset: blockEntry
        ? pageOffsetForBlock(blockEntry.block, target.blockOffset ?? 0)
        : initialPageOffset,
    };
    lastAnchorRef.current = restored;
    pendingRestoreRef.current = restored;
    restoredRef.current = true;
    scrollToAnchor(restored);
    measureAndReport();
    // Restore only once per mounted flow/model; later height changes re-anchor
    // through pendingRestoreRef until the user interacts.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pages]);

  // Keep the current block/page anchored while translations hydrate/expand
  // during initial restore, and refresh measurements on layout changes.
  useEffect(() => {
    if (!restoredRef.current) return;
    if (pendingRestoreRef.current) {
      scrollToAnchor(pendingRestoreRef.current);
    }
    measureAndReport();
  }, [states, fontScale, pages, measureAndReport, scrollToAnchor]);

  // Preserve the nearest-block position across Bilingual <-> Translated mode
  // switches (source/translation visibility changes dynamic page height).
  useEffect(() => {
    if (lastViewModeRef.current === viewMode) return;
    lastViewModeRef.current = viewMode;
    if (!restoredRef.current) return;
    const target = lastAnchorRef.current;
    scrollToAnchor(target);
    if (pendingRestoreRef.current) {
      pendingRestoreRef.current = target;
    }
    measureAndReport();
  }, [viewMode, measureAndReport, scrollToAnchor]);

  // Scroll tracking with a single stable reading reference line.
  useEffect(() => {
    const container = scrollRef.current;
    if (!container) return;
    let frame: number | null = null;
    const handleScroll = () => {
      if (suppressScrollRef.current) {
        suppressScrollRef.current = false;
        if (
          programmaticScrollTopRef.current !== null &&
          Math.abs(container.scrollTop - programmaticScrollTopRef.current) < 1
        ) {
          return;
        }
      }
      pendingRestoreRef.current = null;
      if (typeof window.requestAnimationFrame === "function") {
        if (frame !== null) return;
        frame = window.requestAnimationFrame(() => {
          frame = null;
          measureAndReport();
        });
      } else {
        measureAndReport();
      }
    };
    container.addEventListener("scroll", handleScroll, { passive: true });
    return () => {
      container.removeEventListener("scroll", handleScroll);
      if (
        frame !== null &&
        typeof window.cancelAnimationFrame === "function"
      ) {
        window.cancelAnimationFrame(frame);
      }
    };
  }, [measureAndReport]);

  // Re-measure when page/content height changes (dynamic page height).
  useEffect(() => {
    const content = contentRef.current;
    if (!content || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      if (!restoredRef.current) return;
      if (pendingRestoreRef.current) {
        scrollToAnchor(pendingRestoreRef.current);
      }
      measureAndReport();
    });
    observer.observe(content);
    return () => observer.disconnect();
  }, [measureAndReport, scrollToAnchor]);

  // Map DOM Selections in source blocks (or translated blocks in Translated
  // mode) to page-level source anchors; reject cross-page selections.
  useEffect(() => {
    const emit = (selection: PageTextSelection | null) => {
      const key = selection
        ? `${selection.pageIndex}:${selection.textStart}:${selection.textEnd}:${selection.rects.length}`
        : "";
      if (key === lastSelectionKeyRef.current) return;
      lastSelectionKeyRef.current = key;
      callbacksRef.current.onSelectionChange(selection);
    };
    const handleSelection = () => {
      const root = scrollRef.current;
      if (!root) return;
      const selection = window.getSelection();
      if (!selection || selection.rangeCount === 0 || selection.isCollapsed) {
        if (lastRejectionRef.current !== null) {
          lastRejectionRef.current = null;
          callbacksRef.current.onSelectionRejected(null);
        }
        emit(null);
        return;
      }
      const range = selection.getRangeAt(0);
      if (
        !root.contains(range.startContainer) ||
        !root.contains(range.endContainer)
      ) {
        return;
      }
      const mapped = mapDomRangeToFlowSelection({
        range,
        root,
        pages: pagesRef.current,
      });
      if (!mapped) {
        if (lastRejectionRef.current !== null) {
          lastRejectionRef.current = null;
          callbacksRef.current.onSelectionRejected(null);
        }
        emit(null);
        return;
      }
      if (mapped.kind === "reject") {
        if (lastRejectionRef.current !== mapped.message) {
          lastRejectionRef.current = mapped.message;
          callbacksRef.current.onSelectionRejected(mapped.message);
        }
        emit(null);
        return;
      }
      if (lastRejectionRef.current !== null) {
        lastRejectionRef.current = null;
        callbacksRef.current.onSelectionRejected(null);
      }
      emit(mapped.selection);
    };
    document.addEventListener("selectionchange", handleSelection);
    return () => {
      document.removeEventListener("selectionchange", handleSelection);
    };
  }, []);

  const unmappableCount = highlightMapping.unmappableCount;
  const orderedPages = useMemo(
    () => [...pages].sort((left, right) => left.pageIndex - right.pageIndex),
    [pages],
  );

  return (
    <div
      className={`reading-flow-view reader-viewport view-mode-${viewMode}`}
      ref={scrollRef}
      tabIndex={0}
      aria-label="重排阅读流"
      data-testid="reading-flow-viewport"
      data-view-mode={viewMode}
      onPointerDown={() => {
        pendingRestoreRef.current = null;
      }}
      onKeyDown={() => {
        pendingRestoreRef.current = null;
      }}
    >
      <div
        className="reading-flow"
        data-testid="reading-flow"
        data-view-mode={viewMode}
        style={
          { "--reading-font-scale": String(fontScale) } as CSSProperties
        }
      >
        <div className="reading-flow-column" ref={contentRef}>
          {unmappableCount > 0 ? (
            <p className="flow-unmappable-notice" role="status">
              有 {unmappableCount} 条高亮无法在重排模式定位，切换到原文查看
            </p>
          ) : null}
          {orderedPages.length === 0 ? (
            <p className="flow-loading" aria-live="polite">
              正在提取 Text Blocks…
            </p>
          ) : null}
          {orderedPages.map((page) => (
            <article
              key={page.pageIndex}
              className={`flow-page${
                page.isScanned ? " flow-page-scanned" : ""
              }`}
              data-flow-page={page.pageIndex}
              data-page-index={page.pageIndex}
              data-testid={`flow-page-${page.pageIndex}`}
            >
              <header className="flow-page-label">
                第 {page.pageIndex + 1} 页
              </header>
              {page.isScanned ? (
                <div className="flow-scanned-page" role="status">
                  <p className="flow-scanned-title">
                    扫描页（无文本层）已跳过翻译
                  </p>
                  <FlowSkippedRegion
                    pageIndex={page.pageIndex}
                    blockId={null}
                    bbox={[0, 0, 1, 1]}
                    kindLabel="扫描页"
                    reason="无文本层，不做 OCR"
                    pdfSource={pdfSource}
                    scrollRootRef={scrollRef}
                    onSwitchToOriginalAtPage={onSwitchToOriginalAtPage}
                  />
                </div>
              ) : page.blocks.length === 0 ? (
                <div className="flow-empty-page">
                  <p>本页没有可重排的 Text Block。</p>
                  <FlowSkippedRegion
                    pageIndex={page.pageIndex}
                    blockId={null}
                    bbox={[0, 0, 1, 1]}
                    kindLabel="本页"
                    reason="无可用 Text Block"
                    pdfSource={pdfSource}
                    scrollRootRef={scrollRef}
                    onSwitchToOriginalAtPage={onSwitchToOriginalAtPage}
                  />
                </div>
              ) : (
                page.blocks.map((block) => (
                  <FlowBlockView
                    key={block.id}
                    page={page}
                    block={block}
                    viewMode={viewMode}
                    states={states}
                    highlightRanges={highlightMapping.rangesByBlock.get(
                      block.id,
                    )}
                    pdfSource={pdfSource}
                    scrollRootRef={scrollRef}
                    onRetryBlock={onRetryBlock}
                    onToggleExpanded={onToggleExpanded}
                    onAskAiBlock={onAskAiBlock}
                    onSelectHighlight={onSelectHighlight}
                    onSwitchToOriginalAtPage={onSwitchToOriginalAtPage}
                  />
                ))
              )}
            </article>
          ))}
        </div>
      </div>
    </div>
  );
}
