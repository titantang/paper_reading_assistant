import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { describe, expect, it } from "vitest";

const root = resolve(__dirname, "../../..");

function read(path: string): string {
  return readFileSync(join(root, path), "utf8");
}

function listSourceFiles(dir: string, out: string[] = []): string[] {
  for (const entry of readdirSync(join(root, dir))) {
    const rel = join(dir, entry);
    const full = join(root, rel);
    if (statSync(full).isDirectory()) {
      listSourceFiles(rel, out);
    } else if (/\.(ts|tsx)$/.test(entry) && !/\.test\.(ts|tsx)$/.test(entry)) {
      out.push(relative(root, full));
    }
  }
  return out;
}

describe("PDF.js integration and viewer isolation", () => {
  it("pins an exact pdfjs-dist 6.x release and uses its legacy build", () => {
    const pkg = JSON.parse(read("package.json")) as {
      dependencies: Record<string, string>;
    };
    const version = pkg.dependencies["pdfjs-dist"];
    expect(version).toMatch(/^6\.\d+\.\d+$/);
    const installed = JSON.parse(read("node_modules/pdfjs-dist/package.json")) as {
      version: string;
    };
    expect(installed.version).toBe(version);
    expect(installed.version.startsWith("6.")).toBe(true);
    expect(version.startsWith("^") || version.startsWith("~")).toBe(false);
  });

  it("configures PDF.js static assets and a classic IIFE worker", () => {
    const viteConfig = read("vite.config.ts");
    expect(viteConfig).toMatch(/format:\s*"iife"/);
    for (const asset of ["cmaps", "standard_fonts", "wasm"]) {
      expect(viteConfig).toContain(`"${asset}"`);
    }
    const worker = read("node_modules/pdfjs-dist/legacy/build/pdf.worker.min.mjs");
    expect(worker.length).toBeGreaterThan(1000);
    expect(read("node_modules/pdfjs-dist/legacy/web/pdf_viewer.css")).toContain(
      "-webkit-text-size-adjust: none",
    );
  });

  it("keeps PDF.js objects imperative and isolated in PdfViewer", () => {
    const files = listSourceFiles("src");
    const pdfjsImporters = files.filter((file) =>
      read(file).includes("pdfjs-dist"),
    );
    expect(pdfjsImporters.sort()).toEqual([
      "src/features/library/replacementExtraction.ts",
      "src/features/reader/PdfViewer.tsx",
      "src/features/reader/pdfDocument.ts",
    ]);

    // Replacement extraction is a non-React imperative helper that owns its
    // loading task/worker lifecycle and never puts PDF.js objects in state.
    const extraction = read("src/features/library/replacementExtraction.ts");
    expect(extraction).toContain("pdfjs-dist/legacy/build/pdf.mjs");
    expect(extraction).toContain("legacy/build/pdf.worker.min.mjs?worker");
    expect(extraction).toContain("GlobalWorkerOptions.workerPort");
    expect(extraction).toContain("disableRange: true");
    expect(extraction).toContain("disableStream: true");
    expect(extraction).toContain("canvasMaxAreaInBytes");
    expect(extraction).toContain("destroy()");
    expect(extraction).toContain("workerPort.terminate()");
    expect(extraction).not.toContain("useState");

    const documentOwner = read("src/features/reader/pdfDocument.ts");
    expect(documentOwner).toContain('pdfjs-dist/legacy/build/pdf.mjs');
    expect(documentOwner).toContain("legacy/build/pdf.worker.min.mjs?worker");
    expect(documentOwner).toContain("GlobalWorkerOptions.workerPort");
    expect(documentOwner).toContain("TextLayer");
    expect(documentOwner).toContain("disableRange: true");
    expect(documentOwner).toContain("disableStream: true");
    expect(documentOwner).toContain("canvasMaxAreaInBytes");
    expect(documentOwner).toContain("loadingTask");
    expect(documentOwner).toContain("destroy()");
    expect(documentOwner).toContain("renderRegion");
    expect(documentOwner).toContain("loadOrExtractTextModel");

    const viewer = read("src/features/reader/PdfViewer.tsx");
    expect(viewer).toContain("legacy/web/pdf_viewer.css");
    expect(viewer).toContain("PREFETCH_PAGES");
    expect(viewer).toContain("computeVisiblePages");
    expect(viewer).toContain("startPageRender");
    expect(viewer).not.toContain("TranslationOverlay");
    // React state must not hold PDF document/page/render/worker objects.
    for (const source of [viewer, documentOwner]) {
      const stateDeclarations = source.match(/useState<[^>]+>/g) ?? [];
      for (const declaration of stateDeclarations) {
        expect(declaration).not.toMatch(/Pdf|PDF|PageProxy|RenderTask|Worker|DocumentHandle/);
      }
    }
    const renderer = read("src/features/reader/pageRenderer.ts");
    expect(renderer).toContain("renderTask.cancel()");
    expect(renderer).toContain("textLayer.cancel()");
    expect(renderer).toContain("page.cleanup()");
  });

  it("declares reader commands via Rust IPC Response and never enables asset protocol", () => {
    const readerCommand = read("src-tauri/src/commands/reader.rs");
    expect(readerCommand).toContain("tauri::ipc::Response");
    expect(readerCommand).toContain("tauri::ipc::Response::new(bytes)");
    const config = JSON.parse(read("src-tauri/tauri.conf.json")) as {
      app: { security: { csp: string; assetProtocol?: { enable?: boolean } } };
    };
    expect(config.app.security.assetProtocol?.enable ?? false).toBe(false);
    expect(config.app.security.csp).not.toContain("asset:");
    expect(config.app.security.csp).toContain("worker-src 'self' blob:");
    expect(config.app.security.csp).toContain("'wasm-unsafe-eval'");
    // 'self' lets PDF.js load self-hosted cmaps/fonts/wasm via fetch/XHR.
    expect(config.app.security.csp).toContain(
      "connect-src 'self' ipc: http://ipc.localhost",
    );
  });
});
