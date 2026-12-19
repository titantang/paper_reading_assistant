import { cpSync, existsSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";

const rootDir = dirname(fileURLToPath(import.meta.url));

/**
 * Copy PDF.js cmaps, standard fonts, and wasm into `public/pdfjs/` before Vite
 * starts or builds so they are self-hosted and satisfy the strict CSP.
 */
function syncPdfjsAssets(): Plugin {
  let synced = false;
  const sync = () => {
    if (synced) {
      return;
    }
    synced = true;
    const sourceRoot = resolve(rootDir, "node_modules/pdfjs-dist");
    const targetRoot = resolve(rootDir, "public/pdfjs");
    if (!existsSync(sourceRoot)) {
      return;
    }
    mkdirSync(targetRoot, { recursive: true });
    for (const directory of ["cmaps", "standard_fonts", "wasm"]) {
      const source = resolve(sourceRoot, directory);
      if (existsSync(source)) {
        cpSync(source, resolve(targetRoot, directory), {
          recursive: true,
          force: true,
        });
      }
    }
    const license = resolve(sourceRoot, "LICENSE");
    if (existsSync(license)) {
      cpSync(license, resolve(targetRoot, "LICENSE"));
    }
  };
  return {
    name: "sync-pdfjs-assets",
    config() {
      sync();
    },
  };
}

// Tauri expects a fixed dev port and ignores Rust build artifacts in watch.
export default defineConfig({
  plugins: [react(), syncPdfjsAssets()],
  clearScreen: false,
  worker: {
    // Classic IIFE worker: `.mjs` module workers can fail silently under tauri://.
    format: "iife",
  },
  server: {
    host: "127.0.0.1",
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
});
