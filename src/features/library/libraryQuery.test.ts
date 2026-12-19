import { describe, expect, it } from "vitest";
import { filterAndSortPapers, matchesQuery, sortPapers } from "./libraryQuery";
import type { PaperSummary } from "./types";

function makePaper(index: number): PaperSummary {
  const day = String((index % 28) + 1).padStart(2, "0");
  return {
    id: `0193b1a0-0000-7000-8000-${String(index + 1).padStart(12, "0")}`,
    title: `Deterministic Paper ${index} on Sparse Mixture Routing`,
    authors: [`Author ${index}`, "Ada Lovelace"],
    year: 2010 + (index % 16),
    venue: null,
    doi: null,
    arxiv: null,
    targetLanguage: null,
    tags: [],
    createdAt: `2026-12-${day}T00:00:00.000Z`,
    updatedAt: `2026-12-${day}T00:00:00.000Z`,
    importedAt: `2026-12-${day}T00:00:00.000Z`,
    pageCount: 10,
    lastOpenedAt:
      index % 5 === 0
        ? `2026-12-${day}T12:${String(index % 60).padStart(2, "0")}:00.000Z`
        : null,
  };
}

function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1
    ? sorted[middle]
    : (sorted[middle - 1] + sorted[middle]) / 2;
}

describe("library search and sorting", () => {
  it("matches title, author, and year case-insensitively and sorts deterministically", () => {
    const papers = [makePaper(2), makePaper(0), makePaper(1)];
    expect(matchesQuery(papers[0], "  SPARSE mixture routing ")).toBe(true);
    expect(matchesQuery(papers[0], "ada lovelace")).toBe(true);
    expect(matchesQuery(papers[1], "2010")).toBe(true);
    expect(matchesQuery(papers[0], "2011")).toBe(false);

    const recent = sortPapers(papers, "recent");
    expect(recent[0].id).toBe(papers[0].id);
    const filtered = filterAndSortPapers(papers, "Author 1", "recent");
    expect(filtered.map((paper) => paper.id)).toEqual([papers[2].id]);
  });

  it("searches a deterministic 100-Paper Library within the 100 ms budget", () => {
    const papers = Array.from({ length: 100 }, (_, index) => makePaper(index));
    const queries = [
      "deterministic",
      "sparse mixture",
      "Ada Lovelace",
      "2015",
      "Author 42",
      "Paper 99",
      "missing result",
    ];
    // Warm up the JIT before measuring.
    filterAndSortPapers(papers, queries[0], "recent");
    const samples: number[] = [];
    for (let round = 0; round < 20; round += 1) {
      const query = queries[round % queries.length];
      const start = performance.now();
      const result = filterAndSortPapers(papers, query, round % 2 ? "imported" : "recent");
      const elapsed = performance.now() - start;
      samples.push(elapsed);
      expect(result.length).toBeGreaterThanOrEqual(0);
    }
    const medianMs = median(samples);
    expect(medianMs, `search median ${medianMs.toFixed(2)} ms`).toBeLessThanOrEqual(100);
    expect(filterAndSortPapers(papers, "Author 42", "recent")).toHaveLength(1);
    expect(filterAndSortPapers(papers, "2015", "recent").length).toBeGreaterThan(0);
  });
});
