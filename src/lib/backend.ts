import { Channel, invoke } from "@tauri-apps/api/core";
import type {
  CommitReplacementRequest,
  DeletePaperOutcome,
  ImportOutcome,
  ImportPaperRequest,
  ImportPreparation,
  LibraryState,
  PaperSummary,
  ReplacementDraft,
  ReplacementOutcome,
  StageReplacementRequest,
  UpdatePaperMetadataRequest,
} from "../features/library/types";
import type {
  ReaderOpen,
  ReadingProgress,
  SaveReadingProgressRequest,
} from "../features/reader/types";
import type {
  AnnotationSnapshot,
  CreateHighlightRequest,
  DeleteHighlightRequest,
  SetHighlightNoteRequest,
  UpdateHighlightColorRequest,
} from "../features/reader/annotations/types";
import type {
  AiAnchorInput,
  AiAnchorThreads,
  AiAskRequest,
  AiCreateThreadRequest,
  AiEvent,
  AiExcerptView,
  AiPayloadPreview,
  AiPreviewRequest,
  AiRegenerateRequest,
  AiRouteInfo,
  AiRunResult,
  AiSetThreadModelRequest,
  AiThreadDetail,
  DeleteAiExcerptRequest,
  EditAiExcerptRequest,
  SaveAiExcerptRequest,
  SaveAiExcerptResult,
  UpdateAiExcerptRequest,
} from "../features/reader/ai/types";
import type { DocumentTextModel } from "../features/reader/text/types";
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
import type {
  ConflictResolution,
  ObsidianConflictResolutionResult,
  ObsidianGlobalSyncStatus,
  ObsidianNoteStatus,
  ObsidianOpenResult,
  ObsidianSettingsInput,
  ObsidianSettingsSnapshot,
  ObsidianTemplateOptions,
  ObsidianTemplateOptionsUpdateInput,
  ObsidianTemplateOptionsUpdateResult,
  ObsidianTemplatePreview,
  ObsidianValidation,
} from "../features/obsidian/types";
import type {
  AiHistoryCleanupResult,
  BackupExportResult,
  BackupProgress,
  BackupRestorePreview,
  BackupRestoreResult,
  CacheDataUsage,
  DeleteProviderResult,
  ExtractionCacheCleanupResult,
  GeneralSettings,
  OnboardingState,
  TranslationCacheCleanupResult,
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
  UpdateOnboardingInput,
} from "../features/settings/types";

/**
 * Typed seam for Rust-owned commands. The webview only calls allowlisted
 * commands and never touches SQLite, the filesystem, network, or secrets.
 */
