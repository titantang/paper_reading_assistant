import { invoke } from "@tauri-apps/api/core";
import type { LibraryState } from "../features/library/types";
import type {
  DeleteProviderResult,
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
} from "../features/settings/types";

/**
 * Typed seam for Rust-owned commands. The webview only calls allowlisted
 * commands and never touches SQLite, the filesystem, network, or secrets.
 */
export interface Backend {
  listLibrary(): Promise<LibraryState>;
  providersSnapshot(): Promise<ProvidersSnapshot>;
  providerSaveConfig(input: ProviderConfigInput): Promise<ProviderSummary>;
  providerSaveKey(input: ProviderSaveKeyInput): Promise<ProviderSummary>;
  providerDeleteKey(providerId: string): Promise<ProviderSummary>;
  providerDelete(input: ProviderDeleteInput): Promise<DeleteProviderResult>;
  providerTestConnection(input: ProviderTestInput): Promise<TestConnectionResult>;
  providerRefreshModels(providerId: string): Promise<ProviderSummary>;
  providerProbeOllama(baseUrl?: string | null): Promise<OllamaProbeResult>;
  settingsSetTaskDefault(input: SetTaskDefaultInput): Promise<TaskDefaults>;
  settingsAcknowledgeDisclosure(providerId: string): Promise<ProvidersSnapshot>;
  settingsRevokeDisclosure(
    providerId: string,
    baseUrl?: string | null,
  ): Promise<ProvidersSnapshot>;
}

export const tauriBackend: Backend = {
  listLibrary: () => invoke<LibraryState>("library_list"),
  providersSnapshot: () => invoke<ProvidersSnapshot>("providers_snapshot"),
  providerSaveConfig: (input) =>
    invoke<ProviderSummary>("provider_save_config", { input }),
  providerSaveKey: (input) =>
    invoke<ProviderSummary>("provider_save_key", { input }),
  providerDeleteKey: (providerId) =>
    invoke<ProviderSummary>("provider_delete_key", { providerId }),
  providerDelete: (input) =>
    invoke<DeleteProviderResult>("provider_delete", { input }),
  providerTestConnection: (input) =>
    invoke<TestConnectionResult>("provider_test_connection", { input }),
  providerRefreshModels: (providerId) =>
    invoke<ProviderSummary>("provider_refresh_models", { providerId }),
  providerProbeOllama: (baseUrl) =>
    invoke<OllamaProbeResult>("provider_ollama_probe", { baseUrl: baseUrl ?? null }),
  settingsSetTaskDefault: (input) =>
    invoke<TaskDefaults>("settings_set_task_default", { input }),
  settingsAcknowledgeDisclosure: (providerId) =>
    invoke<ProvidersSnapshot>("settings_privacy_acknowledge", { providerId }),
  settingsRevokeDisclosure: (providerId, baseUrl) =>
    invoke<ProvidersSnapshot>("settings_privacy_revoke", {
      providerId,
      baseUrl: baseUrl ?? null,
    }),
};
