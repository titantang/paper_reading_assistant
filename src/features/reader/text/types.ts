import type { NormalizedRect } from "../types";

export type { NormalizedRect };

export const TEXT_MODEL_SCHEMA_VERSION = 1 as const;
export const PIPELINE_VERSION = "text-blocks-v1" as const;

/**
 * Semantic categories for a Text Block. The set is closed so translation
 * policy (and later persisted caches / UI) can exhaustively switch on it.
 */
export type TextBlockKind =
  | "title"
  | "abstract"
  | "body"
  | "section_heading"
  | "caption"
  | "footnote"
  | "formula"
  | "figure_table_internal"
  | "code"
  | "reference_entry"
  | "header"
  | "footer"
  | "numeric_citation";

export const TEXT_BLOCK_KINDS: readonly TextBlockKind[] = [
  "title",
  "abstract",
  "body",
  "section_heading",
  "caption",
  "footnote",
  "formula",
  "figure_table_internal",
  "code",
  "reference_entry",
  "header",
  "footer",
  "numeric_citation",
];

/**
 * A positioned PDF.js text fragment normalized to page space: bbox is
 * `[x0, y0, x1, y1]` with origin bottom-left and 0..1 coordinates, matching
 * highlight rects. `fontSize` is normalized by page height.
 */
export interface PositionedFragment {
  text: string;
  bbox: NormalizedRect;
  fontSize: number;
  bold?: boolean;
  italic?: boolean;
  monospace?: boolean;
  fontFamily?: string;
  /** Original content-stream item index, used only as a deterministic tie-break. */
  itemIndex: number;
  hasEOL?: boolean;
  /** Baseline advance angle in radians (0 for horizontal text). */
  rotation?: number;
  /** Optional tagged-PDF structure role; treated as a hint only. */
  structHint?: string | null;
}

export interface TextBlock {
  id: string;
  pageIndex: number;
  blockIndex: number;
  kind: TextBlockKind;
  confidence: number;
  text: string;
  bbox: NormalizedRect;
  column: number;
  lineCount: number;
  translatable: boolean;
  skipReason: string | null;
}

export interface PageTextModel {
  pageIndex: number;
  isScanned: boolean;
  width: number;
  height: number;
  blocks: TextBlock[];
}

export interface DocumentTextModel {
  schemaVersion: typeof TEXT_MODEL_SCHEMA_VERSION;
  pipelineVersion: typeof PIPELINE_VERSION;
  scannedPages: number[];
  pages: PageTextModel[];
}

export interface ExtractPageState {
  inReferences: boolean;
  bodyFontSize?: number;
}

export interface ExtractPageOptions {
  pageIndex: number;
  pageWidth?: number;
  pageHeight?: number;
  /** True only for the first page of the document (title detection). */
  isDocumentStart?: boolean;
  /** Section state carried from the previous page (references span pages). */
  initialState?: Partial<ExtractPageState>;
}

export interface ExtractPageResult {
  page: PageTextModel;
  state: ExtractPageState;
}