export interface Backend {
  listLibrary(): Promise<LibraryState>;
  pickPdf(): Promise<string | null>;
  prepareImport(sourcePath: string): Promise<ImportPreparation>;
  importPaper(request: ImportPaperRequest): Promise<ImportOutcome>;
  updatePaperMetadata(request: UpdatePaperMetadataRequest): Promise<PaperSummary>;
  stagePdfReplacement(request: StageReplacementRequest): Promise<ReplacementDraft>;
  loadStagedPdfBytes(token: string): Promise<Uint8Array>;
  commitPdfReplacement(
    request: CommitReplacementRequest,
  ): Promise<ReplacementOutcome>;
  cancelPdfReplacement(token: string): Promise<boolean>;
  deletePaper(paperId: string): Promise<DeletePaperOutcome>;
  openPaper(paperId: string): Promise<ReaderOpen>;
  saveReadingProgress(
    request: SaveReadingProgressRequest,
  ): Promise<ReadingProgress>;
  loadPdfBytes(paperId: string): Promise<Uint8Array>;
  loadTextModel(paperId: string): Promise<DocumentTextModel | null>;
  saveTextModel(paperId: string, model: DocumentTextModel): Promise<void>;
  saveThumbnail(paperId: string, pngBytes: Uint8Array): Promise<void>;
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
  settingsGetGeneral(): Promise<GeneralSettings>;
  settingsUpdateGeneral(
    input: UpdateGeneralSettingsInput,
  ): Promise<GeneralSettings>;
  settingsGetOnboarding(): Promise<OnboardingState>;
  settingsUpdateOnboarding(
    input: UpdateOnboardingInput,
  ): Promise<OnboardingState>;
  cacheUsage(): Promise<CacheDataUsage>;
  cacheClearExtraction(): Promise<ExtractionCacheCleanupResult>;
  cacheClearTranslation(): Promise<TranslationCacheCleanupResult>;
  cacheClearAiHistory(): Promise<AiHistoryCleanupResult>;
  backupPickExportPath(): Promise<string | null>;
  backupExport(
    destinationPath: string,
    onProgress: (progress: BackupProgress) => void,
  ): Promise<BackupExportResult>;
  backupRevealInFinder(path: string): Promise<void>;
  backupPickRestoreZip(): Promise<string | null>;
  backupPrepareRestore(zipPath: string): Promise<BackupRestorePreview>;
  backupApplyRestore(
    stagingId: string,
    confirmed: boolean,
  ): Promise<BackupRestoreResult>;
  backupCancelRestore(stagingId: string): Promise<void>;
  translationRoute(paperId: string): Promise<TranslationRouteInfo>;
  translationCachedPage(
    paperId: string,
    pageIndex: number,
  ): Promise<CachedPageTranslations>;
  translatePage(
    request: TranslatePageRequest,
    onEvent: (event: TranslationEvent) => void,
  ): Promise<TranslationRunSummary>;
  translationCancel(jobId: string): Promise<boolean>;
  translationPause(jobId: string): Promise<boolean>;
  translationWholePaperPlan(paperId: string): Promise<WholePaperPlan>;
  translateWholePaper(
    paperId: string,
    onEvent: (event: WholePaperEvent) => void,
  ): Promise<WholePaperSummary>;
  translateSelection(
    request: TranslateSelectionRequest,
  ): Promise<SelectionTranslationResult>;
  translationSwitchToLocalOllama(
    paperId: string,
  ): Promise<TranslationRouteInfo>;
  annotationsSnapshot(paperId: string): Promise<AnnotationSnapshot>;
  createHighlight(request: CreateHighlightRequest): Promise<AnnotationSnapshot>;
  updateHighlightColor(
    request: UpdateHighlightColorRequest,
  ): Promise<AnnotationSnapshot>;
  setHighlightNote(
    request: SetHighlightNoteRequest,
  ): Promise<AnnotationSnapshot>;
  deleteHighlight(
    request: DeleteHighlightRequest,
  ): Promise<AnnotationSnapshot>;
  annotationsUndo(paperId: string): Promise<AnnotationSnapshot>;
  annotationsRedo(paperId: string): Promise<AnnotationSnapshot>;
  aiRouteInfo(paperId: string): Promise<AiRouteInfo>;
  aiAnchorThreads(
    paperId: string,
    anchor: AiAnchorInput,
  ): Promise<AiAnchorThreads>;
  aiThreadDetail(threadId: string): Promise<AiThreadDetail>;
  aiCreateThread(request: AiCreateThreadRequest): Promise<AiThreadDetail>;
  aiAsk(
    request: AiAskRequest,
    onEvent: (event: AiEvent) => void,
  ): Promise<AiRunResult>;
  aiRegenerate(
    request: AiRegenerateRequest,
    onEvent: (event: AiEvent) => void,
  ): Promise<AiRunResult>;
  aiCancel(jobId: string): Promise<boolean>;
  aiSetThreadModel(request: AiSetThreadModelRequest): Promise<AiThreadDetail>;
  aiPreviewContext(request: AiPreviewRequest): Promise<AiPayloadPreview>;
  aiExcerptsList(paperId: string): Promise<AiExcerptView[]>;
  aiExcerptSave(request: SaveAiExcerptRequest): Promise<SaveAiExcerptResult>;
  aiExcerptUpdate(request: UpdateAiExcerptRequest): Promise<AiExcerptView>;
  aiExcerptEdit(request: EditAiExcerptRequest): Promise<AiExcerptView>;
  aiExcerptDelete(request: DeleteAiExcerptRequest): Promise<boolean>;
  obsidianSettingsGet(): Promise<ObsidianSettingsSnapshot>;
  obsidianValidateSettings(
    input: ObsidianSettingsInput,
  ): Promise<ObsidianValidation>;
  obsidianSettingsUpdate(
    input: ObsidianSettingsInput,
  ): Promise<ObsidianSettingsSnapshot>;
  obsidianPickVault(): Promise<string | null>;
  obsidianSyncStatus(paperId: string): Promise<ObsidianNoteStatus>;
  obsidianNotifyChange(paperId: string): Promise<ObsidianNoteStatus>;
  obsidianFlush(
    paperId: string,
    confirmCreateFolder?: boolean,
  ): Promise<ObsidianNoteStatus>;
  obsidianSyncNow(
    paperId: string,
    confirmCreateFolder?: boolean,
  ): Promise<ObsidianNoteStatus>;
  obsidianSyncAll(
    confirmCreateFolder?: boolean,
  ): Promise<ObsidianGlobalSyncStatus>;
  obsidianRecreateNote(paperId: string): Promise<ObsidianNoteStatus>;
  obsidianTemplatePreview(
    options: ObsidianTemplateOptions,
  ): Promise<ObsidianTemplatePreview>;
  obsidianTemplateOptionsUpdate(
    input: ObsidianTemplateOptionsUpdateInput,
  ): Promise<ObsidianTemplateOptionsUpdateResult>;
  obsidianConflictResolve(
    paperId: string,
    resolution: ConflictResolution,
  ): Promise<ObsidianConflictResolutionResult>;
  obsidianConflictRecheck(paperId: string): Promise<ObsidianNoteStatus>;
  obsidianConflictResume(paperId: string): Promise<ObsidianNoteStatus>;
  obsidianOpenNote(paperId: string): Promise<ObsidianOpenResult>;
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunkSize = 0x8000;
  for (let index = 0; index < bytes.length; index += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(index, index + chunkSize));
  }
  return btoa(binary);
}

