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

  it("opens the native picker through the allowlisted command", async () => {
    invokeMock.mockResolvedValue("/tmp/paper.pdf");
    const path = await tauriBackend.pickPdf();
    expect(invokeMock).toHaveBeenCalledWith("library_pick_pdf");
    expect(path).toBe("/tmp/paper.pdf");
  });

  it("prepares an import with a camelCase sourcePath argument", async () => {
    const draft = {
      sourcePath: "/tmp/paper.pdf",
      sha256: "abc",
      byteSize: 10,
      pageCount: 1,
      metadata: {
        title: "Paper",
        authors: [],
        year: null,
        venue: null,
        doi: null,
        arxiv: null,
      },
    };
    invokeMock.mockResolvedValue({ kind: "draft", draft });
    const result = await tauriBackend.prepareImport("/tmp/paper.pdf");
    expect(invokeMock).toHaveBeenCalledWith("library_prepare_import", {
      sourcePath: "/tmp/paper.pdf",
    });
    expect(result).toEqual({ kind: "draft", draft });
  });

  it("commits an import with a typed request", async () => {
    const request = {
      sourcePath: "/tmp/paper.pdf",
      expectedSha256: "abc",
      metadata: {
        title: "Paper",
        authors: ["Ada"],
        year: 2017,
        venue: null,
        doi: null,
        arxiv: null,
      },
    };
    const paper = {
      id: "0193b1a0-0000-7000-8000-000000000001",
      title: "Paper",
      authors: ["Ada"],
      year: 2017,
      venue: null,
      doi: null,
      arxiv: null,
      targetLanguage: null,
      tags: [],
      createdAt: "2026-12-19T00:00:00.000Z",
      updatedAt: "2026-12-19T00:00:00.000Z",
      importedAt: "2026-12-19T00:00:00.000Z",
      pageCount: null,
      lastOpenedAt: null,
    };
    invokeMock.mockResolvedValue({ kind: "imported", paper });
    const result = await tauriBackend.importPaper(request);
    expect(invokeMock).toHaveBeenCalledWith("import_paper", { request });
    expect(result).toEqual({ kind: "imported", paper });
  });

  it("updates metadata through the allowlisted command", async () => {
    const request = {
      paperId: "0193b1a0-0000-7000-8000-000000000001",
      metadata: {
        title: "Updated",
        authors: [],
        year: null,
        venue: null,
        doi: null,
        arxiv: null,
      },
    };
    const paper = {
      id: request.paperId,
      title: "Updated",
      authors: [],
      year: null,
      venue: null,
      doi: null,
      arxiv: null,
      targetLanguage: null,
      tags: [],
      createdAt: "2026-12-19T00:00:00.000Z",
      updatedAt: "2026-12-19T00:00:00.000Z",
      importedAt: "2026-12-19T00:00:00.000Z",
      pageCount: null,
      lastOpenedAt: null,
    };
    invokeMock.mockResolvedValue(paper);
    const result = await tauriBackend.updatePaperMetadata(request);
    expect(invokeMock).toHaveBeenCalledWith("library_update_metadata", { request });
    expect(result).toEqual(paper);
  });
});
