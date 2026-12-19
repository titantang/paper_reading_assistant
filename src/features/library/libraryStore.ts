import { create } from "zustand";
import { tauriBackend, type Backend } from "../../lib/backend";
import { extractReplacementArtifacts } from "./replacementExtraction";
import type {
  AppErrorEnvelope,
  ImportDraft,
  PaperMetadata,
  PaperSummary,
  ReplacementOutcome,
} from "./types";

export type LibraryStatus = "idle" | "loading" | "ready" | "error";
export type ImportPhase =
  | "idle"
  | "picking"
  | "preparing"
  | "editing"
  | "committing";

export interface PaperActionState {
  paperId: string;
  kind: "replace" | "delete";
}

interface LibraryStore {
  status: LibraryStatus;
  papers: PaperSummary[];
  error: AppErrorEnvelope | null;

  importPhase: ImportPhase;
  draft: ImportDraft | null;
  importError: AppErrorEnvelope | null;
  notice: string | null;

  openedPaper: PaperSummary | null;
  editingPaper: PaperSummary | null;
  editError: AppErrorEnvelope | null;
  editSaving: boolean;

  paperAction: PaperActionState | null;
  paperActionError: AppErrorEnvelope | null;

  load: (backend?: Backend) => Promise<void>;
  pickAndPrepare: (backend?: Backend) => Promise<void>;
  prepareDroppedPaths: (paths: string[], backend?: Backend) => Promise<void>;
  prepareImport: (sourcePath: string, backend?: Backend) => Promise<void>;
  cancelImportDraft: () => void;
  commitImport: (metadata: PaperMetadata, backend?: Backend) => Promise<void>;

  openPaper: (paper: PaperSummary) => void;
  closePaper: () => void;
  applyPaperUpdate: (paper: PaperSummary) => void;

  beginEditMetadata: (paper: PaperSummary) => void;
  cancelEditMetadata: () => void;
  saveMetadata: (
    paperId: string,
    metadata: PaperMetadata,
    backend?: Backend,
    targetLanguage?: string | null,
  ) => Promise<void>;

  replacePdf: (
    paper: PaperSummary,
    backend?: Backend,
  ) => Promise<ReplacementOutcome | null>;
  deletePaper: (paperId: string, backend?: Backend) => Promise<boolean>;
  clearPaperActionError: () => void;

  dismissNotice: () => void;
  reloadAfterRestore: (message: string, backend?: Backend) => Promise<void>;
  reset: () => void;
}

const initialState = {
  status: "idle" as LibraryStatus,
  papers: [] as PaperSummary[],
  error: null as AppErrorEnvelope | null,
  importPhase: "idle" as ImportPhase,
  draft: null as ImportDraft | null,
  importError: null as AppErrorEnvelope | null,
  notice: null as string | null,
  openedPaper: null as PaperSummary | null,
  editingPaper: null as PaperSummary | null,
  editError: null as AppErrorEnvelope | null,
  editSaving: false,
  paperAction: null as PaperActionState | null,
  paperActionError: null as AppErrorEnvelope | null,
};

function normalizeError(error: unknown): AppErrorEnvelope {
  if (typeof error === "string") {
    return { kind: "internal", message: error };
  }
  if (typeof error === "object" && error !== null) {
    const record = error as Record<string, unknown>;
    if (typeof record.message === "string") {
      return {
        ...(record as unknown as AppErrorEnvelope),
        kind: typeof record.kind === "string" ? record.kind : "internal",
        message: record.message,
      };
    }
  }
  return { kind: "internal", message: "发生未知错误" };
}

