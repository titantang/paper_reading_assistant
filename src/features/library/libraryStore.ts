import { create } from "zustand";
import { tauriBackend, type Backend } from "../../lib/backend";
import type { AppErrorEnvelope, PaperSummary } from "./types";

export type LibraryStatus = "idle" | "loading" | "ready" | "error";

interface LibraryStore {
  status: LibraryStatus;
  papers: PaperSummary[];
  error: AppErrorEnvelope | null;
  load: (backend?: Backend) => Promise<void>;
  reset: () => void;
}

const initialState = {
  status: "idle" as LibraryStatus,
  papers: [] as PaperSummary[],
  error: null as AppErrorEnvelope | null,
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
  reset: () => set({ ...initialState, papers: [], error: null }),
}));
