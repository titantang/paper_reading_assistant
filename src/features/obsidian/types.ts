export type ObsidianValidationStatus = "valid" | "needs_folder_creation" | "invalid";

export interface ObsidianValidation {
  status: ObsidianValidationStatus;
  ok: boolean;
  message: string;
  icon: "check" | "warning" | "error" | string;
  canonicalVaultRoot: string | null;
  vaultName: string | null;
  folderExists: boolean;
  sampleNotePath: string | null;
}

export interface RegisteredVault {
  id: string;
  name: string;
  path: string;
  active: boolean;
}

export type ObsidianTitleLanguage = "zh" | "en";

export interface ObsidianTemplateOptions {
  titleLanguage: ObsidianTitleLanguage;
  includeTranslationSnapshot: boolean;
  extraTags: string[];
}

export interface ObsidianTemplatePreview {
  options: ObsidianTemplateOptions;
  sampleMarkdown: string;
}

export interface ObsidianTemplateOptionsUpdateInput {
  templateOptions: ObsidianTemplateOptions;
  rerenderExisting: boolean;
}

export interface ObsidianTemplateOptionsUpdateResult {
  settings: ObsidianSettingsSnapshot;
  affectedNoteCount: number;
  rerenderRequested: boolean;
  rerenderedCount: number;
  skippedConflictCount: number;
  skippedDeletedCount: number;
  failedCount: number;
  message: string;
}

export interface ObsidianSettingsSnapshot {
  vaultRoot: string;
  vaultName: string;
  noteFolder: string;
  registeredVaults: RegisteredVault[];
  validation: ObsidianValidation;
  templateOptions: ObsidianTemplateOptions;
  linkedNoteCount: number;
}

export interface ObsidianSettingsInput {
  vaultRoot: string;
  noteFolder: string;
}

export type NoteSyncStatus =
  | "pending"
  | "saving"
  | "synced"
  | "error"
  | "conflict"
  | "paused_deleted";

export interface ObsidianNoteStatus {
  paperId: string;
  status: NoteSyncStatus;
  vaultName: string;
  vaultRoot: string;
  noteFolder: string;
  noteRelativePath: string | null;
  lastSyncedAt: string | null;
  errorMessage: string | null;
  needsFolderCreation: boolean;
  canOpenInObsidian: boolean;
  manualMergePaused: boolean;
}

export type ConflictResolution =
  | "overwrite_obsidian"
  | "save_conflict_copy"
  | "pause_manual";

export interface ObsidianConflictResolutionResult {
  status: ObsidianNoteStatus;
  resolution: ConflictResolution;
  conflictCopyPath: string | null;
  message: string;
}

export interface ObsidianOpenResult {
  url: string;
  opened: boolean;
}
