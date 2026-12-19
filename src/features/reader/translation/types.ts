import type { AppErrorEnvelope } from "../../../lib/errors";
import type { ProviderSummary } from "../../settings/types";

export type TranslationPriority = "visible" | "prefetch";

export type TranslationBlockStatus =
  | "queued"
  | "loading"
  | "translated"
  | "error"
  | "skipped";

export interface LocalOllamaTarget {
  providerId: string;
  providerLabel: string;
  model: string;
}

export interface TranslationRouteInfo {
  configured: boolean;
  provider?: ProviderSummary | null;
  providerId?: string | null;
  providerLabel?: string | null;
  model?: string | null;
  local: boolean;
  cloud: boolean;
  deepseekRisk: boolean;
  targetLanguage: string;
  followsGlobal: boolean;
  promptVersion: string;
  message?: string | null;
  action?: string | null;
  localOllama?: LocalOllamaTarget | null;
}

export interface TranslatePageRequest {
  paperId: string;
  pageIndex: number;
  priority: TranslationPriority;
  blockIds?: string[] | null;
}

export interface TranslationStartedEvent {
  type: "started";
  jobId: string;
  providerId: string;
  providerLabel: string;
  model: string;
  local: boolean;
  cloud: boolean;
  targetLanguage: string;
  promptVersion: string;
}

export interface TranslationBlockEvent {
  type: "block";
  blockId: string;
  pageIndex: number;
  status: TranslationBlockStatus;
  translatedText?: string | null;
  skipReason?: string | null;
  error?: AppErrorEnvelope | null;
  cached?: boolean | null;
}

export interface TranslationCompletedEvent {
  type: "completed";
  jobId: string;
  totalBlocks: number;
  translatedCount: number;
  cachedCount: number;
  skippedCount: number;
  failedCount: number;
  cancelled: boolean;
  scannedPage: boolean;
}

export type TranslationEvent =
  | TranslationStartedEvent
  | TranslationBlockEvent
  | TranslationCompletedEvent;

export interface TranslationRunSummary {
  jobId: string;
  providerId: string;
  providerLabel: string;
  model: string;
  targetLanguage: string;
  scannedPage: boolean;
  totalBlocks: number;
  translatedCount: number;
  cachedCount: number;
  skippedCount: number;
  failedCount: number;
  cancelled: boolean;
}

export interface CachedBlockTranslation {
  blockId: string;
  translatedText: string;
}

export interface CachedPageTranslations {
  routeConfigured: boolean;
  targetLanguage: string;
  blocks: CachedBlockTranslation[];
}

export interface BlockTranslationState {
  status: TranslationBlockStatus;
  translatedText?: string | null;
  skipReason?: string | null;
  error?: AppErrorEnvelope | null;
  cached?: boolean;
  expanded?: boolean;
}

export type TranslationStateMap = Record<string, BlockTranslationState>;

export interface PageTranslationSummary {
  total: number;
  translated: number;
  skipped: number;
  failed: number;
  pending: number;
}

export interface CostEstimate {
  inputTokens: number;
  outputTokens: number;
  inputPricePerMillion: number;
  outputPricePerMillion: number;
  estimatedCost: number;
  currency: string;
}

export interface WholePaperPlan {
  paperId: string;
  targetLanguage: string;
  followsGlobal: boolean;
  routeConfigured: boolean;
  providerId?: string | null;
  providerLabel?: string | null;
  model?: string | null;
  local: boolean;
  cloud: boolean;
  deepseekRisk: boolean;
  totalPages: number;
  scannedPages: number[];
  totalBlocks: number;
  translatableBlocks: number;
  cachedBlocks: number;
  pendingBlocks: number;
  skippedBlocks: number;
  pendingPages: number;
  estimatedInputTokens: number;
  estimatedOutputTokens: number;
  costEstimate?: CostEstimate | null;
  message?: string | null;
  action?: string | null;
  localOllama?: LocalOllamaTarget | null;
}

export interface WholePaperStartedEvent {
  type: "started";
  jobId: string;
  providerId: string;
  providerLabel: string;
  model: string;
  local: boolean;
  cloud: boolean;
  targetLanguage: string;
  promptVersion: string;
  totalPages: number;
  totalBlocks: number;
  pendingBlocks: number;
}

export interface WholePaperPageStartedEvent {
  type: "pageStarted";
  jobId: string;
  pageIndex: number;
}

export interface WholePaperBlockEvent {
  type: "block";
  blockId: string;
  pageIndex: number;
  status: TranslationBlockStatus;
  translatedText?: string | null;
  skipReason?: string | null;
  error?: AppErrorEnvelope | null;
  cached?: boolean | null;
}

export interface WholePaperPageCompletedEvent {
  type: "pageCompleted";
  pageIndex: number;
  totalBlocks: number;
  translatedCount: number;
  cachedCount: number;
  skippedCount: number;
  failedCount: number;
  scannedPage: boolean;
  cancelled: boolean;
}

export interface WholePaperCompletedEvent {
  type: "completed";
  jobId: string;
  totalPages: number;
  translatedCount: number;
  cachedCount: number;
  skippedCount: number;
  failedCount: number;
  scannedPages: number[];
  paused: boolean;
  cancelled: boolean;
}

export type WholePaperEvent =
  | WholePaperStartedEvent
  | WholePaperPageStartedEvent
  | WholePaperBlockEvent
  | WholePaperPageCompletedEvent
  | WholePaperCompletedEvent;

export interface WholePaperSummary {
  jobId: string;
  providerId: string;
  providerLabel: string;
  model: string;
  targetLanguage: string;
  totalPages: number;
  translatedCount: number;
  cachedCount: number;
  skippedCount: number;
  failedCount: number;
  scannedPages: number[];
  paused: boolean;
  cancelled: boolean;
}

export interface TranslateSelectionRequest {
  paperId: string;
  text: string;
}

export interface SelectionTranslationResult {
  translatedText: string;
  targetLanguage: string;
  providerId: string;
  providerLabel: string;
  model: string;
  local: boolean;
  cloud: boolean;
  promptVersion: string;
}
