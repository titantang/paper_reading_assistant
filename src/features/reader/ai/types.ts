import type { AppErrorEnvelope } from "../../../lib/errors";
import type { ProviderSummary } from "../../settings/types";

export type AiAnchorKind =
  | "highlight"
  | "selection"
  | "text_block"
  | "page"
  | "paper";

export interface AiAnchorInput {
  kind: AiAnchorKind;
  highlightId?: string | null;
  pageIndex?: number | null;
  blockId?: string | null;
  quote?: string | null;
  textStart?: number | null;
  textEnd?: number | null;
  quotePrefix?: string | null;
  quoteSuffix?: string | null;
  rects?: Array<[number, number, number, number]> | null;
}

export interface AiAnchorSnapshot {
  kind: AiAnchorKind;
  anchorKey: string;
  highlightId?: string | null;
  pageIndex?: number | null;
  blockId?: string | null;
  quote?: string | null;
  textStart?: number | null;
  textEnd?: number | null;
  quotePrefix?: string | null;
  quoteSuffix?: string | null;
  rects?: Array<[number, number, number, number]> | null;
}

export interface AiContextOptions {
  includeAdjacentBlocks?: boolean;
  includeCurrentPage?: boolean;
  includeFullPaper?: boolean;
}

export interface AiContextMetadata {
  anchorKind: AiAnchorKind;
  anchorKey: string;
  highlightId?: string | null;
  pageIndex?: number | null;
  blockId?: string | null;
  includedBlockIds: string[];
  includedBlockCount: number;
  quoteChars: number;
  sourceChars: number;
  historyMessageCount: number;
  language: string;
  paperTitle: string;
  paperAuthors: string[];
  paperYear: number | null;
  estimatedInputTokens: number;
  promptVersion: string;
  scope: string;
  contextOptions?: AiContextOptions;
}

export interface AiPreviewMessage {
  role: string;
  content: string;
}

export interface AiPayloadPreview {
  systemPrompt: string;
  messages: AiPreviewMessage[];
  metadata: AiContextMetadata;
  estimatedInputTokens: number;
}

export interface AiTokenUsage {
  inputTokens: number | null;
  outputTokens: number | null;
  estimated: boolean;
}

export type AiMessageStatus =
  | "complete"
  | "incomplete"
  | "superseded"
  | "failed";

export interface AiMessageView {
  id: string;
  threadId: string;
  sequenceNo: number;
  role: "user" | "assistant";
  contentMarkdown: string;
  status: AiMessageStatus;
  inReplyToId: string | null;
  providerId: string | null;
  modelId: string | null;
  promptVersion: string | null;
  contextMetadata: AiContextMetadata | null;
  tokenUsage: AiTokenUsage | null;
  error: AppErrorEnvelope | null;
  createdAt: string;
  updatedAt: string;
}

export interface AiThreadRoute {
  configured: boolean;
  providerId: string | null;
  providerLabel: string | null;
  model: string | null;
  local: boolean;
  cloud: boolean;
  deepseekRisk: boolean;
  promptVersion: string;
  message: string | null;
  action: string | null;
  provider: ProviderSummary | null;
}

export interface AiThreadDetail {
  id: string;
  paperId: string;
  anchor: AiAnchorSnapshot;
  route: AiThreadRoute;
  providerId: string | null;
  modelId: string | null;
  messages: AiMessageView[];
  createdAt: string;
  updatedAt: string;
}

export interface AiThreadSummary {
  id: string;
  paperId: string;
  anchor: AiAnchorSnapshot;
  providerId: string | null;
  modelId: string | null;
  messageCount: number;
  lastQuestionPreview: string;
  createdAt: string;
  updatedAt: string;
}

export interface AiAnchorThreads {
  paperId: string;
  anchor: AiAnchorSnapshot;
  threads: AiThreadSummary[];
  latest: AiThreadDetail | null;
}

export interface AiRouteInfo {
  configured: boolean;
  providerId: string | null;
  providerLabel: string | null;
  model: string | null;
  local: boolean;
  cloud: boolean;
  deepseekRisk: boolean;
  promptVersion: string;
  message: string | null;
  action: string | null;
  provider: ProviderSummary | null;
}

export interface AiCreateThreadRequest {
  paperId: string;
  anchor: AiAnchorInput;
  providerId?: string | null;
  model?: string | null;
}

export interface AiAskRequest {
  paperId: string;
  threadId?: string | null;
  anchor?: AiAnchorInput | null;
  question: string;
  providerId?: string | null;
  model?: string | null;
  contextOptions?: AiContextOptions | null;
  currentPageIndex?: number | null;
}

export interface AiPreviewRequest {
  paperId: string;
  threadId?: string | null;
  anchor?: AiAnchorInput | null;
  question?: string;
  contextOptions?: AiContextOptions | null;
  currentPageIndex?: number | null;
  providerId?: string | null;
  model?: string | null;
}

export interface AiExcerptView {
  id: string;
  paperId: string;
  highlightId: string | null;
  anchorKind: AiAnchorKind;
  pageIndex: number | null;
  anchor: AiAnchorSnapshot;
  questionMarkdown: string;
  answerMarkdown: string;
  providerId: string;
  modelId: string;
  promptVersion: string;
  sourceThreadId: string | null;
  sourceMessageId: string | null;
  sourceQuestionMessageId: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface SaveAiExcerptRequest {
  paperId: string;
  assistantMessageId: string;
  pageIndex?: number | null;
}

export interface SaveAiExcerptResult {
  excerpt: AiExcerptView;
  created: boolean;
}

export interface UpdateAiExcerptRequest {
  paperId: string;
  excerptId: string;
  assistantMessageId: string;
}

export interface EditAiExcerptRequest {
  paperId: string;
  excerptId: string;
  questionMarkdown?: string | null;
  answerMarkdown?: string | null;
}

export interface DeleteAiExcerptRequest {
  paperId: string;
  excerptId: string;
}

export interface AiRegenerateRequest {
  paperId: string;
  assistantMessageId: string;
}

export interface AiSetThreadModelRequest {
  threadId: string;
  providerId: string;
  model: string;
}

export interface AiStartedEvent {
  type: "started";
  jobId: string;
  thread: AiThreadDetail;
  userMessageId: string;
  assistantMessageId: string;
  preview: AiPayloadPreview;
}

export interface AiDeltaEvent {
  type: "delta";
  assistantMessageId: string;
  delta: string;
}

export interface AiFinishedEvent {
  type: "finished";
  thread: AiThreadDetail;
  assistantMessage: AiMessageView;
  cancelled: boolean;
  error?: AppErrorEnvelope | null;
}

export type AiEvent = AiStartedEvent | AiDeltaEvent | AiFinishedEvent;

export interface AiRunResult {
  thread: AiThreadDetail;
  assistantMessage: AiMessageView;
  cancelled: boolean;
  error?: AppErrorEnvelope | null;
  preview: AiPayloadPreview;
}
