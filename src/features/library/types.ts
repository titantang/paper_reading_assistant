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

export interface AppErrorEnvelope {
  kind: string;
  message: string;
  retryable?: boolean;
  retryAfterSec?: number;
  provider?: string;
  field?: string;
  action?: string;
}
