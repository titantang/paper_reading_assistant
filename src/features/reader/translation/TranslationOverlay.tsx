import type { PageLayouts } from "../pageLayout";
import { projectNormalizedRect } from "../annotations/geometry";
import type { PageTextModel, TextBlock } from "../text/types";
import type { ViewMode } from "../types";
import type { BlockTranslationState, TranslationStateMap } from "./types";

interface TranslationOverlayProps {
  layout: PageLayouts;
  pages: readonly PageTextModel[];
  states: TranslationStateMap;
  viewMode: ViewMode;
  rotation?: number;
  onRetryBlock?: (blockId: string) => void;
  onToggleExpanded?: (blockId: string) => void;
  onAskAiBlock?: (block: TextBlock, pageIndex: number) => void;
}

const LONG_TRANSLATION_CHARS = 140;

function statusLabel(state: BlockTranslationState): string {
  switch (state.status) {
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

function TranslationBlockOverlay({
  block,
  state,
  pageWidth,
  pageHeight,
  rotation,
  onRetryBlock,
  onToggleExpanded,
  onAskAiBlock,
}: {
  block: TextBlock;
  state: BlockTranslationState;
  pageWidth: number;
  pageHeight: number;
  rotation?: number;
  onRetryBlock?: (blockId: string) => void;
  onToggleExpanded?: (blockId: string) => void;
  onAskAiBlock?: (block: TextBlock, pageIndex: number) => void;
}) {
  const box = projectNormalizedRect(block.bbox, pageWidth, pageHeight, rotation ?? 0);
  const left = box.left;
  const width = Math.max(box.width, 24);
  const height = Math.max(box.height, 16);
  const top = box.top;
  const lineHeight = height / Math.max(block.lineCount, 1);
  const fontSize = Math.min(15, Math.max(9, lineHeight * 0.62));
  const translatedText = state.translatedText ?? "";
  const longTranslation =
    state.status === "translated" &&
    translatedText.length > LONG_TRANSLATION_CHARS;
  const expanded = Boolean(state.expanded);

  return (
    <div
      className={`translation-block translation-block-${block.kind}`}
      data-testid={`translation-block-${block.id}`}
      data-block-id={block.id}
      data-status={state.status}
      data-expanded={expanded ? "true" : "false"}
      style={{
        left: `${left}px`,
        top: `${top}px`,
        width: `${width}px`,
        height: `${height}px`,
        fontSize: `${fontSize}px`,
      }}
      aria-label={`${statusLabel(state)}：${block.text.slice(0, 48)}`}
    >
      {state.status === "translated" ? (
        <>
          <div className="translation-badge" aria-hidden="true">
            译
          </div>
          <div
            className={`translation-text${expanded ? " expanded" : ""}`}
            data-testid={`translation-text-${block.id}`}
          >
            {translatedText}
          </div>
          {longTranslation ? (
            <button
              type="button"
              className="translation-expand"
              aria-expanded={expanded}
              onClick={() => onToggleExpanded?.(block.id)}
            >
              {expanded ? "收起译文" : "展开译文"}
            </button>
          ) : null}
        </>
      ) : null}
      {state.status === "queued" || state.status === "loading" ? (
        <div className="translation-status-pill" role="status">
          <span className="translation-dot" aria-hidden="true" />
          {statusLabel(state)}
        </div>
      ) : null}
      {state.status === "skipped" ? (
        <div className="translation-skipped">
          已跳过 · {state.skipReason ?? "不翻译"}
        </div>
      ) : null}
      {state.status === "error" ? (
        <div className="translation-error" role="alert">
          <span>失败：{state.error?.message ?? "翻译失败"}</span>
          <button
            type="button"
            className="translation-retry"
            onClick={() => onRetryBlock?.(block.id)}
          >
            重试
          </button>
        </div>
      ) : null}
      {onAskAiBlock ? (
        <button
          type="button"
          className="translation-ask-ai"
          onClick={(event) => {
            event.stopPropagation();
            onAskAiBlock(block, block.pageIndex);
          }}
        >
          问 AI
        </button>
      ) : null}
    </div>
  );
}

/**
 * In-page translation overlay positioned strictly inside each source Text
 * Block's PDF-space bounding box. Hidden in Original mode; bilingual mode
 * keeps the source page visible beneath translucent cards; translated mode
 * uses opaque cards.
 */
export function TranslationOverlay({
  layout,
  pages,
  states,
  viewMode,
  rotation = 0,
  onRetryBlock,
  onToggleExpanded,
  onAskAiBlock,
}: TranslationOverlayProps) {
  if (viewMode === "original") {
    return null;
  }
  if (layout.pages.length === 0) {
    return null;
  }
  const pageWidth = layout.displayWidth;
  return (
    <div
      className={`translation-overlay view-mode-${viewMode}`}
      data-testid="translation-overlay"
      style={{
        width: `${pageWidth}px`,
        height: `${layout.totalHeight}px`,
      }}
    >
      {pages.map((page) => {
        const metrics = layout.pages[page.pageIndex];
        if (!metrics || page.isScanned || page.blocks.length === 0) {
          return null;
        }
        const blocksWithState = page.blocks.filter((block) => states[block.id]);
        if (blocksWithState.length === 0) {
          return null;
        }
        return (
          <div
            key={page.pageIndex}
            className="translation-page-overlay"
            data-page-index={page.pageIndex}
            style={{
              top: `${metrics.top}px`,
              width: `${pageWidth}px`,
              height: `${metrics.height}px`,
            }}
          >
            {blocksWithState.map((block) => (
              <TranslationBlockOverlay
                key={block.id}
                block={block}
                state={states[block.id]}
                pageWidth={pageWidth}
                pageHeight={metrics.height}
                rotation={rotation}
                onRetryBlock={onRetryBlock}
                onToggleExpanded={onToggleExpanded}
                onAskAiBlock={onAskAiBlock}
              />
            ))}
          </div>
        );
      })}
    </div>
  );
}
