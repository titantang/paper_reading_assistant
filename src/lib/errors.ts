export interface AppErrorEnvelope {
  kind: string;
  message: string;
  retryable?: boolean;
  retryAfterSec?: number;
  provider?: string;
  field?: string;
  action?: string;
}

export type NormalizedBackendError = AppErrorEnvelope;

/** Normalize typed Rust error envelopes and unexpected failures into one shape. */
export function normalizeBackendError(error: unknown): AppErrorEnvelope {
  if (typeof error === "string") {
    return { kind: "internal", message: error };
  }
  if (typeof error === "object" && error !== null) {
    const record = error as Record<string, unknown>;
    if (typeof record.message === "string") {
      return {
        ...(record as unknown as AppErrorEnvelope),
        kind: typeof record.kind === "string" ? record.kind : "internal",
        message: record.message,
      };
    }
  }
  return { kind: "internal", message: "发生未知错误" };
}

/** Reader-facing alias for the same normalization used by settings. */
export function normalizeError(error: unknown): AppErrorEnvelope {
  return normalizeBackendError(error);
}

export const SETTINGS_SECTION_IDS = [
  "general",
  "providers",
  "obsidian",
  "cache",
  "backup",
  "privacy",
] as const;

export type SettingsSection = (typeof SETTINGS_SECTION_IDS)[number];

/**
 * Parse an error action deep-link such as `open_settings:providers` into a
 * Settings section id. Returns null when the action is not a Settings link.
 */
export function parseSettingsAction(action?: string): SettingsSection | null {
  if (!action) return null;
  const prefix = "open_settings";
  if (action === prefix) return "providers";
  if (!action.startsWith(`${prefix}:`)) return null;
  const section = action.slice(prefix.length + 1);
  return (SETTINGS_SECTION_IDS as readonly string[]).includes(section)
    ? (section as SettingsSection)
    : null;
}

export function isSettingsAction(action?: string): boolean {
  return parseSettingsAction(action) !== null;
}
