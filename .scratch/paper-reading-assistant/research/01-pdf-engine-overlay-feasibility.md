# 01 — PDF rendering, text extraction & overlay feasibility: research findings

Researched: 2026-12-19. All web sources accessed 2026-12-19; package versions checked against the npm registry and unpkg on the same date. PDF.js source references are pinned to `mozilla/pdf.js` commit `c255a29906e61a48d57f8c25465a81b2a1b24833` (master, 2026-12-18), which is slightly ahead of the latest npm release `pdfjs-dist@6.5.438`; details must be re-checked against the exact pinned release during implementation. Inline `[N]` citations refer to the Sources list at the end. Community reports (Stack Overflow, third-party repos) are explicitly labeled as such and are not treated as official guarantees.

Scope: PDF engine choice and licensing; PDF.js in Tauri 2 on macOS WKWebView (rendering performance, worker/CSP integration, memory); text extraction, reading order, paragraph/block reconstruction for translation alignment; text layer, selection, and highlight anchoring under zoom/rotation; in-place translation overlay feasibility and fallbacks; reusable OSS patterns/libraries; implications for tickets 06, 07, 08, and 12. Sibling research `04-tauri-stack-persistence-packaging.md` and `05-prior-art-reading-workflows.md` cover the broader Tauri stack and UX prior art; this file focuses on the PDF engine and geometry.

---

## 1. Executive summary

