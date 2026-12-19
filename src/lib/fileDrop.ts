import { getCurrentWebview } from "@tauri-apps/api/webview";

export type FileDropHandler = (paths: string[]) => void;
export type FileDropSubscription = (
  handler: FileDropHandler,
) => Promise<() => void>;

/**
 * Subscribe to Tauri's native drag/drop events in the webview. Outside a Tauri
 * runtime (browser tests / preview) this is a no-op.
 */
export const subscribeTauriFileDrop: FileDropSubscription = async (handler) => {
  if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) {
    return () => {};
  }
  const webview = getCurrentWebview();
  return webview.onDragDropEvent((event) => {
    if (event.payload.type === "drop") {
      handler(event.payload.paths);
    }
  });
};
