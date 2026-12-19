import { create } from "zustand";
import { tauriBackend, type Backend } from "../../lib/backend";
import { normalizeBackendError, type AppErrorEnvelope } from "../../lib/errors";
import { formatBytes } from "./cacheFormat";
import type {
  CacheDataUsage,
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

export interface CacheFeedback {
  operation: "recompute" | "extraction" | "translation" | "ai" | null;
  state: "idle" | "working" | "done" | "error";
  message: string | null;
  error: AppErrorEnvelope | null;
}

const initialCacheFeedback: CacheFeedback = {
  operation: null,
  state: "idle",
  message: null,
  error: null,
};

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
  cacheUsage: CacheDataUsage | null;
  cacheStatus: "idle" | "loading" | "ready" | "error";
  cacheError: AppErrorEnvelope | null;
  cacheFeedback: CacheFeedback;
  load: (backend?: Backend) => Promise<void>;
  loadGeneral: (backend?: Backend) => Promise<void>;
  loadCacheUsage: (backend?: Backend) => Promise<void>;
  recomputeCacheUsage: (backend?: Backend) => Promise<CacheDataUsage | null>;
  clearExtractionCache: (backend?: Backend) => Promise<boolean>;
  clearTranslationCache: (backend?: Backend) => Promise<boolean>;
  clearAiHistory: (backend?: Backend) => Promise<boolean>;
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
  cacheUsage: null as CacheDataUsage | null,
  cacheStatus: "idle" as const,
  cacheError: null as AppErrorEnvelope | null,
  cacheFeedback: initialCacheFeedback,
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
  loadCacheUsage: async (backend = tauriBackend) => {
    const current = get();
    if (current.cacheStatus === "loading") return;
    if (current.cacheStatus === "ready" && current.cacheUsage) return;
    set({ cacheStatus: "loading", cacheError: null });
    try {
      const cacheUsage = await backend.cacheUsage();
      set({ cacheStatus: "ready", cacheUsage, cacheError: null });
    } catch (error) {
      set({
        cacheStatus: "error",
        cacheError: normalizeBackendError(error),
      });
    }
  },
  recomputeCacheUsage: async (backend = tauriBackend) => {
    set({
      cacheFeedback: {
        operation: "recompute",
        state: "working",
        message: "正在重新计算缓存与数据占用…",
        error: null,
      },
    });
    try {
      const cacheUsage = await backend.cacheUsage();
      set({
        cacheStatus: "ready",
        cacheUsage,
        cacheError: null,
        cacheFeedback: {
          operation: "recompute",
          state: "done",
          message: `已重新计算缓存与数据占用（提取/缩略图缓存 ${formatBytes(
            cacheUsage.extractionCacheBytes,
          )}，翻译缓存 ${cacheUsage.translationEntryCount} 条）`,
          error: null,
        },
      });
      return cacheUsage;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      set({
        cacheFeedback: {
          operation: "recompute",
          state: "error",
          message: `重新计算失败：${envelope.message}`,
          error: envelope,
        },
      });
      return null;
    }
  },
  clearExtractionCache: async (backend = tauriBackend) => {
    set({
      cacheFeedback: {
        operation: "extraction",
        state: "working",
        message: "正在清理提取/缩略图缓存…",
        error: null,
      },
    });
    try {
      const result = await backend.cacheClearExtraction();
      let usage = get().cacheUsage;
      try {
        usage = await backend.cacheUsage();
        set({ cacheUsage: usage, cacheStatus: "ready", cacheError: null });
      } catch {
        // Cleanup succeeded; keep previous usage if refresh failed.
      }
      set({
        cacheFeedback: {
          operation: "extraction",
          state: "done",
          message: `已清理提取/缩略图缓存：${result.removedFiles} 个文件，释放 ${formatBytes(
            result.freedBytes,
          )}`,
          error: null,
        },
      });
      return true;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      set({
        cacheFeedback: {
          operation: "extraction",
          state: "error",
          message: `清理提取/缩略图缓存失败：${envelope.message}`,
          error: envelope,
        },
      });
      return false;
    }
  },
  clearTranslationCache: async (backend = tauriBackend) => {
    set({
      cacheFeedback: {
        operation: "translation",
        state: "working",
        message: "正在清除翻译缓存…",
        error: null,
      },
    });
    try {
      const result = await backend.cacheClearTranslation();
      try {
        const cacheUsage = await backend.cacheUsage();
        set({ cacheUsage, cacheStatus: "ready", cacheError: null });
      } catch {
        // Cleanup succeeded; keep previous usage if refresh failed.
      }
      set({
        cacheFeedback: {
          operation: "translation",
          state: "done",
          message: `已清除翻译缓存：${result.deletedEntries} 条 Translation Entries；Highlight 译文快照不受影响`,
          error: null,
        },
      });
      return true;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      set({
        cacheFeedback: {
          operation: "translation",
          state: "error",
          message: `清除翻译缓存失败：${envelope.message}`,
          error: envelope,
        },
      });
      return false;
    }
  },
  clearAiHistory: async (backend = tauriBackend) => {
    set({
      cacheFeedback: {
        operation: "ai",
        state: "working",
        message: "正在清除 AI 历史并取消进行中的请求…",
        error: null,
      },
    });
    try {
      const result = await backend.cacheClearAiHistory();
      try {
        const cacheUsage = await backend.cacheUsage();
        set({ cacheUsage, cacheStatus: "ready", cacheError: null });
      } catch {
        // Cleanup succeeded; keep previous usage if refresh failed.
      }
      set({
        cacheFeedback: {
          operation: "ai",
          state: "done",
          message: `已清除 AI 历史：${result.deletedThreads} 个 AI Threads、${result.deletedMessages} 条 Messages；已取消 ${result.cancelledRequests} 个进行中的 AI 请求；保留 ${result.preservedExcerpts} 条 AI Excerpts`,
          error: null,
        },
      });
      return true;
    } catch (error) {
      const envelope = normalizeBackendError(error);
      set({
        cacheFeedback: {
          operation: "ai",
          state: "error",
          message: `清除 AI 历史失败：${envelope.message}`,
          error: envelope,
        },
      });
      return false;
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
