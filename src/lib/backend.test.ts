import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
const { MockChannel } = vi.hoisted(() => {
  class MockChannel<T> {
    onmessage: ((message: T) => void) | null = null;
  }
  return { MockChannel };
});
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
  Channel: MockChannel,
}));

import { tauriBackend } from "./backend";
import type { CreateHighlightRequest } from "../features/reader/annotations/types";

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

    await tauriBackend.settingsGetGeneral();
    expect(invokeMock).toHaveBeenLastCalledWith("settings_get_general");

    await tauriBackend.settingsUpdateGeneral({ targetLanguage: "en" });
    expect(invokeMock).toHaveBeenLastCalledWith("settings_update_general", {
      input: { targetLanguage: "en" },
    });

    await tauriBackend.settingsGetOnboarding();
    expect(invokeMock).toHaveBeenLastCalledWith("settings_get_onboarding");

    await tauriBackend.settingsUpdateOnboarding({ wizardCompleted: true });
    expect(invokeMock).toHaveBeenLastCalledWith("settings_update_onboarding", {
      input: { wizardCompleted: true },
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

  it("opens a Paper and restores Reading Progress through reader_open_paper", async () => {
    const paper = {
      id: "0193b1a0-0000-7000-8000-000000000001",
      title: "Paper",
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
      pageCount: 5,
      lastOpenedAt: "2026-12-19T00:00:00.000Z",
    };
    const progress = {
      pageIndex: 2,
      pageOffset: 0.25,
      viewMode: "bilingual",
      zoom: 1.25,
      lastOpenedAt: "2026-12-19T00:00:00.000Z",
      updatedAt: "2026-12-19T00:00:00.000Z",
    };
    invokeMock.mockResolvedValue({ paper, progress });
    const result = await tauriBackend.openPaper(paper.id);
    expect(invokeMock).toHaveBeenCalledWith("reader_open_paper", {
      paperId: paper.id,
    });
    expect(result).toEqual({ paper, progress });
  });

  it("persists Reading Progress through reader_save_progress", async () => {
    const request = {
      paperId: "0193b1a0-0000-7000-8000-000000000001",
      pageIndex: 3,
      pageOffset: 0.5,
      viewMode: "translated" as const,
      zoom: 1.5,
      readingFontScale: 1.2,
      readingFlowBlockId: "p3-b2-anchor",
      readingFlowBlockOffset: 0.25,
    };
    const saved = {
      pageIndex: 3,
      pageOffset: 0.5,
      viewMode: "translated",
      zoom: 1.5,
      readingFontScale: 1.2,
      readingFlowBlockId: "p3-b2-anchor",
      readingFlowBlockOffset: 0.25,
      lastOpenedAt: "2026-12-19T00:00:00.000Z",
      updatedAt: "2026-12-19T00:00:00.000Z",
    };
    invokeMock.mockResolvedValue(saved);
    const result = await tauriBackend.saveReadingProgress(request);
    expect(invokeMock).toHaveBeenCalledWith("reader_save_progress", { request });
    expect(result).toEqual(saved);
  });

  it("loads raw PDF bytes from reader_pdf_bytes as a Uint8Array", async () => {
    const bytes = new Uint8Array([0x25, 0x50, 0x44, 0x46, 0x2d]);
    invokeMock.mockResolvedValue(bytes.buffer);
    const result = await tauriBackend.loadPdfBytes(
      "0193b1a0-0000-7000-8000-000000000001",
    );
    expect(invokeMock).toHaveBeenCalledWith("reader_pdf_bytes", {
      paperId: "0193b1a0-0000-7000-8000-000000000001",
    });
    expect(result).toBeInstanceOf(Uint8Array);
    expect(Array.from(result)).toEqual([0x25, 0x50, 0x44, 0x46, 0x2d]);
  });

  it("loads and persists Text Block models and thumbnails through cache commands", async () => {
    invokeMock.mockResolvedValue(null);
    const loaded = await tauriBackend.loadTextModel(
      "0193b1a0-0000-7000-8000-000000000001",
    );
    expect(invokeMock).toHaveBeenLastCalledWith("reader_text_model_load", {
      paperId: "0193b1a0-0000-7000-8000-000000000001",
    });
    expect(loaded).toBeNull();

    const model = {
      schemaVersion: 1 as const,
      pipelineVersion: "text-blocks-v1" as const,
      scannedPages: [],
      pages: [],
    };
    await tauriBackend.saveTextModel(
      "0193b1a0-0000-7000-8000-000000000001",
      model,
    );
    expect(invokeMock).toHaveBeenLastCalledWith("reader_text_model_save", {
      paperId: "0193b1a0-0000-7000-8000-000000000001",
      model,
    });

    const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47]);
    await tauriBackend.saveThumbnail(
      "0193b1a0-0000-7000-8000-000000000001",
      png,
    );
    expect(invokeMock).toHaveBeenLastCalledWith("reader_thumbnail_save", {
      paperId: "0193b1a0-0000-7000-8000-000000000001",
      pngBase64: "iVBORw==",
    });
  });

  it("invokes allowlisted translation commands and wires the event Channel", async () => {
    invokeMock.mockResolvedValue({
      configured: true,
      local: true,
      cloud: false,
      deepseekRisk: false,
      targetLanguage: "zh-CN",
      followsGlobal: true,
      promptVersion: "translation-v1",
    });
    await tauriBackend.translationRoute("paper-1");
    expect(invokeMock).toHaveBeenLastCalledWith("translation_route", {
      paperId: "paper-1",
    });

    invokeMock.mockResolvedValue({
      routeConfigured: true,
      targetLanguage: "zh-CN",
      blocks: [],
    });
    await tauriBackend.translationCachedPage("paper-1", 2);
    expect(invokeMock).toHaveBeenLastCalledWith("translation_cached_page", {
      paperId: "paper-1",
      pageIndex: 2,
    });

    const onEvent = vi.fn();
    const summary = {
      jobId: "0193b1a0-0000-7000-8000-000000000099",
      providerId: "mock",
      providerLabel: "Deterministic Mock",
      model: "mock-fast",
      targetLanguage: "zh-CN",
      scannedPage: false,
      totalBlocks: 0,
      translatedCount: 0,
      cachedCount: 0,
      skippedCount: 0,
      failedCount: 0,
      cancelled: false,
    };
    invokeMock.mockResolvedValue(summary);
    const request = {
      paperId: "paper-1",
      pageIndex: 0,
      priority: "visible" as const,
      blockIds: null,
    };
    const result = await tauriBackend.translatePage(request, onEvent);
    expect(result).toEqual(summary);
    const [command, args] = invokeMock.mock.calls.at(-1)!;
    expect(command).toBe("translation_translate_page");
    expect(args.request).toEqual(request);
    const channel = args.onEvent as {
      onmessage: ((event: unknown) => void) | null;
    };
    expect(channel).toBeInstanceOf(MockChannel);
    expect(channel.onmessage).toBe(onEvent);

    invokeMock.mockResolvedValue(true);
    await tauriBackend.translationCancel("0193b1a0-0000-7000-8000-000000000099");
    expect(invokeMock).toHaveBeenLastCalledWith("translation_cancel", {
      jobId: "0193b1a0-0000-7000-8000-000000000099",
    });
    await tauriBackend.translationPause("0193b1a0-0000-7000-8000-000000000099");
    expect(invokeMock).toHaveBeenLastCalledWith("translation_pause", {
      jobId: "0193b1a0-0000-7000-8000-000000000099",
    });

    const plan = {
      paperId: "paper-1",
      targetLanguage: "zh-CN",
      followsGlobal: true,
      routeConfigured: true,
      local: true,
      cloud: false,
      deepseekRisk: false,
      totalPages: 3,
      scannedPages: [],
      totalBlocks: 8,
      translatableBlocks: 7,
      cachedBlocks: 1,
      pendingBlocks: 6,
      skippedBlocks: 1,
      pendingPages: 2,
      estimatedInputTokens: 1000,
      estimatedOutputTokens: 1200,
      costEstimate: null,
    };
    invokeMock.mockResolvedValue(plan);
    await tauriBackend.translationWholePaperPlan("paper-1");
    expect(invokeMock).toHaveBeenLastCalledWith("translation_whole_paper_plan", {
      paperId: "paper-1",
    });

    const wholeEvent = vi.fn();
    const wholeSummary = {
      jobId: "0193b1a0-0000-7000-8000-000000000098",
      providerId: "mock",
      providerLabel: "Deterministic Mock",
      model: "mock-fast",
      targetLanguage: "zh-CN",
      totalPages: 3,
      translatedCount: 6,
      cachedCount: 1,
      skippedCount: 1,
      failedCount: 0,
      scannedPages: [],
      paused: false,
      cancelled: false,
    };
    invokeMock.mockResolvedValue(wholeSummary);
    const wholeResult = await tauriBackend.translateWholePaper("paper-1", wholeEvent);
    expect(wholeResult).toEqual(wholeSummary);
    const [wholeCommand, wholeArgs] = invokeMock.mock.calls.at(-1)!;
    expect(wholeCommand).toBe("translation_translate_whole_paper");
    expect(wholeArgs.paperId).toBe("paper-1");
    const wholeChannel = wholeArgs.onEvent as {
      onmessage: ((event: unknown) => void) | null;
    };
    expect(wholeChannel).toBeInstanceOf(MockChannel);
    expect(wholeChannel.onmessage).toBe(wholeEvent);

    const selectionRequest = { paperId: "paper-1", text: "Selected text" };
    const selectionResult = {
      translatedText: "选区译文",
      targetLanguage: "zh-CN",
      providerId: "mock",
      providerLabel: "Deterministic Mock",
      model: "mock-fast",
      local: true,
      cloud: false,
      promptVersion: "translation-v1",
    };
    invokeMock.mockResolvedValue(selectionResult);
    const selection = await tauriBackend.translateSelection(selectionRequest);
    expect(selection).toEqual(selectionResult);
    expect(invokeMock).toHaveBeenLastCalledWith(
      "translation_translate_selection",
      { request: selectionRequest },
    );

    invokeMock.mockResolvedValue({
      configured: true,
      providerId: "ollama",
      providerLabel: "Ollama（本地）",
      model: "translategemma:12b",
      local: true,
      cloud: false,
      deepseekRisk: false,
      targetLanguage: "zh-CN",
      followsGlobal: true,
      promptVersion: "translation-v1",
    });
    await tauriBackend.translationSwitchToLocalOllama("paper-1");
    expect(invokeMock).toHaveBeenLastCalledWith(
      "translation_switch_to_local_ollama",
      { paperId: "paper-1" },
    );
  });

  it("invokes annotation commands with camelCase payloads", async () => {
    const paperId = "0193b1a0-0000-7000-8000-000000000001";
    const highlightId = "0193b1a0-0000-7000-8000-000000000101";
    invokeMock.mockResolvedValue({ paperId, highlights: [], canUndo: true, canRedo: false });
    await tauriBackend.annotationsSnapshot(paperId);
    expect(invokeMock).toHaveBeenLastCalledWith("annotations_snapshot", { paperId });

    const createRequest: CreateHighlightRequest = {
      paperId,
      pageIndex: 0,
      textStart: 0,
      textEnd: 5,
      quoteExact: "quote",
      quotePrefix: "pre",
      quoteSuffix: "post",
      rects: [[0.1, 0.2, 0.3, 0.4]],
      colorKey: "yellow" as const,
      translationSnapshot: null,
    };
    await tauriBackend.createHighlight(createRequest);
    expect(invokeMock).toHaveBeenLastCalledWith("highlight_create", {
      request: createRequest,
    });

    const colorRequest = { paperId, highlightId, colorKey: "blue" as const };
    await tauriBackend.updateHighlightColor(colorRequest);
    expect(invokeMock).toHaveBeenLastCalledWith("highlight_update_color", {
      request: colorRequest,
    });

    const noteRequest = { paperId, highlightId, bodyMarkdown: "note" };
    await tauriBackend.setHighlightNote(noteRequest);
    expect(invokeMock).toHaveBeenLastCalledWith("highlight_set_note", {
      request: noteRequest,
    });

    const deleteRequest = { paperId, highlightId };
    await tauriBackend.deleteHighlight(deleteRequest);
    expect(invokeMock).toHaveBeenLastCalledWith("highlight_delete", {
      request: deleteRequest,
    });

    await tauriBackend.annotationsUndo(paperId);
    expect(invokeMock).toHaveBeenLastCalledWith("annotations_undo", { paperId });
    await tauriBackend.annotationsRedo(paperId);
    expect(invokeMock).toHaveBeenLastCalledWith("annotations_redo", { paperId });
  });

  it("invokes allowlisted AI commands and wires the streaming Channel", async () => {
    const paperId = "0193b1a0-0000-7000-8000-000000000001";
    const threadId = "0193b1a0-0000-7000-8000-000000000201";
    invokeMock.mockResolvedValue({ configured: true, providerId: null });
    await tauriBackend.aiRouteInfo(paperId);
    expect(invokeMock).toHaveBeenLastCalledWith("ai_route_info", { paperId });

    const anchor = {
      kind: "selection" as const,
      pageIndex: 0,
      quote: "quote",
      textStart: 0,
      textEnd: 5,
    };
    await tauriBackend.aiAnchorThreads(paperId, anchor);
    expect(invokeMock).toHaveBeenLastCalledWith("ai_anchor_threads", {
      paperId,
      anchor,
    });

    await tauriBackend.aiThreadDetail(threadId);
    expect(invokeMock).toHaveBeenLastCalledWith("ai_thread_detail", {
      threadId,
    });

    const createThreadRequest = {
      paperId,
      anchor,
      providerId: null,
      model: null,
    };
    await tauriBackend.aiCreateThread(createThreadRequest);
    expect(invokeMock).toHaveBeenLastCalledWith("ai_create_thread", {
      request: createThreadRequest,
    });

    const onAskEvent = vi.fn();
    const askRequest = {
      paperId,
      threadId: null,
      anchor,
      question: "请解释",
      providerId: null,
      model: null,
    };
    await tauriBackend.aiAsk(askRequest, onAskEvent);
    const [askCommand, askArgs] = invokeMock.mock.calls.at(-1)!;
    expect(askCommand).toBe("ai_ask");
    expect(askArgs.request).toEqual(askRequest);
    const askChannel = askArgs.onEvent as {
      onmessage: ((event: unknown) => void) | null;
    };
    expect(askChannel).toBeInstanceOf(MockChannel);
    expect(askChannel.onmessage).toBe(onAskEvent);

    const onRegenerateEvent = vi.fn();
    const regenerateRequest = {
      paperId,
      assistantMessageId: "0193b1a0-0000-7000-8000-000000000302",
    };
    await tauriBackend.aiRegenerate(regenerateRequest, onRegenerateEvent);
    const [regenCommand, regenArgs] = invokeMock.mock.calls.at(-1)!;
    expect(regenCommand).toBe("ai_regenerate");
    expect(regenArgs.request).toEqual(regenerateRequest);
    const regenChannel = regenArgs.onEvent as {
      onmessage: ((event: unknown) => void) | null;
    };
    expect(regenChannel).toBeInstanceOf(MockChannel);
    expect(regenChannel.onmessage).toBe(onRegenerateEvent);

    invokeMock.mockResolvedValue(true);
    await tauriBackend.aiCancel("0193b1a0-0000-7000-8000-000000000401");
    expect(invokeMock).toHaveBeenLastCalledWith("ai_cancel", {
      jobId: "0193b1a0-0000-7000-8000-000000000401",
    });

    const setModelRequest = {
      threadId,
      providerId: "openai",
      model: "gpt-strong",
    };
    await tauriBackend.aiSetThreadModel(setModelRequest);
    expect(invokeMock).toHaveBeenLastCalledWith("ai_set_thread_model", {
      request: setModelRequest,
    });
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

    const withTargetLanguage = { ...request, targetLanguage: "en" as const };
    await tauriBackend.updatePaperMetadata(withTargetLanguage);
    expect(invokeMock).toHaveBeenLastCalledWith("library_update_paper_info", {
      request: withTargetLanguage,
    });

    const resetTargetLanguage = { ...request, targetLanguage: null };
    await tauriBackend.updatePaperMetadata(resetTargetLanguage);
    expect(invokeMock).toHaveBeenLastCalledWith("library_update_paper_info", {
      request: resetTargetLanguage,
    });
  });

  it("invokes allowlisted obsidian commands with camelCase DTOs and no Markdown payloads", async () => {
    invokeMock.mockResolvedValue({});
    await tauriBackend.obsidianSettingsGet();
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_settings_get");

    const input = { vaultRoot: "/vault", noteFolder: "3.Resources/Papers" };
    await tauriBackend.obsidianValidateSettings(input);
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_validate_settings", {
      input,
    });

    await tauriBackend.obsidianSettingsUpdate(input);
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_settings_update", {
      input,
    });

    await tauriBackend.obsidianPickVault();
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_pick_vault");

    await tauriBackend.obsidianSyncStatus("paper-1");
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_sync_status", {
      paperId: "paper-1",
    });

    await tauriBackend.obsidianNotifyChange("paper-1");
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_notify_change", {
      paperId: "paper-1",
    });

    await tauriBackend.obsidianFlush("paper-1", true);
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_flush", {
      paperId: "paper-1",
      confirmCreateFolder: true,
    });

    await tauriBackend.obsidianSyncNow("paper-1", true);
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_sync_now", {
      paperId: "paper-1",
      confirmCreateFolder: true,
    });

    await tauriBackend.obsidianRecreateNote("paper-1");
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_recreate_note", {
      paperId: "paper-1",
    });

    const templateOptions = {
      titleLanguage: "en" as const,
      includeTranslationSnapshot: false,
      extraTags: ["paper-reading", "reading"],
    };
    await tauriBackend.obsidianTemplatePreview(templateOptions);
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_template_preview", {
      options: templateOptions,
    });

    await tauriBackend.obsidianTemplateOptionsUpdate({
      templateOptions,
      rerenderExisting: true,
    });
    expect(invokeMock).toHaveBeenLastCalledWith(
      "obsidian_template_options_update",
      {
        input: { templateOptions, rerenderExisting: true },
      },
    );

    await tauriBackend.obsidianConflictResolve("paper-1", "save_conflict_copy");
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_conflict_resolve", {
      paperId: "paper-1",
      resolution: "save_conflict_copy",
    });

    await tauriBackend.obsidianConflictRecheck("paper-1");
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_conflict_recheck", {
      paperId: "paper-1",
    });

    await tauriBackend.obsidianConflictResume("paper-1");
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_conflict_resume", {
      paperId: "paper-1",
    });

    await tauriBackend.obsidianOpenNote("paper-1");
    expect(invokeMock).toHaveBeenLastCalledWith("obsidian_open_note", {
      paperId: "paper-1",
    });
  });

});
