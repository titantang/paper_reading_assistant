import { describe, expect, it } from "vitest";
import type { PageTextModel } from "../text/types";
import {
  applyBlockEvent,
  applyCachedTranslations,
  failPendingBlocks,
  findBlockPageIndex,
  isPageTranslationDone,
  prepareBlocksForRetry,
  preparePageForTranslation,
  summarizePageStates,
  toggleBlockExpanded,
} from "./state";
import type { BlockTranslationState } from "./types";

function makeBlock(
  id: string,
  kind: PageTextModel["blocks"][number]["kind"],
  blockIndex: number,
) {
  return {
    id,
    pageIndex: 0,
    blockIndex,
    kind,
    confidence: 0.9,
    text: `${kind} text`,
    bbox: [0.1, 0.2, 0.9, 0.3] as [number, number, number, number],
    column: 0,
    lineCount: 1,
    translatable: !["formula", "header", "footer"].includes(kind),
    skipReason: null,
  };
}

const page: PageTextModel = {
  pageIndex: 0,
  isScanned: false,
  width: 612,
  height: 792,
  blocks: [
    makeBlock("p0-b0-title", "title", 0),
    makeBlock("p0-b1-body", "body", 1),
    makeBlock("p0-b2-formula", "formula", 2),
  ],
};

describe("translation UI state helpers", () => {
  it("initializes queued blocks, marks hard-skip kinds skipped with reason, and keeps successes", () => {
    const initial = preparePageForTranslation(page, {});
    expect(initial["p0-b0-title"].status).toBe("queued");
    expect(initial["p0-b1-body"].status).toBe("queued");
    expect(initial["p0-b2-formula"]).toMatchObject({
      status: "skipped",
      skipReason: "公式不翻译",
    });

    const withSuccess: Record<string, BlockTranslationState> = {
      ...initial,
      "p0-b0-title": {
        status: "translated",
        translatedText: "已有标题译文",
        expanded: true,
      },
    };
    const retried = preparePageForTranslation(page, withSuccess);
    expect(retried["p0-b0-title"].translatedText).toBe("已有标题译文");
    expect(retried["p0-b0-title"].expanded).toBe(true);
  });

  it("applies block events and preserves expanded state", () => {
    let states = preparePageForTranslation(page, {});
    states = toggleBlockExpanded(states, "p0-b1-body");
    states = applyBlockEvent(states, {
      type: "block",
      blockId: "p0-b1-body",
      pageIndex: 0,
      status: "loading",
    });
    expect(states["p0-b1-body"].status).toBe("loading");
    expect(states["p0-b1-body"].expanded).toBe(true);

    states = applyBlockEvent(states, {
      type: "block",
      blockId: "p0-b1-body",
      pageIndex: 0,
      status: "translated",
      translatedText: "译文",
      cached: false,
    });
    expect(states["p0-b1-body"]).toMatchObject({
      status: "translated",
      translatedText: "译文",
      expanded: true,
    });

    states = applyBlockEvent(states, {
      type: "block",
      blockId: "p0-b1-body",
      pageIndex: 0,
      status: "error",
      error: { kind: "auth", message: "认证失败", retryable: false },
    });
    expect(states["p0-b1-body"].error?.kind).toBe("auth");
    expect(states["p0-b1-body"].translatedText ?? null).toBeNull();
  });

  it("applies cached translations without overwriting errors or existing translated blocks", () => {
    const existing: Record<string, BlockTranslationState> = {
      "p0-b0-title": { status: "error", error: { kind: "auth", message: "bad" } },
      "p0-b1-body": { status: "translated", translatedText: "current" },
    };
    const next = applyCachedTranslations(existing, [
      { blockId: "p0-b0-title", translatedText: "cached title" },
      { blockId: "p0-b1-body", translatedText: "cached body" },
      { blockId: "p0-b2-formula", translatedText: "cached formula" },
    ]);
    expect(next["p0-b0-title"].status).toBe("error");
    expect(next["p0-b1-body"].translatedText).toBe("current");
    expect(next["p0-b2-formula"]).toMatchObject({
      status: "translated",
      translatedText: "cached formula",
      cached: true,
    });
  });

  it("marks pending blocks failed on a job-level error and summarizes page progress", () => {
    let states = preparePageForTranslation(page, {});
    states = applyBlockEvent(states, {
      type: "block",
      blockId: "p0-b0-title",
      pageIndex: 0,
      status: "translated",
      translatedText: "标题",
    });
    states = applyBlockEvent(states, {
      type: "block",
      blockId: "p0-b1-body",
      pageIndex: 0,
      status: "loading",
    });
    expect(summarizePageStates(page, states)).toEqual({
      total: 3,
      translated: 1,
      skipped: 1,
      failed: 0,
      pending: 1,
    });
    expect(isPageTranslationDone(page, states)).toBe(false);

    states = failPendingBlocks(states, page, {
      kind: "auth",
      message: "认证失败",
    });
    expect(states["p0-b1-body"].status).toBe("error");
    expect(states["p0-b1-body"].error?.message).toBe("认证失败");
    expect(states["p0-b0-title"].status).toBe("translated");
    expect(summarizePageStates(page, states)).toEqual({
      total: 3,
      translated: 1,
      skipped: 1,
      failed: 1,
      pending: 0,
    });
  });

  it("retries only requested blocks and finds block page indexes", () => {
    const states = preparePageForTranslation(page, {});
    const retried = prepareBlocksForRetry(["p0-b1-body"], {
      ...states,
      "p0-b1-body": {
        status: "error",
        error: { kind: "auth", message: "auth failed" },
      },
    });
    expect(retried["p0-b0-title"].status).toBe("queued");
    expect(retried["p0-b1-body"]).toMatchObject({
      status: "queued",
      error: null,
    });
    expect(findBlockPageIndex([page], "p0-b1-body")).toBe(0);
    expect(findBlockPageIndex([page], "missing")).toBeNull();
  });
});
