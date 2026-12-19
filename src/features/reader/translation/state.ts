import type { AppErrorEnvelope } from "../../../lib/errors";
import {
  translationPolicyForKind,
} from "../text/policy";
import type { PageTextModel, TextBlock } from "../text/types";
import type {
  BlockTranslationState,
  CachedBlockTranslation,
  PageTranslationSummary,
  TranslationBlockEvent,
  TranslationEvent,
  TranslationStateMap,
} from "./types";

/**
 * Initialize per-block UI states when the user starts translating a page:
 * hard-skip kinds show skipped(reason), already successful/skipped blocks are
 * preserved (successful translations are never overwritten), and the rest are
 * queued for the backend pipeline.
 */
export function preparePageForTranslation(
  page: PageTextModel,
  current: TranslationStateMap,
): TranslationStateMap {
  const next: TranslationStateMap = { ...current };
  for (const block of page.blocks) {
    const existing = current[block.id];
    if (
      existing &&
      (existing.status === "translated" || existing.status === "skipped")
    ) {
      continue;
    }
    const policy = translationPolicyForKind(block.kind);
    if (!policy.translatable) {
      next[block.id] = {
        status: "skipped",
        skipReason: policy.skipReason ?? block.skipReason ?? "已跳过翻译",
        translatedText: null,
        error: null,
        expanded: existing?.expanded ?? false,
      };
    } else {
      next[block.id] = {
        status: "queued",
        translatedText: null,
        skipReason: null,
        error: null,
        cached: false,
        expanded: existing?.expanded ?? false,
      };
    }
  }
  return next;
}

/** Mark only the requested retry blocks as queued without touching successes. */
export function prepareBlocksForRetry(
  blockIds: readonly string[],
  current: TranslationStateMap,
): TranslationStateMap {
  const next: TranslationStateMap = { ...current };
  for (const id of blockIds) {
    next[id] = {
      status: "queued",
      translatedText: null,
      skipReason: null,
      error: null,
      cached: false,
      expanded: current[id]?.expanded ?? false,
    };
  }
  return next;
}

/** Apply one backend block event to the UI state map. */
export function applyBlockEvent(
  current: TranslationStateMap,
  event: TranslationBlockEvent,
): TranslationStateMap {
  const existing = current[event.blockId];
  const nextState: BlockTranslationState = {
    status: event.status,
    translatedText:
      event.status === "translated"
        ? event.translatedText ?? existing?.translatedText ?? null
        : null,
    skipReason: event.status === "skipped" ? event.skipReason ?? null : null,
    error: event.status === "error" ? event.error ?? null : null,
    cached: event.status === "translated" ? Boolean(event.cached) : false,
    expanded: existing?.expanded ?? false,
  };
  return { ...current, [event.blockId]: nextState };
}

export function applyTranslationEvent(
  current: TranslationStateMap,
  event: TranslationEvent,
): TranslationStateMap {
  if (event.type === "block") {
    return applyBlockEvent(current, event);
  }
  return current;
}

/** Merge cached Translation Entries hydrated from SQLite without a Provider call. */
export function applyCachedTranslations(
  current: TranslationStateMap,
  blocks: readonly CachedBlockTranslation[],
): TranslationStateMap {
  if (blocks.length === 0) {
    return current;
  }
  const next: TranslationStateMap = { ...current };
  for (const block of blocks) {
    const existing = current[block.blockId];
    if (existing && (existing.status === "translated" || existing.status === "error")) {
      continue;
    }
    next[block.blockId] = {
      status: "translated",
      translatedText: block.translatedText,
      skipReason: null,
      error: null,
      cached: true,
      expanded: existing?.expanded ?? false,
    };
  }
  return next;
}

/** Mark queued/loading blocks on a page as failed when a job-level error occurs. */
export function failPendingBlocks(
  current: TranslationStateMap,
  page: PageTextModel,
  error: AppErrorEnvelope,
): TranslationStateMap {
  let changed = false;
  const next: TranslationStateMap = { ...current };
  for (const block of page.blocks) {
    const existing = current[block.id];
    if (
      existing &&
      (existing.status === "queued" || existing.status === "loading")
    ) {
      next[block.id] = {
        ...existing,
        status: "error",
        error,
      };
      changed = true;
    }
  }
  return changed ? next : current;
}

export function toggleBlockExpanded(
  current: TranslationStateMap,
  blockId: string,
): TranslationStateMap {
  const existing = current[blockId];
  if (!existing) {
    return current;
  }
  return {
    ...current,
    [blockId]: { ...existing, expanded: !existing.expanded },
  };
}

export function summarizePageStates(
  page: PageTextModel | null | undefined,
  states: TranslationStateMap,
): PageTranslationSummary {
  const summary: PageTranslationSummary = {
    total: 0,
    translated: 0,
    skipped: 0,
    failed: 0,
    pending: 0,
  };
  if (!page || page.isScanned) {
    return summary;
  }
  for (const block of page.blocks) {
    summary.total += 1;
    const state = states[block.id];
    if (!state) {
      summary.pending += 1;
      continue;
    }
    switch (state.status) {
      case "translated":
        summary.translated += 1;
        break;
      case "skipped":
        summary.skipped += 1;
        break;
      case "error":
        summary.failed += 1;
        break;
      case "queued":
      case "loading":
        summary.pending += 1;
        break;
    }
  }
  return summary;
}

/** Whether every block on a page has reached a terminal translated/skipped state. */
export function isPageTranslationDone(
  page: PageTextModel | null | undefined,
  states: TranslationStateMap,
): boolean {
  if (!page || page.isScanned) {
    return true;
  }
  if (page.blocks.length === 0) {
    return true;
  }
  return page.blocks.every((block) => {
    const status = states[block.id]?.status;
    return status === "translated" || status === "skipped";
  });
}

/** Reading-order Text Blocks that should be translated (non-hard-skip policy). */
export function translatableBlocks(page: PageTextModel): TextBlock[] {
  return page.blocks.filter(
    (block) => translationPolicyForKind(block.kind).translatable,
  );
}

export function findBlockPageIndex(
  pages: readonly PageTextModel[],
  blockId: string,
): number | null {
  for (const page of pages) {
    if (page.blocks.some((block) => block.id === blockId)) {
      return page.pageIndex;
    }
  }
  return null;
}
