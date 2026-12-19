import type { Backend } from "../lib/backend";
import type {
  ImportOutcome,
  ImportPaperRequest,
  ImportPreparation,
  PaperSummary,
  UpdatePaperMetadataRequest,
} from "../features/library/types";
import type {
  Capabilities,
  DisclosureCopy,
  GeneralSettings,
  PrivacyAcknowledgement,
  ProviderSummary,
  ProvidersSnapshot,
  UpdateGeneralSettingsInput,
} from "../features/settings/types";
import type {
  ReaderOpen,
  ReadingProgress,
  SaveReadingProgressRequest,
} from "../features/reader/types";
import type {
  AnnotationSnapshot,
  CreateHighlightRequest,
  DeleteHighlightRequest,
  Highlight,
  SetHighlightNoteRequest,
  UpdateHighlightColorRequest,
} from "../features/reader/annotations/types";
import type {
  CachedPageTranslations,
  SelectionTranslationResult,
  TranslatePageRequest,
  TranslateSelectionRequest,
  TranslationEvent,
  TranslationRouteInfo,
  TranslationRunSummary,
  WholePaperEvent,
  WholePaperPlan,
  WholePaperSummary,
} from "../features/reader/translation/types";

export function makeReadingProgress(
  overrides: Partial<ReadingProgress> = {},
): ReadingProgress {
  return {
    pageIndex: 0,
    pageOffset: 0,
    viewMode: "bilingual",
    zoom: null,
    lastOpenedAt: "2026-12-19T00:00:00.000Z",
    updatedAt: "2026-12-19T00:00:00.000Z",
    ...overrides,
  };
}

export const cloudCapabilities: Capabilities = {
  local: false,
  cloud: true,
  streaming: true,
  jsonSchema: true,
  jsonObject: true,
  promptCache: true,
  reasoningToggle: true,
  contextWindow: 1_050_000,
  maxOutputTokens: 128_000,
};

export const localCapabilities: Capabilities = {
  local: true,
  cloud: false,
  streaming: true,
  jsonSchema: true,
  jsonObject: true,
  promptCache: true,
  reasoningToggle: true,
  contextWindow: 8_192,
  maxOutputTokens: 4_096,
};

export const disclosureVersion = "2026-12-19.1";

export function makeDisclosure(
  overrides: Partial<DisclosureCopy> = {},
): DisclosureCopy {
  return {
    version: disclosureVersion,
    providerLabel: "OpenAI",
    endpoint: "https://api.openai.com/v1",
    whatIsSent:
      "发送内容：触发翻译时发送当前页面所选 Text Block 的文本；触发 AI 解释时发送所选文本/区块、必要相邻上下文、论文元数据（标题、作者、年份）与页码。默认绝不发送整份 PDF。",
    neverSent: "不会发送：整份 PDF（除非你在 AI 抽屉中显式选择加入整篇上下文）、API Key、本地文件路径或笔记内容。",
    trainingRetention:
      "OpenAI：API 数据默认不用于训练模型；滥用监控日志默认最多保留 30 天。",
    deepseekWarning: null,
    ...overrides,
  };
}

export function makeProvider(
  overrides: Partial<ProviderSummary> = {},
): ProviderSummary {
  const base: ProviderSummary = {
    id: "openai",
    preset: "openai",
    kind: "openai_compatible",
    label: "OpenAI",
    baseUrl: "https://api.openai.com/v1",
    saved: false,
    hasKey: false,
    keyHint: null,
    models: [],
    enabled: true,
    local: false,
    cloud: true,
    deepseekRisk: false,
    riskNotice: null,
    capabilities: cloudCapabilities,
    privacy: {
      requiresDisclosure: true,
      acknowledged: false,
      acknowledgementOutdated: false,
      acknowledgedVersion: null,
      disclosure: makeDisclosure(),
    },
    isPreset: true,
    canDelete: false,
  };
  return {
    ...base,
    ...overrides,
    privacy: { ...base.privacy, ...(overrides.privacy ?? {}) },
    capabilities: { ...base.capabilities, ...(overrides.capabilities ?? {}) },
  };
}

