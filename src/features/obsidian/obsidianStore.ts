import { create } from "zustand";
import { tauriBackend, type Backend } from "../../lib/backend";
import {
  normalizeBackendError,
  type AppErrorEnvelope,
} from "../../lib/errors";
import type {
  ObsidianNoteStatus,
  ObsidianOpenResult,
  ObsidianSettingsInput,
  ObsidianSettingsSnapshot,
  ObsidianValidation,
} from "./types";

export interface ObsidianSettingsFeedback {
  state?: "idle" | "saving" | "saved" | "error";
  message?: string;
  error?: AppErrorEnvelope | null;
}

interface ObsidianStore {
  settings: ObsidianSettingsSnapshot | null;
  settingsStatus: "idle" | "loading" | "ready" | "error";
  settingsError: AppErrorEnvelope | null;
  validation: ObsidianValidation | null;
  feedback: ObsidianSettingsFeedback;
  statuses: Record<string, ObsidianNoteStatus>;
  loadSettings: (backend?: Backend) => Promise<void>;
  validateSettings: (
    backend: Backend | undefined,
    input: ObsidianSettingsInput,
  ) => Promise<ObsidianValidation | null>;
  updateSettings: (
    backend: Backend | undefined,
    input: ObsidianSettingsInput,
  ) => Promise<ObsidianSettingsSnapshot | null>;
  pickVault: (backend?: Backend) => Promise<string | null>;
  loadStatus: (
    backend: Backend | undefined,
    paperId: string,
  ) => Promise<ObsidianNoteStatus | null>;
  notifyChange: (
    backend: Backend | undefined,
    paperId: string,
  ) => Promise<ObsidianNoteStatus | null>;
  flush: (
    backend: Backend | undefined,
    paperId: string,
    confirmCreateFolder?: boolean,
  ) => Promise<ObsidianNoteStatus | null>;
  syncNow: (
    backend: Backend | undefined,
    paperId: string,
    confirmCreateFolder?: boolean,
  ) => Promise<ObsidianNoteStatus | null>;
  recreateNote: (
    backend: Backend | undefined,
    paperId: string,
  ) => Promise<ObsidianNoteStatus | null>;
  openNote: (
    backend: Backend | undefined,
    paperId: string,
  ) => Promise<ObsidianOpenResult>;
  setStatus: (paperId: string, status: ObsidianNoteStatus) => void;
  reset: () => void;
}

const initialState = {
  settings: null as ObsidianSettingsSnapshot | null,
  settingsStatus: "idle" as const,
  settingsError: null as AppErrorEnvelope | null,
  validation: null as ObsidianValidation | null,
  feedback: {} as ObsidianSettingsFeedback,
  statuses: {} as Record<string, ObsidianNoteStatus>,
};

function optimisticSaving(
  previous: ObsidianNoteStatus | undefined,
  paperId: string,
): ObsidianNoteStatus {
  if (previous) {
    return { ...previous, status: "saving", errorMessage: null };
  }
  return {
    paperId,
    status: "saving",
    vaultName: "Obsidian",
    vaultRoot: "",
    noteFolder: "",
    noteRelativePath: null,
    lastSyncedAt: null,
    errorMessage: null,
    needsFolderCreation: false,
    canOpenInObsidian: false,
  };
}

