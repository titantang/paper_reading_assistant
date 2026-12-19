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

export interface ObsidianSettingsSnapshot {
  vaultRoot: string;
  vaultName: string;
  noteFolder: string;
  registeredVaults: RegisteredVault[];
  validation: ObsidianValidation;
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
}

export interface ObsidianOpenResult {
  url: string;
  opened: boolean;
}