export function makeDefaultProviders(): ProviderSummary[] {
  return [
    makeProvider(),
    makeProvider({
      id: "anthropic",
      preset: "anthropic",
      kind: "anthropic",
      label: "Anthropic",
      baseUrl: "https://api.anthropic.com",
      privacy: {
        requiresDisclosure: true,
        acknowledged: false,
        acknowledgementOutdated: false,
        acknowledgedVersion: null,
        disclosure: makeDisclosure({
          providerLabel: "Anthropic",
          endpoint: "https://api.anthropic.com",
          trainingRetention:
            "Anthropic：未经许可不会用数据训练模型；默认不保留对话内容。",
        }),
      },
    }),
    makeProvider({
      id: "deepseek",
      preset: "deepseek",
      kind: "openai_compatible",
      label: "DeepSeek",
      baseUrl: "https://api.deepseek.com/v1",
      deepseekRisk: true,
      riskNotice:
        "高风险警示：DeepSeek 的数据训练与零留存（ZDR）承诺不明确，且数据存储于中国。",
      privacy: {
        requiresDisclosure: true,
        acknowledged: false,
        acknowledgementOutdated: false,
        acknowledgedVersion: null,
        disclosure: makeDisclosure({
          providerLabel: "DeepSeek",
          endpoint: "https://api.deepseek.com/v1",
          trainingRetention:
            "DeepSeek：API 数据的训练/零留存（ZDR）姿态不清晰，且存储于中国。",
          deepseekWarning:
            "高风险警示：DeepSeek 的数据训练与零留存（ZDR）承诺不明确，且数据存储于中国。",
        }),
      },
    }),
    makeProvider({
      id: "ollama",
      preset: "ollama",
      kind: "ollama",
      label: "Ollama（本地）",
      baseUrl: "http://127.0.0.1:11434",
      saved: false,
      enabled: false,
      local: true,
      cloud: false,
      capabilities: localCapabilities,
      privacy: {
        requiresDisclosure: false,
        acknowledged: true,
        acknowledgementOutdated: false,
        acknowledgedVersion: null,
        disclosure: makeDisclosure({
          providerLabel: "Ollama（本地）",
          endpoint: "http://127.0.0.1:11434",
          trainingRetention: "本地 Ollama 在 127.0.0.1 运行，无需云端隐私披露。",
          deepseekWarning: null,
        }),
      },
      canDelete: false,
    }),
  ];
}

export function makeGeneralSettings(
  overrides: Partial<GeneralSettings> = {},
): GeneralSettings {
  return {
    targetLanguage: "zh-CN",
    explanationLanguage: "zh-CN",
    customInstructions: "",
    autoTranslateCurrentPage: false,
    translationInputPricePerMillion: null,
    translationOutputPricePerMillion: null,
    basePromptVersion: "explanation-v1",
    ...overrides,
  };
}

export function makeLocalTranslationProvider(): ProviderSummary {
  return makeProvider({
    id: "mock",
    preset: null,
    kind: "ollama",
    label: "Deterministic Mock",
    baseUrl: "http://127.0.0.1:0",
    saved: true,
    hasKey: false,
    keyHint: null,
    models: ["mock-fast"],
    enabled: true,
    local: true,
    cloud: false,
    deepseekRisk: false,
    riskNotice: null,
    privacy: {
      requiresDisclosure: false,
      acknowledged: true,
      acknowledgementOutdated: false,
      acknowledgedVersion: null,
      disclosure: makeDisclosure({
        providerLabel: "Deterministic Mock",
        endpoint: "http://127.0.0.1:0",
        trainingRetention: "本地 mock Provider 不联网。",
        deepseekWarning: null,
      }),
    },
    isPreset: false,
    canDelete: true,
  });
}

export function makeTranslationRoute(
  overrides: Partial<TranslationRouteInfo> = {},
): TranslationRouteInfo {
  const provider = makeLocalTranslationProvider();
  return {
    configured: true,
    provider,
    providerId: provider.id,
    providerLabel: provider.label,
    model: "mock-fast",
    local: true,
    cloud: false,
    deepseekRisk: false,
    targetLanguage: "zh-CN",
    followsGlobal: true,
    promptVersion: "translation-v1",
    message: null,
    action: null,
    localOllama: null,
    ...overrides,
  };
}