export const useObsidianStore = create<ObsidianStore>((set, get) => ({
  ...initialState,
  loadSettings: async (backend = tauriBackend) => {
    if (get().settingsStatus === "loading") return;
    set({ settingsStatus: "loading", settingsError: null });
    try {
      const settings = await backend.obsidianSettingsGet();
      set({
        settingsStatus: "ready",
        settings,
        validation: settings.validation,
        settingsError: null,
      });
    } catch (error) {
      set({
        settingsStatus: "error",
        settingsError: normalizeBackendError(error),
      });
    }
  },
  validateSettings: async (backend = tauriBackend, input) => {
    try {
      const validation = await backend.obsidianValidateSettings(input);
      set({ validation });
      return validation;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      set({
        validation: {
          status: "invalid",
          ok: false,
          message: envelope.message,
          icon: "error",
          canonicalVaultRoot: null,
          vaultName: null,
          folderExists: false,
          sampleNotePath: null,
        },
      });
      return null;
    }
  },
  updateSettings: async (backend = tauriBackend, input) => {
    set({ feedback: { state: "saving" } });
    try {
      const settings = await backend.obsidianSettingsUpdate(input);
      set({
        settings,
        settingsStatus: "ready",
        settingsError: null,
        validation: settings.validation,
        feedback: { state: "saved", message: "已保存", error: null },
      });
      return settings;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      set({
        feedback: {
          state: "error",
          message: envelope.message,
          error: envelope,
        },
      });
      return null;
    }
  },
  pickVault: async (backend = tauriBackend) => {
    try {
      return await backend.obsidianPickVault();
    } catch (error) {
      const envelope = normalizeBackendError(error);
      set({ feedback: { state: "error", message: envelope.message, error: envelope } });
      return null;
    }
  },
  loadStatus: async (backend = tauriBackend, paperId) => {
    try {
      const status = await backend.obsidianSyncStatus(paperId);
      set((state) => ({
        statuses: { ...state.statuses, [paperId]: status },
      }));
      return status;
    } catch {
      return null;
    }
  },
  notifyChange: async (backend = tauriBackend, paperId) => {
    const previous = get().statuses[paperId];
    set((state) => ({
      statuses: {
        ...state.statuses,
        [paperId]: optimisticSaving(previous, paperId),
      },
    }));
    try {
      const status = await backend.obsidianNotifyChange(paperId);
      set((state) => ({
        statuses: { ...state.statuses, [paperId]: status },
      }));
      return status;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      const failed: ObsidianNoteStatus = {
        ...optimisticSaving(previous, paperId),
        status: "error",
        errorMessage: envelope.message,
      };
      set((state) => ({
        statuses: { ...state.statuses, [paperId]: failed },
      }));
      return failed;
    }
  },
  flush: async (backend = tauriBackend, paperId, confirmCreateFolder = false) => {
    try {
      const status = await backend.obsidianFlush(paperId, confirmCreateFolder);
      set((state) => ({
        statuses: { ...state.statuses, [paperId]: status },
      }));
      return status;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      const failed: ObsidianNoteStatus = {
        ...optimisticSaving(get().statuses[paperId], paperId),
        status: "error",
        errorMessage: envelope.message,
      };
      set((state) => ({
        statuses: { ...state.statuses, [paperId]: failed },
      }));
      return failed;
    }
  },
  syncNow: async (backend = tauriBackend, paperId, confirmCreateFolder = false) => {
    set((state) => ({
      statuses: {
        ...state.statuses,
        [paperId]: optimisticSaving(state.statuses[paperId], paperId),
      },
    }));
    try {
      const status = await backend.obsidianSyncNow(paperId, confirmCreateFolder);
      set((state) => ({
        statuses: { ...state.statuses, [paperId]: status },
      }));
      return status;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      const failed: ObsidianNoteStatus = {
        ...optimisticSaving(get().statuses[paperId], paperId),
        status: "error",
        errorMessage: envelope.message,
      };
      set((state) => ({
        statuses: { ...state.statuses, [paperId]: failed },
      }));
      return failed;
    }
  },
  recreateNote: async (backend = tauriBackend, paperId) => {
    try {
      const status = await backend.obsidianRecreateNote(paperId);
      set((state) => ({
        statuses: { ...state.statuses, [paperId]: status },
      }));
      return status;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      const failed: ObsidianNoteStatus = {
        ...optimisticSaving(get().statuses[paperId], paperId),
        status: "error",
        errorMessage: envelope.message,
      };
      set((state) => ({
        statuses: { ...state.statuses, [paperId]: failed },
      }));
      return failed;
    }
  },
  openNote: async (backend = tauriBackend, paperId) =>
    backend.obsidianOpenNote(paperId),
  setStatus: (paperId, status) =>
    set((state) => ({
      statuses: { ...state.statuses, [paperId]: status },
    })),
  reset: () => set({ ...initialState, feedback: {}, statuses: {} }),
}));
