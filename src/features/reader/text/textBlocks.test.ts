import { describe, expect, it, vi } from "vitest";
import { makeBackend as makeFixtureBackend } from "../../../test/backendFixtures";
import { contentHash, makeBlockId, mapBlockResponsesById } from "./id";
import { extractPageTextBlocks } from "./pipeline";
import {
  fragmentsFromPdfTextContent,
  type PdfJsTextContent,
  type PdfJsStructNode,
} from "./pdfjsAdapter";
import {
  HARD_SKIP_KINDS,
  TRANSLATABLE_KINDS,
  translationPolicyForKind,
} from "./policy";
import {
  extractDocumentTextModel,
  isCurrentTextModel,
  loadOrExtractTextModel,
  type PdfTextDocumentLike,
  type PdfTextPageLike,
} from "./extraction";
import {
  PIPELINE_VERSION,
  TEXT_BLOCK_KINDS,
  TEXT_MODEL_SCHEMA_VERSION,
  type DocumentTextModel,
  type PositionedFragment,
  type TextBlockKind,
} from "./types";

function frag(
  text: string,
  x0: number,
  y0: number,
  x1: number,
  fontHeight: number,
  overrides: Partial<PositionedFragment> = {},
): PositionedFragment {
  return {
    text,
    bbox: [x0, y0, x1, y0 + fontHeight],
    fontSize: fontHeight,
    itemIndex: overrides.itemIndex ?? 0,
    ...overrides,
  };
}

function indexed(fragments: PositionedFragment[]): PositionedFragment[] {
  return fragments.map((fragment, index) => ({
    ...fragment,
    itemIndex: fragment.itemIndex || index,
  }));
}

describe("Text Block translation policy", () => {
  it("maps every kind to translate or hard-skip with a skip reason", () => {
    for (const kind of TEXT_BLOCK_KINDS) {
      const policy = translationPolicyForKind(kind);
      if (
        (HARD_SKIP_KINDS as readonly TextBlockKind[]).includes(kind)
      ) {
        expect(policy.translatable).toBe(false);
        expect(policy.skipReason).toBeTruthy();
      } else {
        expect(policy.translatable).toBe(true);
        expect(policy.skipReason).toBeNull();
      }
    }
    expect([...(TRANSLATABLE_KINDS as readonly string[])].sort()).toEqual(
      [
        "abstract",
        "body",
        "caption",
        "footnote",
        "section_heading",
        "title",
      ].sort(),
    );
    expect([...(HARD_SKIP_KINDS as readonly string[])].sort()).toEqual(
      [
        "code",
        "figure_table_internal",
        "footer",
        "formula",
        "header",
        "numeric_citation",
        "reference_entry",
      ].sort(),
    );
  });
});

describe("stable Text Block IDs and ID-keyed mapping", () => {
  it("composes page index, block index, and deterministic content hash", () => {
    expect(contentHash("The quick brown fox.")).toBe(
      contentHash("The quick brown fox."),
    );
    expect(contentHash("The quick brown fox.")).not.toBe(
      contentHash("The quick brown cat."),
    );
    expect(contentHash("The quick brown fox.")).toMatch(/^[0-9a-f]{16}$/);

    const blockId = makeBlockId(2, 7, "Stable paragraph text.");
    expect(blockId).toBe(`p2-b7-${contentHash("Stable paragraph text.")}`);
    expect(makeBlockId(2, 7, "Stable paragraph text.")).toBe(blockId);
    expect(makeBlockId(3, 7, "Stable paragraph text.")).not.toBe(blockId);
    expect(makeBlockId(2, 8, "Stable paragraph text.")).not.toBe(blockId);
    expect(makeBlockId(2, 7, "Changed paragraph text.")).not.toBe(blockId);
  });

  it("maps LLM responses by blockId regardless of response order and reports bad IDs", () => {
    const blocks = [{ id: "p0-b0-a" }, { id: "p0-b1-b" }, { id: "p0-b2-c" }];
    const mapped = mapBlockResponsesById(blocks, [
      { blockId: "p0-b2-c", text: "第三块" },
      { blockId: "p0-b0-a", text: "第一块" },
      { blockId: "p0-b0-a", text: "重复" },
      { blockId: "p0-b9-z", text: "未知" },
    ]);
    expect(mapped.byBlockId).toEqual({
      "p0-b2-c": "第三块",
      "p0-b0-a": "第一块",
    });
    expect(mapped.missingBlockIds).toEqual(["p0-b1-b"]);
    expect(mapped.duplicateBlockIds).toEqual(["p0-b0-a"]);
    expect(mapped.unknownBlockIds).toEqual(["p0-b9-z"]);
  });
});