export function makeWholePaperPlan(
  overrides: Partial<WholePaperPlan> = {},
): WholePaperPlan {
  return {
    paperId: "0193b1a0-0000-7000-8000-000000000001",
    targetLanguage: "zh-CN",
    followsGlobal: true,
    routeConfigured: true,
    providerId: "mock",
    providerLabel: "Deterministic Mock",
    model: "mock-fast",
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
    message: null,
    action: null,
    localOllama: null,
    ...overrides,
  };
}

export function makeWholePaperSummary(
  overrides: Partial<WholePaperSummary> = {},
): WholePaperSummary {
  return {
    jobId: "0193b1a0-0000-7000-8000-000000000098",
    providerId: "mock",
    providerLabel: "Deterministic Mock",
    model: "mock-fast",
    targetLanguage: "zh-CN",
    totalPages: 3,
    translatedCount: 0,
    cachedCount: 0,
    skippedCount: 0,
    failedCount: 0,
    scannedPages: [],
    paused: false,
    cancelled: false,
    ...overrides,
  };
}

export function makeSelectionTranslationResult(
  overrides: Partial<SelectionTranslationResult> = {},
): SelectionTranslationResult {
  return {
    translatedText: "选区即时译文",
    targetLanguage: "zh-CN",
    providerId: "mock",
    providerLabel: "Deterministic Mock",
    model: "mock-fast",
    local: true,
    cloud: false,
    promptVersion: "translation-v1",
    ...overrides,
  };
}

export function makeTranslationSummary(
  overrides: Partial<TranslationRunSummary> = {},
): TranslationRunSummary {
  return {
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
    ...overrides,
  };
}

export function makeSnapshot(
  overrides: Partial<ProvidersSnapshot> = {},
): ProvidersSnapshot {
  return {
    providers: makeDefaultProviders(),
    taskDefaults: { translation: null, explanation: null },
    privacyAcknowledgements: [] as PrivacyAcknowledgement[],
    disclosureVersion,
    ...overrides,
  };
}

