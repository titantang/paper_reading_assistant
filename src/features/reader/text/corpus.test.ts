import { describe, expect, it } from "vitest";
import corpus from "./fixtures/acceptance-corpus.json";
import expectations from "./fixtures/acceptance-corpus-expectations.json";
import { fragmentsFromPdfTextContent } from "./pdfjsAdapter";
import { extractPageTextBlocks } from "./pipeline";
import {
  HARD_SKIP_KINDS,
  translationPolicyForKind,
} from "./policy";
import type { PageTextModel } from "./types";
import type { PdfJsStructNode, PdfJsTextContent } from "./pdfjsAdapter";

function normalizeText(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

interface ExpectedPage {
  bodyParagraphs?: Array<{ start: string; end: string }>;
  qualitative?: Array<{ kind: string; contains: string }>;
  hardSkip?: Array<{ kind: string; contains: string }>;
}

const expectedDocuments = expectations.documents as Record<
  string,
  Record<string, ExpectedPage>
>;

function extractCorpusPage(
  doc: (typeof corpus.documents)[number],
  sourcePageNumber: number,
  initialReferences = false,
): { page: PageTextModel; inReferences: boolean } {
  const page = doc.pages.find(
    (candidate) => (candidate as { sourcePageNumber: number }).sourcePageNumber === sourcePageNumber,
  );
  if (!page) {
    throw new Error(`missing corpus page ${doc.id} p${sourcePageNumber}`);
  }
  const content: PdfJsTextContent = {
    items: page.items as unknown as PdfJsTextContent["items"],
    styles: page.styles as unknown as PdfJsTextContent["styles"],
  };
  const viewBox =
    (page as { viewBox?: number[] }).viewBox ?? [
      0,
      0,
      page.pageWidth,
      page.pageHeight,
    ];
  const fragments = fragmentsFromPdfTextContent(
    content,
    viewBox,
    null as PdfJsStructNode | null,
  );
  const result = extractPageTextBlocks(fragments, {
    pageIndex: page.pageIndex,
    pageWidth: page.pageWidth,
    pageHeight: page.pageHeight,
    isDocumentStart: page.pageIndex === 0,
    initialState: { inReferences: initialReferences },
  });
  return { page: result.page, inReferences: result.state.inReferences };
}

describe("frozen English acceptance corpus", () => {
  it("declares frozen open-access coverage and the scanned negative fixture", () => {
    const documents = corpus.documents as Array<{
      id: string;
      title: string;
      sourceUrl: string;
      license: string;
      sourceSha256: string;
      coverage?: string[];
      pages: unknown[];
    }>;
    expect((corpus as { frozenOn?: string }).frozenOn).toBe("2026-12-19");
    expect(documents.length).toBeGreaterThanOrEqual(3);
    expect(documents.length).toBeLessThanOrEqual(5);
    expect(new Set(documents.map((doc) => doc.id)).size).toBe(documents.length);
    expect(new Set(documents.map((doc) => doc.sourceSha256)).size).toBe(documents.length);
    const coverage = new Set<string>();
    for (const doc of documents) {
      expect(doc.title.length).toBeGreaterThan(0);
      expect(doc.sourceUrl).toMatch(/^https:\/\/arxiv\.org\/pdf\//);
      expect(doc.license.toLowerCase()).toContain("open access");
      expect(doc.sourceSha256).toMatch(/^[0-9a-f]{64}$/);
      expect(doc.pages.length).toBeGreaterThan(0);
      expect(doc.coverage?.length ?? 0).toBeGreaterThan(0);
      for (const item of doc.coverage ?? []) {
        coverage.add(item);
      }
    }
    for (const required of [
      "single-column",
      "two-column",
      "formulas",
      "figures-tables",
      "footnotes",
    ]) {
      expect(coverage.has(required), `corpus coverage missing ${required}`).toBe(true);
    }
    const scanned = corpus.scannedFixture;
    expect(scanned.id).toBe("scanned-page-example");
    expect(scanned.pages).toHaveLength(1);
    expect(scanned.pages[0].items).toEqual([]);
  });

  it("detects the scanned-page negative fixture without inventing blocks", () => {
    const scanned = corpus.scannedFixture.pages[0];
    const result = extractPageTextBlocks(
      fragmentsFromPdfTextContent(
        {
          items: scanned.items as unknown as PdfJsTextContent["items"],
          styles: scanned.styles as unknown as PdfJsTextContent["styles"],
        },
        [0, 0, scanned.pageWidth, scanned.pageHeight],
      ),
      {
        pageIndex: scanned.pageIndex,
        pageWidth: scanned.pageWidth,
        pageHeight: scanned.pageHeight,
        isDocumentStart: true,
      },
    );
    expect(result.page.isScanned).toBe(true);
    expect(result.page.blocks).toEqual([]);
  });

  it("scores exact body paragraph boundaries on the frozen corpus at >= 90%", () => {
    const results: string[] = [];
    let passed = 0;
    let total = 0;

    for (const [docId, pages] of Object.entries(expectedDocuments)) {
      const doc = corpus.documents.find((candidate) => candidate.id === docId);
      expect(doc, `corpus document ${docId}`).toBeDefined();
      let inReferences = false;
      for (const [sourcePageNumberRaw, expectedPage] of Object.entries(pages)) {
        const sourcePageNumber = Number(sourcePageNumberRaw);
        const extracted = extractCorpusPage(doc!, sourcePageNumber, inReferences);
        inReferences = extracted.inReferences;
        const blocks = extracted.page.blocks;

        for (const expected of expectedPage.bodyParagraphs ?? []) {
          total += 1;
          const startSnippet = normalizeText(expected.start);
          const endSnippet = normalizeText(expected.end);
          const match = blocks.some((block) => {
            if (block.kind !== "body") {
              return false;
            }
            const text = normalizeText(block.text);
            return text.startsWith(startSnippet) && text.endsWith(endSnippet);
          });
          if (match) {
            passed += 1;
          } else {
            const near = blocks
              .filter(
                (block) =>
                  normalizeText(block.text).includes(
                    startSnippet.split(" ").slice(0, 4).join(" "),
                  ),
              )
              .map(
                (block) =>
                  `${block.kind}: ${normalizeText(block.text).slice(0, 120)}...`,
              );
            results.push(
              `${docId} p${sourcePageNumber}: expected boundary ${JSON.stringify(expected)} not matched; near=${JSON.stringify(near)}`,
            );
          }
        }

        // Every kind-based policy decision in the corpus must follow the
        // hard-skip classification (no formula/table/ref block translatable).
        for (const block of blocks) {
          const policy = translationPolicyForKind(block.kind);
          expect(block.translatable).toBe(policy.translatable);
          expect(block.skipReason).toBe(policy.skipReason);
        }
      }
    }

    expect(total).toBeGreaterThanOrEqual(30);
    const rate = passed / total;
    expect(
      rate,
      `body paragraph boundary pass rate ${passed}/${total} (${(rate * 100).toFixed(1)}%)\n${results.join("\n")}`,
    ).toBeGreaterThanOrEqual(0.9);
  });

  it("qualitatively checks title/caption/footnote/heading blocks and hard-skip categories", () => {
    const missing: string[] = [];
    for (const [docId, pages] of Object.entries(expectedDocuments)) {
      const doc = corpus.documents.find((candidate) => candidate.id === docId);
      expect(doc, `corpus document ${docId}`).toBeDefined();
      let inReferences = false;
      for (const [sourcePageNumberRaw, expectedPage] of Object.entries(pages)) {
        const sourcePageNumber = Number(sourcePageNumberRaw);
        const extracted = extractCorpusPage(doc!, sourcePageNumber, inReferences);
        inReferences = extracted.inReferences;
        const blocks = extracted.page.blocks;

        for (const qualitative of expectedPage.qualitative ?? []) {
          const found = blocks.some(
            (block) =>
              block.kind === qualitative.kind &&
              normalizeText(block.text).includes(normalizeText(qualitative.contains)),
          );
          if (!found) {
            missing.push(
              `${docId} p${sourcePageNumber}: missing [${qualitative.kind}] containing ${JSON.stringify(qualitative.contains)}`,
            );
          }
        }

        for (const hardSkip of expectedPage.hardSkip ?? []) {
          const matching = blocks.filter(
            (block) =>
              block.kind === hardSkip.kind &&
              normalizeText(block.text).includes(normalizeText(hardSkip.contains)),
          );
          if (matching.length === 0) {
            missing.push(
              `${docId} p${sourcePageNumber}: missing hard-skip [${hardSkip.kind}] containing ${JSON.stringify(hardSkip.contains)}`,
            );
          }
          for (const block of matching) {
            if (block.translatable) {
              missing.push(
                `${docId} p${sourcePageNumber}: hard-skip block is translatable: ${block.kind} ${block.text.slice(0, 80)}`,
              );
            }
            if (!(HARD_SKIP_KINDS as readonly string[]).includes(block.kind)) {
              missing.push(
                `${docId} p${sourcePageNumber}: expected hard-skip kind, got ${block.kind}`,
              );
            }
            if (!block.skipReason) {
              missing.push(
                `${docId} p${sourcePageNumber}: hard-skip block lacks skipReason`,
              );
            }
          }
        }
      }
    }
    expect(missing).toEqual([]);
  });
});