describe("deterministic geometry pipeline", () => {
  it("detects scanned pages with no text layer", () => {
    const result = extractPageTextBlocks([], {
      pageIndex: 4,
      pageWidth: 612,
      pageHeight: 792,
    });
    expect(result.page.isScanned).toBe(true);
    expect(result.page.blocks).toEqual([]);
    expect(result.page.pageIndex).toBe(4);
    expect(result.state).toEqual({ inReferences: false, bodyFontSize: undefined });
  });

  it("joins lines into body paragraphs and splits on vertical gaps", () => {
    const fragments = indexed([
      frag("First paragraph first line", 0.1, 0.7, 0.9, 0.015),
      frag("continues on the second line.", 0.1, 0.682, 0.5, 0.015),
      frag("Second paragraph starts here with a", 0.1, 0.65, 0.9, 0.015),
      frag("full continuation line and ends", 0.1, 0.632, 0.9, 0.015),
      frag("here.", 0.1, 0.614, 0.25, 0.015),
    ]);
    const result = extractPageTextBlocks(fragments, {
      pageIndex: 0,
      pageWidth: 612,
      pageHeight: 792,
      isDocumentStart: false,
    });
    expect(result.page.isScanned).toBe(false);
    expect(result.page.blocks).toHaveLength(2);
    expect(result.page.blocks[0]).toMatchObject({
      kind: "body",
      translatable: true,
      skipReason: null,
      lineCount: 2,
      text: "First paragraph first line continues on the second line.",
    });
    expect(result.page.blocks[1]).toMatchObject({
      kind: "body",
      lineCount: 3,
      text:
        "Second paragraph starts here with a full continuation line and ends here.",
    });
    expect(result.page.blocks[0].confidence).toBeGreaterThan(0.5);
    expect(result.page.blocks[0].confidence).toBeLessThanOrEqual(1);
    expect(result.page.blocks[0].id).toMatch(/^p0-b0-[0-9a-f]{16}$/);
    expect(result.page.blocks[1].id).toMatch(/^p0-b1-[0-9a-f]{16}$/);
    expect(result.page.blocks[0].bbox[0]).toBeCloseTo(0.1, 3);
    expect(result.page.blocks[0].bbox[2]).toBeCloseTo(0.9, 3);
  });

  it("splits paragraphs on first-line indentation and short preceding lines", () => {
    const fragments = indexed([
      frag("Indented start of a new paragraph", 0.13, 0.7, 0.9, 0.015),
      frag("that continues to the right margin on", 0.1, 0.682, 0.9, 0.015),
      frag("the next line without a gap.", 0.1, 0.664, 0.9, 0.015),
      frag("Next paragraph begins after a short", 0.13, 0.628, 0.9, 0.015),
      frag("line.", 0.13, 0.61, 0.35, 0.015),
      frag("Third paragraph starts at the margin", 0.1, 0.592, 0.9, 0.015),
      frag("and runs to the edge of the column", 0.1, 0.574, 0.9, 0.015),
      frag("before ending here.", 0.1, 0.556, 0.45, 0.015),
    ]);
    const result = extractPageTextBlocks(fragments, {
      pageIndex: 0,
      isDocumentStart: false,
    });
    expect(result.page.blocks.map((block) => block.kind)).toEqual([
      "body",
      "body",
      "body",
    ]);
    expect(result.page.blocks.map((block) => block.lineCount)).toEqual([3, 2, 3]);
    expect(result.page.blocks[2].text).toContain("Third paragraph starts");
  });

  it("orders full-width blocks and two-column text in reading order", () => {
    const fragments = indexed([
      frag("A Full Width Paper Title", 0.2, 0.84, 0.8, 0.028),
      frag("Left column line one full width.", 0.1, 0.72, 0.45, 0.015),
      frag("Left column line two ends here.", 0.1, 0.702, 0.43, 0.015),
      frag("Left column second paragraph starts", 0.1, 0.668, 0.45, 0.015),
      frag("and ends on this line.", 0.1, 0.65, 0.38, 0.015),
      frag("Right column line one full width.", 0.55, 0.72, 0.9, 0.015),
      frag("Right column line two ends here.", 0.55, 0.702, 0.88, 0.015),
      frag("Right column second paragraph starts", 0.55, 0.668, 0.9, 0.015),
      frag("and ends on this line.", 0.55, 0.65, 0.83, 0.015),
    ]);
    const result = extractPageTextBlocks(fragments, {
      pageIndex: 1,
      isDocumentStart: false,
    });
    const kindsAndColumns = result.page.blocks.map((block) => ({
      kind: block.kind,
      column: block.column,
      starts: block.text.split(" ").slice(0, 2).join(" "),
    }));
    expect(kindsAndColumns).toEqual([
      { kind: "section_heading", column: -1, starts: "A Full" },
      // (A full-width top line on a later page is a section-level heading.)
      { kind: "body", column: 0, starts: "Left column" },
      { kind: "body", column: 0, starts: "Left column" },
      { kind: "body", column: 1, starts: "Right column" },
      { kind: "body", column: 1, starts: "Right column" },
    ]);
    expect(result.page.blocks[1].text).toContain("Left column line one");
    expect(result.page.blocks[3].text).toContain("Right column line one");
  });

  it("classifies title, abstract, headings, captions, footnotes, and hard-skip kinds", () => {
    const fragments = indexed([
      frag("Page Running Header", 0.35, 0.965, 0.65, 0.01),
      frag("A Study of Deterministic Layout", 0.25, 0.84, 0.75, 0.028),
      frag("Abstract", 0.4, 0.77, 0.47, 0.015),
      frag("We present a deterministic geometry pipeline", 0.2, 0.74, 0.8, 0.015),
      frag("that extracts paragraph level blocks.", 0.2, 0.722, 0.58, 0.015),
      frag("1 Introduction", 0.2, 0.67, 0.38, 0.018),
      frag("Body text introduces the problem and", 0.2, 0.63, 0.8, 0.015),
      frag("continues to the right margin on this line", 0.2, 0.612, 0.8, 0.015),
      frag("before ending here.", 0.2, 0.594, 0.4, 0.015),
      frag("Figure 1: An example pipeline diagram.", 0.2, 0.55, 0.6, 0.013),
      frag("with a second caption line.", 0.2, 0.535, 0.45, 0.013),
      frag("E = mc2 (1)", 0.35, 0.48, 0.65, 0.015),
      frag("Body resumes after the equation with", 0.2, 0.43, 0.8, 0.015),
      frag("another full line of body text that", 0.2, 0.412, 0.8, 0.015),
      frag("ends normally.", 0.2, 0.394, 0.35, 0.015),
      frag("def compute(x):", 0.2, 0.34, 0.42, 0.014, {
        monospace: true,
        fontFamily: "monospace",
      }),
      frag("    return x + 1", 0.2, 0.324, 0.5, 0.014, {
        monospace: true,
        fontFamily: "monospace",
      }),
      frag("[12]", 0.2, 0.29, 0.24, 0.015),
      frag("1 A footnote at the bottom of the page.", 0.2, 0.12, 0.62, 0.011),
      frag("Page Footer", 0.42, 0.03, 0.58, 0.011),
    ]);
    const result = extractPageTextBlocks(fragments, {
      pageIndex: 0,
      isDocumentStart: true,
    });
    const kinds = result.page.blocks.map((block) => block.kind);
    expect(kinds).toContain("title");
    expect(kinds).toContain("abstract");
    expect(kinds).toContain("section_heading");
    expect(kinds).toContain("body");
    expect(kinds).toContain("caption");
    expect(kinds).toContain("formula");
    expect(kinds).toContain("code");
    expect(kinds).toContain("numeric_citation");
    expect(kinds).toContain("footnote");
    expect(kinds).toContain("header");
    expect(kinds).toContain("footer");

    const byKind = (kind: TextBlockKind) =>
      result.page.blocks.filter((block) => block.kind === kind);
    expect(byKind("title")[0].text).toContain(
      "A Study of Deterministic Layout",
    );
    expect(byKind("title")[0].translatable).toBe(true);
    expect(byKind("abstract")[0].text).toContain("Abstract");
    expect(byKind("caption")[0].lineCount).toBe(2);
    expect(byKind("caption")[0].translatable).toBe(true);
    expect(byKind("formula")[0].translatable).toBe(false);
    expect(byKind("formula")[0].skipReason).toBeTruthy();
    expect(byKind("code")[0].translatable).toBe(false);
    expect(byKind("numeric_citation")[0].translatable).toBe(false);
    expect(byKind("footnote")[0].translatable).toBe(true);
    expect(byKind("header")[0].translatable).toBe(false);
    expect(byKind("footer")[0].translatable).toBe(false);
  });

  it("classifies multi-cell table rows and reference entries as hard-skip", () => {
    const fragments = indexed([
      frag("Table 1: Results across models.", 0.2, 0.85, 0.6, 0.013),
      frag("Model", 0.2, 0.82, 0.3, 0.013),
      frag("BLEU", 0.5, 0.82, 0.56, 0.013),
      frag("Cost", 0.78, 0.82, 0.85, 0.013),
      frag("Transformer", 0.2, 0.805, 0.35, 0.013),
      frag("28.4", 0.5, 0.805, 0.55, 0.013),
      frag("12.5", 0.78, 0.805, 0.83, 0.013),
      frag("1 Introduction", 0.2, 0.74, 0.38, 0.018),
      frag("Body text resumes well below the table", 0.2, 0.7, 0.8, 0.015),
      frag("with a full line of normal prose that", 0.2, 0.682, 0.8, 0.015),
      frag("ends here.", 0.2, 0.664, 0.35, 0.015),
      frag("References", 0.2, 0.6, 0.34, 0.018),
      frag("[1] Ada Lovelace. Notes on the analytical engine.", 0.2, 0.56, 0.8, 0.013),
      frag("Scientific Memoirs, 1843.", 0.23, 0.545, 0.5, 0.013),
      frag("[2] Alan Turing. Computing machinery and intelligence.", 0.2, 0.51, 0.8, 0.013),
      frag("Mind, 1950.", 0.23, 0.495, 0.4, 0.013),
    ]);
    const result = extractPageTextBlocks(fragments, {
      pageIndex: 2,
      isDocumentStart: false,
    });
    const tableBlocks = result.page.blocks.filter(
      (block) => block.kind === "figure_table_internal",
    );
    expect(tableBlocks.length).toBeGreaterThanOrEqual(1);
    expect(tableBlocks.every((block) => !block.translatable)).toBe(true);

    const references = result.page.blocks.filter(
      (block) => block.kind === "reference_entry",
    );
    expect(references).toHaveLength(2);
    expect(references.every((block) => !block.translatable)).toBe(true);
    expect(references[0].text).toContain("Ada Lovelace");
    expect(references[0].text).toContain("Scientific Memoirs");
    expect(references[1].text).toContain("Alan Turing");
  });

  it("uses tagged-PDF structure roles as hints without depending on them", () => {
    const captionLine = indexed([
      frag("Hinted caption text", 0.2, 0.7, 0.6, 0.015, {
        structHint: "Caption",
      }),
    ]);
    const withCaptionHint = extractPageTextBlocks(captionLine, {
      pageIndex: 1,
      isDocumentStart: false,
    });
    expect(withCaptionHint.page.blocks.map((block) => block.kind)).toEqual([
      "caption",
    ]);
    const withoutCaptionHint = extractPageTextBlocks(
      captionLine.map((fragment) => ({ ...fragment, structHint: null })),
      { pageIndex: 1, isDocumentStart: false },
    );
    expect(withoutCaptionHint.page.blocks.map((block) => block.kind)).toEqual([
      "body",
    ]);

    const referenceLine = indexed([
      frag("Hinted reference text", 0.2, 0.62, 0.7, 0.015, {
        structHint: "BibEntry",
      }),
    ]);
    const withReferenceHint = extractPageTextBlocks(referenceLine, {
      pageIndex: 1,
      isDocumentStart: false,
    });
    expect(withReferenceHint.page.blocks.map((block) => block.kind)).toEqual([
      "reference_entry",
    ]);
    const withoutReferenceHint = extractPageTextBlocks(
      referenceLine.map((fragment) => ({ ...fragment, structHint: null })),
      { pageIndex: 1, isDocumentStart: false },
    );
    expect(withoutReferenceHint.page.blocks.map((block) => block.kind)).toEqual([
      "body",
    ]);
  });

  it("is deterministic and keeps Block IDs stable across identical runs", () => {
    const fragments = indexed([
      frag("Deterministic first paragraph line one", 0.1, 0.7, 0.9, 0.015),
      frag("and line two.", 0.1, 0.682, 0.4, 0.015),
      frag("Second paragraph line.", 0.1, 0.65, 0.5, 0.015),
    ]);
    const first = extractPageTextBlocks(fragments, {
      pageIndex: 3,
      isDocumentStart: false,
    });
    const reordered = extractPageTextBlocks(
      [...fragments].reverse(),
      { pageIndex: 3, isDocumentStart: false },
    );
    expect(reordered.page).toEqual(first.page);
    expect(reordered.state).toEqual(first.state);
    expect(first.page.blocks[0].id).not.toBe(first.page.blocks[1].id);
  });
});

