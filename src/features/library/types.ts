export interface PaperSummary {
  id: string;
  title: string;
  authors: string[];
  year: number | null;
  venue: string | null;
  doi: string | null;
  arxiv: string | null;
  targetLanguage: string | null;
  tags: string[];
  createdAt: string;
  updatedAt: string;
  importedAt: string;
  pageCount: number | null;
  lastOpenedAt: string | null;
}

export interface LibraryState {
  papers: PaperSummary[];
}

export interface PaperMetadata {
  title: string;
  authors: string[];
  year: number | null;
  venue: string | null;
  doi: string | null;
  arxiv: string | null;
}

export interface ImportDraft {
  sourcePath: string;
  sha256: string;
  byteSize: number;
  pageCount: number;
  metadata: PaperMetadata;
}

export type ImportPreparation =
  | { kind: "draft"; draft: ImportDraft }
  | { kind: "duplicate"; paper: PaperSummary };

export interface ImportPaperRequest {
  sourcePath: string;
  expectedSha256?: string | null;
  metadata: PaperMetadata;
}

export type ImportOutcome =
  | { kind: "imported"; paper: PaperSummary }
  | { kind: "duplicate"; paper: PaperSummary };

export interface UpdatePaperMetadataRequest {
  paperId: string;
  metadata: PaperMetadata;
}

export interface AppErrorEnvelope {
  kind: string;
  message: string;
  retryable?: boolean;
  retryAfterSec?: number;
  provider?: string;
  field?: string;
  action?: string;
}
