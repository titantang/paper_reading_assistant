import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

import { tauriBackend } from "./backend";

describe("tauriBackend", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("reads the Library through the allowlisted library_list command", async () => {
    invokeMock.mockResolvedValue({ papers: [] });
    const state = await tauriBackend.listLibrary();
    expect(invokeMock).toHaveBeenCalledWith("library_list");
    expect(state).toEqual({ papers: [] });
  });
});
