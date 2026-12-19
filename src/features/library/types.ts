import type { DocumentTextModel } from "../reader/text/types";

export type { AppErrorEnvelope } from "../../lib/errors";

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
  /**
   * Present only when the per-Paper target language changes. `null` means
   * follow global; omitted leaves the existing override untouched.
   */
  targetLanguage?: string | null;
}

export interface ReplacementDraft {
  token: string;
  paperId: string;
  sha256: string;
  byteSize: number;
  pageCount: number;
  originalFilename: string;
}

export interface StageReplacementRequest {
  paperId: string;
  sourcePath: string;
  expectedSha256?: string | null;
}

export interface CommitReplacementRequest {
  paperId: string;
  token: string;
  textModel: DocumentTextModel;
}

export interface ReplacementOutcome {
  paper: PaperSummary;
  reanchoredHighlights: number;
  orphanedHighlights: number;
  deletedTranslationEntries: number;
  cancelledJobs: number;
  message: string;
}

export interface DeletePaperOutcome {
  paperId: string;
  cancelledJobs: number;
  cancelledJobIds: string[];
  deletedTranslationEntries: number;
  message: string;
}
