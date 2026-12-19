import type { NormalizedRect } from "../types";

/** Stable 5-color keys. Never persist hex values. */
export const HIGHLIGHT_COLOR_KEYS = [
  "yellow",
  "green",
  "blue",
  "pink",
  "purple",
] as const;

export type HighlightColorKey = (typeof HIGHLIGHT_COLOR_KEYS)[number];

export const HIGHLIGHT_COLOR_LABELS: Record<HighlightColorKey, string> = {
  yellow: "黄色高亮",
  green: "绿色高亮",
  blue: "蓝色高亮",
  pink: "粉色高亮",
  purple: "紫色高亮",
};

export interface HighlightNote {
  bodyMarkdown: string;
  createdAt: string;
  updatedAt: string;
}

export interface Highlight {
  id: string;
  paperId: string;
  pageIndex: number;
  textStart: number;
  textEnd: number;
  quoteExact: string;
  quotePrefix: string | null;
  quoteSuffix: string | null;
  rects: NormalizedRect[];
  colorKey: HighlightColorKey;
  translationSnapshot: string | null;
  anchorStatus: "valid" | "orphaned";
  note: HighlightNote | null;
  createdAt: string;
  updatedAt: string;
}

export interface AnnotationSnapshot {
  paperId: string;
  highlights: Highlight[];
  canUndo: boolean;
  canRedo: boolean;
}

export interface CreateHighlightRequest {
  paperId: string;
  pageIndex: number;
  textStart: number;
  textEnd: number;
  quoteExact: string;
  quotePrefix: string | null;
  quoteSuffix: string | null;
  rects: NormalizedRect[];
  colorKey: HighlightColorKey;
  translationSnapshot: string | null;
}

export interface UpdateHighlightColorRequest {
  paperId: string;
  highlightId: string;
  colorKey: HighlightColorKey;
}

export interface SetHighlightNoteRequest {
  paperId: string;
  highlightId: string;
  bodyMarkdown: string;
}

export interface DeleteHighlightRequest {
  paperId: string;
  highlightId: string;
}
