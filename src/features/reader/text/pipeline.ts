import { makeBlockId } from "./id";
import { translationPolicyForKind } from "./policy";
import type {
  ExtractPageOptions,
  ExtractPageResult,
  NormalizedRect,
  PageTextModel,
  PositionedFragment,
  TextBlock,
  TextBlockKind,
} from "./types";

interface Line {
  fragments: PositionedFragment[];
  text: string;
  bbox: NormalizedRect;
  x0: number;
  y0: number;
  x1: number;
  y1: number;
  centerY: number;
  fontSize: number;
  boldRatio: number;
  italicRatio: number;
  monospaceRatio: number;
  itemIndex: number;
  rowId: number;
  gridRow: boolean;
  segmentCount: number;
  column: number;
  kind: TextBlockKind;
  confidence: number;
  structHint: string | null;
}

interface ColumnBounds {
  left: number;
  right: number;
  width: number;
}

interface PageContext {
  pageIndex: number;
  isDocumentStart: boolean;
  bodyFontSize: number;
  gutter: number | null;
  columnBounds: Map<number, ColumnBounds>;
  normalGapRatio: number;
  inReferences: boolean;
  inAbstract: boolean;
  inTableContext: boolean;
  captionIsTable: boolean;
  captionRunLength: number;
}

const STUB_HEADING_NAMES = new Set([
  "abstract",
  "introduction",
  "related work",
  "background",
  "method",
  "methods",
  "methodology",
  "approach",
  "model",
  "model architecture",
  "architecture",
  "experiments",
  "experiment",
  "results",
  "result",
  "evaluation",
  "discussion",
  "conclusion",
  "conclusions",
  "acknowledgment",
  "acknowledgments",
  "acknowledgement",
  "acknowledgements",
  "references",
  "bibliography",
  "appendix",
  "limitations",
  "future work",
  "preliminaries",
  "implementation details",
]);

const CAPTION_START_RE =
  /^(?:fig(?:ure)?\.?|table|tab\.?|listing|algorithm)\s+[A-Z]?\d+(?:[.:]\s*|\s+|$)/i;
const TABLE_CAPTION_RE = /^table\b/i;
const NUMERIC_ONLY_RE = /^[\d\s.,%+\-–—/()]+$/;
const CITATION_ONLY_RE = /^(?:\[\d+(?:[-,–]\s*\d+)*\]|\(\d+\))$/;
const REFERENCE_MARKER_RE = /^\[\d+\]\s+\p{Lu}/u;
const FOOTNOTE_MARKER_RE = /^[∗*†‡§¶#]\s*|^\d{1,2}\s+[A-Z]/;
const LIST_MARKER_RE = /^(?:[•▪◦●]|[-–—]\s|\d{1,2}[.)]\s|[a-z][.)]\s)/;
const HEADING_NUMBER_RE =
  /^(?:\d{1,2}(?:\.\d{1,2})*|[A-Z]|[IVX]+)\.?\s+[A-Z][A-Za-z0-9 ,:&/\-–—]{1,80}$/;
