import { create } from "zustand";
import { tauriBackend, type Backend } from "../../lib/backend";
import {
  normalizeBackendError,
  type AppErrorEnvelope,
} from "../../lib/errors";

interface OnboardingStore {
  status: "idle" | "loading" | "ready" | "error";
  wizardCompleted: boolean;
  /** Locally reopened from Settings ("重新运行引导"). */
  wizardOpen: boolean;
  error: AppErrorEnvelope | null;
  load: (backend?: Backend) => Promise<void>;
  completeWizard: (backend?: Backend) => Promise<boolean>;
  reopenWizard: () => void;
  reset: () => void;
}

const initialState = {
  status: "idle" as const,
  wizardCompleted: false,
  wizardOpen: false,
  error: null as AppErrorEnvelope | null,
};

export const useOnboardingStore = create<OnboardingStore>((set, get) => ({
  ...initialState,
  load: async (backend = tauriBackend) => {
    if (get().status === "loading") return;
    if (get().status === "ready") return;
    set({ status: "loading", error: null });
    try {
      const state = await backend.settingsGetOnboarding();
      set({
        status: "ready",
        wizardCompleted: state.wizardCompleted,
        error: null,
      });
    } catch (error) {
      set({ status: "error", error: normalizeBackendError(error) });
    }
  },
  completeWizard: async (backend = tauriBackend) => {
    try {
      const state = await backend.settingsUpdateOnboarding({
        wizardCompleted: true,
      });
      set({
        status: "ready",
        wizardCompleted: state.wizardCompleted,
        wizardOpen: false,
        error: null,
      });
      return true;
    } catch (error) {
      set({ error: normalizeBackendError(error) });
      return false;
    }
  },
  reopenWizard: () => set({ wizardOpen: true, error: null }),
  reset: () => set({ ...initialState }),
}));
