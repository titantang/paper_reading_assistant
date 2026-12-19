import { create } from "zustand";
import { tauriBackend, type Backend } from "../../lib/backend";
import { normalizeBackendError, type AppErrorEnvelope } from "../../lib/errors";
import type {
  DeleteProviderResult,
  GeneralSettings,
  OllamaProbeResult,
  ProviderConfigInput,
  ProviderDeleteInput,
  ProviderSaveKeyInput,
  ProviderSummary,
  ProvidersSnapshot,
  ProviderTestInput,
  SetTaskDefaultInput,
  TaskDefaults,
  TestConnectionResult,
  UpdateGeneralSettingsInput,
} from "./types";

export interface ProviderFeedback {
  saveState?: "idle" | "saving" | "saved" | "error";
  saveMessage?: string;
  saveError?: AppErrorEnvelope | null;
  refreshState?: "idle" | "loading" | "saved" | "error";
  refreshError?: AppErrorEnvelope | null;
  testState?: "idle" | "loading" | "success" | "error";
  testResult?: TestConnectionResult | null;
  testError?: AppErrorEnvelope | null;
  deleteState?: "idle" | "working" | "saved" | "error";
  deleteMessage?: string;
  deleteError?: AppErrorEnvelope | null;
}

export interface GeneralFeedback {
  saveState?: "idle" | "saving" | "saved" | "error";
  saveMessage?: string;
  saveError?: AppErrorEnvelope | null;
}

interface SettingsStore {
  status: "idle" | "loading" | "ready" | "error";
  snapshot: ProvidersSnapshot | null;
  error: AppErrorEnvelope | null;
  feedback: Record<string, ProviderFeedback>;
  ollamaProbe: OllamaProbeResult | null;
  general: GeneralSettings | null;
  generalStatus: "idle" | "loading" | "ready" | "error";
  generalError: AppErrorEnvelope | null;
  generalFeedback: GeneralFeedback;
  load: (backend?: Backend) => Promise<void>;
  loadGeneral: (backend?: Backend) => Promise<void>;
  updateGeneral: (
    backend: Backend | undefined,
    input: UpdateGeneralSettingsInput,
  ) => Promise<GeneralSettings | null>;
  saveProviderConfig: (
    backend: Backend | undefined,
    input: ProviderConfigInput,
  ) => Promise<ProviderSummary | null>;
  saveProviderKey: (
    backend: Backend | undefined,
    input: ProviderSaveKeyInput,
  ) => Promise<ProviderSummary | null>;
  deleteProviderKey: (
    backend: Backend | undefined,
    providerId: string,
  ) => Promise<ProviderSummary | null>;
  deleteProvider: (
    backend: Backend | undefined,
    input: ProviderDeleteInput,
  ) => Promise<DeleteProviderResult | null>;
  testConnection: (
    backend: Backend | undefined,
    providerId: string,
    input: ProviderTestInput,
  ) => Promise<void>;
  refreshModels: (
    backend: Backend | undefined,
    providerId: string,
  ) => Promise<ProviderSummary | null>;
  probeOllama: (
    backend: Backend | undefined,
    baseUrl?: string | null,
  ) => Promise<void>;
  setTaskDefault: (
    backend: Backend | undefined,
    input: SetTaskDefaultInput,
  ) => Promise<boolean>;
  acknowledgeDisclosure: (
    backend: Backend | undefined,
    providerId: string,
  ) => Promise<boolean>;
  revokeDisclosure: (
    backend: Backend | undefined,
    providerId: string,
    baseUrl?: string | null,
  ) => Promise<boolean>;
  patchFeedback: (key: string, patch: Partial<ProviderFeedback>) => void;
  reset: () => void;
}

const initialState = {
  status: "idle" as const,
  snapshot: null,
  error: null,
  feedback: {} as Record<string, ProviderFeedback>,
  ollamaProbe: null,
  general: null as GeneralSettings | null,
  generalStatus: "idle" as const,
  generalError: null as AppErrorEnvelope | null,
  generalFeedback: {} as GeneralFeedback,
};