export const useLibraryStore = create<LibraryStore>((set, get) => ({
  ...initialState,
  load: async (backend: Backend = tauriBackend) => {
    if (get().status === "loading") {
      return;
    }
    set({ status: "loading", error: null });
    try {
      const library = await backend.listLibrary();
      set({ status: "ready", papers: library.papers, error: null });
    } catch (error) {
      set({ status: "error", error: normalizeError(error) });
    }
  },
  pickAndPrepare: async (backend: Backend = tauriBackend) => {
    if (get().importPhase !== "idle") {
      return;
    }
    set({ importPhase: "picking", importError: null, notice: null });
    try {
      const path = await backend.pickPdf();
      if (!path) {
        set({ importPhase: "idle" });
        return;
      }
      await get().prepareImport(path, backend);
    } catch (error) {
      set({ importPhase: "idle", importError: normalizeError(error) });
    }
  },
  prepareDroppedPaths: async (paths: string[], backend: Backend = tauriBackend) => {
    if (paths.length === 0) {
      return;
    }
    if (paths.length > 1) {
      set({
        notice: null,
        importError: {
          kind: "validation",
          message: "每次只能导入一份 PDF",
          field: "sourcePath",
        },
      });
      return;
    }
    await get().prepareImport(paths[0], backend);
  },
  prepareImport: async (sourcePath: string, backend: Backend = tauriBackend) => {
    set({
      importPhase: "preparing",
      importError: null,
      notice: null,
      draft: null,
    });
    try {
      const preparation = await backend.prepareImport(sourcePath);
      if (preparation.kind === "duplicate") {
        const paper = preparation.paper;
        set({
          importPhase: "idle",
          notice: `该 PDF 已在文库中，已打开已有论文「${paper.title}」`,
          openedPaper: paper,
        });
        return;
      }
      set({ importPhase: "editing", draft: preparation.draft });
    } catch (error) {
      set({ importPhase: "idle", importError: normalizeError(error) });
    }
  },
  cancelImportDraft: () => {
    if (get().importPhase === "committing") {
      return;
    }
    set({ importPhase: "idle", draft: null, importError: null });
  },
  commitImport: async (metadata: PaperMetadata, backend: Backend = tauriBackend) => {
    const draft = get().draft;
    if (!draft || get().importPhase !== "editing") {
      return;
    }
    set({ importPhase: "committing", importError: null, notice: null });
    try {
      const outcome = await backend.importPaper({
        sourcePath: draft.sourcePath,
        expectedSha256: draft.sha256,
        metadata,
      });
      if (outcome.kind === "duplicate") {
        set({
          importPhase: "idle",
          draft: null,
          notice: `该 PDF 已在文库中，已打开已有论文「${outcome.paper.title}」`,
          openedPaper: outcome.paper,
        });
        return;
      }
      const paper = outcome.paper;
      set((state) => ({
        status: "ready",
        error: null,
        papers: [paper, ...state.papers.filter((item) => item.id !== paper.id)],
        importPhase: "idle",
        draft: null,
        importError: null,
        notice: `已导入「${paper.title}」`,
      }));
    } catch (error) {
      set({ importPhase: "editing", importError: normalizeError(error) });
    }
  },
  openPaper: (paper: PaperSummary) => {
    set({ openedPaper: paper, notice: null });
  },
  closePaper: () => set({ openedPaper: null }),
  applyPaperUpdate: (paper: PaperSummary) => {
    set((state) => ({
      papers: state.papers.map((item) => (item.id === paper.id ? paper : item)),
      openedPaper:
        state.openedPaper?.id === paper.id ? paper : state.openedPaper,
    }));
  },
  beginEditMetadata: (paper: PaperSummary) => {
    set({ editingPaper: paper, editError: null, notice: null });
  },
  cancelEditMetadata: () => {
    if (get().editSaving) {
      return;
    }
    set({ editingPaper: null, editError: null });
  },
  saveMetadata: async (
    paperId,
    metadata,
    backend: Backend = tauriBackend,
    targetLanguage,
  ) => {
    if (get().editSaving) {
      return;
    }
    set({ editSaving: true, editError: null, notice: null });
    try {
      const updated = await backend.updatePaperMetadata(
        targetLanguage === undefined
          ? { paperId, metadata }
          : { paperId, metadata, targetLanguage },
      );
      set((state) => ({
        papers: state.papers.map((paper) =>
          paper.id === paperId ? updated : paper,
        ),
        openedPaper:
          state.openedPaper?.id === paperId ? updated : state.openedPaper,
        editingPaper: null,
        editSaving: false,
        notice: `已更新「${updated.title}」`,
      }));
    } catch (error) {
      set({ editSaving: false, editError: normalizeError(error) });
    }
  },
  replacePdf: async (paper, backend = tauriBackend) => {
    if (get().paperAction) {
      return null;
    }
    set({
      paperAction: { paperId: paper.id, kind: "replace" },
      paperActionError: null,
      notice: null,
    });
    let token: string | null = null;
    try {
      const sourcePath = await backend.pickPdf();
      if (!sourcePath) {
        set({ paperAction: null });
        return null;
      }
      const draft = await backend.stagePdfReplacement({
        paperId: paper.id,
        sourcePath,
      });
      token = draft.token;
      const bytes = await backend.loadStagedPdfBytes(draft.token);
      const artifacts = await extractReplacementArtifacts(bytes);
      const outcome = await backend.commitPdfReplacement({
        paperId: paper.id,
        token: draft.token,
        textModel: artifacts.model,
      });
      token = null;
      if (artifacts.thumbnail) {
        try {
          await backend.saveThumbnail(paper.id, artifacts.thumbnail);
        } catch {
          // Thumbnail generation is best-effort after a committed replacement.
        }
      }
      set((state) => ({
        papers: state.papers.map((item) =>
          item.id === outcome.paper.id ? outcome.paper : item,
        ),
        openedPaper:
          state.openedPaper?.id === outcome.paper.id
            ? outcome.paper
            : state.openedPaper,
        editingPaper:
          state.editingPaper?.id === outcome.paper.id
            ? outcome.paper
            : state.editingPaper,
        paperAction: null,
        paperActionError: null,
        notice: outcome.message,
      }));
      return outcome;
    } catch (error) {
      if (token) {
        try {
          await backend.cancelPdfReplacement(token);
        } catch {
          // Best-effort cleanup; the original Paper remains untouched.
        }
      }
      set({
        paperAction: null,
        paperActionError: normalizeError(error),
      });
      return null;
    }
  },
  deletePaper: async (paperId, backend = tauriBackend) => {
    if (get().paperAction) {
      return false;
    }
    set({
      paperAction: { paperId, kind: "delete" },
      paperActionError: null,
      notice: null,
    });
    try {
      const outcome = await backend.deletePaper(paperId);
      set((state) => ({
        papers: state.papers.filter((paper) => paper.id !== paperId),
        openedPaper:
          state.openedPaper?.id === paperId ? null : state.openedPaper,
        editingPaper:
          state.editingPaper?.id === paperId ? null : state.editingPaper,
        paperAction: null,
        paperActionError: null,
        notice: outcome.message,
      }));
      return true;
    } catch (error) {
      set({
        paperAction: null,
        paperActionError: normalizeError(error),
      });
      return false;
    }
  },
  clearPaperActionError: () => set({ paperActionError: null }),
  dismissNotice: () => set({ notice: null }),
  reloadAfterRestore: async (message, backend = tauriBackend) => {
    set({
      openedPaper: null,
      editingPaper: null,
      editError: null,
      draft: null,
      importPhase: "idle",
      importError: null,
      notice: message,
    });
    await get().load(backend);
  },
  reset: () => set({ ...initialState }),
}));
