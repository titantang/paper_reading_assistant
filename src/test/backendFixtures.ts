import type { Backend } from "../lib/backend";
import type {
  CommitReplacementRequest,
  DeletePaperOutcome,
  ImportOutcome,
  ImportPaperRequest,
  ImportPreparation,
  PaperSummary,
  ReplacementDraft,
  ReplacementOutcome,
  StageReplacementRequest,
  UpdatePaperMetadataRequest,
} from "../features/library/types";
import type {
  BackupExportResult,
  BackupRestorePreview,
  BackupRestoreResult,
  BackupSummaryCounts,
  CacheDataUsage,
  Capabilities,
  DisclosureCopy,
  GeneralSettings,
  OnboardingState,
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
  AiAnchorInput,
  AiAnchorSnapshot,
  AiAnchorThreads,
  AiAskRequest,
  AiCreateThreadRequest,
  AiEvent,
  AiExcerptView,
  AiMessageView,
  AiPayloadPreview,
  AiPreviewRequest,
  AiRegenerateRequest,
  AiRouteInfo,
  AiRunResult,
  AiSetThreadModelRequest,
  AiThreadDetail,
  AiThreadSummary,
  DeleteAiExcerptRequest,
  EditAiExcerptRequest,
  SaveAiExcerptRequest,
  SaveAiExcerptResult,
  UpdateAiExcerptRequest,
} from "../features/reader/ai/types";
import type {
  ConflictResolution,
  ObsidianGlobalSyncStatus,
  ObsidianNoteStatus,
  ObsidianSettingsInput,
  ObsidianSettingsSnapshot,
  ObsidianTemplateOptions,
  ObsidianTemplateOptionsUpdateInput,
  ObsidianTemplateOptionsUpdateResult,
  ObsidianTemplatePreview,
  ObsidianValidation,
} from "../features/obsidian/types";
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

export function makePaper(overrides: Partial<PaperSummary> = {}): PaperSummary {
  return {
    id: "0193b1a0-0000-7000-8000-000000000001",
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
    lastOpenedAt: null,
    ...overrides,
  };
}