let generalRequestSeq = 0;

function replaceProvider(
  snapshot: ProvidersSnapshot | null,
  provider: ProviderSummary,
): ProvidersSnapshot | null {
  if (!snapshot) return snapshot;
  return {
    ...snapshot,
    providers: snapshot.providers.map((item) =>
      item.id === provider.id ? provider : item,
    ),
  };
}

export const useSettingsStore = create<SettingsStore>((set, get) => ({
  ...initialState,
  load: async (backend = tauriBackend) => {
    if (get().status === "loading") return;
    set({ status: "loading", error: null });
    try {
      const snapshot = await backend.providersSnapshot();
      set({ status: "ready", snapshot, error: null });
    } catch (error) {
      set({ status: "error", error: normalizeBackendError(error) });
    }
  },
  loadGeneral: async (backend = tauriBackend) => {
    const current = get();
    if (current.generalStatus === "loading") return;
    if (current.generalStatus === "ready" && current.general) return;
    set({ generalStatus: "loading", generalError: null });
    try {
      const general = await backend.settingsGetGeneral();
      set({ generalStatus: "ready", general, generalError: null });
    } catch (error) {
      set({
        generalStatus: "error",
        generalError: normalizeBackendError(error),
      });
    }
  },
  updateGeneral: async (backend = tauriBackend, input) => {
    const seq = ++generalRequestSeq;
    set((state) => ({
      general:
        state.general === null
          ? state.general
          : { ...state.general, ...input },
      generalFeedback: { saveState: "saving", saveError: null },
    }));
    try {
      const next = await backend.settingsUpdateGeneral(input);
      if (seq === generalRequestSeq) {
        set({
          generalStatus: "ready",
          general: next,
          generalError: null,
          generalFeedback: {
            saveState: "saved",
            saveMessage: "已保存",
            saveError: null,
          },
        });
      }
      return next;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      if (seq === generalRequestSeq) {
        set({
          generalFeedback: {
            saveState: "error",
            saveMessage: envelope.message,
            saveError: envelope,
          },
        });
      }
      return null;
    }
  },
  patchFeedback: (key, patch) =>
    set((state) => ({
      feedback: {
        ...state.feedback,
        [key]: { ...state.feedback[key], ...patch },
      },
    })),
  saveProviderConfig: async (backend = tauriBackend, input) => {
    get().patchFeedback(input.id ?? "new", { saveState: "saving", saveError: null });
    try {
      const provider = await backend.providerSaveConfig(input);
      set((state) => ({
        snapshot: replaceProvider(state.snapshot, provider),
      }));
      get().patchFeedback(provider.id, {
        saveState: "saved",
        saveMessage: "已保存配置",
        saveError: null,
      });
      return provider;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      get().patchFeedback(input.id ?? "new", {
        saveState: "error",
        saveError: envelope,
        saveMessage: envelope.message,
      });
      return null;
    }
  },
  saveProviderKey: async (backend = tauriBackend, input) => {
    const key = input.config.id ?? "new";
    get().patchFeedback(key, { saveState: "saving", saveError: null });
    try {
      const provider = await backend.providerSaveKey(input);
      set((state) => ({
        snapshot: replaceProvider(state.snapshot, provider),
      }));
      get().patchFeedback(provider.id, {
        saveState: "saved",
        saveMessage: "已保存密钥与配置",
        saveError: null,
      });
      return provider;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      get().patchFeedback(key, {
        saveState: "error",
        saveError: envelope,
        saveMessage: envelope.message,
      });
      return null;
    }
  },
  deleteProviderKey: async (backend = tauriBackend, providerId) => {
    get().patchFeedback(providerId, { deleteState: "working", deleteError: null });
    try {
      const provider = await backend.providerDeleteKey(providerId);
      set((state) => ({
        snapshot: replaceProvider(state.snapshot, provider),
      }));
      get().patchFeedback(providerId, {
        deleteState: "saved",
        deleteMessage: "已从 Keychain 删除密钥",
        deleteError: null,
      });
      return provider;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      get().patchFeedback(providerId, {
        deleteState: "error",
        deleteError: envelope,
        deleteMessage: envelope.message,
      });
      return null;
    }
  },
  deleteProvider: async (backend = tauriBackend, input) => {
    get().patchFeedback(input.providerId, {
      deleteState: "working",
      deleteError: null,
    });
    try {
      const result = await backend.providerDelete(input);
      const snapshot = await backend.providersSnapshot();
      set({ snapshot });
      get().patchFeedback(input.providerId, {
        deleteState: "saved",
        deleteMessage: result.message,
        deleteError: null,
      });
      return result;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      get().patchFeedback(input.providerId, {
        deleteState: "error",
        deleteError: envelope,
        deleteMessage: envelope.message,
      });
      return null;
    }
  },
  testConnection: async (backend = tauriBackend, providerId, input) => {
    get().patchFeedback(providerId, {
      testState: "loading",
      testError: null,
      testResult: null,
    });
    try {
      const result = await backend.providerTestConnection(input);
      get().patchFeedback(providerId, {
        testState: "success",
        testResult: result,
        testError: null,
      });
    } catch (error) {
      get().patchFeedback(providerId, {
        testState: "error",
        testError: normalizeBackendError(error),
        testResult: null,
      });
    }
  },
  refreshModels: async (backend = tauriBackend, providerId) => {
    get().patchFeedback(providerId, {
      refreshState: "loading",
      refreshError: null,
    });
    try {
      const provider = await backend.providerRefreshModels(providerId);
      set((state) => ({
        snapshot: replaceProvider(state.snapshot, provider),
      }));
      get().patchFeedback(providerId, {
        refreshState: "saved",
        refreshError: null,
      });
      return provider;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      // Keep the previous model list from the snapshot; only record the failure.
      get().patchFeedback(providerId, {
        refreshState: "error",
        refreshError: envelope,
      });
      return null;
    }
  },
  probeOllama: async (backend = tauriBackend, baseUrl) => {
    try {
      const result = await backend.providerProbeOllama(baseUrl ?? null);
      set({ ollamaProbe: result });
    } catch {
      set({ ollamaProbe: { status: "unavailable", models: [] } });
    }
  },
  setTaskDefault: async (backend = tauriBackend, input) => {
    const feedbackKey = `default:${input.task}`;
    get().patchFeedback(feedbackKey, { saveState: "saving", saveError: null });
    try {
      const taskDefaults: TaskDefaults = await backend.settingsSetTaskDefault(input);
      set((state) => ({
        snapshot: state.snapshot
          ? { ...state.snapshot, taskDefaults }
          : state.snapshot,
      }));
      get().patchFeedback(feedbackKey, {
        saveState: "saved",
        saveMessage: input.default ? "已保存默认" : "已清除默认",
        saveError: null,
      });
      return true;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      get().patchFeedback(feedbackKey, {
        saveState: "error",
        saveError: envelope,
        saveMessage: envelope.message,
      });
      return false;
    }
  },
  acknowledgeDisclosure: async (backend = tauriBackend, providerId) => {
    try {
      const snapshot = await backend.settingsAcknowledgeDisclosure(providerId);
      set({ snapshot });
      return true;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      get().patchFeedback("privacy", {
        saveState: "error",
        saveError: envelope,
        saveMessage: envelope.message,
      });
      return false;
    }
  },
  revokeDisclosure: async (backend = tauriBackend, providerId, baseUrl) => {
    try {
      const snapshot = await backend.settingsRevokeDisclosure(
        providerId,
        baseUrl ?? null,
      );
      set({ snapshot });
      get().patchFeedback("privacy", {
        saveState: "saved",
        saveMessage: "已撤销云端披露确认",
        saveError: null,
      });
      return true;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      get().patchFeedback("privacy", {
        saveState: "error",
        saveError: envelope,
        saveMessage: envelope.message,
      });
      return false;
    }
  },
  reset: () => {
    generalRequestSeq += 1;
    set({
      ...initialState,
      feedback: {},
      ollamaProbe: null,
      generalFeedback: {},
    });
  },
}));