export const tauriBackend: Backend = {
  listLibrary: () => invoke<LibraryState>("library_list"),
  pickPdf: () => invoke<string | null>("library_pick_pdf"),
  prepareImport: (sourcePath) =>
    invoke<ImportPreparation>("library_prepare_import", { sourcePath }),
  importPaper: (request) => invoke<ImportOutcome>("import_paper", { request }),
  updatePaperMetadata: (request) =>
    "targetLanguage" in request
      ? invoke<PaperSummary>("library_update_paper_info", { request })
      : invoke<PaperSummary>("library_update_metadata", { request }),
  stagePdfReplacement: (request) =>
    invoke<ReplacementDraft>("library_stage_pdf_replacement", { request }),
  loadStagedPdfBytes: async (token) => {
    const raw = await invoke<ArrayBuffer | Uint8Array>(
      "library_staged_pdf_bytes",
      { token },
    );
    return raw instanceof Uint8Array ? raw : new Uint8Array(raw);
  },
  commitPdfReplacement: (request) =>
    invoke<ReplacementOutcome>("library_commit_pdf_replacement", { request }),
  cancelPdfReplacement: (token) =>
    invoke<boolean>("library_cancel_pdf_replacement", { token }),
  deletePaper: (paperId) =>
    invoke<DeletePaperOutcome>("library_delete_paper", { paperId }),
  openPaper: (paperId) => invoke<ReaderOpen>("reader_open_paper", { paperId }),
  saveReadingProgress: (request) =>
    invoke<ReadingProgress>("reader_save_progress", { request }),
  loadPdfBytes: async (paperId) => {
    // Rust returns PDF bytes as a raw `tauri::ipc::Response`, which arrives as
    // an ArrayBuffer over IPC; no asset protocol or filesystem access is used.
    const raw = await invoke<ArrayBuffer | Uint8Array>("reader_pdf_bytes", {
      paperId,
    });
    return raw instanceof Uint8Array ? raw : new Uint8Array(raw);
  },
  loadTextModel: (paperId) =>
    invoke<DocumentTextModel | null>("reader_text_model_load", { paperId }),
  saveTextModel: (paperId, model) =>
    invoke<void>("reader_text_model_save", { paperId, model }),
  saveThumbnail: (paperId, pngBytes) =>
    invoke<void>("reader_thumbnail_save", {
      paperId,
      pngBase64: bytesToBase64(pngBytes),
    }),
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
  settingsGetGeneral: () => invoke<GeneralSettings>("settings_get_general"),
  settingsUpdateGeneral: (input) =>
    invoke<GeneralSettings>("settings_update_general", { input }),
  settingsGetOnboarding: () =>
    invoke<OnboardingState>("settings_get_onboarding"),
  settingsUpdateOnboarding: (input) =>
    invoke<OnboardingState>("settings_update_onboarding", { input }),
  cacheUsage: () => invoke<CacheDataUsage>("cache_usage"),
  cacheClearExtraction: () =>
    invoke<ExtractionCacheCleanupResult>("cache_clear_extraction"),
  cacheClearTranslation: () =>
    invoke<TranslationCacheCleanupResult>("cache_clear_translation"),
  cacheClearAiHistory: () =>
    invoke<AiHistoryCleanupResult>("cache_clear_ai_history"),
  backupPickExportPath: () =>
    invoke<string | null>("backup_pick_export_path"),
  backupExport: (destinationPath, onProgress) => {
    const channel = new Channel<BackupProgress>();
    channel.onmessage = onProgress;
    return invoke<BackupExportResult>("backup_export", {
      destinationPath,
      onProgress: channel,
    });
  },
  backupRevealInFinder: (path) =>
    invoke<void>("backup_reveal_in_finder", { path }),
  backupPickRestoreZip: () =>
    invoke<string | null>("backup_pick_restore_zip"),
  backupPrepareRestore: (zipPath) =>
    invoke<BackupRestorePreview>("backup_prepare_restore", { zipPath }),
  backupApplyRestore: (stagingId, confirmed) =>
    invoke<BackupRestoreResult>("backup_apply_restore", {
      stagingId,
      confirmed,
    }),
  backupCancelRestore: (stagingId) =>
    invoke<void>("backup_cancel_restore", { stagingId }),
  translationRoute: (paperId) =>
    invoke<TranslationRouteInfo>("translation_route", { paperId }),
  translationCachedPage: (paperId, pageIndex) =>
    invoke<CachedPageTranslations>("translation_cached_page", {
      paperId,
      pageIndex,
    }),
  translatePage: (request, onEvent) => {
    const channel = new Channel<TranslationEvent>();
    channel.onmessage = onEvent;
    return invoke<TranslationRunSummary>("translation_translate_page", {
      request,
      onEvent: channel,
    });
  },
  translationCancel: (jobId) =>
    invoke<boolean>("translation_cancel", { jobId }),
  translationPause: (jobId) =>
    invoke<boolean>("translation_pause", { jobId }),
  translationWholePaperPlan: (paperId) =>
    invoke<WholePaperPlan>("translation_whole_paper_plan", { paperId }),
  translateWholePaper: (paperId, onEvent) => {
    const channel = new Channel<WholePaperEvent>();
    channel.onmessage = onEvent;
    return invoke<WholePaperSummary>("translation_translate_whole_paper", {
      paperId,
      onEvent: channel,
    });
  },
  translateSelection: (request) =>
    invoke<SelectionTranslationResult>("translation_translate_selection", {
      request,
    }),
  translationSwitchToLocalOllama: (paperId) =>
    invoke<TranslationRouteInfo>("translation_switch_to_local_ollama", {
      paperId,
    }),
  annotationsSnapshot: (paperId) =>
    invoke<AnnotationSnapshot>("annotations_snapshot", { paperId }),
  createHighlight: (request) =>
    invoke<AnnotationSnapshot>("highlight_create", { request }),
  updateHighlightColor: (request) =>
    invoke<AnnotationSnapshot>("highlight_update_color", { request }),
  setHighlightNote: (request) =>
    invoke<AnnotationSnapshot>("highlight_set_note", { request }),
  deleteHighlight: (request) =>
    invoke<AnnotationSnapshot>("highlight_delete", { request }),
  annotationsUndo: (paperId) =>
    invoke<AnnotationSnapshot>("annotations_undo", { paperId }),
  annotationsRedo: (paperId) =>
    invoke<AnnotationSnapshot>("annotations_redo", { paperId }),
  aiRouteInfo: (paperId) => invoke<AiRouteInfo>("ai_route_info", { paperId }),
  aiAnchorThreads: (paperId, anchor) =>
    invoke<AiAnchorThreads>("ai_anchor_threads", { paperId, anchor }),
  aiThreadDetail: (threadId) =>
    invoke<AiThreadDetail>("ai_thread_detail", { threadId }),
  aiCreateThread: (request) =>
    invoke<AiThreadDetail>("ai_create_thread", { request }),
  aiAsk: (request, onEvent) => {
    const channel = new Channel<AiEvent>();
    channel.onmessage = onEvent;
    return invoke<AiRunResult>("ai_ask", { request, onEvent: channel });
  },
  aiRegenerate: (request, onEvent) => {
    const channel = new Channel<AiEvent>();
    channel.onmessage = onEvent;
    return invoke<AiRunResult>("ai_regenerate", {
      request,
      onEvent: channel,
    });
  },
  aiCancel: (jobId) => invoke<boolean>("ai_cancel", { jobId }),
  aiSetThreadModel: (request) =>
    invoke<AiThreadDetail>("ai_set_thread_model", { request }),
  aiPreviewContext: (request) =>
    invoke<AiPayloadPreview>("ai_preview_context", { request }),
  aiExcerptsList: (paperId) =>
    invoke<AiExcerptView[]>("ai_excerpts_list", { paperId }),
  aiExcerptSave: (request) =>
    invoke<SaveAiExcerptResult>("ai_excerpt_save", { request }),
  aiExcerptUpdate: (request) =>
    invoke<AiExcerptView>("ai_excerpt_update", { request }),
  aiExcerptEdit: (request) =>
    invoke<AiExcerptView>("ai_excerpt_edit", { request }),
  aiExcerptDelete: (request) =>
    invoke<boolean>("ai_excerpt_delete", { request }),
  obsidianSettingsGet: () =>
    invoke<ObsidianSettingsSnapshot>("obsidian_settings_get"),
  obsidianValidateSettings: (input) =>
    invoke<ObsidianValidation>("obsidian_validate_settings", { input }),
  obsidianSettingsUpdate: (input) =>
    invoke<ObsidianSettingsSnapshot>("obsidian_settings_update", { input }),
  obsidianPickVault: () => invoke<string | null>("obsidian_pick_vault"),
  obsidianSyncStatus: (paperId) =>
    invoke<ObsidianNoteStatus>("obsidian_sync_status", { paperId }),
  obsidianNotifyChange: (paperId) =>
    invoke<ObsidianNoteStatus>("obsidian_notify_change", { paperId }),
  obsidianFlush: (paperId, confirmCreateFolder = false) =>
    invoke<ObsidianNoteStatus>("obsidian_flush", {
      paperId,
      confirmCreateFolder,
    }),
  obsidianSyncNow: (paperId, confirmCreateFolder = false) =>
    invoke<ObsidianNoteStatus>("obsidian_sync_now", {
      paperId,
      confirmCreateFolder,
    }),
  obsidianSyncAll: (confirmCreateFolder = false) =>
    invoke<ObsidianGlobalSyncStatus>("obsidian_sync_all", {
      confirmCreateFolder,
    }),
  obsidianRecreateNote: (paperId) =>
    invoke<ObsidianNoteStatus>("obsidian_recreate_note", { paperId }),
  obsidianTemplatePreview: (options) =>
    invoke<ObsidianTemplatePreview>("obsidian_template_preview", { options }),
  obsidianTemplateOptionsUpdate: (input) =>
    invoke<ObsidianTemplateOptionsUpdateResult>(
      "obsidian_template_options_update",
      { input },
    ),
  obsidianConflictResolve: (paperId, resolution) =>
    invoke<ObsidianConflictResolutionResult>("obsidian_conflict_resolve", {
      paperId,
      resolution,
    }),
  obsidianConflictRecheck: (paperId) =>
    invoke<ObsidianNoteStatus>("obsidian_conflict_recheck", { paperId }),
  obsidianConflictResume: (paperId) =>
    invoke<ObsidianNoteStatus>("obsidian_conflict_resume", { paperId }),
  obsidianOpenNote: (paperId) =>
    invoke<ObsidianOpenResult>("obsidian_open_note", { paperId }),
};