- **Recommended engine: Mozilla PDF.js (`pdfjs-dist` 6.x, latest `6.5.438`, Apache-2.0) in the Tauri webview.** It is the only option that ships a maintained DOM text layer (native selection, copy, find), canvas rendering, page-coordinate viewport transforms, and a first-party highlight/free-text annotation implementation under a permissive license [2][6][11][24]. PDFium is permissively licensed (BSD-3-Clause) and viable as a later native/WASM fallback, but its C API is character/rect-level and would require building the text layer, selection, and annotation UI from scratch [39][40][41]. MuPDF is AGPL-3.0 or commercial and conflicts with the permissive-license posture; reject it [38].
- **PDF.js on macOS WKWebView is feasible for the MVP's target machine, with caveats.** Upstream lists Firefox/Chrome for the modern build and only **Safari 18+ on the `legacy` build ("Mostly", no automated Safari testing)** [3]. macOS 27 ships WebKit newer than Safari 18 [28], so the floor is met, but Safari/WKWebView is not CI-tested upstream: pin `pdfjs-dist`, use the legacy build (`legacy/build/pdf.mjs` + worker), bundle the worker through Vite as a classic worker via `GlobalWorkerOptions.workerPort`, and smoke-test the packaged `.app` [24][35][37]. Community reports specifically describe `.mjs` module workers over `tauri://` failing silently while a Vite-bundled classic worker via `workerPort` works [35][37].
- **Load PDF bytes from Rust over IPC, not via a URL, for the MVP.** `tauri::ipc::Response::new(bytes)` returns raw binary without JSON/base64 overhead [25]; pass a `Uint8Array` to `getDocument({ data })` [4]. PDF.js transfers the typed array to its worker and takes ownership, so copy if the bytes are needed again [4]. This avoids asset-protocol scope/CSP/range-header complications; the asset protocol is a later option for very large files if range requests are verified [27][30].
- **Rendering is practical if pages are virtualized.** PDF.js's own FAQ recommends rendering only visible pages and notes a HiDPI letter page canvas costs ~14 MB [3]. The viewer caps canvases at `maxCanvasPixels` (default 2^25 ≈ 33.5 MP on desktop, 5,242,880 px on iOS/Android) and scales down output resolution when exceeded [16][17]; iOS WebKit's hard canvas limit has been reported at 16,777,216 pixels [23]. Render visible pages lazily, cancel obsolete render tasks/text layers, call `page.cleanup()`, and destroy the loading task on close [5][6][36].
- **Text extraction has no paragraph/block API.** `getTextContent()` returns positioned fragments (`str`, `transform`, `width`, `height`, `fontName`, `dir`, `hasEOL`) in PDF content-stream order, not reading order [4][19][20][21]. `getStructTree()` only helps tagged PDFs and must be joined to marked content manually [4][20]. Academic two-column layouts, equations, figures, captions, and footnotes require a heuristic geometric pipeline with confidence/kind flags, and accuracy must be measured on a representative paper corpus. Optional future upgrade: GROBID (Apache-2.0, Java service) does ML-based scholarly structuring with PDF coordinates [47].
- **Highlight anchoring is solid if anchors are stored in PDF page space, not screen space.** Store per-page rects/quads in PDF coordinates (plus quote/offset selectors), convert through `PageViewport.convertToViewportPoint`/`convertToPdfPoint` (or reuse PDF.js's percentage-positioned text layer/CSS zoom approach), and apply the official rotation/zoom CSS [6][8][9][10]. PDF.js's own `HighlightEditor` serializes text-anchored highlights as `quadPoints` using page dimensions and handles zoom/rotation; copy its model (Apache-2.0) or its mechanisms, not its PDF-save workflow [11][12][14][15].
- **In-place translation overlays are feasible as page-anchored HTML boxes, but true layout reflow is not.** A PDF page is a fixed canvas; translated text can be positioned over the source block's page-space bbox using DOM text, font/line-height controls, and zoom/rotation transforms, but longer translations can overflow the bbox or cover neighboring content [13][36]. Recommended UX: shrink-to-fit inside the block → expandable/inner-scroll box on demand → side-panel/paragraph reading view as first-class fallback, plus a global font-scale control and explicit block states. Ticket 05 already documented Immersive Translate's overflow ladder (inner scrolling, resizable boxes, overlap limit, font scale) as prior art [54].
- **License hygiene:** PDF.js, PDFium, `react-pdf`, `unpdf`, GROBID, Hypothesis anchoring, and `pdfium-render` are permissive; `@react-pdf-viewer/core` requires a commercial license, and MuPDF, PDFMathTranslate, BabelDOC, Readest, and Zotero are AGPL or otherwise not reusable under the permissive posture [2][38][39][41][42][44][45][46][48][49][51]. Study AGPL layout-translation systems only for behavior/UX patterns; do not copy code or bundle AGPL binaries.

---

## 2. Engine options and licensing

| Option | License | Strengths | Gaps / integration cost | Verdict |
|---|---|---|---|---|
| **PDF.js (`pdfjs-dist` 6.5.438)** | **Apache-2.0** [2][24] | Canvas renderer + DOM `TextLayer` (selection/copy/find), viewport transforms, rotation-aware text layer CSS, `HighlightEditor`/`FreeTextEditor`/annotation editor layer, streaming text extraction, `getStructTree`, runs entirely in webview/WASM; no native binaries [4][6][11][13][18] | Safari/WKWebView not in automated test matrix [3]; worker/CSP bundling pitfalls [35][37]; text extraction is fragment-level only [4][19]; annotation editor writes PDF annotations, not app-defined storage [15] | **Choose for MVP** |
| **PDFium (native via `pdfium-render`, or WASM via `@hyzyla/pdfium`)** | **BSD-3-Clause** (plus Apache-2.0 and other third-party components) [39][41]; `pdfium-render` MIT OR Apache-2.0 [42]; `@hyzyla/pdfium` wrapper MIT, PDFium WASM BSD-3-Clause/Apache-2.0 [41] | Fast C++ renderer; permissive; `FPDFText_*` gives per-character boxes/rect merging for highlights [40]; WASM wrapper tests WebKit/Safari 15+ and exposes per-character boxes/font info [41] | No DOM text layer, selection, copy, or find — must build all selection/highlight/annotation infrastructure; native route adds C++ dynamic library packaging, code signing, architecture/universal binary complexity [42][43]; WASM adds bundle/memory/worker cost and still needs all text-layer UI; text API is char/rect level, no paragraph model [40] | **Fallback only** if PDF.js rendering/perf fails on target corpus; keep behind an engine adapter |
| **MuPDF / PyMuPDF / mupdf.js** | **AGPL-3.0** or paid commercial license from Artifex [38] | High-quality structured text blocks/lines + rendering; strong layout engine [53] | AGPL copyleft (entire distributed app must be AGPL-compatible) or commercial cost; violates permissive posture; PyMuPDF-based tools are AGPL [38][48][49] | **Reject** |
| Browser built-in `<object>`/iframe PDF plugin | n/a | Zero code | WebView PDF plugin behavior is OS-dependent and not controllable for text layer/selection overlays; cannot anchor app UI or extracts; cross-platform inconsistency (documented in Tolaria ADR) [36] | **Reject** |

Additional licensing/library notes:

- `react-pdf` 11.1.0 is MIT and pins `pdfjs-dist@6.5.438`; usable if React is chosen, but it wraps the same engine and custom overlay/highlight layers still require direct PDF.js APIs [45].
- `@react-pdf-viewer/core` 3.12.0 is **not open source**: its repository `LICENSE.md` states a commercial license must be purchased [46]. Do not adopt it under the permissive posture.
- `unpdf` (MIT) provides `extractTextItems` with PDF-space `x/y/width/height/fontSize/fontFamily/dir/hasEOL` and PDF.js wrapper helpers; a useful reference/helper for extraction tests, though the live reader still needs the same `PDFDocumentProxy` that drives the text layer [44].
- GROBID (Apache-2.0) extracts scholarly sections, paragraphs, figures, tables, footnotes, references, and PDF coordinates into TEI XML, but it is a Java service with ML models — a heavy optional post-MVP sidecar, not an MVP dependency [47].
- AGPL layout-translation prior art — PDFMathTranslate and BabelDOC — demonstrate paragraph regrouping, formula-aware layout preservation, and bilingual PDF generation, but are AGPL-3.0 and must not be copied or bundled [48][49]. Their visible UX is covered in ticket 05 research [54].
- Anchoring pattern: W3C Web Annotation `TextQuoteSelector` (`exact`/`prefix`/`suffix`) + `TextPositionSelector` (`start`/`end`) + `RangeSelector` [50]; Hypothesis client (BSD-3-Clause) uses multiple selectors with fuzzy re-anchoring; `dom-anchor-text-quote` is MIT [51][52].

---

## 3. PDF.js in Tauri 2 on macOS WKWebView

### 3.1 Runtime and browser support

- Tauri on macOS uses the system `WKWebView`; WebKit is updated with macOS, so unsupported macOS versions freeze the WebKit feature surface [28]. The target machine is macOS 27.0.1, newer than the Safari 18 floor in PDF.js's support table.
- PDF.js FAQ (updated 2026-05-31): modern build table lists Firefox and Chrome; the **`legacy` build** lists Firefox ESR+, Chrome 125+, Opera, Edge, **Safari 18+ ("Mostly", no automated testing; some missing features/defects reported)** [3]. Because Safari is not in upstream automated testing, treat WKWebView as a first-class manual/packaged-app test target.
- The project README documents that prebuilt generic and `generic-legacy` builds are published as the npm `pdfjs-dist` package [1].
- Latest npm release checked 2026-12-19: **`pdfjs-dist@6.5.438`**, `license: Apache-2.0`, `main: build/pdf.mjs`; both `build/pdf.mjs`/`build/pdf.worker.mjs` and `legacy/build/pdf.mjs`/`legacy/build/pdf.worker.mjs` exist, as do `cmaps/` and `wasm/` assets [24]. PDF.js requires API and worker versions to match exactly or it throws [3].
- A community report notes PDF.js 6 calls `Promise.withResolvers()` (Safari 17.4+); that report added a polyfill and switched from module worker `workerSrc` to a Vite `?worker` classic worker via `workerPort` to fix a silent blank PDF preview in a packaged Tauri app on WKWebView [37]. macOS 27 should have native support, and the legacy build targets older environments, but package and test the real `.app`.

### 3.2 Worker, CSP, and static assets

- Configure the worker explicitly: `GlobalWorkerOptions.workerSrc` or, preferred for Tauri/Vite, create a worker from a bundled entry (`import PdfWorker from 'pdfjs-dist/build/pdf.worker.mjs?worker'` or `new Worker(new URL(...), ...)`) and set `GlobalWorkerOptions.workerPort = new Worker(...)` [4][37]. Community reports on Tauri + WKWebView describe `workerSrc` resolution to `node_modules`/`.mjs` over `tauri://` failing silently, while a Vite-bundled classic worker via `workerPort` works in the packaged app [35][37]. Verify in the packaged macOS build, not only `tauri dev`.
- CSP in Tauri is only enforced when configured; Tauri hashes/nonces bundled scripts and styles at compile time, needs `'wasm-unsafe-eval'` in `script-src` for WebAssembly, and needs Tauri IPC sources (`ipc:` and `http://ipc.localhost`) in `connect-src` [26]. For PDF.js, allow the worker script (`worker-src 'self' blob:`; community Tauri CSP examples use `worker-src tauri://localhost blob:` when serving over the custom scheme) [34]. Self-hosted `workerSrc`/Vite `?worker` entries are same-origin; blob-URL workers (a community workaround [35]) require `blob:` in `worker-src`. If using the asset protocol or `blob:` URLs, allow `asset:` / `http://asset.localhost` and `blob:` in `connect-src`/`worker-src` as appropriate [26][27]. Avoid `'unsafe-eval'`; prefer `'wasm-unsafe-eval'` only.
- PDF.js ancillary files: `cMapUrl` (CJK CMaps), `standardFontDataUrl` (standard fonts), `wasmUrl` (image codecs), optionally `iccUrl` [4]. These directories ship with `pdfjs-dist` and must be copied into the frontend's static assets and referenced by app-relative URLs (`cMapPacked: true`, `useWorkerFetch` defaults on for web) [4][24]. Note: `standard_fonts` actual filenames differ by version; copy the whole directory rather than guessing names.

### 3.3 Loading PDF bytes in Tauri

- **Recommended MVP path:** Rust reads the managed PDF and returns `tauri::ipc::Response::new(bytes)` (raw binary, no JSON serialization overhead) [25]; frontend converts to `Uint8Array` and calls `getDocument({ data: bytes, cMapUrl, standardFontDataUrl, wasmUrl })` [4]. Remember PDF.js takes ownership/transfers the `TypedArray` to the worker; pass a copy if the frontend also needs the original bytes [4].
- **Asset protocol (optional for very large docs):** enable `app.security.assetProtocol.enable = true` with a narrow scope (e.g. `$APPDATA/library/pdfs/**` / `**/*`, mind dot-directory matching) [27], serve a URL via `convertFileSrc`, and allow `asset:` / `http://asset.localhost` in `connect-src` [26][27]. PDF.js range loading needs `Accept-Ranges` and `Content-Range` exposed to JS: Tauri issue #11371 reported `Content-Range` missing from fetch/XHR on macOS asset/http protocols and was closed by exposing it via PR #11374 (Oct 2024), though a Dec 2025 comment still reported missing range headers for local media in some setups [30]. Tauri's `app.security.headers` configuration can add or expose a narrow set of headers such as `Access-Control-Expose-Headers` if needed [29]. If using URLs, set `rangeChunkSize`/`disableAutoFetch`/`disableStream` deliberately [4] and verify range behavior in the packaged build.
- **Avoid custom protocol scheme handlers for PDF bytes** unless needed: Tauri issue #9177 documents a macOS crash when a custom protocol request is aborted before/during response (historical, wry later added guards), and aborting requests is normal when switching papers or pages [32]. Asset protocol/IPC is safer.
- Tauri nested-worker fetch hangs are reported on WebView2 (not macOS) [33]; PDF.js uses a single worker, not nested workers, but keep this in mind for cross-platform readiness if worker pools or nested WASM threads are added later.

### 3.4 Rendering performance and memory behavior

- PDF.js's FAQ: a letter page at 96 DPI is 816×1056 px and a canvas takes ~3.45 MB; multiply by `devicePixelRatio²` on HiDPI (~14 MB at 2×) [3]. It explicitly recommends creating/rendering canvases only for visible pages [3].
- Viewer defaults: `maxCanvasPixels` = 2^25 ≈ 33.5 MP on desktop, overridden to 5,242,880 on iOS/Android; `OutputScale.limitCanvas` scales output resolution down when the page canvas would exceed the limit; `PDFViewer` also has `maxCanvasDim` (default 32767) and `capCanvasAreaFactor` [16][17]. Pass sensible limits to `getDocument` (`canvasMaxAreaInBytes`) / viewer; 16,777,216 px is a known WebKit/iOS canvas ceiling [23].
- Render at `devicePixelRatio` with a transform `[dpr, 0, 0, dpr, 0, 0]` and CSS size in CSS px; the same canvas cannot render two pages concurrently [4][56]. Use an intersection/lazy queue: render visible pages + small prefetch margin, cancel off-screen `RenderTask`s, and destroy the document on close [5][36]. Tolaria's ADR 0182 describes this exact pattern for a Tauri app: bundled `pdfjs-dist`, canvas render, eager first page, intersection-based lazy rendering, abort renders/destroy doc on close, self-hosted worker under CSP [36].
- **Text layer memory:** `TextLayer` creates one absolutely-positioned `<span>` per text item and streams text content in chunks, yielding to the event loop every ~10 steps/processing slice to keep the page responsive; it supports `cancel()` (which aborts the reader and releases generated fonts) and cheap `update({ viewport })` on zoom/rotation because positions are percentages/CSS variables rather than recomputed inline pixels [6][7]. Still, every rendered page holds hundreds–thousands of spans plus canvas; keep only a window of pages rendered and clean up pages outside the window (`page.cleanup()`, `TextLayer.cancel()`) [5][6].
- PDF.js source data is parsed/cached in the worker; for range-loaded URLs, `disableAutoFetch: true` + `disableStream: true` stops fetching the rest of the file while only visible pages are needed [4]. For typical academic papers (a few MB to tens of MB), binary IPC is simpler; for 100+ MB scanned books prefer ranges/streaming and test memory in WKWebView [30][36].
- The reader is imperative canvas/DOM work; keep PDF.js document/page/render objects out of React state (ticket 04 recommends React 19 + TS + Vite 8, with PDF.js isolated in an imperative component) [55].

### 3.5 WKWebView/Safari pitfalls checklist

1. **Upstream Safari testing gap:** Safari is "legacy build only / mostly" with no upstream automated tests [3]; test actual packaged Tauri app on macOS 27 for render, selection, rotation, zoom, overlay.
2. **Worker loading over `tauri://`:** prefer Vite `?worker` classic worker + `GlobalWorkerOptions.workerPort`; verify no silent fallback to fake/main-thread worker (which freezes UI) [4][35][37].
3. **CSP:** `worker-src`, `connect-src` IPC/asset, `style-src 'unsafe-inline'` if inline styles are used for overlays, `'wasm-unsafe-eval'` for PDF.js wasm; test production build, not just dev [26][34].
4. **Text layer CSS is part of the contract:** include the official `pdf_viewer.css` (imports `text_layer_builder.css` and annotation editor CSS). It sets `text-size-adjust: none` (iOS/Safari text inflation bug #14243), `zoom: var(--layer-zoom)`, span transforms (`rotate`/`scaleX`), and the `[data-main-rotation="90/180/270"]` transforms; omitting these produces misaligned selection/rotation [8][9][22].
5. **CSS zoom `getBoundingClientRect` bug:** PDF.js's `HighlightEditor` comments that Safari before 26.4 (and Chrome before 128) can omit CSS zoom from `getBoundingClientRect` (WebKit bug 300474), so it measures the annotation-editor layer rect instead of the zoomed text layer rect [11]. On macOS 27 this should be fixed, but any highlight/overlay code measuring DOM rects should avoid assuming zoomed text-layer rects are accurate on older engines.
6. **Rotation:** the text layer/annotation layer must receive the page rotation transform (`data-main-rotation`, or be placed inside the rotated page wrapper); otherwise selection targets and highlights are displaced on `/Rotate` 90/180/270 pages [9][11].
7. **`TextLayer` lifecycle:** call `cancel()` before recreating on zoom/rotation and `TextLayer.update({ viewport })` for cheap updates; never leave duplicate spans from an uncancelled render [6][7].
8. **Tauri service workers:** service workers cannot register on the `tauri://` custom scheme on macOS (Tauri issue #13031 open); PDF.js only needs a dedicated Web Worker, which works, but do not design around service-worker caching [31].

---

## 4. Text extraction, reading order, and paragraph/block reconstruction

### 4.1 What PDF.js exposes

- `page.getTextContent()` (or `streamTextContent()`) returns items with `str`, `dir` (`ltr`/`rtl`/`ttb`), `transform` (6-element matrix; `transform[4]`/`[5]` are x/y baseline position in PDF user space), `width`, `height`, `fontName`, `hasEOL`, plus newer text-layer font fields; `styles` maps font names to ascent/descent/vertical/fontFamily [4][5]. There is **no** line, paragraph, column, or block object.
- `getTextContent()` item order follows the PDF content stream, not visual reading order; items may start with a footer, interleave columns, or jumble table cells [19][20][21]. PDF.js maintainers treat this as a property of the PDF content (frequently a generator/OCR bug) and an open, hard problem (RTL, vertical writing, tables, multi-column); issue #2344/#17191 remain the canonical discussion and no built-in reading-order reconstruction exists [19][21].
- `page.getStructTree()` returns the PDF logical structure tree for **tagged** PDFs: nodes have `role`, `children`, table metadata; `StructTreeContent` has `id` which maps to the text layer/marked content [4]. Joining structure leaves to text items is not automatic: one must call `getTextContent({ includeMarkedContent: true })` and match marked-content IDs, and many academic PDFs (especially LaTeX-generated) are untagged or inconsistently tagged, so the struct tree can be incomplete/wrong [4][20].
- `RenderParameters` includes `recordImages` (record image locations) and `recordOperations` (record dependencies and bounding boxes of rendering operations) [4]; these can help locate figures/vector art regions, though they add render overhead and should be used only during an extraction pass if needed.

### 4.2 Recommended extraction pipeline (heuristic, testable)

1. **Acquire text items** for pages in the translation scope via `page.getTextContent({ includeMarkedContent: true, ... })` in the same worker/document used for rendering, so item order/strings match the live `TextLayer` and selection mapping [4][6].
2. **Cascade structure sources:** if a PDF is tagged and its struct tree yields plausible reading order, use it to group leaves; otherwise use geometric layout analysis; fall back to content-stream order (filtered of headers/footers) when geometry is ambiguous [4][19][20][47].
3. **Geometric layout pass (TypeScript, testable pure functions):**
   - Merge sibling items on the same baseline (y within tolerance of font size/2) into line segments; use gaps/font changes for word spaces; preserve per-item index/char offsets for text-layer mapping [4][6].
   - Detect columns/gutters via vertical whitespace runs / recursive XY-cut (projection profiles); academic two-column pages should be read column-by-column, not row-by-row [19][21].
   - Group lines into paragraphs using vertical gap relative to median line height, first-line indent/outdent, font-size/style change, and hyphenation (`infor-` + `mation`) [4].
   - Classify blocks: title/heading, body paragraph, caption (near figure/table bbox), footnote (bottom region, smaller font, rule above), equation (math fonts/symbols or isolated centered short lines), reference/bibliography entry, header/footer (repeated across pages), table/other/unknown. Flag confidence and `translatable` separately.
   - Detect figure/table regions from image/vector bboxes (`recordImages`/`recordOperations`) and whitespace; avoid merging captions with body text around them [4].
4. **Build the block model:** `{ id, pageIndex, order, kind, bboxPdf:[x0,y0,x1,y1], rectsPdf:[...], text, items:[{itemIndex, startOffset, endOffset}], confidence, flags }` in PDF user-space coordinates (origin bottom-left, y up) [4][10]. Keep `id` stable across sessions (e.g., page + normalized bbox + text hash) for translation cache, overlays, and annotation links.
5. **Translation unit selection:** translate body paragraphs, headings, captions, footnotes when enabled; protect/skip equations and citations/math spans (replace with inline placeholders or exclude the block); keep reading order across columns; allow user to see/adjust segmentation later if error rates justify it.

### 4.3 Why this is hard on academic papers (and reference points)

- **Two-column/float layouts:** visual reading order differs from content-stream order; captions and footnotes sit at page bottom; equations interrupt paragraphs. PDF.js has no built-in fix [19][21].
- **Equations/math:** glyph runs and Computer Modern/symbol fonts produce fragments that look like text; segmentation must detect and exclude/protect them or translations will garble formulas. Ticket 05 notes free PDF translators fail on formulas/tables unless formula-aware tooling is added [54].
- **Footnotes/citations:** smaller font at page bottom separated by a rule; bibliography entries are many short blocks; citations are inline `[12]` / `(Smith et al., 2019)` tokens that must survive translation.
- **Scanned PDFs:** image-only pages return empty text; detection and OCR are out of MVP scope (could be post-MVP).
- **Reference implementations:** MuPDF's structured-text device groups blocks/lines/chars, but its docs note reading order comes from draw order and "may not be accurate" [53]; PDFium provides character boxes, rect runs, and bounded-text extraction, not paragraphs/reading order [40][41]; `unpdf` returns positioned items for custom heuristics [44]; GROBID is the permissive high-accuracy scholarly option but heavy (Java + models) and optional post-MVP [47]; PDFMathTranslate/BabelDOC show layout analysis + formula recognition + paragraph regrouping in AGPL Python/Rust — study patterns only [48][49].

**Recommendation:** ship a deterministic geometric extraction module with a small, curated test corpus (20–50 real papers: arXiv/IEEE/ACM/Springer, single- and two-column, equations, figures, footnotes, tables). Measure: reading-order accuracy, paragraph-boundary F1, text-layer quote coverage (characters mapped to items), and translation-overlay fit rate. Treat segmentation as heuristic and expose block kind/confidence; do not block the MVP on perfect paragraphs.

---

## 5. Text layer, selection, and highlight coordinate anchoring

### 5.1 How PDF.js's text layer works

- One `.textLayer` div per page is layered over the canvas; each text item becomes a transparent absolutely-positioned `<span>` whose `left`/`top` are percentages of the page dimensions (`((100 * left) / pageWidth).toFixed(3)%`) and whose font size, `--scale-x`, and `--rotate` come from the text item transform/ascent measurement [6][8]. Because positioning is percentage-based and the container uses CSS `zoom: var(--total-scale-factor)`, spans follow page resize/zoom without re-layout; `TextLayer.update({ viewport })` only updates rotation/scale/pixel ratio state [6][8].
- Selection is native DOM selection over these spans (`user-select: text`, transparent text, styled `::selection`), with `TextLayerBuilder` adding an `.endOfContent` helper, handling `selectionchange`, copy interception, and multi-page selection resets [7][8].
- The official viewer CSS (`pdf_viewer.css`) imports `text_layer_builder.css` and annotation editor CSS and contains the `[data-main-rotation]` transforms for rotated pages [9]. Any custom page component must import these styles (or replicate all rules) or selection/highlights will misalign under zoom/rotation [8][9][22].

### 5.2 Coordinate systems and anchor model

- `page.getViewport({ scale, rotation })` returns a `PageViewport` whose `transform` converts PDF user-space coordinates (origin bottom-left, y up) to canvas/viewport coordinates (origin top-left, y down) for the current scale/rotation; `convertToViewportPoint`/`convertToViewportRectangle` (and inverse `convertToPdfPoint`) perform the mapping [4][10].
- **Store annotation geometry in PDF page coordinates** (per page: line-level rects or quads `[x0,y0,x1,y1]` in PDF units, optionally normalized to page width/height). Re-render highlights by converting stored rects through the current viewport (or use the same percentage/CSS-zoom approach as the text layer). Never persist `getBoundingClientRect()` screen coordinates [6][10].
- **Selections to anchors:** from a DOM `Range` over `.textLayer` spans, identify start/end text-layer span index + character offset (map spans to text items/strings from `TextLayer.textDivs`/`textContentItemsStr`), then compute line rects from the text item geometry (transform + width/height/ascent) or from `Range.getClientRects()` converted back with `viewport.convertToPdfPoint` (if using client rects, avoid the CSS-zoom `getBoundingClientRect` bug on older Safari [11]). Split selections spanning multiple pages/columns into one rect group per page under one annotation [4][6][10].
- **Durable selectors (recommended alongside rects):** W3C-style `TextQuoteSelector` (`exact`, `prefix`, `suffix`), `TextPositionSelector` (page text start/end offsets), and page/rect anchor; Hypothesis's multi-selector + fuzzy quote re-anchoring is the battle-tested pattern if blocks/text ever change [50][51][52]. For a read-only imported PDF, rects + offsets never change; quote selectors protect against future extraction-version changes.
- **Rotation/zoom:** rotate highlights with the page using the same `[data-main-rotation]` wrapper/transform as the text layer or by recomputing via `getViewport({ rotation })`; zoom re-projection is cheap because anchors are in PDF space [9][10]. Overlapping highlights are naturally handled by z-order/color alpha in an SVG or absolute-div overlay layer.

### 5.3 Reusing PDF.js's annotation editor patterns

- PDF.js's built-in `HighlightEditor` anchors text highlights to DOM selection nodes/offsets (`anchorNode`/`anchorOffset`/`focusNode`/`focusOffset`), stores `quadPoints`, and renders via the annotation-editor layer/draw layer [11][14]. `deserializeDraw` normalizes PDF quad points by page translation/dimensions; `serialize()` emits `rect`, `rotation`, `quadPoints` for PDF annotation storage [11][12].
- `AnnotationStorage.serializable` produces a map + hash of serialized annotations keyed by page, and `saveDocument({ annotationStorage })` can embed annotation edits into the PDF [4][15]. `PDFViewer` exposes `annotationEditorMode` (e.g., `AnnotationEditorType.HIGHLIGHT`), `annotationEditorHighlightColors`, and `maxCanvasPixels` [17].
- `FreeTextEditor` proves page-anchored HTML text overlays work across zoom/rotation: it uses a `contentEditable` div with font size `calc(Npx * var(--total-scale-factor))`, computes dimensions relative to page/rotation, and serializes rect/rotation/font size [13].
- **MVP recommendation:** keep app annotations in SQLite (map says PDF-native annotation round-trip is out of scope) and implement a custom highlight overlay layer using the page-space + quote model. Borrow/adapt PDF.js's quadPoints/serialization and layer geometry under Apache-2.0 (with attribution/NOTICE) if useful; do not couple MVP persistence to PDF.js `AnnotationStorage` unless PDF round-trip is later desired. If reusing the built-in editor, note it is designed around PDF annotation storage and viewer UI assumptions [11][15][17].

---

## 6. In-place translation overlay feasibility and fallbacks

### 6.1 What is feasible

- A page container can hold: canvas (`page.render`) + `.textLayer` + highlight overlay SVG/divs + translation overlay divs, all sharing the same page-space viewport. Translation blocks are HTML boxes positioned at the block's PDF-space bbox (converted via `PageViewport`/`convertToViewportRectangle` or percentage/CSS zoom), so they track zoom, rotation, and resize with the page [6][9][10].
- Translated text can be real selectable DOM text with chosen font family/size/line-height/weight; state styling (queued/loading/streaming/translated/error) is straightforward. PDF.js `FreeTextEditor` is an existence proof of page-anchored editable DOM text boxes with scaled font size and rotation handling [13].
- Bilingual mode can keep the original page canvas visible and render translations in a contrasting style over/below source blocks; original mode hides the translation layer; "translated" mode covers source blocks (with masking or white background) for pure-text blocks.

### 6.2 Hard limits

- **No reflow:** the PDF page is a fixed raster canvas; HTML overlay cannot push down subsequent lines/columns. If the translation is longer than the source bbox (e.g., English/German target from Chinese, or verbose LLM output), it overflows or must shrink/scroll/expand [13][36].
- **Masking collateral:** covering original text with an opaque box can hide figures, equations, table rules, or neighboring text if the block bbox is inaccurate; restrict opaque masking to confirmed text-only blocks and keep original toggle/hover available.
- **Segmentation errors propagate:** wrong column/paragraph boundaries produce merged or split translations; equations/citations placed inside body blocks corrupt translation unless protected.
- **Rotation/zoom CSS pitfalls:** overlay transforms must match the page/text layer; avoid measuring zoomed text-layer rects on Safari before 26.4 (WebKit bug 300474) [11].
- **Performance:** streaming/frequent overlay updates over many blocks should be isolated from the page canvas and React shell (ticket 04's overlay architecture note) [55]; avoid re-rendering all pages when one translation arrives.

### 6.3 Recommended presentation ladder (aligns with ticket 05)

1. **Primary in-place overlay:** translated DOM text inside the source block bbox, original column width, font-size scaled from source block with shrink-to-fit (respecting a minimum readable size), subtle background to mask source text for body text blocks only; per-block state and error affordance.
2. **On overflow:** expandable anchored box (user-controlled) with inner scroll, or white background expanding over subsequent content only when the user expands it; global font-scale and line-height controls; optional "overlap limit" behavior like Immersive Translate [54].
3. **First-class fallback:** a paragraph/reading-order side panel showing source + translation per block (click block ↔ scroll to page location), and selection translation popover/card. This guarantees usability on dense/equation/table pages where overlay cannot fit, and gives ticket 06 a realistic escape hatch.
4. **Out of MVP:** true layout-preserving bilingual PDF rewrite/reflow (PDFMathTranslate/BabelDOC approach; AGPL and heavy) and WYSIWYG PDF export [48][49][54].
5. **Selection/highlight interplay:** decide in ticket 08 whether translated mode disables original text selection; recommended: highlights always anchor to source PDF coordinates/text, remain visible/overlaid on translated blocks (possibly dimmed), and clicking a translated block selects/opens the underlying block; selection translation resolves back to the source quote [50][54].

---

## 7. Recommendation

**Adopt PDF.js (`pdfjs-dist@6.5.438` pinned, Apache-2.0) as the sole PDF engine for the MVP**, with:

1. **Build/runtime:** `pdfjs-dist` legacy build + legacy worker bundled by Vite as a classic worker, `GlobalWorkerOptions.workerPort` set from a bundled worker entry; `cmaps/`, `standard_fonts/`, and `wasm/` copied to static assets and passed via `cMapUrl`/`standardFontDataUrl`/`wasmUrl`; exact version pin between API and worker; test packaged macOS `.app` on macOS 27 [3][4][24][35][37].
2. **Tauri integration:** Rust returns PDF bytes via `tauri::ipc::Response`; frontend calls `getDocument({ data: Uint8Array, ... })`; no asset protocol needed for MVP (revisit only for very large files, with scope/CSP/range tests) [4][25][27][30].
3. **CSP/capabilities:** strict Tauri CSP with `script-src 'self' 'wasm-unsafe-eval'`, `worker-src 'self' blob:`, `connect-src 'self' ipc: http://ipc.localhost`, `style-src 'self' 'unsafe-inline'` (needed for dynamic overlay/position styles), no remote scripts; no frontend fs/http/sql capabilities [26][27][34][55].
4. **Viewer structure:** custom lightweight page components on `pdfjs-dist` core + official viewer CSS (`pdf_viewer.css`, which imports text layer/editor CSS) and optionally official `TextLayerBuilder` / `PDFViewer` components from `pdfjs-dist/web/pdf_viewer.mjs` [8][9][18]. Canvas rendered at `devicePixelRatio`, visible-page virtualization, render cancellation, `page.cleanup()`, destroy on close [3][5][16][36].
5. **Layers per page:** canvas → `.textLayer` (selection) → highlight overlay (page-space rects/quads rendered as SVG/divs) → translation overlay (page-space block divs) [6][10][11][13].
6. **Extraction:** TypeScript geometric layout pipeline (line → column → paragraph → classify) with optional struct-tree cascade, PDF-space block model + item/char mapping, confidence/kind, protect equations/citations, skip scanned pages; optional GROBID later [4][19][20][47].
7. **Persistence:** PDF read-only; annotations/translations/cache in app SQLite via Rust; highlights store page-space rects + W3C-style quote/offset selectors; no PDF-native annotation round-trip in MVP [15][50].
8. **Do not use:** MuPDF (AGPL/commercial), `@react-pdf-viewer` (commercial), AGPL code/bundles from PDFMathTranslate/BabelDOC/Readest/Zotero, or browser built-in PDF viewer for the reader surface [38][46][48][49][36].

**Empirical checks still required before/within ticket 06 prototype (no implementation exists yet):**

- Packaged Tauri `.app` on macOS 27: worker loads under CSP, first page renders, text selection/copy, zoom 50–400%, rotation 0/90/180/270, highlight alignment after zoom/rotate/resize.
- Representative two-column paper with equations/figures/footnotes: extraction block quality + overlay fit/overflow behavior, selection toolbar, highlight across columns/pages.
- 100+ page document: scroll performance, memory growth, page cleanup/destroy; PDF.js canvas limit behavior at high DPR/zoom.
- Decide official `PDFViewer` components vs custom page components by prototype ergonomics and CSP/bundle verification [18][55].

---

## 8. Risks and mitigations

| Risk | Evidence | Mitigation |
|---|---|---|
| Safari/WKWebView not upstream-tested; PDF.js defects appear only in WebKit | FAQ lists Safari 18+ legacy "Mostly", no automated testing [3] | Legacy build, pinned version, packaged-app smoke tests on macOS 27, small WKWebView compatibility test harness; avoid relying on newest features |
| Worker fails silently in packaged Tauri build / CSP blocks it | Community reports of module worker over `tauri://` and packaged blank preview [35][37]; CSP docs require explicit worker/wasm allowances [26][34] | Bundle worker via Vite `?worker`, use `workerPort`, verify `worker-src`/`wasm-unsafe-eval` in production CSP, fail loudly if worker falls back to fake worker |
| Reading-order/paragraph errors on two-column, equations, footnotes | PDF.js returns content-stream fragments; maintainers call reading order hard/open [4][19][20][21] | Geometric pipeline + corpus tests, block kind/confidence, protect/skip math, fallback paragraph panel, optional GROBID later [47] |
| Translated text overflows blocks / covers figures | Fixed raster page cannot reflow; prior art uses inner scroll/resize/overlap limit [13][54] | Shrink-to-fit with min size, expandable overlay, paragraph side panel, mask only confirmed text blocks, font-scale controls |
| Highlight drift under zoom/rotation/resize | Text layer relies on percentage CSS, CSS zoom, rotation transforms [8][9]; WebKit zoom getBoundingClientRect bug pre-26.4 [11] | Store PDF-space rects/quads + quotes; recompute via `PageViewport`; import official CSS; include rotation wrapper; test 0/90/180/270 and zoom |
| Cross-page/column selection DOM order weirdness | Text layer DOM order = content-stream order; PDF selection issues [19][21] | Map selection to text items/offsets, split per page into rect groups; don't rely on DOM order for reading order; quote selectors |
| Memory/performance on large PDFs | FAQ canvas memory warning [3]; canvas caps [16][17][23] | Visible-page virtualization, cancel/cleanup, `maxCanvasPixels`/`canvasMaxAreaInBytes`, binary IPC for MB-scale files, asset ranges for huge files only after verification [30][36] |
| Tauri asset protocol / range quirks | Content-Range fix + later comment [30]; custom protocol abort crash history [32]; annotation/files abort on navigation | Prefer IPC bytes for MVP; narrow asset scope + CSP if used; handle cancellation carefully; test packaged build |
| License contamination | MuPDF AGPL/commercial [38]; PDFMathTranslate/BabelDOC AGPL [48][49]; @react-pdf-viewer commercial [46] | Maintainer allowlist: Apache-2.0/MIT/BSD; do not copy AGPL code; attribution/NOTICE for PDF.js; review transitive deps (e.g., @napi-rs/canvas is optional Node-only) [24] |
| PDF.js master vs release drift | Source checked at `c255a29` ahead of npm 6.5.438 [24] | Pin exact npm version; re-verify CSS/source APIs against that version; don't mix API/worker versions [3] |
| Cross-platform readiness | macOS WKWebView vs Windows WebView2 (nested-worker hang #15755 [33]) vs Linux WebKitGTK; asset protocol scheme differs (community note in #11371/Tauri docs) | Keep engine behind adapter; standard-compliant DOM/CSS; test WebKit first, Chromium/WebKitGTK later; avoid platform-specific custom protocols [27][28][33] |

---

## 9. Implications for other tickets

### Ticket 06 — Reader, translation & AI panel UX prototype
- Build the prototype around PDF.js: lazy-rendered pages with canvas + official text layer CSS, zoom/rotation toolbar, original/translated/bilingual toggle, and page-anchored translation overlay/highlight layers [8][9][18][55].
- Prototype must exercise the **overflow fallback ladder** on a realistic two-column paper with equations/footnotes: shrink-to-fit block overlay → expandable/inner-scroll box → paragraph/reading-order side panel; per-block states (queued/streaming/translated/error) with retry; global font-scale control [54].
- Show selection toolbar (translate/highlight/ask AI) over the text layer; highlight colors/notes anchored to source; behavior of highlights in translated mode; AI side panel and Obsidian sync status (ticket 05 patterns) [54].
- Use a packaged Tauri build for the final visual check (worker/CSP/WKWebView), not only browser dev server [3][35][37].

### Ticket 07 — Translation pipeline & behavior contract
- Contract the extraction/block model explicitly: `pageIndex`, `blockId` (stable hash of page/bbox/text), `kind`, `bboxPdf`/`rectsPdf`, `text`, `items[{itemIndex,startOffset,endOffset}]`, `confidence`/`flags`; translation units align 1:1 with block IDs and overlay/highlight mapping [4][6][10].
- Define segmentation strategy: geometric columns → lines → paragraphs + optional struct-tree cascade; protect/skip equations, citations/math spans, tables; footnotes/captions/headings translated per setting; reading order column-aware [4][19][47].
- Translation timing: visible page first, prefetch next at low priority, on-demand selection translation; per-block streaming updates; never block on whole document [54].
- Cache key: PDF content hash + block ID + source text hash + source/target language + provider/model + prompt/glossary version (align with ticket 05 proposal) [54]; cache successes only; retranslate changed blocks.
- Failure/retry/offline states per block; cost guardrails (token estimate/confirm for large pages); scanned PDF detection; malformed PDF error surface [4].

### Ticket 08 — Annotation model & interaction decision
- Store annotations in SQLite with: `pageIndex`, `rectsPdf`/`quadPoints` (PDF coords), `textQuote` (`exact`/`prefix`/`suffix`), `textPosition` (page text offsets), color, note, timestamps, optional blockId; split cross-page/cross-column selections into per-page rect groups under one annotation [10][50][51].
- Anchor rendering to PDF page space via `PageViewport`/official CSS so zoom/rotation/resize never move highlights; include `[data-main-rotation]` handling; test Safari/WKWebView zoom rect behavior [9][10][11].
- Decide highlight behavior in translated view: recommend source-anchored highlights remain authoritative, rendered over translated blocks (dimmed or same color) and restorable in original view; selection in translated view maps back to source block/quote [54].
- Decide color semantics (e.g., fixed palette or user-defined tags) and note attachment; overlapping highlights via z-order. Optionally reuse PDF.js `HighlightEditor` geometry/`AnnotationStorage` only if PDF round-trip is added later; MVP keeps PDFs read-only [11][15].

### Ticket 12 — Architecture, stack & provider boundaries
- Lock PDF engine: `pdfjs-dist` 6.x pinned (Apache-2.0), legacy build, Vite-bundled worker via `workerPort`, bundled `cmaps`/`standard_fonts`/`wasm`; no native PDF library, no AGPL dependencies [2][24][38].
- Boundary: Rust owns file import/storage, SQLite, providers, Obsidian writer; returns PDF bytes with `tauri::ipc::Response`; webview owns PDF.js document/page/worker, text extraction/block model, selection/highlight/translation overlays, reader state; expose an internal `PdfEngine`/extraction adapter boundary so PDFium (BSD-3) or GROBID (Apache-2.0) could be added later without rewriting UI [25][39][41][47][55].
- CSP/capabilities: strict CSP with worker/wasm/inline-style allowances as above; no frontend fs/http/sql capabilities; asset protocol only if needed with narrow scope [26][27][55].
- License checklist: PDF.js Apache-2.0 (include license/NOTICE); react (if used) MIT; `react-pdf` MIT optional; avoid `@react-pdf-viewer` commercial, MuPDF/PyMuPDF/BabelDOC/PDFMathTranslate/Readest/Zotero AGPL; document third-party notices for any PDFium fallback (BSD-3/Apache-2.0/components) [2][38][39][41][46][48][49].
- Cross-platform readiness: keep to standard DOM/CSS/Canvas/Worker; expect WKWebView (macOS) vs WebView2 (Windows) vs WebKitGTK (Linux) differences; avoid nested-worker assumptions [28][33].

---

## 10. Sources

All accessed 2026-12-19 unless noted. PDF.js source links are pinned to commit `c255a29906e61a48d57f8c25465a81b2a1b24833`.

1. PDF.js — README (building generic/legacy, API docs links). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/README.md
2. PDF.js — LICENSE (Apache License 2.0). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/LICENSE
3. PDF.js — Frequently Asked Questions (support matrix, legacy Safari 18+ "Mostly", render visible pages, annotations subset, range requests, worker/API version match). https://github.com/mozilla/pdf.js/wiki/Frequently-Asked-Questions
4. PDF.js — API reference `pdfjsLib` (DocumentInitParameters, TextContent/TextItem/StructTreeContent, RenderParameters, PageViewport, SaveDocumentParameters). https://mozilla.github.io/pdf.js/api/draft/module-pdfjsLib.html
5. PDF.js source — `src/display/api.js` (`PDFPageProxy.getViewport/getTextContent/streamTextContent/getStructTree/cleanup`, `canvasMaxAreaInBytes`). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/src/display/api.js
6. PDF.js source — `src/display/text_layer.js` (percentage positioning, streaming/yield, `update`, `cancel`, span CSS variables). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/src/display/text_layer.js
7. PDF.js source — `web/text_layer_builder.js` (`TextLayerBuilder`, selection, `.endOfContent`, `selectionchange`). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/web/text_layer_builder.js
8. PDF.js source — `web/text_layer_builder.css` (`.textLayer` CSS zoom, spans, rotation variables, `::selection`, `text-size-adjust`). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/web/text_layer_builder.css
9. PDF.js source — `web/pdf_viewer.css` (imports text-layer/editor CSS; `[data-main-rotation]` transforms). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/web/pdf_viewer.css
10. PDF.js source — `src/display/page_viewport.js` (`PageViewport`, transform, `convertToViewportPoint`, `convertToPdfPoint`). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/src/display/page_viewport.js
11. PDF.js source — `src/display/editor/highlight.js` (`HighlightEditor`, selection anchors, `quadPoints`, Safari 26.4 `getBoundingClientRect` zoom workaround). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/src/display/editor/highlight.js
12. PDF.js source — `src/display/editor/editor.js` (`pageDimensions`/`pageTranslation`, `getPDFRect`, `serialize` rect/rotation). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/src/display/editor/editor.js
13. PDF.js source — `src/display/editor/freetext.js` (`FreeTextEditor` contenteditable overlay, `--total-scale-factor`, rotation-aware dimensions). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/src/display/editor/freetext.js
14. PDF.js source — `src/display/draw_layer.js` (`DrawLayer` SVG overlays over text layers). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/src/display/draw_layer.js
15. PDF.js source — `src/display/annotation_storage.js` (`AnnotationStorage.serializable` map/hash). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/src/display/annotation_storage.js
16. PDF.js source — `web/app_options.js` (`maxCanvasPixels` default 2^25; mobile 5,242,880), `src/display/output_scale.js` (`limitCanvas`, `capPixels`), `web/pdf_page_view.js` (`#computeScale`). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/web/app_options.js ; https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/src/display/output_scale.js ; https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/web/pdf_page_view.js
17. PDF.js source — `web/pdf_viewer.js` (`PDFViewer` options: `textLayerMode`, `annotationEditorMode`, `annotationEditorHighlightColors`, `maxCanvasPixels`, `maxCanvasDim`, `capCanvasAreaFactor`). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/web/pdf_viewer.js
18. PDF.js source — `web/pdf_viewer.component.js` (official viewer component exports: `PDFViewer`, `PDFPageView`, `TextLayerBuilder`, `EventBus`, `PDFFindController`, etc.). https://github.com/mozilla/pdf.js/blob/c255a29906e61a48d57f8c25465a81b2a1b24833/web/pdf_viewer.component.js
19. PDF.js issue #2344 — "Text selection is wrong: missing lines" (reading order, multi-column, tables; maintainer discussion). https://github.com/mozilla/pdf.js/issues/2344
20. PDF.js issue #14493 — "array of items in getTextContent() not always in correct order" (struct tree vs getTextContent; `includeMarkedContent` join). https://github.com/mozilla/pdf.js/issues/14493
21. PDF.js issue #17191 — "(Re)ordering of the PDF textcontent elements in the DOM" (content-stream order; duplicate of #2344; RTL/vertical considerations). https://github.com/mozilla/pdf.js/issues/17191
22. PDF.js issue #14243 — "Random textLayer inflation in iOS Safari" (`-webkit-text-size-adjust: none`). https://github.com/mozilla/pdf.js/issues/14243
23. PDF.js issue #16680 — "Large image in pdf not displayed in IOS" (canvas area exceeds 16,777,216 limit). https://github.com/mozilla/pdf.js/issues/16680
24. npm registry / unpkg — `pdfjs-dist` latest metadata (version 6.5.438, Apache-2.0, `main`, engine) and package files (`legacy/build/pdf.mjs`, `legacy/build/pdf.worker.mjs`, `build/pdf.mjs`, `build/pdf.worker.mjs`, `cmaps/`, `wasm/`). https://registry.npmjs.org/pdfjs-dist/latest ; https://unpkg.com/pdfjs-dist@6.5.438/package.json
25. Tauri — "Calling Rust from the Frontend" (commands, `tauri::ipc::Response` raw binary returns, channels/events). https://v2.tauri.app/develop/calling-rust/
26. Tauri — "Content Security Policy (CSP)" (CSP configuration, nonces/hashes, `'wasm-unsafe-eval'`, example `connect-src ipc: http://ipc.localhost`). https://v2.tauri.app/security/csp/
27. Tauri — "Asset protocol scope" (`app.security.assetProtocol.enable`/`scope`, `convertFileSrc`, path rules). https://v2.tauri.app/security/asset-protocol/
28. Tauri — "Webview Versions" (macOS uses system WKWebView/WebKit; OS coupling; version mapping). https://v2.tauri.app/reference/webview-versions/
29. Tauri — "HTTP Headers" (`app.security.headers`, allowed headers including `Access-Control-Expose-Headers`, `Cross-Origin-*`). https://v2.tauri.app/security/http-headers/
30. tauri-apps/tauri issue #11371 — `fetch`/XHR response has no `content-range` header (PDF.js range requests; fixed by PR #11374; later Dec 2025 comment). https://github.com/tauri-apps/tauri/issues/11371
31. tauri-apps/tauri issue #13031 — "Allow service worker registration on custom schemes for macOS (eg. tauri://)" (open; custom scheme limitations). https://github.com/tauri-apps/tauri/issues/13031
32. tauri-apps/tauri issue #9177 — "[macOS] APP crashes when web custom protocol request is aborted before or during response". https://github.com/tauri-apps/tauri/issues/9177
33. tauri-apps/tauri issue #15755 — "Nested Web Worker script fetch hangs" (packaged custom protocol, WebView2 issue). https://github.com/tauri-apps/tauri/issues/15755
34. tauri-apps discussion #12092 — "content policy confusion" (community CSP `worker-src tauri://localhost blob:` example). https://github.com/orgs/tauri-apps/discussions/12092
35. Stack Overflow #79093607 — "How to set the worker for Pdfjs-dist in a Tauri app?" (community report: workerSrc path/module worker issues in release build). https://stackoverflow.com/questions/79093607/how-to-set-the-worker-for-pdfjs-dist-in-a-tauri-app
36. Tolaria ADR 0182 — "App-owned cross-platform PDF rendering" (Tauri + bundled `pdfjs-dist`, lazy page rendering, CSP self-hosted worker, cancel/destroy patterns). https://github.com/refactoringhq/tolaria/blob/00b958e55408c92126e5b2ef94bfb5830c16ff31/docs/adr/0182-app-owned-cross-platform-pdf-rendering.md
37. ai4s-research/open-science — `PROGRESS.md` v0.2.3 (community report: PDF.js 6 `Promise.withResolvers` polyfill and `.mjs` worker over `tauri://` failing; fixed with Vite `?worker` classic worker + `workerPort`). https://github.com/ai4s-research/open-science/blob/v0.2.3/PROGRESS.md
38. MuPDF — License documentation (AGPL-3.0 or Artifex commercial license) and README. https://mupdf.readthedocs.io/en/1.28.0/license.html ; https://github.com/ArtifexSoftware/mupdf
39. PDFium — LICENSE (BSD-3-Clause style; includes Apache-2.0 components per third-party notices). https://pdfium.googlesource.com/pdfium/+/refs/heads/main/LICENSE
40. PDFium — `public/fpdf_text.h` (`FPDFText_LoadPage`, `FPDFText_CountChars`, `FPDFText_GetCharBox`, `FPDFText_GetText`, `FPDFText_CountRects`/`GetRect`, `FPDFText_GetBoundedText`; no paragraph/reading-order API). https://pdfium.googlesource.com/pdfium/+/refs/heads/main/public/fpdf_text.h
41. `@hyzyla/pdfium` — README (MIT wrapper; PDFium WASM; Safari 15+ tested; `getTextChars` API) and `THIRD_PARTY_NOTICES.md` (PDFium BSD-3-Clause/Apache-2.0 and components). https://github.com/hyzyla/pdfium
42. `pdfium-render` — LICENSE.md (MIT OR Apache-2.0) and crates.io metadata (`pdfium-render` 0.9.7). https://github.com/ajrcarey/pdfium-render/blob/master/LICENSE.md ; https://crates.io/crates/pdfium-render
43. `bblanchon/pdfium-binaries` — LICENSE (MIT for project) and repository README (prebuilt PDFium binary distribution; third-party PDFium notices apply). https://github.com/bblanchon/pdfium-binaries
44. `unpdf` — README (`extractTextItems` with PDF-space coordinates, `pdfjs-dist` wrapper) and LICENSE (MIT). https://github.com/unjs/unpdf
45. npm registry — `react-pdf` latest metadata (version 11.1.0, MIT, depends on `pdfjs-dist@6.5.438`, peer React 19). https://registry.npmjs.org/react-pdf/latest
46. `@react-pdf-viewer/core` — `LICENSE.md` in react-pdf-viewer/react-pdf-viewer (commercial license required; purchase at official website) and npm metadata (license URL). https://github.com/react-pdf-viewer/react-pdf-viewer/blob/master/LICENSE.md ; https://registry.npmjs.org/@react-pdf-viewer/core/latest
47. GROBID — README/Introduction (Apache-2.0; full-text structuring into sections/paragraphs/figures/tables/footnotes/references with PDF coordinates; scholarly PDF focus). https://github.com/grobidOrg/grobid
48. PDFMathTranslate — README (layout-preserving scientific PDF translation; formulas/tables; paragraph regrouping) and repository license (AGPL-3.0). https://github.com/PDFMathTranslate/PDFMathTranslate
49. BabelDOC — README (PDF scientific paper translation and bilingual comparison library) and repository license (AGPL-3.0). https://github.com/funstory-ai/BabelDOC
50. W3C — Selectors and States (TextQuoteSelector, TextPositionSelector, RangeSelector; Web Annotation Data Model note). https://www.w3.org/TR/2017/NOTE-selectors-states-20170223/
51. Hypothesis client — LICENSE (BSD-3-Clause). https://github.com/hypothesis/client/blob/main/LICENSE
52. npm registry — `dom-anchor-text-quote` latest metadata (MIT). https://registry.npmjs.org/dom-anchor-text-quote/latest
53. MuPDF C API — `structured-text.h` reference (`fz_new_stext_device`: "Gather the text on a page into blocks and lines. The reading order is taken from the order the text is drawn in the source file, so may not be accurate"; `fz_paragraph_break`). https://mupdf.readthedocs.io/en/1.28.4/_static/generated/c/html/structured-text_8h.html
54. Local research: `.scratch/paper-reading-assistant/research/05-prior-art-reading-workflows.md` (ticket 05; Immersive Translate PDF overflow ladder — inner scrolling, resizable boxes, overlap limit, font scale, editable boxes — and its primary source list; cross-referenced 2026-12-19).
55. Local research: `.scratch/paper-reading-assistant/research/04-tauri-stack-persistence-packaging.md` (ticket 04; Tauri stack, React 19/TS/Vite recommendation, PDF bytes via IPC Response, CSP/overlay architecture notes; cross-referenced 2026-12-19).
56. PDF.js — Examples (canvas rendering with `devicePixelRatio`, viewport scale, cannot render two pages concurrently on the same canvas). https://mozilla.github.io/pdf.js/examples/
