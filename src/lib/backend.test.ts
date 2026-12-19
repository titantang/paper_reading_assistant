import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

import { tauriBackend } from "./backend";

describe("tauriBackend", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue({});
  });

  it("reads the Library through the allowlisted library_list command", async () => {
    invokeMock.mockResolvedValue({ papers: [] });
    const state = await tauriBackend.listLibrary();
    expect(invokeMock).toHaveBeenCalledWith("library_list");
    expect(state).toEqual({ papers: [] });
  });

  it("invokes allowlisted provider commands with camelCase DTO payloads", async () => {
    await tauriBackend.providersSnapshot();
    expect(invokeMock).toHaveBeenLastCalledWith("providers_snapshot");

    const config = {
      id: "openai",
      preset: "openai" as const,
      kind: "openai_compatible" as const,
      label: "OpenAI",
      baseUrl: "https://api.openai.com/v1",
    };
    await tauriBackend.providerSaveConfig(config);
    expect(invokeMock).toHaveBeenLastCalledWith("provider_save_config", {
      input: config,
    });

    await tauriBackend.providerSaveKey({ config, apiKey: "sk-test-1234" });
    expect(invokeMock).toHaveBeenLastCalledWith("provider_save_key", {
      input: { config, apiKey: "sk-test-1234" },
    });

    await tauriBackend.providerDeleteKey("openai");
    expect(invokeMock).toHaveBeenLastCalledWith("provider_delete_key", {
      providerId: "openai",
    });

    await tauriBackend.providerDelete({
      providerId: "openai",
      clearDefaults: true,
    });
    expect(invokeMock).toHaveBeenLastCalledWith("provider_delete", {
      input: { providerId: "openai", clearDefaults: true },
    });

    await tauriBackend.providerTestConnection({
      providerId: "openai",
      preset: "openai",
      kind: "openai_compatible",
      baseUrl: "https://api.openai.com/v1",
      apiKey: "sk-test-1234",
    });
    expect(invokeMock).toHaveBeenLastCalledWith("provider_test_connection", {
      input: {
        providerId: "openai",
        preset: "openai",
        kind: "openai_compatible",
        baseUrl: "https://api.openai.com/v1",
        apiKey: "sk-test-1234",
      },
    });

    await tauriBackend.providerRefreshModels("openai");
    expect(invokeMock).toHaveBeenLastCalledWith("provider_refresh_models", {
      providerId: "openai",
    });

    await tauriBackend.providerProbeOllama();
    expect(invokeMock).toHaveBeenLastCalledWith("provider_ollama_probe", {
      baseUrl: null,
    });

    await tauriBackend.settingsSetTaskDefault({
      task: "translation",
      default: { providerId: "openai", model: "gpt-6-luna" },
    });
    expect(invokeMock).toHaveBeenLastCalledWith("settings_set_task_default", {
      input: {
        task: "translation",
        default: { providerId: "openai", model: "gpt-6-luna" },
      },
    });

    await tauriBackend.settingsAcknowledgeDisclosure("deepseek");
    expect(invokeMock).toHaveBeenLastCalledWith(
      "settings_privacy_acknowledge",
      { providerId: "deepseek" },
    );

    await tauriBackend.settingsRevokeDisclosure(
      "deepseek",
      "https://api.deepseek.com/v1",
    );
    expect(invokeMock).toHaveBeenLastCalledWith("settings_privacy_revoke", {
      providerId: "deepseek",
      baseUrl: "https://api.deepseek.com/v1",
    });
  });
});
