import type { PaperSummary } from "./types";

export type SortMode = "recent" | "imported";

function activityTimestamp(paper: PaperSummary): number {
  const raw = paper.lastOpenedAt ?? paper.importedAt;
  const parsed = Date.parse(raw);
  return Number.isNaN(parsed) ? 0 : parsed;
}

function importedTimestamp(paper: PaperSummary): number {
  const parsed = Date.parse(paper.importedAt);
  return Number.isNaN(parsed) ? 0 : parsed;
}

/** Sort a copy of the Library list by recent activity or import time. */
export function sortPapers(
  papers: PaperSummary[],
  mode: SortMode,
): PaperSummary[] {
  return [...papers].sort((left, right) => {
    const diff =
      mode === "recent"
        ? activityTimestamp(right) - activityTimestamp(left)
        : importedTimestamp(right) - importedTimestamp(left);
    if (diff !== 0) {
      return diff;
    }
    return right.id.localeCompare(left.id);
  });
}

/** Case-insensitive substring match over title, authors, and year. */
export function matchesQuery(paper: PaperSummary, query: string): boolean {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return true;
  }
  const haystack = [
    paper.title,
    ...paper.authors,
    paper.year === null ? "" : String(paper.year),
  ]
    .join(" ")
    .toLowerCase();
  return haystack.includes(needle);
}

/** Filter and sort Library Papers for the current search query and sort mode. */
export function filterAndSortPapers(
  papers: PaperSummary[],
  query: string,
  mode: SortMode,
): PaperSummary[] {
  return sortPapers(
    papers.filter((paper) => matchesQuery(paper, query)),
    mode,
  );
}
