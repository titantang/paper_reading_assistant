export interface NormalizedBackendError {
  kind: string;
  message: string;
  retryable?: boolean;
  retryAfterSec?: number;
  provider?: string;
  field?: string;
  action?: string;
}

/** Normalize typed Rust error envelopes and unexpected failures into one shape. */
export function normalizeError(error: unknown): NormalizedBackendError {
  if (typeof error === "string") {
    return { kind: "internal", message: error };
  }
  if (typeof error === "object" && error !== null) {
    const record = error as Record<string, unknown>;
    if (typeof record.message === "string") {
      return {
        ...(record as unknown as NormalizedBackendError),
        kind: typeof record.kind === "string" ? record.kind : "internal",
        message: record.message,
      };
    }
  }
  return { kind: "internal", message: "发生未知错误" };
}