const EQUATION_NUMBER_RE = /\(\s*\d+(?:\.\d+)?\s*\)\s*$/;
const MATH_CHAR_RE = /[=+\-−×÷±∑∏∫√∞≤≥≈≠∂∇∈∉⊂⊆→←↔⋅·^_]/g;
const CODE_PATTERN_RE =
  /^\s*(?:[{}]|function\s|def\s|class\s|return\b|for\s*\(|while\s*\(|if\s*\(|else\s*\{|import\s|from\s|const\s|let\s|var\s|print\(|#include\b)/;
const HEADER_LICENSE_RE =
  /copyright|permission|license|licence|preprint|proceedings|conference|journal|volume|vol\.|doi|arxiv/i;

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function round4(value: number): number {
  return Math.round(value * 10000) / 10000;
}

function median(values: number[]): number {
  if (values.length === 0) {
    return 0;
  }
  const sorted = [...values].sort((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1
    ? sorted[middle]
    : (sorted[middle - 1] + sorted[middle]) / 2;
}

function percentile(values: number[], fraction: number): number {
  if (values.length === 0) {
    return 0;
  }
  const sorted = [...values].sort((a, b) => a - b);
  const index = clamp(
    Math.round((sorted.length - 1) * fraction),
    0,
    sorted.length - 1,
  );
  return sorted[index];
}

function weightedMedian(values: { value: number; weight: number }[]): number {
  if (values.length === 0) {
    return 0;
  }
  const sorted = [...values].sort((a, b) => a.value - b.value);
  const total = sorted.reduce((sum, entry) => sum + entry.weight, 0);
  if (total <= 0) {
    return median(sorted.map((entry) => entry.value));
  }
  let running = 0;
  for (const entry of sorted) {
    running += entry.weight;
    if (running >= total / 2) {
      return entry.value;
    }
  }
  return sorted[sorted.length - 1].value;
}

function normalizeFragment(raw: PositionedFragment): PositionedFragment | null {
  if (!raw || typeof raw.text !== "string" || raw.text.trim().length === 0) {
    return null;
  }
  const [rawX0, rawY0, rawX1, rawY1] = raw.bbox;
  if (
    ![rawX0, rawY0, rawX1, rawY1].every((value) => Number.isFinite(value))
  ) {
    return null;
  }
  const x0 = clamp(Math.min(rawX0, rawX1), 0, 1);
  const x1 = clamp(Math.max(rawX0, rawX1), 0, 1);
  const y0 = clamp(Math.min(rawY0, rawY1), 0, 1);
  const y1 = clamp(Math.max(rawY0, rawY1), 0, 1);
  if (x1 <= x0 && y1 <= y0) {
    return null;
  }
  const derivedFontSize = Math.max(y1 - y0, 0.001);
  const fontSize =
    Number.isFinite(raw.fontSize) && raw.fontSize > 0
      ? raw.fontSize
      : derivedFontSize;
  // Sideways margin stamps/watermarks are not reading-order text.
  const rotation = raw.rotation ?? 0;
  if (Math.abs(Math.sin(rotation)) > 0.17) {
    return null;
  }
  return {
    text: raw.text,
    bbox: [x0, y0, x1, y1],
    fontSize,
    bold: Boolean(raw.bold),
    italic: Boolean(raw.italic),
    monospace: Boolean(raw.monospace),
    fontFamily: raw.fontFamily,
    itemIndex: Number.isFinite(raw.itemIndex) ? raw.itemIndex : 0,
    hasEOL: Boolean(raw.hasEOL),
    rotation,
    structHint: raw.structHint ?? null,
  };
}

function joinLineFragments(fragments: PositionedFragment[]): string {
  const sorted = [...fragments].sort(
    (a, b) => a.bbox[0] - b.bbox[0] || a.itemIndex - b.itemIndex,
  );
  let output = "";
  let previousX1 = 0;
  let previousFontSize = 0;
  let hasPrevious = false;
  for (const fragment of sorted) {
    const piece = fragment.text.replace(/\s+/g, " ").trim();
    if (!piece) {
      continue;
    }
    if (!hasPrevious) {
      output = piece;
      previousX1 = fragment.bbox[2];
      previousFontSize = fragment.fontSize;
      hasPrevious = true;
      continue;
    }
    const gap = fragment.bbox[0] - previousX1;
    const referenceFont = Math.max(previousFontSize, fragment.fontSize, 0.001);
    const needsSpace = gap > 0.18 * referenceFont;
    if (needsSpace && !output.endsWith(" ")) {
      output += " ";
    }
    output += piece;
    previousX1 = Math.max(previousX1, fragment.bbox[2]);
    previousFontSize = fragment.fontSize;
  }
  return output.replace(/\s+/g, " ").trim();
}

function lineMetrics(fragments: PositionedFragment[]): Omit<
  Line,
  "rowId" | "gridRow" | "segmentCount" | "column" | "kind" | "confidence"
> {
  let x0 = 1;
  let y0 = 1;
  let x1 = 0;
  let y1 = 0;
  let totalWeight = 0;
  let boldWeight = 0;
  let italicWeight = 0;
  let monospaceWeight = 0;
  let minItemIndex = Number.POSITIVE_INFINITY;
  const fontSamples: { value: number; weight: number }[] = [];
  const hintCounts = new Map<string, number>();
  let hintTotal = 0;

  for (const fragment of fragments) {
    x0 = Math.min(x0, fragment.bbox[0]);
    y0 = Math.min(y0, fragment.bbox[1]);
    x1 = Math.max(x1, fragment.bbox[2]);
    y1 = Math.max(y1, fragment.bbox[3]);
    minItemIndex = Math.min(minItemIndex, fragment.itemIndex);
    const weight = Math.max(1, fragment.text.trim().length);
    totalWeight += weight;
    if (fragment.bold) boldWeight += weight;
    if (fragment.italic) italicWeight += weight;
    if (fragment.monospace) monospaceWeight += weight;
    fontSamples.push({ value: fragment.fontSize, weight });
    if (fragment.structHint) {
      hintCounts.set(
        fragment.structHint,
        (hintCounts.get(fragment.structHint) ?? 0) + weight,
      );
      hintTotal += weight;
    }
  }

  let structHint: string | null = null;
  let bestHintWeight = 0;
  for (const [hint, weight] of hintCounts) {
    if (weight > bestHintWeight) {
      bestHintWeight = weight;
      structHint = hint;
    }
  }
  if (hintTotal > 0 && bestHintWeight < hintTotal * 0.5) {
    structHint = null;
  }

  const fontSize = Math.max(0.0001, weightedMedian(fontSamples));
  const bbox: NormalizedRect = [
    round4(clamp(x0, 0, 1)),
    round4(clamp(y0, 0, 1)),
    round4(clamp(x1, 0, 1)),
    round4(clamp(y1, 0, 1)),
  ];
  return {
    fragments,
    text: joinLineFragments(fragments),
    bbox,
    x0: bbox[0],
    y0: bbox[1],
    x1: bbox[2],
    y1: bbox[3],
    centerY: (bbox[1] + bbox[3]) / 2,
    fontSize,
    boldRatio: totalWeight > 0 ? boldWeight / totalWeight : 0,
    italicRatio: totalWeight > 0 ? italicWeight / totalWeight : 0,
    monospaceRatio: totalWeight > 0 ? monospaceWeight / totalWeight : 0,
    itemIndex: Number.isFinite(minItemIndex) ? minItemIndex : 0,
    structHint,
  };
}

function createLine(
  fragments: PositionedFragment[],
  rowId: number,
  gridRow: boolean,
  segmentCount: number,
): Line {
  return {
    ...lineMetrics(fragments),
    rowId,
    gridRow,
    segmentCount,
    column: 0,
    kind: "body",
    confidence: 0.75,
  };
}

function buildLines(fragments: PositionedFragment[]): Line[] {
  interface Row {
    fragments: PositionedFragment[];
    centerY: number;
    fontSize: number;
    weight: number;
    rowId: number;
  }
  const sorted = [...fragments].sort((a, b) => {
    const aCenter = (a.bbox[1] + a.bbox[3]) / 2;
    const bCenter = (b.bbox[1] + b.bbox[3]) / 2;
    return (
      bCenter - aCenter || a.bbox[0] - b.bbox[0] || a.itemIndex - b.itemIndex
    );
  });

  const rows: Row[] = [];
  let nextRowId = 1;
  for (const fragment of sorted) {
    const centerY = (fragment.bbox[1] + fragment.bbox[3]) / 2;
    let bestRow: Row | null = null;
    let bestDistance = Number.POSITIVE_INFINITY;
    for (const row of rows) {
      const tolerance =
        0.7 * Math.max(Math.min(fragment.fontSize, row.fontSize), 0.001);
      const distance = Math.abs(centerY - row.centerY);
      if (distance <= tolerance && distance < bestDistance) {
        bestDistance = distance;
        bestRow = row;
      }
    }
    if (bestRow) {
      bestRow.fragments.push(fragment);
      const weight = Math.max(1, fragment.text.trim().length);
      bestRow.centerY =
        (bestRow.centerY * bestRow.weight + centerY * weight) /
        (bestRow.weight + weight);
      bestRow.weight += weight;
      bestRow.fontSize =
        (bestRow.fontSize * (bestRow.weight - weight) +
          fragment.fontSize * weight) /
        bestRow.weight;
    } else {
      const weight = Math.max(1, fragment.text.trim().length);
      rows.push({
        fragments: [fragment],
        centerY,
        fontSize: fragment.fontSize,
        weight,
        rowId: nextRowId++,
      });
    }
  }

  const rawLines: Line[] = [];
  for (const row of rows) {
    const rowFragments = [...row.fragments].sort(
      (a, b) => a.bbox[0] - b.bbox[0] || a.itemIndex - b.itemIndex,
    );
    const medianFont = weightedMedian(
      rowFragments.map((fragment) => ({
        value: fragment.fontSize,
        weight: Math.max(1, fragment.text.trim().length),
      })),
    );
    const splitThreshold = Math.max(1.35 * medianFont, 0.008);
    let segments: PositionedFragment[][] = [[]];
    let currentMaxX = -Infinity;
    for (const fragment of rowFragments) {
      const last = segments[segments.length - 1];
      if (last.length === 0) {
        last.push(fragment);
        currentMaxX = fragment.bbox[2];
        continue;
      }
      const gap = fragment.bbox[0] - currentMaxX;
      if (gap > splitThreshold) {
        segments.push([fragment]);
        currentMaxX = fragment.bbox[2];
      } else {
        last.push(fragment);
        currentMaxX = Math.max(currentMaxX, fragment.bbox[2]);
      }
    }
    segments = segments.filter((segment) => segment.length > 0);
    for (const segment of segments) {
      const line = createLine(segment, row.rowId, false, 1);
      if (line.text) {
        rawLines.push(line);
      }
    }
  }

  // Re-attach tiny superscript/marker lines (e.g. math exponents, footnote
  // stars) to the adjacent main text line. Lines that are genuinely small
  // (footnotes are still >78% of body size) are left alone.
  const active: Line[] = rawLines.map((line) => ({ ...line }));
  const order = active
    .map((line, index) => ({ line, index }))
    .sort((a, b) => a.line.fontSize - b.line.fontSize || a.index - b.index);
  const removed = new Set<number>();
  for (let orderIndex = 0; orderIndex < order.length; orderIndex += 1) {
    const entry = order[orderIndex];
    if (removed.has(entry.index)) {
      continue;
    }
    const small = entry.line;
    if (small.fontSize <= 0) {
      continue;
    }
    let bestTarget: Line | null = null;
    let bestScore = Number.POSITIVE_INFINITY;
    for (let candidateIndex = 0; candidateIndex < active.length; candidateIndex += 1) {
      if (candidateIndex === entry.index || removed.has(candidateIndex)) {
        continue;
      }
      const target = active[candidateIndex];
      if (small.fontSize > 0.78 * target.fontSize) {
        continue;
      }
      const vertical = Math.abs(small.centerY - target.centerY);
      if (vertical > 1.15 * target.fontSize) {
        continue;
      }
      const reach = 1.5 * target.fontSize;
      if (small.x1 < target.x0 - reach || small.x0 > target.x1 + reach) {
        continue;
      }
      const score = vertical * 10 + Math.min(
        Math.abs(small.x0 - target.x1),
        Math.abs(target.x0 - small.x1),
      );
      if (score < bestScore) {
        bestScore = score;
        bestTarget = target;
      }
    }
    if (bestTarget) {
      const mergedFragments = [...bestTarget.fragments, ...small.fragments];
      const preservedRowId = bestTarget.rowId;
      const preservedGrid = bestTarget.gridRow;
      const preservedSegments = bestTarget.segmentCount;
      Object.assign(bestTarget, lineMetrics(mergedFragments));
      bestTarget.rowId = preservedRowId;
      bestTarget.gridRow = preservedGrid;
      bestTarget.segmentCount = preservedSegments;
      removed.add(entry.index);
    }
  }
  return active.filter((_, index) => !removed.has(index));
}

function detectGutter(lines: Line[]): number | null {
  let best: { x: number; score: number; narrowCross: number } | null = null;
  for (let step = 0; step <= 72; step += 1) {
    const x = 0.32 + step * 0.005;
    let left = 0;
    let right = 0;
    let narrowCross = 0;
    let wideCross = 0;
    for (const line of lines) {
      const width = line.x1 - line.x0;
      const words = line.text.trim().split(/\s+/).filter(Boolean);
      const isProseLike =
        width >= 0.12 && line.text.trim().length >= 18 && words.length >= 3;
      if (line.x1 <= x + 0.012 && isProseLike) {
        left += 1;
      } else if (line.x0 >= x - 0.012 && isProseLike) {
        right += 1;
      } else if (
        isProseLike &&
        line.x0 < x - 0.012 &&
        line.x1 > x + 0.012
      ) {
        const crossesFullWidth =
          width >= 0.55 ||
          (line.x0 < x - 0.05 && line.x1 > x + 0.05 && width >= 0.4);
        if (crossesFullWidth) {
          wideCross += 1;
        } else {
          narrowCross += 1;
        }
      }
    }
    if (
      left >= 4 &&
      right >= 4 &&
      wideCross <= Math.max(3, 0.6 * (left + right))
    ) {
      const score =
        Math.min(left, right) - 10 * narrowCross - Math.abs(x - 0.5) * 4;
      if (
        !best ||
        score > best.score ||
        (score === best.score && narrowCross < best.narrowCross)
      ) {
        best = { x, score, narrowCross };
      }
    }
  }
  if (!best) {
    return null;
  }
  return best.narrowCross <= 2 && best.score > 0 ? best.x : null;
}

function assignColumns(lines: Line[], gutter: number | null): void {
  if (gutter === null) {
    for (const line of lines) {
      line.column = 0;
    }
    return;
  }
  for (const line of lines) {
    const width = line.x1 - line.x0;
    const crossesWithBothSides =
      line.x0 < gutter - 0.02 && line.x1 > gutter + 0.02;
    if (crossesWithBothSides && width >= 0.4) {
      line.column = -1;
    } else if (line.x0 < gutter && line.x1 <= gutter + 0.02) {
      line.column = 0;
    } else if (line.x0 >= gutter - 0.02 && line.x1 > gutter) {
      line.column = 1;
    } else {
      line.column = (line.x0 + line.x1) / 2 < gutter ? 0 : 1;
    }
  }
}

function mergeGridRowLines(line: Line, subsequent: Line): void {
  const subsequentX0 = Math.min(
    ...subsequent.fragments.map((fragment) => fragment.bbox[0]),
  );
  const gapBefore = subsequentX0 - line.x1;
  const largeGap =
    gapBefore > 2.2 * Math.max(line.fontSize, subsequent.fontSize, 0.001);
  const mergedFragments = [...line.fragments, ...subsequent.fragments];
  const preservedRowId = line.rowId;
  const preservedColumn = line.column;
  const preservedSegments = line.segmentCount + subsequent.segmentCount;
  const preservedGrid = line.gridRow || subsequent.gridRow || largeGap;
  const metrics = lineMetrics(mergedFragments);
  Object.assign(line, metrics);
  line.rowId = preservedRowId;
  line.column = preservedColumn;
  line.segmentCount = preservedSegments;
  line.gridRow = preservedGrid;
}

function orderReadingOrder(lines: Line[], gutter: number | null): Line[] {
  let ordered: Line[];
  if (gutter === null) {
    ordered = [...lines].sort(
      (a, b) =>
        b.centerY - a.centerY ||
        a.x0 - b.x0 ||
        a.itemIndex - b.itemIndex,
    );
  } else {
    const fullLines = lines
      .filter((line) => line.column === -1)
      .sort(
        (a, b) =>
          b.centerY - a.centerY ||
          a.x0 - b.x0 ||
          a.itemIndex - b.itemIndex,
      );
    const columnLines = lines.filter((line) => line.column >= 0);
    const bands: Line[][] = Array.from(
      { length: fullLines.length + 1 },
      () => [],
    );
    for (const line of columnLines) {
      let band = 0;
      for (const full of fullLines) {
        if (full.centerY > line.centerY + 0.001) {
          band += 1;
        }
      }
      bands[clamp(band, 0, bands.length - 1)].push(line);
    }
    ordered = [];
    for (let bandIndex = 0; bandIndex < bands.length; bandIndex += 1) {
      const band = bands[bandIndex].sort(
        (a, b) =>
          a.column - b.column ||
          b.centerY - a.centerY ||
          a.x0 - b.x0 ||
          a.itemIndex - b.itemIndex,
      );
      ordered.push(...band);
      if (bandIndex < fullLines.length) {
        ordered.push(fullLines[bandIndex]);
      }
    }
  }

  // Merge segments that came from the same visual row and ended up in the same
  // column (e.g. table cells or multi-label figure rows). Segments from the
  // two different columns never merge because their columns differ.
  const merged: Line[] = [];
  for (const line of ordered) {
    const previous = merged[merged.length - 1];
    if (
      previous &&
      previous.rowId === line.rowId &&
      previous.column === line.column
    ) {
      mergeGridRowLines(previous, line);
    } else {
      merged.push({ ...line });
    }
  }
  return merged;
}

function computeColumnBounds(lines: Line[]): Map<number, ColumnBounds> {
  const bounds = new Map<number, ColumnBounds>();
  const byColumn = new Map<number, Line[]>();
  for (const line of lines) {
    const list = byColumn.get(line.column) ?? [];
    list.push(line);
    byColumn.set(line.column, list);
  }
  for (const [column, columnLines] of byColumn) {
    const left = percentile(
      columnLines.map((line) => line.x0),
      0.05,
    );
    const maxX1 = Math.max(...columnLines.map((line) => line.x1));
    const span = Math.max(maxX1 - left, 0.01);
    const wideRightEdges = columnLines
      .filter((line) => line.x1 - line.x0 >= 0.5 * span)
      .map((line) => line.x1);
    const right =
      wideRightEdges.length > 0
        ? median(wideRightEdges)
        : percentile(
            columnLines.map((line) => line.x1),
            0.95,
          );
    bounds.set(column, {
      left,
      right: Math.max(right, left + 0.01),
      width: Math.max(right - left, 0.01),
    });
  }
  return bounds;
}

function estimateBodyFontSize(lines: Line[]): number {
  const samples: { value: number; weight: number }[] = [];
  for (const line of lines) {
    if (line.gridRow) {
      continue;
    }
    if (line.y0 >= 0.9 || line.y1 <= 0.09) {
      continue;
    }
    samples.push({
      value: line.fontSize,
      weight: Math.max(1, line.text.trim().length),
    });
  }
  if (samples.length === 0) {
    for (const line of lines) {
      samples.push({
        value: line.fontSize,
        weight: Math.max(1, line.text.trim().length),
      });
    }
  }
  return samples.length > 0 ? weightedMedian(samples) : 0.012;
}

function stripHeadingNumber(text: string): string {
  return text
    .replace(/^(?:\d+(?:\.\d+)*|[A-Z]|[IVX]+)\.?\s+/, "")
    .trim();
}

function isStandaloneHeadingText(text: string): boolean {
  const stripped = stripHeadingNumber(text).replace(/[:.]$/, "").trim();
  return STUB_HEADING_NAMES.has(stripped.toLowerCase());
}

function isIsolatedShortLabel(
  line: Line,
  previousInColumn: Line | undefined,
  nextInColumn: Line | undefined,
): boolean {
  const text = line.text.trim();
  if (text.length === 0 || text.length > 32) {
    return false;
  }
  if (text.split(/\s+/).filter(Boolean).length > 6) {
    return false;
  }
  if (/[.!?]["')\]]?$/.test(text)) {
    return false;
  }
  if (LIST_MARKER_RE.test(text)) {
    return false;
  }
  const gapBefore = previousInColumn
    ? (previousInColumn.centerY - line.centerY) / Math.max(line.fontSize, 0.001)
    : 0;
  const gapAfter = nextInColumn
    ? (line.centerY - nextInColumn.centerY) / Math.max(line.fontSize, 0.001)
    : 0;
  return gapBefore > 3 || gapAfter > 3;
}

function isNumericOrCitation(text: string): boolean {
  const trimmed = text.trim();
  return (
    NUMERIC_ONLY_RE.test(trimmed) ||
    CITATION_ONLY_RE.test(trimmed) ||
    /^\[\d+(?:[-,–]\s*\d+)*\]$/.test(trimmed)
  );
}

function mathCharCount(text: string): number {
  const matches = text.match(MATH_CHAR_RE);
  return matches ? matches.length : 0;
}

function isFormulaLine(
  line: Line,
  text: string,
  bounds: ColumnBounds,
): boolean {
  const nonSpaceLength = text.replace(/\s+/g, "").length;
  if (nonSpaceLength === 0) {
    return false;
  }
  const width = line.x1 - line.x0;
  const mathCount = mathCharCount(text);
  const mathRatio = mathCount / nonSpaceLength;
  const hasEquals = /[=≈≠≤≥]/.test(text);
  const hasEquationNumber = EQUATION_NUMBER_RE.test(text);
  const narrowEnough = width < 0.78 * bounds.width;
  const endsSentence = /[.!?]["')\]]?$/.test(text) && !hasEquationNumber;
  const wordCount = text.split(/\s+/).filter(Boolean).length;

  if (hasEquationNumber && (hasEquals || mathCount > 0 || narrowEnough)) {
    return true;
  }
  if (hasEquals && narrowEnough && width < 0.72 && !endsSentence) {
    return true;
  }
  if (
    narrowEnough &&
    mathRatio >= 0.12 &&
    !endsSentence &&
    wordCount <= 28 &&
    text.length <= 140 &&
    !/^[A-Z][a-z]+(?:\s+[a-z]+){3,}\.?$/.test(text)
  ) {
    return true;
  }
  return false;
}

function isCodeLine(line: Line, text: string): boolean {
  if (line.monospaceRatio >= 0.5) {
    if (
      /https?:\/\/|www\.|@|^[\w.-]+(?:\/[\w./-]+)+$/.test(text.trim())
    ) {
      return false;
    }
    return true;
  }
  return CODE_PATTERN_RE.test(text) && line.text.length <= 120;
}

function applyStructHint(kind: TextBlockKind, confidence: number, hint: string | null): {
  kind: TextBlockKind;
  confidence: number;
} {
  if (!hint) {
    return { kind, confidence };
  }
  const normalized = hint.toLowerCase();
  let hinted: TextBlockKind | null = null;
  if (normalized === "title" || normalized === "h1") {
    hinted = kind === "title" ? "title" : "section_heading";
  } else if (/^h[2-6]$/.test(normalized)) {
    hinted = "section_heading";
  } else if (normalized === "caption") {
    hinted = "caption";
  } else if (normalized === "note" || normalized === "footnote") {
    hinted = "footnote";
  } else if (normalized === "formula") {
    hinted = "formula";
  } else if (
    ["table", "tr", "td", "th", "figure", "tbody", "thead"].includes(normalized)
  ) {
    hinted = "figure_table_internal";
  } else if (normalized === "code") {
    hinted = "code";
  } else if (
    ["bibentry", "reference", "lbl", "bibliography"].includes(normalized)
  ) {
    hinted = "reference_entry";
  } else if (normalized === "p" || normalized === "lbody") {
    hinted = kind === "title" || kind === "section_heading" ? kind : "body";
  }
  if (!hinted) {
    return { kind, confidence };
  }
  if (kind === hinted) {
    return { kind, confidence: clamp(confidence + 0.05, 0, 1) };
  }
  if (kind === "body" || kind === "numeric_citation" || confidence <= 0.7) {
    return { kind: hinted, confidence: clamp(confidence, 0.55, 0.85) };
  }
  return { kind, confidence };
}

function classifyLine(
  line: Line,
  context: PageContext,
  previousInColumn: Line | undefined,
  nextInColumn: Line | undefined,
): { kind: TextBlockKind; confidence: number } {
  const text = line.text.trim();
  const bounds = context.columnBounds.get(line.column) ?? {
    left: 0,
    right: 1,
    width: 1,
  };
  const bodyFont = context.bodyFontSize;
  const gapFromPrevious = previousInColumn
    ? (previousInColumn.centerY - line.centerY) /
      Math.max(line.fontSize, 0.001)
    : Number.POSITIVE_INFINITY;

  // Captions are recognized before header zones so a table caption at the top
  // of a page is still a caption, not a running header.
  if (CAPTION_START_RE.test(text)) {
    return { kind: "caption", confidence: 0.92 };
  }
  if (
    previousInColumn &&
    previousInColumn.kind === "caption" &&
    context.captionRunLength < 4 &&
    !isStandaloneHeadingText(text) &&
    line.fontSize <= previousInColumn.fontSize * 1.12 &&
    gapFromPrevious <= 1.9
  ) {
    return { kind: "caption", confidence: 0.82 };
  }

  // Header / footer zones and multi-line header continuation.
  if (
    previousInColumn &&
    previousInColumn.kind === "header" &&
    line.y0 >= 0.8 &&
    line.fontSize <= bodyFont * 1.25 &&
    gapFromPrevious <= 1.9
  ) {
    return { kind: "header", confidence: 0.85 };
  }
  if (
    line.y0 >= 0.93 ||
    (line.y0 >= 0.86 &&
      (HEADER_LICENSE_RE.test(text) || /^\d+$/.test(text)))
  ) {
    if (!(line.fontSize >= bodyFont * 1.25 && line.y0 < 0.9)) {
      if (!(context.inReferences && line.y0 < 0.93 && text.length > 20)) {
        return { kind: "header", confidence: 0.88 };
      }
    }
  }
  if (
    (line.y1 <= 0.085 &&
      (isNumericOrCitation(text) ||
        text.length <= 40 ||
        /conference|proceedings|journal|preprint|arxiv|copyright|doi|license/i.test(
          text,
        ))) ||
    (line.centerY <= 0.04 && line.fontSize <= bodyFont * 0.95)
  ) {
    return { kind: "footer", confidence: 0.9 };
  }

  // Title: first-page top line(s) with clearly larger typography.
  const canBeTitle =
    context.isDocumentStart &&
    line.y0 >= 0.55 &&
    line.fontSize >= bodyFont * 1.25 &&
    !isStandaloneHeadingText(text);
  if (canBeTitle) {
    return { kind: "title", confidence: 0.92 };
  }
  if (
    context.isDocumentStart &&
    previousInColumn &&
    previousInColumn.kind === "title" &&
    line.fontSize >= bodyFont * 1.15 &&
    line.fontSize <= previousInColumn.fontSize * 1.2 &&
    gapFromPrevious <= 2.5
  ) {
    return { kind: "title", confidence: 0.88 };
  }

  // Abstract heading (standalone or inline "Abstract — ...").
  const lower = text.toLowerCase();
  if (/^abstract\b/.test(lower) && text.length <= 140) {
    return { kind: "abstract", confidence: 0.94 };
  }

  // Section headings: common names, numbered headings, or larger bold type.
  const stripped = stripHeadingNumber(text);
  const isCommonHeading = isStandaloneHeadingText(text);
  const lineWidth = line.x1 - line.x0;
  const headingByNumber =
    HEADING_NUMBER_RE.test(text) &&
    text.length <= 85 &&
    !/[.!?]$/.test(text);
  const headingByType =
    line.fontSize >= bodyFont * 1.12 &&
    text.length <= 120 &&
    (lineWidth < bounds.width * 0.72 || line.fontSize >= bodyFont * 1.3) &&
    !/[.!?]$/.test(text) &&
    !isNumericOrCitation(text);
  const headingByBold =
    line.boldRatio >= 0.5 &&
    text.length <= 90 &&
    lineWidth < bounds.width * 0.72 &&
    !/[.!?]$/.test(text) &&
    !LIST_MARKER_RE.test(text);
  if (
    (isCommonHeading || headingByNumber || headingByType || headingByBold) &&
    !REFERENCE_MARKER_RE.test(text)
  ) {
    const lowerStripped = stripped.replace(/[:.]$/, "").toLowerCase();
    if (lowerStripped === "abstract" || lowerStripped === "summary") {
      return { kind: "abstract", confidence: 0.94 };
    }
    if (lowerStripped === "references" || lowerStripped === "bibliography") {
      return { kind: "section_heading", confidence: 0.92 };
    }
    return { kind: "section_heading", confidence: 0.9 };
  }

  // Reference entries (explicit marker, continuation, or active section).
  if (
    context.inReferences ||
    REFERENCE_MARKER_RE.test(text) ||
    (previousInColumn &&
      previousInColumn.kind === "reference_entry" &&
      line.fontSize <= previousInColumn.fontSize * 1.08 &&
      gapFromPrevious <= 1.9 &&
      line.x0 > bounds.left + 0.5 * line.fontSize)
  ) {
    return { kind: "reference_entry", confidence: 0.9 };
  }

  // Footnotes: small text at the bottom of a page/column (or continuation).
  const bottomZone = line.centerY <= 0.25;
  const smallerThanBody = line.fontSize <= bodyFont * 0.92;
  if (
    (bottomZone && smallerThanBody) ||
    (bottomZone && FOOTNOTE_MARKER_RE.test(text)) ||
    (previousInColumn &&
      previousInColumn.kind === "footnote" &&
      line.fontSize <= bodyFont * 0.95 &&
      gapFromPrevious <= 1.8)
  ) {
    return { kind: "footnote", confidence: 0.86 };
  }

  // Inside a table region, short/grid-like lines are figure/table internals.
  if (context.inTableContext) {
    const wordCount = text.split(/\s+/).filter(Boolean).length;
    const digitCount = (text.match(/\d/g) ?? []).length;
    if (
      line.gridRow ||
      line.segmentCount >= 2 ||
      text.length <= 34 ||
      (digitCount >= 2 && wordCount <= 10)
    ) {
      return {
        kind: "figure_table_internal",
        confidence: line.gridRow ? 0.9 : 0.76,
      };
    }
  }

  if (isCodeLine(line, text)) {
    return { kind: "code", confidence: 0.86 };
  }

  // Grid rows with a strong equation signal stay formula; other grid rows are
  // table/figure internals.
  const strongFormulaSignal =
    EQUATION_NUMBER_RE.test(text) ||
    (/[=≈≠≤≥]/.test(text) && lineWidth < bounds.width * 0.78);
  if (line.gridRow && !strongFormulaSignal) {
    return { kind: "figure_table_internal", confidence: 0.9 };
  }
  if (isFormulaLine(line, text, bounds)) {
    return { kind: "formula", confidence: 0.82 };
  }
  if (
    previousInColumn &&
    previousInColumn.kind === "formula" &&
    gapFromPrevious <= 2.0 &&
    lineWidth < bounds.width * 0.8
  ) {
    return { kind: "formula", confidence: 0.74 };
  }
  if (line.gridRow) {
    return { kind: "figure_table_internal", confidence: 0.9 };
  }

  if (isNumericOrCitation(text)) {
    return { kind: "numeric_citation", confidence: 0.9 };
  }

  if (context.inAbstract) {
    return { kind: "abstract", confidence: 0.86 };
  }

  if (isIsolatedShortLabel(line, previousInColumn, nextInColumn)) {
    return { kind: "figure_table_internal", confidence: 0.64 };
  }

  return { kind: "body", confidence: 0.75 };
}

function updateSectionState(line: Line, context: PageContext): void {
  const text = line.text.trim();
  const stripped = stripHeadingNumber(text)
    .replace(/[:.]$/, "")
    .trim()
    .toLowerCase();
  if (line.kind === "header" || line.kind === "footer") {
    return;
  }
  if (line.kind === "title") {
    context.inReferences = false;
    context.inAbstract = false;
    context.inTableContext = false;
    return;
  }
  if (line.kind === "abstract") {
    if (/^abstract\b/.test(text.toLowerCase()) && text.length <= 140) {
      context.inAbstract = true;
    }
    context.inReferences = false;
    context.inTableContext = false;
    return;
  }
  if (line.kind === "section_heading") {
    context.inAbstract = false;
    if (stripped === "references" || stripped === "bibliography") {
      context.inReferences = true;
    } else {
      context.inReferences = false;
    }
    context.inTableContext = false;
    return;
  }
  if (line.kind === "caption") {
    if (CAPTION_START_RE.test(text)) {
      context.captionIsTable = TABLE_CAPTION_RE.test(text);
      context.captionRunLength = 1;
    } else {
      context.captionRunLength += 1;
    }
    context.inTableContext = context.captionIsTable;
    return;
  }
  if (line.kind === "body") {
    context.inAbstract = false;
    context.inTableContext = false;
    return;
  }
  if (line.kind === "footnote" || line.kind === "code") {
    context.inTableContext = false;
    return;
  }
  if (line.kind === "formula") {
    context.inAbstract = false;
    return;
  }
}

function classifyLines(lines: Line[], context: PageContext): void {
  const previousByColumn = new Map<number, Line>();
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index];
    const previous = previousByColumn.get(line.column);
    let next: Line | undefined;
    for (let nextIndex = index + 1; nextIndex < lines.length; nextIndex += 1) {
      if (lines[nextIndex].column === line.column) {
        next = lines[nextIndex];
        break;
      }
    }
    // Look ahead past recognized table context only when classifying.
    const base = classifyLine(line, context, previous, next);
    const hinted = applyStructHint(base.kind, base.confidence, line.structHint);
    line.kind = hinted.kind;
    line.confidence = round4(clamp(hinted.confidence, 0.05, 1));

    // Reference mode can begin mid-page at the References heading.
    if (
      line.kind === "section_heading" &&
      ["references", "bibliography"].includes(
        stripHeadingNumber(line.text).replace(/[:.]$/, "").trim().toLowerCase(),
      )
    ) {
      context.inReferences = true;
    }
    updateSectionState(line, context);
    if (line.kind !== "caption") {
      context.captionRunLength = 0;
      if (line.kind !== "figure_table_internal") {
        context.captionIsTable = false;
      }
    }
    previousByColumn.set(line.column, line);
  }

  // Re-attach short math-only lines immediately adjacent to a formula line
  // (e.g. a raised numerator rendered as its own content-stream row).
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index];
    if (line.kind !== "body") {
      continue;
    }
    const previous = index > 0 ? lines[index - 1] : undefined;
    const next = index + 1 < lines.length ? lines[index + 1] : undefined;
    const adjacentFormula =
      (previous?.kind === "formula" || next?.kind === "formula") &&
      ((previous?.kind === "formula" &&
        (previous.centerY - line.centerY) / Math.max(line.fontSize, 0.001) <=
          1.5) ||
        (next?.kind === "formula" &&
          (line.centerY - next.centerY) / Math.max(line.fontSize, 0.001) <=
            1.5));
    if (
      adjacentFormula &&
      line.text.length <= 24 &&
      /^[A-Za-z0-9()\[\]{}+\-−·×^_/=√∑∏∫ ]+$/.test(line.text.trim())
    ) {
      line.kind = "formula";
      line.confidence = 0.76;
    }
  }
}

function estimateNormalGapRatio(lines: Line[]): number {
  const ratios: number[] = [];
  let previousByColumn = new Map<number, Line>();
  for (const line of lines) {
    const previous = previousByColumn.get(line.column);
    if (
      previous &&
      (previous.kind === "body" ||
        previous.kind === "abstract" ||
        previous.kind === "reference_entry") &&
      line.kind === previous.kind
    ) {
      const font = Math.max(previous.fontSize, line.fontSize, 0.001);
      const ratio = (previous.centerY - line.centerY) / font;
      if (ratio >= 0.6 && ratio <= 2.4) {
        ratios.push(ratio);
      }
    }
    previousByColumn.set(line.column, line);
  }
  return ratios.length > 0 ? median(ratios) : 1.1;
}

function startsWithListMarker(text: string): boolean {
  return LIST_MARKER_RE.test(text.trim());
}

function isShortLine(line: Line, bounds: ColumnBounds): boolean {
  if (line.text.trim().endsWith("-")) {
    return false;
  }
  return bounds.right - line.x1 > 1.8 * line.fontSize;
}

function startsNewReferenceEntry(
  previous: Line,
  current: Line,
  bounds: ColumnBounds,
): boolean {
  const text = current.text.trim();
  if (REFERENCE_MARKER_RE.test(text)) {
    return true;
  }
  if (/^\d+\.\s/.test(text)) {
    return true;
  }
  if (current.x0 <= previous.x0 - 0.3 * current.fontSize) {
    return true;
  }
  if (
    previous.x0 > bounds.left + 0.5 * previous.fontSize &&
    current.x0 <= bounds.left + 0.5 * current.fontSize
  ) {
    return true;
  }
  if (isShortLine(previous, bounds)) {
    return true;
  }
  return false;
}

function shouldJoinBlock(
  blockLines: Line[],
  previous: Line,
  current: Line,
  kind: TextBlockKind,
  context: PageContext,
): boolean {
  if (kind !== current.kind || kind !== previous.kind) {
    return false;
  }
  if (previous.column !== current.column) {
    if (kind !== "body" && kind !== "abstract") {
      return false;
    }
    const previousBounds = context.columnBounds.get(previous.column) ?? {
      left: 0,
      right: 1,
      width: 1,
    };
    const currentBounds = context.columnBounds.get(current.column) ?? {
      left: 0,
      right: 1,
      width: 1,
    };
    if (isShortLine(previous, previousBounds)) {
      return false;
    }
    const previousText = previous.text.trim();
    const currentText = current.text.trim();
    const startsLowercase = /^[a-z]/.test(currentText);
    if (
      /[.!?]["')\]]?$/.test(previousText) &&
      !startsLowercase &&
      !previousText.endsWith("-")
    ) {
      return false;
    }
    if (current.x0 > currentBounds.left + 0.9 * current.fontSize) {
      return false;
    }
    if (startsWithListMarker(currentText)) {
      return false;
    }
    return true;
  }
  if (current.centerY >= previous.centerY - 0.0001) {
    return false;
  }
  const bounds = context.columnBounds.get(current.column) ?? {
    left: 0,
    right: 1,
    width: 1,
  };
  const font = Math.max(previous.fontSize, current.fontSize, 0.001);
  const gapRatio = (previous.centerY - current.centerY) / font;
  const sizeRatio =
    Math.max(previous.fontSize, current.fontSize) /
    Math.max(Math.min(previous.fontSize, current.fontSize), 0.0001);
  const firstLine = blockLines[0];

  switch (kind) {
    case "header":
    case "footer":
      return false;
    case "title":
    case "section_heading":
    case "code":
      if (gapRatio > 1.8 || sizeRatio > 1.18) {
        return false;
      }
      if (
        kind === "section_heading" &&
        HEADING_NUMBER_RE.test(previous.text.trim()) &&
        HEADING_NUMBER_RE.test(current.text.trim())
      ) {
        return false;
      }
      return true;
    case "caption":
      if (CAPTION_START_RE.test(current.text.trim())) {
        return false;
      }
      return gapRatio <= 1.9 && sizeRatio <= 1.15;
    case "formula":
      return gapRatio <= 2.0 && sizeRatio <= 1.25;
    case "footnote":
      if (FOOTNOTE_MARKER_RE.test(current.text.trim())) {
        return false;
      }
      return (
        gapRatio <= 1.8 &&
        sizeRatio <= 1.15 &&
        current.fontSize <= context.bodyFontSize * 0.95
      );
    case "figure_table_internal":
      return gapRatio <= 1.7 && sizeRatio <= 1.25;
    case "reference_entry":
      return !startsNewReferenceEntry(previous, current, bounds) &&
        gapRatio <= 1.75 &&
        sizeRatio <= 1.15;
    case "numeric_citation":
      return gapRatio <= 1.6 && sizeRatio <= 1.15;
    case "abstract":
    case "body": {
      if (gapRatio > Math.max(1.4, context.normalGapRatio * 1.3)) {
        return false;
      }
      if (startsWithListMarker(current.text)) {
        return false;
      }
      if (
        !startsWithListMarker(firstLine.text) &&
        current.x0 > bounds.left + 0.8 * current.fontSize &&
        previous.x0 <= bounds.left + 0.5 * previous.fontSize
      ) {
        return false;
      }
      if (isShortLine(previous, bounds)) {
        return false;
      }
      return true;
    }
  }
}

function joinBlockLines(lines: Line[]): string {
  let text = "";
  for (const line of lines) {
    const piece = line.text.trim().replace(/\s+/g, " ");
    if (!piece) {
      continue;
    }
    if (!text) {
      text = piece;
    } else if (text.endsWith("-") && /^[a-z]/.test(piece)) {
      text = text.slice(0, -1) + piece;
    } else {
      text = `${text} ${piece}`;
    }
  }
  return text.replace(/\s+/g, " ").trim();
}

function unionBBox(lines: Line[]): NormalizedRect {
  return [
    round4(Math.min(...lines.map((line) => line.bbox[0]))),
    round4(Math.min(...lines.map((line) => line.bbox[1]))),
    round4(Math.max(...lines.map((line) => line.bbox[2]))),
    round4(Math.max(...lines.map((line) => line.bbox[3]))),
  ];
}

/**
 * Deterministic geometry pipeline for one PDF page:
 * positioned fragments → lines → columns/reading order → paragraph blocks.
 * Tagged-PDF structure roles are accepted only as fragment hints.
 */
export function extractPageTextBlocks(
  rawFragments: readonly PositionedFragment[],
  options: ExtractPageOptions,
): ExtractPageResult {
  const pageWidth = options.pageWidth ?? 612;
  const pageHeight = options.pageHeight ?? 792;
  const initialState = options.initialState ?? {};
  const normalizedFragments = rawFragments
    .map(normalizeFragment)
    .filter((fragment): fragment is PositionedFragment => fragment !== null);

  if (normalizedFragments.length === 0) {
    return {
      page: {
        pageIndex: options.pageIndex,
        isScanned: true,
        width: pageWidth,
        height: pageHeight,
        blocks: [],
      },
      state: {
        inReferences: initialState.inReferences ?? false,
        bodyFontSize: initialState.bodyFontSize,
      },
    };
  }

  const lines = buildLines(normalizedFragments);
  const gutter = detectGutter(lines);
  assignColumns(lines, gutter);
  const orderedLines = orderReadingOrder(lines, gutter);
  const bodyFontSize = estimateBodyFontSize(orderedLines);
  const columnBounds = computeColumnBounds(orderedLines);
  const context: PageContext = {
    pageIndex: options.pageIndex,
    isDocumentStart: options.isDocumentStart ?? options.pageIndex === 0,
    bodyFontSize,
    gutter,
    columnBounds,
    normalGapRatio: 1.1,
    inReferences: initialState.inReferences ?? false,
    inAbstract: false,
    inTableContext: false,
    captionIsTable: false,
    captionRunLength: 0,
  };

  classifyLines(orderedLines, context);
  context.normalGapRatio = estimateNormalGapRatio(orderedLines);

  const headerLines = orderedLines
    .filter((line) => line.kind === "header")
    .sort((a, b) => b.centerY - a.centerY || a.x0 - b.x0);
  const footerLines = orderedLines
    .filter((line) => line.kind === "footer")
    .sort((a, b) => b.centerY - a.centerY || a.x0 - b.x0);
  const footnoteLines = orderedLines.filter((line) => line.kind === "footnote");
  const flowLines = orderedLines.filter(
    (line) =>
      line.kind !== "header" &&
      line.kind !== "footer" &&
      line.kind !== "footnote",
  );
  const groupLines = (lines: Line[]): Line[][] => {
    const groups: Line[][] = [];
    let current: Line[] = [];
    for (const line of lines) {
      if (current.length === 0) {
        current = [line];
        continue;
      }
      const previous = current[current.length - 1];
      if (shouldJoinBlock(current, previous, line, previous.kind, context)) {
        current.push(line);
      } else {
        groups.push(current);
        current = [line];
      }
    }
    if (current.length > 0) {
      groups.push(current);
    }
    return groups;
  };
  const groupedBlocks = groupLines(flowLines);
  const groupedFootnotes = groupLines(footnoteLines);
  const orderedBlocks: Line[][] = [
    ...headerLines.map((line) => [line]),
    ...groupedBlocks,
    ...groupedFootnotes,
    ...footerLines.map((line) => [line]),
  ];

  const blocks: TextBlock[] = orderedBlocks.map((blockLines, blockIndex) => {
    const text = joinBlockLines(blockLines);
    const kind = blockLines[0].kind;
    const policy = translationPolicyForKind(kind);
    const confidence = round4(
      clamp(
        blockLines.reduce((sum, line) => sum + line.confidence, 0) /
          blockLines.length,
        0.05,
        1,
      ),
    );
    return {
      id: makeBlockId(options.pageIndex, blockIndex, text),
      pageIndex: options.pageIndex,
      blockIndex,
      kind,
      confidence,
      text,
      bbox: unionBBox(blockLines),
      column: blockLines[0].column,
      lineCount: blockLines.length,
      translatable: policy.translatable,
      skipReason: policy.skipReason,
    };
  });

  const page: PageTextModel = {
    pageIndex: options.pageIndex,
    isScanned: false,
    width: pageWidth,
    height: pageHeight,
    blocks,
  };
  return {
    page,
    state: {
      inReferences: context.inReferences,
      bodyFontSize,
    },
  };
}