export function makeBackend(overrides: Partial<Backend> = {}): Backend {
  const snapshot = makeSnapshot();
  let general = makeGeneralSettings();
  let annotationHighlights: Highlight[] = [];
  let annotationCounter = 100;
  let canUndo = false;
  let canRedo = false;
  const annotationSnapshot = (): AnnotationSnapshot => ({
    paperId: "0193b1a0-0000-7000-8000-000000000001",
    highlights: annotationHighlights,
    canUndo,
    canRedo,
  });
  return {
    listLibrary: async () => ({ papers: [] }),
    pickPdf: async () => null,
    prepareImport: async (_sourcePath: string): Promise<ImportPreparation> => {
      throw { kind: "internal", message: "prepareImport not mocked" };
    },
    importPaper: async (_request: ImportPaperRequest): Promise<ImportOutcome> => {
      throw { kind: "internal", message: "importPaper not mocked" };
    },
    updatePaperMetadata: async (
      _request: UpdatePaperMetadataRequest,
    ): Promise<PaperSummary> => {
      throw { kind: "internal", message: "updatePaperMetadata not mocked" };
    },
    openPaper: async (paperId: string): Promise<ReaderOpen> => ({
      paper: {
        id: paperId,
        title: "Attention Is All You Need",
        authors: ["Vaswani"],
        year: 2017,
        venue: null,
        doi: null,
        arxiv: null,
        targetLanguage: null,
        tags: [],
        createdAt: "2026-12-19T00:00:00.000Z",
        updatedAt: "2026-12-19T00:00:00.000Z",
        importedAt: "2026-12-19T00:00:00.000Z",
        pageCount: 15,
        lastOpenedAt: "2026-12-19T00:00:00.000Z",
      },
      progress: makeReadingProgress(),
    }),
    saveReadingProgress: async (
      request: SaveReadingProgressRequest,
    ): Promise<ReadingProgress> =>
      makeReadingProgress({
        pageIndex: request.pageIndex,
        pageOffset: request.pageOffset,
        viewMode: request.viewMode,
        zoom: request.zoom,
      }),
    loadPdfBytes: async () => new Uint8Array(),
    loadTextModel: async () => null,
    saveTextModel: async () => {},
    saveThumbnail: async () => {},
    providersSnapshot: async () => snapshot,
    providerSaveConfig: async (input) =>
      makeProvider({
        id: input.id ?? "custom-id",
        preset: input.preset ?? null,
        kind: input.kind,
        label: input.label,
        baseUrl: input.baseUrl,
        saved: true,
        enabled: input.kind === "ollama" ? Boolean(input.enabled) : true,
        canDelete: true,
      }),
    providerSaveKey: async (input) =>
      makeProvider({
        id: input.config.id ?? "custom-id",
        preset: input.config.preset ?? null,
        kind: input.config.kind,
        label: input.config.label,
        baseUrl: input.config.baseUrl,
        saved: true,
        hasKey: true,
        keyHint: `…${input.apiKey.slice(-4)}`,
        canDelete: true,
      }),
    providerDeleteKey: async (providerId) =>
      makeProvider({
        id: providerId,
        saved: true,
        hasKey: false,
        keyHint: null,
        canDelete: true,
      }),
    providerDelete: async (input) => ({
      providerId: input.providerId,
      clearedDefaults: [],
      cancelledJobs: [],
      message: "已删除 Provider 与 Keychain 密钥",
    }),
    providerTestConnection: async () => ({
      ok: true,
      models: ["gpt-6-luna"],
      message: "连接成功，发现 1 个模型",
    }),
    providerRefreshModels: async (providerId) =>
      makeProvider({
        id: providerId,
        saved: true,
        models: ["gpt-6-luna", "gpt-6.3-astra"],
      }),
    providerProbeOllama: async () => ({
      status: "not_detected",
      models: [],
    }),
    settingsSetTaskDefault: async (input) => ({
      translation:
        input.task === "translation" ? input.default : snapshot.taskDefaults.translation,
      explanation:
        input.task === "explanation" ? input.default : snapshot.taskDefaults.explanation,
    }),
    settingsAcknowledgeDisclosure: async (providerId) => {
      const providers = snapshot.providers.map((provider) =>
        provider.id === providerId
          ? makeProvider({
              ...provider,
              privacy: {
                ...provider.privacy,
                acknowledged: true,
                acknowledgedVersion: snapshot.disclosureVersion,
              },
            })
          : provider,
      );
      return {
        ...snapshot,
        providers,
        privacyAcknowledgements: [
          ...snapshot.privacyAcknowledgements,
          {
            providerId,
            baseUrl:
              snapshot.providers.find((p) => p.id === providerId)?.baseUrl ?? "",
            disclosureVersion: snapshot.disclosureVersion,
            acknowledgedAt: "2026-12-19T00:00:00.000Z",
          },
        ],
      };
    },
    settingsRevokeDisclosure: async (providerId) => ({
      ...snapshot,
      providers: snapshot.providers.map((provider) =>
        provider.id === providerId
          ? makeProvider({
              ...provider,
              privacy: {
                ...provider.privacy,
                acknowledged: false,
                acknowledgedVersion: null,
              },
            })
          : provider,
      ),
      privacyAcknowledgements: snapshot.privacyAcknowledgements.filter(
        (ack) => ack.providerId !== providerId,
      ),
    }),
    settingsGetGeneral: async () => general,
    settingsUpdateGeneral: async (input: UpdateGeneralSettingsInput) => {
      general = { ...general, ...input };
      return general;
    },
    translationRoute: async () => makeTranslationRoute(),
    translationCachedPage: async (): Promise<CachedPageTranslations> => ({
      routeConfigured: true,
      targetLanguage: "zh-CN",
      blocks: [],
    }),
    translatePage: async (
      _request: TranslatePageRequest,
      onEvent: (event: TranslationEvent) => void,
    ): Promise<TranslationRunSummary> => {
      const started: TranslationEvent = {
        type: "started",
        jobId: "0193b1a0-0000-7000-8000-000000000099",
        providerId: "mock",
        providerLabel: "Deterministic Mock",
        model: "mock-fast",
        local: true,
        cloud: false,
        targetLanguage: "zh-CN",
        promptVersion: "translation-v1",
      };
      onEvent(started);
      const completed: TranslationEvent = {
        type: "completed",
        jobId: started.jobId,
        totalBlocks: 0,
        translatedCount: 0,
        cachedCount: 0,
        skippedCount: 0,
        failedCount: 0,
        cancelled: false,
        scannedPage: false,
      };
      onEvent(completed);
      return makeTranslationSummary({
        jobId: started.jobId,
        providerId: started.providerId,
        providerLabel: started.providerLabel,
        model: started.model,
        targetLanguage: started.targetLanguage,
      });
    },
    translationCancel: async () => true,
    translationPause: async () => true,
    translationWholePaperPlan: async () => makeWholePaperPlan(),
    translateWholePaper: async (
      _paperId: string,
      onEvent: (event: WholePaperEvent) => void,
    ): Promise<WholePaperSummary> => {
      const jobId = "0193b1a0-0000-7000-8000-000000000098";
      onEvent({
        type: "started",
        jobId,
        providerId: "mock",
        providerLabel: "Deterministic Mock",
        model: "mock-fast",
        local: true,
        cloud: false,
        targetLanguage: "zh-CN",
        promptVersion: "translation-v1",
        totalPages: 3,
        totalBlocks: 8,
        pendingBlocks: 6,
      });
      onEvent({
        type: "completed",
        jobId,
        totalPages: 3,
        translatedCount: 0,
        cachedCount: 0,
        skippedCount: 0,
        failedCount: 0,
        scannedPages: [],
        paused: false,
        cancelled: false,
      });
      return makeWholePaperSummary({ jobId });
    },
    translateSelection: async (
      _request: TranslateSelectionRequest,
    ): Promise<SelectionTranslationResult> => makeSelectionTranslationResult(),
    translationSwitchToLocalOllama: async () => makeTranslationRoute(),
    annotationsSnapshot: async () => annotationSnapshot(),
    createHighlight: async (request: CreateHighlightRequest) => {
      const existing = annotationHighlights.find(
        (item) =>
          item.paperId === request.paperId &&
          item.pageIndex === request.pageIndex &&
          item.textStart === request.textStart &&
          item.textEnd === request.textEnd,
      );
      if (!existing) {
        annotationCounter += 1;
        const id = `0193b1a0-0000-7000-8000-${String(annotationCounter).padStart(12, "0")}`;
        annotationHighlights = [
          ...annotationHighlights,
          {
            id,
            paperId: request.paperId,
            pageIndex: request.pageIndex,
            textStart: request.textStart,
            textEnd: request.textEnd,
            quoteExact: request.quoteExact,
            quotePrefix: request.quotePrefix,
            quoteSuffix: request.quoteSuffix,
            rects: request.rects,
            colorKey: request.colorKey,
            translationSnapshot: request.translationSnapshot,
            anchorStatus: "valid",
            note: null,
            createdAt: "2026-12-19T00:00:00.000Z",
            updatedAt: "2026-12-19T00:00:00.000Z",
          },
        ];
        canUndo = true;
        canRedo = false;
      }
      return annotationSnapshot();
    },
    updateHighlightColor: async (request: UpdateHighlightColorRequest) => {
      annotationHighlights = annotationHighlights.map((item) =>
        item.id === request.highlightId
          ? { ...item, colorKey: request.colorKey }
          : item,
      );
      canUndo = true;
      canRedo = false;
      return annotationSnapshot();
    },
    setHighlightNote: async (request: SetHighlightNoteRequest) => {
      annotationHighlights = annotationHighlights.map((item) =>
        item.id === request.highlightId
          ? {
              ...item,
              note: request.bodyMarkdown.trim()
                ? {
                    bodyMarkdown: request.bodyMarkdown,
                    createdAt:
                      item.note?.createdAt ?? "2026-12-19T00:00:01.000Z",
                    updatedAt: "2026-12-19T00:00:02.000Z",
                  }
                : null,
            }
          : item,
      );
      canUndo = true;
      canRedo = false;
      return annotationSnapshot();
    },
    deleteHighlight: async (request: DeleteHighlightRequest) => {
      annotationHighlights = annotationHighlights.filter(
        (item) => item.id !== request.highlightId,
      );
      canUndo = true;
      canRedo = false;
      return annotationSnapshot();
    },
    annotationsUndo: async () => annotationSnapshot(),
    annotationsRedo: async () => annotationSnapshot(),
    ...overrides,
  };
}