describe("PDF.js fragment adapter", () => {
  it("normalizes positioned PDF.js items and applies tagged-PDF role hints", () => {
    const content: PdfJsTextContent = {
      items: [
        { type: "beginMarkedContentProps", id: "c1" },
        {
          str: "Caption text",
          dir: "ltr",
          width: 60,
          height: 12,
          transform: [12, 0, 0, 12, 100, 500],
          fontName: "f1",
          hasEOL: true,
        },
        { str: "   ", width: 0, height: 0, transform: [12, 0, 0, 12, 0, 0] },
        { type: "endMarkedContent" },
        {
          str: "return x",
          width: 30,
          height: 10,
          transform: [10, 0, 0, 10, 200, 300],
          fontName: "f2",
        },
      ],
      styles: {
        f1: { fontFamily: "serif" },
        f2: { fontFamily: "monospace" },
      },
    };
    const structTree: PdfJsStructNode = {
      role: "Document",
      children: [
        {
          role: "Caption",
          children: [{ type: "content", id: "c1" }],
        },
      ],
    };
    const fragments = fragmentsFromPdfTextContent(
      content,
      [0, 0, 612, 792],
      structTree,
    );
    expect(fragments).toHaveLength(2);
    const caption = fragments[0];
    expect(caption.text).toBe("Caption text");
    expect(caption.fontSize).toBeCloseTo(12 / 792, 6);
    expect(caption.bbox[0]).toBeCloseTo(100 / 612, 4);
    expect(caption.bbox[2]).toBeCloseTo(160 / 612, 4);
    expect(caption.bbox[1]).toBeCloseTo((500 - 0.22 * 12) / 792, 4);
    expect(caption.bbox[3]).toBeCloseTo((500 + 0.78 * 12) / 792, 4);
    expect(caption.structHint).toBe("Caption");
    expect(caption.monospace).toBe(false);
    expect(fragments[1].monospace).toBe(true);
    expect(fragments[1].structHint).toBeNull();
  });
});

