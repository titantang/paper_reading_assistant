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

  it("opens the native picker through the allowlisted command", async () => {
    invokeMock.mockResolvedValue("/tmp/paper.pdf");
    const path = await tauriBackend.pickPdf();
    expect(invokeMock).toHaveBeenCalledWith("library_pick_pdf");
    expect(path).toBe("/tmp/paper.pdf");
  });

  it("prepares an import with a camelCase sourcePath argument", async () => {
    const draft = {
      sourcePath: "/tmp/paper.pdf",
      sha256: "abc",
      byteSize: 10,
      pageCount: 1,
      metadata: {
        title: "Paper",
        authors: [],
        year: null,
        venue: null,
        doi: null,
        arxiv: null,
      },
    };
    invokeMock.mockResolvedValue({ kind: "draft", draft });
    const result = await tauriBackend.prepareImport("/tmp/paper.pdf");
    expect(invokeMock).toHaveBeenCalledWith("library_prepare_import", {
      sourcePath: "/tmp/paper.pdf",
    });
    expect(result).toEqual({ kind: "draft", draft });
  });

  it("commits an import with a typed request", async () => {
    const request = {
      sourcePath: "/tmp/paper.pdf",
      expectedSha256: "abc",
      metadata: {
        title: "Paper",
        authors: ["Ada"],
        year: 2017,
        venue: null,
        doi: null,
        arxiv: null,
      },
    };
    const paper = {
      id: "0193b1a0-0000-7000-8000-000000000001",
      title: "Paper",
      authors: ["Ada"],
      year: 2017,
      venue: null,
      doi: null,
      arxiv: null,
      targetLanguage: null,
      tags: [],
      createdAt: "2026-12-19T00:00:00.000Z",
      updatedAt: "2026-12-19T00:00:00.000Z",
      importedAt: "2026-12-19T00:00:00.000Z",
      pageCount: null,
      lastOpenedAt: null,
    };
    invokeMock.mockResolvedValue({ kind: "imported", paper });
    const result = await tauriBackend.importPaper(request);
    expect(invokeMock).toHaveBeenCalledWith("import_paper", { request });
    expect(result).toEqual({ kind: "imported", paper });
  });

  it("opens a Paper and restores Reading Progress through reader_open_paper", async () => {
    const paper = {
      id: "0193b1a0-0000-7000-8000-000000000001",
      title: "Paper",
      authors: [],
      year: null,
      venue: null,
      doi: null,
      arxiv: null,
      targetLanguage: null,
      tags: [],
      createdAt: "2026-12-19T00:00:00.000Z",
      updatedAt: "2026-12-19T00:00:00.000Z",
      importedAt: "2026-12-19T00:00:00.000Z",
      pageCount: 5,
      lastOpenedAt: "2026-12-19T00:00:00.000Z",
    };
    const progress = {
      pageIndex: 2,
      pageOffset: 0.25,
      viewMode: "bilingual",
      zoom: 1.25,
      lastOpenedAt: "2026-12-19T00:00:00.000Z",
      updatedAt: "2026-12-19T00:00:00.000Z",
    };
    invokeMock.mockResolvedValue({ paper, progress });
    const result = await tauriBackend.openPaper(paper.id);
    expect(invokeMock).toHaveBeenCalledWith("reader_open_paper", {
      paperId: paper.id,
    });
    expect(result).toEqual({ paper, progress });
  });

  it("persists Reading Progress through reader_save_progress", async () => {
    const request = {
      paperId: "0193b1a0-0000-7000-8000-000000000001",
      pageIndex: 3,
      pageOffset: 0.5,
      viewMode: "translated" as const,
      zoom: 1.5,
    };
    const saved = {
      pageIndex: 3,
      pageOffset: 0.5,
      viewMode: "translated",
      zoom: 1.5,
      lastOpenedAt: "2026-12-19T00:00:00.000Z",
      updatedAt: "2026-12-19T00:00:00.000Z",
    };
    invokeMock.mockResolvedValue(saved);
    const result = await tauriBackend.saveReadingProgress(request);
    expect(invokeMock).toHaveBeenCalledWith("reader_save_progress", { request });
    expect(result).toEqual(saved);
  });

  it("loads raw PDF bytes from reader_pdf_bytes as a Uint8Array", async () => {
    const bytes = new Uint8Array([0x25, 0x50, 0x44, 0x46, 0x2d]);
    invokeMock.mockResolvedValue(bytes.buffer);
    const result = await tauriBackend.loadPdfBytes(
      "0193b1a0-0000-7000-8000-000000000001",
    );
    expect(invokeMock).toHaveBeenCalledWith("reader_pdf_bytes", {
      paperId: "0193b1a0-0000-7000-8000-000000000001",
    });
    expect(result).toBeInstanceOf(Uint8Array);
    expect(Array.from(result)).toEqual([0x25, 0x50, 0x44, 0x46, 0x2d]);
  });

  it("updates metadata through the allowlisted command", async () => {
    const request = {
      paperId: "0193b1a0-0000-7000-8000-000000000001",
      metadata: {
        title: "Updated",
        authors: [],
        year: null,
        venue: null,
        doi: null,
        arxiv: null,
      },
    };
    const paper = {
      id: request.paperId,
      title: "Updated",
      authors: [],
      year: null,
      venue: null,
      doi: null,
      arxiv: null,
      targetLanguage: null,
      tags: [],
      createdAt: "2026-12-19T00:00:00.000Z",
      updatedAt: "2026-12-19T00:00:00.000Z",
      importedAt: "2026-12-19T00:00:00.000Z",
      pageCount: null,
      lastOpenedAt: null,
    };
    invokeMock.mockResolvedValue(paper);
    const result = await tauriBackend.updatePaperMetadata(request);
    expect(invokeMock).toHaveBeenCalledWith("library_update_metadata", { request });
    expect(result).toEqual(paper);
  });
});
