import { describe, expect, it, vi } from "vitest";
import type { PdfTextDocumentLike } from "../reader/text/extraction";
import { extractReplacementArtifacts } from "./replacementExtraction";

describe("replacement PDF extraction", () => {
  it("extracts a fresh Text Block model, renders a best-effort thumbnail, and always disposes", async () => {
    const dispose = vi.fn().mockResolvedValue(undefined);
    const doc: PdfTextDocumentLike = {
      numPages: 1,
      getPage: vi.fn().mockResolvedValue({
        getTextContent: vi.fn().mockResolvedValue({ items: [], styles: {} }),
        getViewport: vi.fn().mockReturnValue({ viewBox: [0, 0, 612, 792] }),
        cleanup: vi.fn(),
      }),
    };
    const renderThumbnail = vi.fn().mockResolvedValue(new Uint8Array([1, 2]));
    const result = await extractReplacementArtifacts(new Uint8Array([1]), {
      loadDocument: async () => ({ doc, dispose }),
      renderThumbnail,
    });
    expect(result.model.schemaVersion).toBe(1);
    expect(result.model.scannedPages).toEqual([0]);
    expect(result.model.pages[0].blocks).toEqual([]);
    expect(renderThumbnail).toHaveBeenCalledWith(doc);
    expect(result.thumbnail).toEqual(new Uint8Array([1, 2]));
    expect(dispose).toHaveBeenCalledOnce();

    const failingThumbnail = vi.fn().mockRejectedValue(new Error("canvas"));
    const disposeAgain = vi.fn().mockResolvedValue(undefined);
    const resultWithoutThumb = await extractReplacementArtifacts(
      new Uint8Array([1]),
      {
        loadDocument: async () => ({ doc, dispose: disposeAgain }),
        renderThumbnail: failingThumbnail,
      },
    );
    expect(resultWithoutThumb.thumbnail).toBeNull();
    expect(disposeAgain).toHaveBeenCalledOnce();
  });
});