function makeFakePage(options: {
  viewBox?: number[];
  items?: unknown[];
  styles?: Record<string, unknown>;
  structTree?: unknown;
  cleanup?: () => void;
}): PdfTextPageLike {
  const viewBox = options.viewBox ?? [0, 0, 612, 792];
  return {
    getViewport: () => ({
      viewBox,
      width: viewBox[2] - viewBox[0],
      height: viewBox[3] - viewBox[1],
    }),
    getTextContent: async () => ({
      items: options.items ?? [],
      styles: options.styles ?? {},
    }),
    getStructTree: async () => options.structTree ?? null,
    cleanup: () => options.cleanup?.(),
  };
}

function makeFakeDoc(pages: PdfTextPageLike[]): PdfTextDocumentLike {
  return {
    numPages: pages.length,
    getPage: vi.fn(async (pageNumber: number) => pages[pageNumber - 1]),
  };
}

function sampleItem(str: string, transform: number[], width: number, height = 12) {
  return {
    str,
    dir: "ltr",
    width,
    height,
    transform,
    fontName: "f1",
    hasEOL: false,
  };
}

describe("Text model extraction and cache persistence", () => {
  it("extracts pages, detects scanned pages, and persists model plus thumbnail", async () => {
    const pageOne = makeFakePage({
      items: [
        sampleItem("Paper Title", [20, 0, 0, 20, 100, 650], 160, 20),
        sampleItem(
          "Body text on the first page continues here.",
          [12, 0, 0, 12, 100, 500],
          300,
          12,
        ),
      ],
      styles: { f1: { fontFamily: "serif" } },
    });
    const pageTwo = makeFakePage({ items: [] });
    const doc = makeFakeDoc([pageOne, pageTwo]);
    const loadTextModel = vi.fn(async () => null);
    const saveTextModel = vi.fn(async () => {});
    const saveThumbnail = vi.fn(async () => {});
    const backend = makeFixtureBackend({
      loadTextModel,
      saveTextModel,
      saveThumbnail,
    });
    const thumbnail = new Uint8Array([0x89, 0x50, 0x4e, 0x47]);

    const outcome = await loadOrExtractTextModel(
      doc,
      backend,
      "0193b1a0-0000-7000-8000-000000000001",
      { renderThumbnail: async () => thumbnail },
    );

    expect(outcome.source).toBe("extracted");
    expect(outcome.model.schemaVersion).toBe(TEXT_MODEL_SCHEMA_VERSION);
    expect(outcome.model.pipelineVersion).toBe(PIPELINE_VERSION);
    expect(outcome.model.pages).toHaveLength(2);
    expect(outcome.model.pages[0].blocks[0].kind).toBe("title");
    expect(outcome.model.pages[1].isScanned).toBe(true);
    expect(outcome.model.scannedPages).toEqual([1]);
    expect(loadTextModel).toHaveBeenCalledWith(
      "0193b1a0-0000-7000-8000-000000000001",
    );
    expect(saveTextModel).toHaveBeenCalledWith(
      "0193b1a0-0000-7000-8000-000000000001",
      outcome.model,
    );
    expect(saveThumbnail).toHaveBeenCalledWith(
      "0193b1a0-0000-7000-8000-000000000001",
      thumbnail,
    );
  });

  it("reuses a current cached model without invoking PDF.js extraction", async () => {
    const doc = makeFakeDoc([makeFakePage({ items: [] }), makeFakePage({ items: [] })]);
    const cached: DocumentTextModel = {
      schemaVersion: TEXT_MODEL_SCHEMA_VERSION,
      pipelineVersion: PIPELINE_VERSION,
      scannedPages: [0, 1],
      pages: [
        { pageIndex: 0, isScanned: true, width: 612, height: 792, blocks: [] },
        { pageIndex: 1, isScanned: true, width: 612, height: 792, blocks: [] },
      ],
    };
    const saveTextModel = vi.fn(async () => {});
    const saveThumbnail = vi.fn(async () => {});
    const backend = makeFixtureBackend({
      loadTextModel: async () => cached,
      saveTextModel,
      saveThumbnail,
    });
    const outcome = await loadOrExtractTextModel(
      doc,
      backend,
      "0193b1a0-0000-7000-8000-000000000001",
      { renderThumbnail: async () => null },
    );
    expect(outcome).toEqual({ model: cached, source: "cache" });
    expect(doc.getPage).not.toHaveBeenCalled();
    expect(saveTextModel).not.toHaveBeenCalled();
    expect(saveThumbnail).not.toHaveBeenCalled();
  });

  it("re-extracts when the cache is stale, corrupt, or fails to load", async () => {
    const page = makeFakePage({ items: [] });
    for (const loadTextModel of [
      async () => ({
        schemaVersion: 99,
        pipelineVersion: "old",
        scannedPages: [],
        pages: [],
      }),
      async () => null,
      async () => {
        throw new Error("corrupt cache");
      },
    ]) {
      const doc = makeFakeDoc([page]);
      const saveTextModel = vi.fn(async () => {});
      const backend = makeFixtureBackend({
        loadTextModel: loadTextModel as never,
        saveTextModel,
        saveThumbnail: async () => {},
      });
      const outcome = await loadOrExtractTextModel(
        doc,
        backend,
        "0193b1a0-0000-7000-8000-000000000001",
        { renderThumbnail: async () => null },
      );
      expect(outcome.source).toBe("extracted");
      expect(saveTextModel).toHaveBeenCalledTimes(1);
      expect(outcome.model.pages[0].isScanned).toBe(true);
    }
  });

  it("validates cached model shape and page count", () => {
    const model = {
      schemaVersion: TEXT_MODEL_SCHEMA_VERSION,
      pipelineVersion: PIPELINE_VERSION,
      scannedPages: [],
      pages: [
        {
          pageIndex: 0,
          isScanned: false,
          width: 612,
          height: 792,
          blocks: [
            {
              id: "p0-b0-0123456789abcdef",
              pageIndex: 0,
              blockIndex: 0,
              kind: "body",
              confidence: 0.75,
              text: "hello",
              bbox: [0, 0, 1, 1],
              column: 0,
              lineCount: 1,
              translatable: true,
              skipReason: null,
            },
          ],
        },
      ],
    };
    expect(isCurrentTextModel(model)).toBe(true);
    expect(isCurrentTextModel(model, 1)).toBe(true);
    expect(isCurrentTextModel(model, 2)).toBe(false);
    expect(isCurrentTextModel({ ...model, schemaVersion: 2 })).toBe(false);
    expect(isCurrentTextModel({ ...model, pipelineVersion: "other" })).toBe(false);
    expect(isCurrentTextModel({ ...model, pages: [{ pageIndex: 9 }] })).toBe(false);
  });

  it("extracts all pages in order and tracks reference state across pages", async () => {
    const headingItem = sampleItem("References", [20, 0, 0, 20, 100, 650], 100, 20);
    const refItem = sampleItem("[1] A reference entry.", [12, 0, 0, 12, 100, 600], 140, 12);
    const first = makeFakePage({ items: [headingItem] });
    const second = makeFakePage({ items: [refItem] });
    const cleanup = vi.fn();
    second.cleanup = cleanup;
    const model = await extractDocumentTextModel(makeFakeDoc([first, second]));
    expect(model.pages[0].blocks[0].kind).toBe("section_heading");
    expect(model.pages[1].blocks[0].kind).toBe("reference_entry");
    expect(model.pages[1].blocks[0].translatable).toBe(false);
    expect(cleanup).toHaveBeenCalled();
  });
});
