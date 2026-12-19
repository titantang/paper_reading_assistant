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
