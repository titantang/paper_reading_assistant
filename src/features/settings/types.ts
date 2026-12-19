export type ProviderKind = "openai_compatible" | "anthropic" | "ollama";
export type ProviderPreset = "openai" | "anthropic" | "deepseek" | "ollama";

export interface Capabilities {
  local: boolean;
  cloud: boolean;
  streaming: boolean;
  jsonSchema: boolean;
  jsonObject: boolean;
  promptCache: boolean;
  reasoningToggle: boolean;
  contextWindow: number;
  maxOutputTokens: number;
}

export interface DisclosureCopy {
  version: string;
  providerLabel: string;
  endpoint: string;
  whatIsSent: string;
  neverSent: string;
  trainingRetention: string;
  deepseekWarning?: string | null;
}

export interface ProviderPrivacyStatus {
  requiresDisclosure: boolean;
  acknowledged: boolean;
  acknowledgementOutdated: boolean;
  acknowledgedVersion?: string | null;
  disclosure: DisclosureCopy;
}

export interface ProviderSummary {
  id: string;
  preset?: ProviderPreset | null;
  kind: ProviderKind;
  label: string;
  baseUrl: string;
  saved: boolean;
  hasKey: boolean;
  keyHint?: string | null;
  models: string[];
  enabled: boolean;
  local: boolean;
  cloud: boolean;
  deepseekRisk: boolean;
  riskNotice?: string | null;
  capabilities: Capabilities;
  privacy: ProviderPrivacyStatus;
  isPreset: boolean;
  canDelete: boolean;
}

export interface TaskDefault {
  providerId: string;
  model: string;
}

export interface TaskDefaults {
  translation: TaskDefault | null;
  explanation: TaskDefault | null;
}

export interface PrivacyAcknowledgement {
  providerId: string;
  baseUrl: string;
  disclosureVersion: string;
  acknowledgedAt: string;
}

export interface ProvidersSnapshot {
  providers: ProviderSummary[];
  taskDefaults: TaskDefaults;
  privacyAcknowledgements: PrivacyAcknowledgement[];
  disclosureVersion: string;
}

export interface ProviderConfigInput {
  id?: string | null;
  preset?: ProviderPreset | null;
  kind: ProviderKind;
  label: string;
  baseUrl: string;
  enabled?: boolean | null;
}

export interface ProviderSaveKeyInput {
  config: ProviderConfigInput;
  apiKey: string;
}

export interface ProviderTestInput {
  providerId?: string | null;
  preset?: ProviderPreset | null;
  kind: ProviderKind;
  baseUrl: string;
  apiKey?: string | null;
}

export interface TestConnectionResult {
  ok: boolean;
  models: string[];
  message: string;
}

export interface DeleteProviderResult {
  providerId: string;
  clearedDefaults: string[];
  cancelledJobs: string[];
  message: string;
}

export interface ProviderDeleteInput {
  providerId: string;
  clearDefaults: boolean;
}

export type OllamaStatus = "running" | "not_detected" | "unavailable";

export interface OllamaProbeResult {
  status: OllamaStatus;
  models: string[];
}

export type TaskSlot = "translation" | "explanation";

export interface SetTaskDefaultInput {
  task: TaskSlot;
  default: TaskDefault | null;
}

export interface GeneralSettings {
  targetLanguage: string;
  explanationLanguage: string;
  customInstructions: string;
  autoTranslateCurrentPage: boolean;
  translationInputPricePerMillion?: number | null;
  translationOutputPricePerMillion?: number | null;
  basePromptVersion: string;
}

export interface CacheDataUsage {
  textCacheBytes: number;
  textCacheFiles: number;
  thumbnailCacheBytes: number;
  thumbnailCacheFiles: number;
  extractionCacheBytes: number;
  extractionCacheFiles: number;
  translationEntryCount: number;
  translationEstimatedBytes: number;
  aiThreadCount: number;
  aiMessageCount: number;
  aiHistoryEstimatedBytes: number;
  libraryPdfCount: number;
  libraryPdfBytes: number;
  databaseBytes: number;
}

export interface ExtractionCacheCleanupResult {
  removedFiles: number;
  freedBytes: number;
  message: string;
}

export interface TranslationCacheCleanupResult {
  deletedEntries: number;
  message: string;
}

export interface AiHistoryCleanupResult {
  deletedThreads: number;
  deletedMessages: number;
  cancelledRequests: number;
  preservedExcerpts: number;
  message: string;
}

export interface UpdateGeneralSettingsInput {
  targetLanguage?: string;
  explanationLanguage?: string;
  customInstructions?: string;
  autoTranslateCurrentPage?: boolean;
  translationInputPricePerMillion?: number | null;
  translationOutputPricePerMillion?: number | null;
}

export interface OnboardingState {
  wizardCompleted: boolean;
}

export interface UpdateOnboardingInput {
  wizardCompleted?: boolean;
}

export interface BackupSummaryCounts {
  papers: number;
  paperFiles: number;
  readingProgress: number;
  highlights: number;
  highlightNotes: number;
  aiThreads: number;
  aiMessages: number;
  aiExcerpts: number;
  translationEntries: number;
  paperNotes: number;
  settings: number;
}

export interface BackupProgress {
  stage: string;
  message: string;
  current?: number | null;
  total?: number | null;
}

export interface BackupExportResult {
  path: string;
  fileName: string;
  byteSize: number;
  createdAt: string;
  appVersion: string;
  schemaVersion: number;
  counts: BackupSummaryCounts;
  message: string;
}

export interface BackupRestorePreview {
  stagingId: string;
  sourcePath: string;
  archiveBytes: number;
  formatVersion: number;
  appVersion: string;
  schemaVersion: number;
  createdAt: string;
  counts: BackupSummaryCounts;
}

export interface BackupRestoreResult {
  stagingId: string;
  appVersion: string;
  schemaVersion: number;
  createdAt: string;
  restoredAt: string;
  counts: BackupSummaryCounts;
  message: string;
}