export function makeReadingProgress(
  overrides: Partial<ReadingProgress> = {},
): ReadingProgress {
  return {
    pageIndex: 0,
    pageOffset: 0,
    viewMode: "bilingual",
    zoom: null,
    readingFontScale: null,
    readingFlowBlockId: null,
    readingFlowBlockOffset: null,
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

export function makeOnboardingState(
  overrides: Partial<OnboardingState> = {},
): OnboardingState {
  return {
    wizardCompleted: false,
    ...overrides,
  };
}

export function makeCacheUsage(
  overrides: Partial<CacheDataUsage> = {},
): CacheDataUsage {
  return {
    textCacheBytes: 0,
    textCacheFiles: 0,
    thumbnailCacheBytes: 0,
    thumbnailCacheFiles: 0,
    extractionCacheBytes: 0,
    extractionCacheFiles: 0,
    translationEntryCount: 0,
    translationEstimatedBytes: 0,
    aiThreadCount: 0,
    aiMessageCount: 0,
    aiHistoryEstimatedBytes: 0,
    libraryPdfCount: 0,
    libraryPdfBytes: 0,
    databaseBytes: 0,
    ...overrides,
  };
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

export function makeAiRoute(
  overrides: Partial<AiRouteInfo> = {},
): AiRouteInfo {
  const provider = makeLocalTranslationProvider();
  return {
    configured: true,
    provider,
    providerId: provider.id,
    providerLabel: provider.label,
    model: "mock-explain",
    local: true,
    cloud: false,
    deepseekRisk: false,
    promptVersion: "explanation-v1",
    message: null,
    action: null,
    ...overrides,
  };
}

export function makeAiAnchorSnapshot(
  input: AiAnchorInput,
): AiAnchorSnapshot {
  const page = input.pageIndex ?? 0;
  let anchorKey = "paper";
  if (input.kind === "highlight") {
    anchorKey = `highlight:${input.highlightId ?? ""}`;
  } else if (input.kind === "selection") {
    anchorKey =
      input.textStart != null && input.textEnd != null
        ? `selection:${page}:${input.textStart}:${input.textEnd}`
        : `selection:${page}:quote:mock`;
  } else if (input.kind === "text_block") {
    anchorKey = `text_block:${input.blockId ?? ""}`;
  } else if (input.kind === "page") {
    anchorKey = `page:${page}`;
  }
  return {
    kind: input.kind,
    anchorKey,
    highlightId: input.highlightId ?? null,
    pageIndex: input.pageIndex ?? null,
    blockId: input.blockId ?? null,
    quote: input.quote ?? null,
    textStart: input.textStart ?? null,
    textEnd: input.textEnd ?? null,
    quotePrefix: input.quotePrefix ?? null,
    quoteSuffix: input.quoteSuffix ?? null,
    rects: input.rects ?? null,
  };
}

export function makeAiRouteForThread(
  provider: ProviderSummary,
  model: string,
  overrides: Partial<AiThreadDetail["route"]> = {},
): AiThreadDetail["route"] {
  return {
    configured: true,
    providerId: provider.id,
    providerLabel: provider.label,
    model,
    local: provider.local,
    cloud: provider.cloud,
    deepseekRisk: provider.deepseekRisk,
    promptVersion: "explanation-v1",
    message: null,
    action: null,
    provider,
    ...overrides,
  };
}

export function makeAiMessage(
  overrides: Partial<AiMessageView> = {},
): AiMessageView {
  return {
    id: "0193b1a0-0000-7000-8000-000000000301",
    threadId: "0193b1a0-0000-7000-8000-000000000201",
    sequenceNo: 1,
    role: "user",
    contentMarkdown: "请解释这段内容。",
    status: "complete",
    inReplyToId: null,
    providerId: null,
    modelId: null,
    promptVersion: "explanation-v1",
    contextMetadata: null,
    tokenUsage: null,
    error: null,
    createdAt: "2026-12-19T00:00:00.000Z",
    updatedAt: "2026-12-19T00:00:00.000Z",
    ...overrides,
  };
}

export function makeAiThread(
  overrides: Partial<AiThreadDetail> = {},
): AiThreadDetail {
  const provider = makeLocalTranslationProvider();
  return {
    id: "0193b1a0-0000-7000-8000-000000000201",
    paperId: "0193b1a0-0000-7000-8000-000000000001",
    anchor: makeAiAnchorSnapshot({
      kind: "selection",
      pageIndex: 0,
      quote: "ention is all",
      textStart: 3,
      textEnd: 16,
    }),
    route: makeAiRouteForThread(provider, "mock-explain"),
    providerId: provider.id,
    modelId: "mock-explain",
    messages: [],
    createdAt: "2026-12-19T00:00:00.000Z",
    updatedAt: "2026-12-19T00:00:00.000Z",
    ...overrides,
  };
}

export function makeAiThreadSummary(
  overrides: Partial<AiThreadSummary> = {},
): AiThreadSummary {
  const thread = makeAiThread();
  return {
    id: thread.id,
    paperId: thread.paperId,
    anchor: thread.anchor,
    providerId: thread.providerId,
    modelId: thread.modelId,
    messageCount: thread.messages.length,
    lastQuestionPreview: "请解释这段内容。",
    createdAt: thread.createdAt,
    updatedAt: thread.updatedAt,
    ...overrides,
  };
}

export function makeAiExcerpt(
  overrides: Partial<AiExcerptView> = {},
): AiExcerptView {
  return {
    id: "0193b1a0-0000-7000-8000-000000000501",
    paperId: "0193b1a0-0000-7000-8000-000000000001",
    highlightId: null,
    anchorKind: "selection",
    pageIndex: 0,
    anchor: makeAiAnchorSnapshot({
      kind: "selection",
      pageIndex: 0,
      quote: "ention is all",
      textStart: 3,
      textEnd: 16,
    }),
    questionMarkdown: "请解释这段内容。",
    answerMarkdown: "已保存的回答",
    providerId: "mock",
    modelId: "mock-explain",
    promptVersion: "explanation-v1",
    sourceThreadId: "0193b1a0-0000-7000-8000-000000000201",
    sourceMessageId: "0193b1a0-0000-7000-8000-000000000302",
    sourceQuestionMessageId: "0193b1a0-0000-7000-8000-000000000301",
    createdAt: "2026-12-19T00:00:00.000Z",
    updatedAt: "2026-12-19T00:00:00.000Z",
    ...overrides,
  };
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


export function makeObsidianValidation(
  overrides: Partial<ObsidianValidation> = {},
): ObsidianValidation {
  return {
    status: "valid",
    ok: true,
    message: "Vault 与目标文件夹有效：titan / 3.Resources/Papers",
    icon: "check",
    canonicalVaultRoot:
      "/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan",
    vaultName: "titan",
    folderExists: true,
    sampleNotePath: "3.Resources/Papers/2026 - Chen - Paper Title.md",
    ...overrides,
  };
}

export function makeObsidianTemplateOptions(
  overrides: Partial<ObsidianTemplateOptions> = {},
): ObsidianTemplateOptions {
  return {
    titleLanguage: "zh",
    includeTranslationSnapshot: true,
    extraTags: ["paper-reading"],
    ...overrides,
  };
}

export function makeObsidianGlobalSyncStatus(
  overrides: Partial<ObsidianGlobalSyncStatus> = {},
): ObsidianGlobalSyncStatus {
  return {
    status: "pending",
    linkedNoteCount: 0,
    syncedCount: 0,
    pendingCount: 0,
    errorCount: 0,
    conflictCount: 0,
    pausedDeletedCount: 0,
    lastSyncedAt: null,
    errorMessage: null,
    primaryPaperId: null,
    primaryNoteRelativePath: null,
    canOpenInObsidian: false,
    needsFolderCreation: false,
    ...overrides,
  };
}

export function makeObsidianSettingsSnapshot(
  overrides: Partial<ObsidianSettingsSnapshot> = {},
): ObsidianSettingsSnapshot {
  return {
    vaultRoot:
      "/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan",
    vaultName: "titan",
    noteFolder: "3.Resources/Papers",
    registeredVaults: [
      {
        id: "v-titan",
        name: "titan",
        path: "/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan",
        active: true,
      },
      {
        id: "v-docs",
        name: "Obsidian Vault",
        path: "/Users/titan/Documents/Obsidian Vault",
        active: false,
      },
    ],
    validation: makeObsidianValidation(),
    templateOptions: makeObsidianTemplateOptions(),
    linkedNoteCount: 0,
    globalSync: makeObsidianGlobalSyncStatus(),
    configured: false,
    ...overrides,
  };
}

export function makeObsidianNoteStatus(
  overrides: Partial<ObsidianNoteStatus> = {},
): ObsidianNoteStatus {
  return {
    paperId: "0193b1a0-0000-7000-8000-000000000001",
    status: "synced",
    vaultName: "titan",
    vaultRoot:
      "/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan",
    noteFolder: "3.Resources/Papers",
    noteRelativePath: "3.Resources/Papers/2026 - Chen - Paper Title.md",
    lastSyncedAt: "2026-12-19T10:30:00.000Z",
    errorMessage: null,
    needsFolderCreation: false,
    canOpenInObsidian: true,
    manualMergePaused: false,
    ...overrides,
  };
}

function normalizeFixtureTemplateOptions(
  options: ObsidianTemplateOptions,
): ObsidianTemplateOptions {
  const tags: string[] = ["paper-reading"];
  const seen = new Set<string>(["paper-reading"]);
  for (const raw of options.extraTags) {
    const cleaned = raw.trim().replace(/^#+/, "").trim();
    if (!cleaned) continue;
    const key = cleaned.toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      tags.push(cleaned);
    }
  }
  return { ...options, extraTags: tags };
}

function fixtureTemplatePreview(options: ObsidianTemplateOptions): ObsidianTemplatePreview {
  const normalized = normalizeFixtureTemplateOptions(options);
  const invalid = normalized.extraTags.find(
    (tag) => !/^[\p{L}\p{N}_/-]+$/u.test(tag) || !/\p{L}/u.test(tag),
  );
  if (invalid) {
    throw {
      kind: "validation",
      message: `标签无效：${invalid}`,
      field: "extraTags",
    };
  }
  const english = normalized.titleLanguage === "en";
  const lines = [
    "---",
    'paper_id: "0193b1a0-0000-7000-8000-000000000001"',
    'title: "Sparse Mixture Routing"',
    "tags:",
    ...normalized.extraTags.map((tag) => `  - "${tag}"`),
    "---",
    "",
    "# Sparse Mixture Routing",
    "",
    "%% paper-assistant:start %%",
    english ? "## Highlights" : "## 高亮",
    "",
    english ? "### Page 1" : "### 第 1 页",
    "",
    "> [!quote]",
    "> The sample quote from the paper.",
    ...(normalized.includeTranslationSnapshot
      ? [english ? "> **Translation:** 示例译文快照" : "> **译文：** 示例译文快照"]
      : []),
    "%% paper-assistant:end %%",
  ];
  return { options: normalized, sampleMarkdown: lines.join("\n") };
}

export function makeBackupSummaryCounts(
  overrides: Partial<BackupSummaryCounts> = {},
): BackupSummaryCounts {
  return {
    papers: 0,
    paperFiles: 0,
    readingProgress: 0,
    highlights: 0,
    highlightNotes: 0,
    aiThreads: 0,
    aiMessages: 0,
    aiExcerpts: 0,
    translationEntries: 0,
    paperNotes: 0,
    settings: 0,
    ...overrides,
  };
}

export function makeBackupExportResult(
  overrides: Partial<BackupExportResult> = {},
): BackupExportResult {
  return {
    path: "/tmp/paper-reading-assistant-backup-20261219-000000.zip",
    fileName: "paper-reading-assistant-backup-20261219-000000.zip",
    byteSize: 1024,
    createdAt: "2026-12-19T00:00:00.000Z",
    appVersion: "0.1.0",
    schemaVersion: 1,
    counts: makeBackupSummaryCounts(),
    message: "备份已导出",
    ...overrides,
  };
}

export function makeBackupRestorePreview(
  overrides: Partial<BackupRestorePreview> = {},
): BackupRestorePreview {
  return {
    stagingId: "0193b1a0-0000-7000-8000-00000000a001",
    sourcePath: "/tmp/backup.zip",
    archiveBytes: 2048,
    formatVersion: 1,
    appVersion: "0.1.0",
    schemaVersion: 1,
    createdAt: "2026-12-18T00:00:00.000Z",
    counts: makeBackupSummaryCounts(),
    ...overrides,
  };
}

export function makeBackupRestoreResult(
  overrides: Partial<BackupRestoreResult> = {},
): BackupRestoreResult {
  return {
    stagingId: "0193b1a0-0000-7000-8000-00000000a001",
    appVersion: "0.1.0",
    schemaVersion: 1,
    createdAt: "2026-12-18T00:00:00.000Z",
    restoredAt: "2026-12-19T00:00:00.000Z",
    counts: makeBackupSummaryCounts(),
    message: "已从备份恢复本地文库与设置",
    ...overrides,
  };
}

export function makeBackend(overrides: Partial<Backend> = {}): Backend {
  const snapshot = makeSnapshot();
  let general = makeGeneralSettings();
  let obsidianSettings = makeObsidianSettingsSnapshot();
  let annotationHighlights: Highlight[] = [];
  let annotationCounter = 100;
  let canUndo = false;
  let canRedo = false;
  let aiExcerpts: AiExcerptView[] = [];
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
    stagePdfReplacement: async (
      _request: StageReplacementRequest,
    ): Promise<ReplacementDraft> => {
      throw { kind: "internal", message: "stagePdfReplacement not mocked" };
    },
    loadStagedPdfBytes: async () => new Uint8Array(),
    commitPdfReplacement: async (
      _request: CommitReplacementRequest,
    ): Promise<ReplacementOutcome> => {
      throw { kind: "internal", message: "commitPdfReplacement not mocked" };
    },
    cancelPdfReplacement: async () => true,
    deletePaper: async (paperId: string): Promise<DeletePaperOutcome> => ({
      paperId,
      cancelledJobs: 0,
      cancelledJobIds: [],
      deletedTranslationEntries: 0,
      message: `已删除论文及其本地应用数据；Obsidian 中的 Paper Note 未被删除`,
    }),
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
        readingFontScale: request.readingFontScale,
        readingFlowBlockId: request.readingFlowBlockId,
        readingFlowBlockOffset: request.readingFlowBlockOffset,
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
    settingsGetOnboarding: async () =>
      makeOnboardingState({ wizardCompleted: true }),
    settingsUpdateOnboarding: async (input) =>
      makeOnboardingState({ wizardCompleted: input.wizardCompleted ?? false }),
    cacheUsage: async () => makeCacheUsage(),
    cacheClearExtraction: async () => ({
      removedFiles: 0,
      freedBytes: 0,
      message: "已清理提取/缩略图缓存",
    }),
    cacheClearTranslation: async () => ({
      deletedEntries: 0,
      message: "已清除翻译缓存",
    }),
    cacheClearAiHistory: async () => ({
      deletedThreads: 0,
      deletedMessages: 0,
      cancelledRequests: 0,
      preservedExcerpts: 0,
      message: "已清除 AI 历史",
    }),
    backupPickExportPath: async () => null,
    backupExport: async (destinationPath: string) =>
      makeBackupExportResult({ path: destinationPath }),
    backupRevealInFinder: async () => undefined,
    backupPickRestoreZip: async () => null,
    backupPrepareRestore: async (zipPath: string) =>
      makeBackupRestorePreview({ sourcePath: zipPath }),
    backupApplyRestore: async (stagingId: string) =>
      makeBackupRestoreResult({ stagingId }),
    backupCancelRestore: async () => undefined,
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
    aiRouteInfo: async () => makeAiRoute(),
    aiAnchorThreads: async (paperId, anchor): Promise<AiAnchorThreads> => ({
      paperId,
      anchor: makeAiAnchorSnapshot(anchor),
      threads: [],
      latest: null,
    }),
    aiThreadDetail: async (threadId): Promise<AiThreadDetail> =>
      makeAiThread({ id: threadId }),
    aiCreateThread: async (
      request: AiCreateThreadRequest,
    ): Promise<AiThreadDetail> =>
      makeAiThread({
        anchor: makeAiAnchorSnapshot(request.anchor),
      }),
    aiAsk: async (
      request: AiAskRequest,
      onEvent: (event: AiEvent) => void,
    ): Promise<AiRunResult> => {
      const provider = makeLocalTranslationProvider();
      const threadId =
        request.threadId ??
        "0193b1a0-0000-7000-8000-000000000201";
      const anchor = request.anchor
        ? makeAiAnchorSnapshot(request.anchor)
        : makeAiAnchorSnapshot({ kind: "page", pageIndex: 0 });
      const userMessage = makeAiMessage({
        id: "0193b1a0-0000-7000-8000-000000000301",
        threadId,
        sequenceNo: 1,
        role: "user",
        contentMarkdown: request.question,
      });
      const assistantMessage = makeAiMessage({
        id: "0193b1a0-0000-7000-8000-000000000302",
        threadId,
        sequenceNo: 2,
        role: "assistant",
        contentMarkdown: `[mock answer] ${request.question}`,
        status: "complete",
        inReplyToId: userMessage.id,
        providerId: provider.id,
        modelId: "mock-explain",
        tokenUsage: { inputTokens: 10, outputTokens: 5, estimated: false },
      });
      const metadata = {
        anchorKind: anchor.kind,
        anchorKey: anchor.anchorKey,
        highlightId: anchor.highlightId ?? null,
        pageIndex: anchor.pageIndex ?? null,
        blockId: anchor.blockId ?? null,
        includedBlockIds: [],
        includedBlockCount: 0,
        quoteChars: anchor.quote?.length ?? 0,
        sourceChars: 0,
        historyMessageCount: 0,
        language: "zh-CN",
        paperTitle: "Attention Is All You Need",
        paperAuthors: ["Vaswani"],
        paperYear: 2017,
        estimatedInputTokens: 10,
        promptVersion: "explanation-v1",
        scope: "anchored",
      };
      const preview = {
        systemPrompt: "mock system prompt",
        messages: [{ role: "user", content: request.question }],
        metadata,
        estimatedInputTokens: 10,
      };
      const thread = makeAiThread({
        id: threadId,
        anchor,
        messages: [userMessage],
      });
      onEvent({
        type: "started",
        jobId: "0193b1a0-0000-7000-8000-000000000401",
        thread,
        userMessageId: userMessage.id,
        assistantMessageId: assistantMessage.id,
        preview,
      });
      onEvent({
        type: "delta",
        assistantMessageId: assistantMessage.id,
        delta: assistantMessage.contentMarkdown,
      });
      const finishedThread = {
        ...thread,
        messages: [
          userMessage,
          { ...assistantMessage },
        ],
      };
      onEvent({
        type: "finished",
        thread: finishedThread,
        assistantMessage,
        cancelled: false,
        error: null,
      });
      return {
        thread: finishedThread,
        assistantMessage,
        cancelled: false,
        error: null,
        preview,
      };
    },
    aiRegenerate: async (
      request: AiRegenerateRequest,
      onEvent: (event: AiEvent) => void,
    ): Promise<AiRunResult> => {
      const thread = makeAiThread({ id: "0193b1a0-0000-7000-8000-000000000201" });
      const assistantMessage = makeAiMessage({
        id: "0193b1a0-0000-7000-8000-000000000305",
        threadId: thread.id,
        sequenceNo: 3,
        role: "assistant",
        contentMarkdown: "重新生成的回答",
        status: "complete",
        inReplyToId: request.assistantMessageId,
        providerId: "mock",
        modelId: "mock-explain",
      });
      const finishedThread = { ...thread, messages: [assistantMessage] };
      onEvent({
        type: "finished",
        thread: finishedThread,
        assistantMessage,
        cancelled: false,
        error: null,
      });
      return {
        thread: finishedThread,
        assistantMessage,
        cancelled: false,
        error: null,
        preview: {
          systemPrompt: "mock system prompt",
          messages: [],
          metadata: {
            anchorKind: "selection",
            anchorKey: "selection:0:0:1",
            includedBlockIds: [],
            includedBlockCount: 0,
            quoteChars: 0,
            sourceChars: 0,
            historyMessageCount: 0,
            language: "zh-CN",
            paperTitle: "Attention Is All You Need",
            paperAuthors: ["Vaswani"],
            paperYear: 2017,
            estimatedInputTokens: 0,
            promptVersion: "explanation-v1",
            scope: "anchored",
          },
          estimatedInputTokens: 0,
        },
      };
    },
    aiCancel: async () => true,
    aiSetThreadModel: async (
      request: AiSetThreadModelRequest,
    ): Promise<AiThreadDetail> => {
      const provider = makeLocalTranslationProvider();
      const route = makeAiRouteForThread(
        { ...provider, id: request.providerId, label: request.providerId },
        request.model,
      );
      return makeAiThread({
        id: request.threadId,
        providerId: request.providerId,
        modelId: request.model,
        route,
      });
    },
    aiPreviewContext: async (
      request: AiPreviewRequest,
    ): Promise<AiPayloadPreview> => {
      const anchor = request.anchor
        ? makeAiAnchorSnapshot(request.anchor)
        : request.threadId
          ? makeAiThread({ id: request.threadId }).anchor
          : makeAiAnchorSnapshot({ kind: "page", pageIndex: 0 });
      const contextOptions = request.contextOptions ?? {};
      const scope = contextOptions.includeFullPaper
        ? "whole_paper"
        : contextOptions.includeCurrentPage || anchor.kind === "page"
          ? "current_page"
          : "anchored";
      const includedBlockIds = contextOptions.includeFullPaper
        ? ["p0-b0-0000000000000000", "p1-b0-0000000000000000"]
        : anchor.kind === "page" || contextOptions.includeCurrentPage
          ? ["p0-b0-0000000000000000", "p0-b1-0000000000000001"]
          : ["p0-b1-0000000000000001"];
      return {
        systemPrompt: "mock system prompt with grounding rules",
        messages: [
          {
            role: "user",
            content: `<source_text>mock source</source_text>\nQuestion: ${
              request.question?.trim() || "请解释这段内容。"
            }`,
          },
        ],
        metadata: {
          anchorKind: anchor.kind,
          anchorKey: anchor.anchorKey,
          highlightId: anchor.highlightId ?? null,
          pageIndex: anchor.pageIndex ?? null,
          blockId: anchor.blockId ?? null,
          includedBlockIds,
          includedBlockCount: includedBlockIds.length,
          quoteChars: anchor.quote?.length ?? 0,
          sourceChars: contextOptions.includeFullPaper ? 12000 : 320,
          historyMessageCount: 0,
          language: "zh-CN",
          paperTitle: "Attention Is All You Need",
          paperAuthors: ["Vaswani"],
          paperYear: 2017,
          estimatedInputTokens: contextOptions.includeFullPaper ? 3000 : 120,
          promptVersion: "explanation-v1",
          scope,
          contextOptions,
        },
        estimatedInputTokens: contextOptions.includeFullPaper ? 3000 : 120,
      };
    },
    aiExcerptsList: async (): Promise<AiExcerptView[]> => aiExcerpts,
    aiExcerptSave: async (
      request: SaveAiExcerptRequest,
    ): Promise<SaveAiExcerptResult> => {
      const existing = aiExcerpts.find(
        (item) => item.sourceMessageId === request.assistantMessageId,
      );
      if (existing) return { excerpt: existing, created: false };
      const excerpt = makeAiExcerpt({
        id: `0193b1a0-0000-7000-8000-${String(500 + aiExcerpts.length).padStart(12, "0")}`,
        sourceMessageId: request.assistantMessageId,
        sourceThreadId: "0193b1a0-0000-7000-8000-000000000201",
        sourceQuestionMessageId: "0193b1a0-0000-7000-8000-000000000301",
        pageIndex: request.pageIndex ?? 0,
      });
      aiExcerpts = [...aiExcerpts, excerpt];
      return { excerpt, created: true };
    },
    aiExcerptUpdate: async (
      request: UpdateAiExcerptRequest,
    ): Promise<AiExcerptView> => {
      const index = aiExcerpts.findIndex((item) => item.id === request.excerptId);
      if (index < 0) throw { kind: "not_found", message: "找不到指定的 AI 摘录" };
      const updated = {
        ...aiExcerpts[index],
        sourceMessageId: request.assistantMessageId,
        answerMarkdown: "更新后的回答",
        updatedAt: "2026-12-19T00:05:00.000Z",
      };
      aiExcerpts = aiExcerpts.map((item, i) => (i === index ? updated : item));
      return updated;
    },
    aiExcerptEdit: async (
      request: EditAiExcerptRequest,
    ): Promise<AiExcerptView> => {
      const index = aiExcerpts.findIndex((item) => item.id === request.excerptId);
      if (index < 0) throw { kind: "not_found", message: "找不到指定的 AI 摘录" };
      const updated = {
        ...aiExcerpts[index],
        questionMarkdown:
          request.questionMarkdown ?? aiExcerpts[index].questionMarkdown,
        answerMarkdown:
          request.answerMarkdown ?? aiExcerpts[index].answerMarkdown,
        updatedAt: "2026-12-19T00:06:00.000Z",
      };
      aiExcerpts = aiExcerpts.map((item, i) => (i === index ? updated : item));
      return updated;
    },
    aiExcerptDelete: async (
      request: DeleteAiExcerptRequest,
    ): Promise<boolean> => {
      const before = aiExcerpts.length;
      aiExcerpts = aiExcerpts.filter((item) => item.id !== request.excerptId);
      return aiExcerpts.length < before;
    },
    obsidianSettingsGet: async () => obsidianSettings,
    obsidianValidateSettings: async (input: ObsidianSettingsInput) => {
      if (input.noteFolder.includes("..") || input.noteFolder === ".obsidian") {
        return makeObsidianValidation({
          status: "invalid",
          ok: false,
          message: "目标文件夹路径无效",
          icon: "error",
          sampleNotePath: null,
        });
      }
      return obsidianSettings.validation;
    },
    obsidianSettingsUpdate: async (input: ObsidianSettingsInput) => {
      obsidianSettings = {
        ...obsidianSettings,
        vaultRoot: input.vaultRoot,
        vaultName: input.vaultRoot.split("/").filter(Boolean).pop() ?? "Obsidian",
        noteFolder: input.noteFolder,
        validation: makeObsidianValidation(),
      };
      return obsidianSettings;
    },
    obsidianPickVault: async () => null,
    obsidianSyncStatus: async (paperId: string) =>
      makeObsidianNoteStatus({ paperId }),
    obsidianNotifyChange: async (paperId: string) =>
      makeObsidianNoteStatus({ paperId, status: "synced" }),
    obsidianFlush: async (paperId: string) =>
      makeObsidianNoteStatus({ paperId, status: "synced" }),
    obsidianSyncNow: async (paperId: string) =>
      makeObsidianNoteStatus({ paperId, status: "synced" }),
    obsidianSyncAll: async (confirmCreateFolder = false) => {
      const linked = obsidianSettings.linkedNoteCount;
      const globalSync = makeObsidianGlobalSyncStatus({
        status: linked > 0 ? "synced" : "pending",
        linkedNoteCount: linked,
        syncedCount: linked,
        needsFolderCreation: false,
        primaryPaperId: linked > 0 ? "0193b1a0-0000-7000-8000-000000000001" : null,
        primaryNoteRelativePath:
          linked > 0 ? "3.Resources/Papers/2026 - Chen - Paper Title.md" : null,
        canOpenInObsidian: linked > 0,
        lastSyncedAt: linked > 0 ? "2026-12-19T10:30:00.000Z" : null,
      });
      void confirmCreateFolder;
      obsidianSettings = { ...obsidianSettings, globalSync };
      return globalSync;
    },
    obsidianRecreateNote: async (paperId: string) =>
      makeObsidianNoteStatus({ paperId, status: "synced" }),
    obsidianTemplatePreview: async (options: ObsidianTemplateOptions) =>
      fixtureTemplatePreview(options),
    obsidianTemplateOptionsUpdate: async (
      input: ObsidianTemplateOptionsUpdateInput,
    ): Promise<ObsidianTemplateOptionsUpdateResult> => {
      const templateOptions = normalizeFixtureTemplateOptions(
        input.templateOptions,
      );
      obsidianSettings = {
        ...obsidianSettings,
        templateOptions,
      };
      const affected = obsidianSettings.linkedNoteCount;
      return {
        settings: obsidianSettings,
        affectedNoteCount: affected,
        rerenderRequested: input.rerenderExisting,
        rerenderedCount: input.rerenderExisting ? affected : 0,
        skippedConflictCount: 0,
        skippedDeletedCount: 0,
        failedCount: 0,
        message: input.rerenderExisting
          ? `模板选项已保存：已重渲染 ${affected} 篇`
          : "模板选项已保存，仅对新写入生效；未重渲染已链接笔记",
      };
    },
    obsidianConflictResolve: async (
      paperId: string,
      resolution: ConflictResolution,
    ) => {
      const current = makeObsidianNoteStatus({ paperId });
      if (resolution === "pause_manual") {
        return {
          status: makeObsidianNoteStatus({
            paperId,
            status: "conflict",
            errorMessage:
              "已暂停同步以手动合并。请在 Obsidian 中手动合并，完成后重新检查或恢复同步",
            manualMergePaused: true,
          }),
          resolution,
          conflictCopyPath: null,
          message: "已暂停同步以手动合并",
        };
      }
      if (resolution === "save_conflict_copy") {
        return {
          status: makeObsidianNoteStatus({ paperId, status: "synced" }),
          resolution,
          conflictCopyPath:
            "3.Resources/Papers/2026 - Chen - Paper Title (conflict 2026-12-19 1030).md",
          message:
            "已将应用版本另存为冲突副本：3.Resources/Papers/2026 - Chen - Paper Title (conflict 2026-12-19 1030).md，并恢复同步",
        };
      }
      return {
        status: makeObsidianNoteStatus({ ...current, status: "synced" }),
        resolution,
        conflictCopyPath: null,
        message: "已用应用当前版本覆盖 Obsidian 笔记并更新基线，已恢复同步",
      };
    },
    obsidianConflictRecheck: async (paperId: string) =>
      makeObsidianNoteStatus({
        paperId,
        status: "conflict",
        errorMessage: "重新检查：仍检测到外部修改，已暂停同步",
        manualMergePaused: true,
      }),
    obsidianConflictResume: async (paperId: string) =>
      makeObsidianNoteStatus({ paperId, status: "synced" }),
    obsidianOpenNote: async () => ({
      url: "obsidian://open?vault=titan&file=3.Resources%2FPapers%2F2026%20-%20Chen%20-%20Paper%20Title.md",
      opened: true,
    }),
    ...overrides,
  };
}
