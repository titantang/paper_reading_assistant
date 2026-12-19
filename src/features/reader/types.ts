import type { PaperSummary } from "../library/types";
export type { AppErrorEnvelope } from "../../lib/errors";

/** Translation Mode: presentation only, never triggers translation. */
export type ViewMode = "original" | "bilingual" | "translated";

export const DEFAULT_VIEW_MODE: ViewMode = "bilingual";

export interface ReadingProgress {
  pageIndex: number;
  pageOffset: number;
  viewMode: ViewMode;
  zoom: number | null;
  lastOpenedAt: string | null;
  updatedAt: string;
}

export interface ReaderOpen {
  paper: PaperSummary;
  progress: ReadingProgress;
}

export interface SaveReadingProgressRequest {
  paperId: string;
  pageIndex: number;
  pageOffset: number;
  viewMode: ViewMode;
  zoom: number | null;
}

/** Normalized PDF-space rectangle `[x0, y0, x1, y1]`, origin bottom-left, 0..1. */
export type NormalizedRect = [number, number, number, number];

/** Page-level Selection mapping produced from PDF.js text layer DOM selection. */
export interface PageTextSelection {
  pageIndex: number;
  textStart: number;
  textEnd: number;
  quoteExact: string;
  quotePrefix?: string;
  quoteSuffix?: string;
  rects: NormalizedRect[];
}

export interface ReaderPageProgress {
  pageIndex: number;
  pageOffset: number;
}
