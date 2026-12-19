# Paper Reading Assistant — MVP 产品与技术规格

> 状态：MVP 交付规格（handoff-ready）  
> 版本：1.1（2026-12-19，ticket 20 Reading Flow 更新）
> 来源：Wayfinder Map [#1](https://github.com/titantang/paper_reading_assistant/issues/1) 及已解决的 14 张决策票（见 [§15 来源追溯](#15-来源追溯)）；ticket 20（[#36](https://github.com/titantang/paper_reading_assistant/issues/36)）以 Reading Flow 取代双语遮罩
> 领域术语以 [`GLOSSARY.md`](../GLOSSARY.md) 为准；架构决策背景见 [ADR-0001](./adr/0001-tauri-rust-trust-boundary.md)、[ADR-0002](./adr/0002-reading-flow.md) 与 [`.scratch/paper-reading-assistant/research/`](../.scratch/paper-reading-assistant/research/)。

---

## 1. 产品概览

### 1.1 愿景

Paper Reading Assistant 是一个**本地优先、面向 macOS 的单用户学术论文阅读助手**：导入 PDF 后在原版面中阅读，以段落级 `Text Block` 为单位提供沉浸式翻译，支持锚定原文的高亮与笔记、显式触发的 AI 解释，并把每篇论文渲染成一篇结构化的 Obsidian `Paper Note` 写入用户 vault。

核心闭环：

```
导入 PDF → 阅读并恢复进度 → 按需沉浸式翻译 → 高亮 / 笔记 → 显式问 AI → 保存 AI Excerpt
        → 写入 Obsidian Paper Note（frontmatter + 高亮 + 笔记 + AI 摘录）
```

### 1.2 目标用户与形态

- **用户**：在 macOS 上阅读英文论文、使用 Obsidian 管理文献笔记、愿意自行配置云端或本地模型 Provider 的个人用户。
- **形态**：Tauri 2 桌面应用（Rust 后端 + TypeScript/React WebView），macOS 优先，架构保持跨平台可能。
- **MVP「完成」定义**：**本机打包后的 `.app` 稳定自用**。Developer ID 签名、公证、分发与 CI 属于发布工程，不作为验收门槛（见 ticket 13）。

### 1.3 产品原则

1. **本地优先**：PDF、文库、标注、AI 会话、翻译缓存与设置均保存在本机；只有用户显式触发的 Provider 请求会联网。
2. **AI 与付费调用显式化**：选择、阅读、高亮、翻译模式切换、打开论文都不会触发 AI；整篇翻译与整篇上下文需要确认。
3. **SQLite 唯一事实源**：标注、AI Thread/Excerpt、阅读进度、翻译缓存与同步状态以本地 SQLite 为准；PDF 只读；Obsidian 为应用 → vault 单向输出。
4. **非破坏性**：Obsidian 托管区之外的用户内容永不覆盖；外部修改与已删笔记以暂停/冲突处理，不静默覆盖、不自动复活、不删除 vault 笔记。
5. **无静默回退**：云端失败不会静默切换到本地 Ollama，也不会在 Provider/模型间自动切换。
6. **信任边界**：Rust 持有 SQLite、文件系统、网络、密钥与审计级工作流；WebView 只做渲染与交互，不接触密钥、原始 SQL、网络或文件句柄。
7. **许可开放**：仓库双许可 `MIT OR Apache-2.0`，依赖仅允许宽松许可，避免 GPL/AGPL 依赖。

### 1.4 支持边界（MVP）

| 维度 | MVP 边界 |
| --- | --- |
| 系统 | 正式支持 macOS 15+（Safari 18+ WKWebView 为 PDF.js legacy 构建底座）、Apple Silicon；Intel 与更旧系统不保证；在本机 macOS 27 打包版实测 |
| PDF 输入 | 仅支持带文本层的 PDF；不做 OCR；扫描页明示并跳过翻译；加密或损坏 PDF 拒绝导入并说明原因；>100 MB 或 >1000 页导入前拒绝；每次导入一份 PDF |
| 语言 | 首发受支持语言对：英文 → 简体中文（全局默认）；其他源语言可读可注但不保证分块质量；支持单篇目标语言覆盖 |
| 标注 | 仅单页内文本高亮与 Highlight Note；原文模式拒绝跨栏/跨页选择，Reading Flow 按线性阅读顺序允许同页相邻块但拒绝跨页选择，均提示「请分开选择」；不支持手写/绘图/区域截图/PDF 原生标注互通 |
| AI / 翻译 Provider | OpenAI-compatible API（含 OpenAI、DeepSeek 等）、Anthropic、本地 Ollama；DeepL 仅保留扩展接口，不在 MVP |
| Obsidian | 应用 → vault 单向写入；PDF 仅保存在应用文库，不复制进 vault；双向同步不在 MVP |
| 交付 | 规格只定义本机自用 MVP；发布工程（CI、公证、分发、社区文档）不在本范围 |

### 1.5 关键成功标准

- 金线剧本从空文库一气贯通到 Obsidian 笔记同步与重启恢复，无需触碰数据库（见 §10.2）。
- 冻结英文验收语料上，正文 `Text Block` 边界通过率 ≥90%；公式、表格内部、参考文献若被送去翻译即一票否决（见 §10.2）。
- 分层性能预算的硬门槛在 release 打包版实测达标（见 §9.2）。
- 所有数据安全失败场景满足「不丢数据」底线，无阻断/严重/一般缺陷放行（见 §9.3、§10）。

---

## 2. 用户流程

### 2.1 首次运行与引导

来源：ticket 15 ([#16](https://github.com/titantang/paper_reading_assistant/issues/16))。

1. 首次启动展示 4 步**可全部跳过**的向导，不强制配置云端密钥：
   - 欢迎 + 本地数据与隐私说明；
   - 配置一个 Provider（云端 API Key 或本地 Ollama，可稍后配置）；
   - 语言偏好（默认 EN→简体中文；解释语言默认简体中文；自定义解释指令可留空）；
   - Obsidian 目标（默认预填 iCloud `titan` 库与 `3.Resources/Papers`，可当场验证或稍后配置）。
2. 完成后进入文库首页。空文库显示**引导清单**（导入第一篇论文 / 配置翻译 / 配置 AI 解释 / 连接 Obsidian），可点击直达对应动作；全部完成后消失。
3. 未配置 Provider 时仍可导入、阅读；首次触发翻译或问 AI 时至多就地引导去设置，不阻塞阅读。
4. 设置中保留「重新运行引导」。向导 `Esc` 等同于「稍后配置」，并记住不再自动弹出。

### 2.2 导入与文库

1. 文库首页点击导入或拖入 PDF（每次一份）。
2. Rust 校验 PDF、计算 SHA-256、查重、原子复制到 `library/pdfs/<paper-id>.pdf`、提取 Info/XMP 与文件名元数据，弹出可编辑元数据表单（标题、作者、年份、venue、DOI、arXiv）。
3. 若为 SHA-256 完全重复，打开已有论文并提示，不创建第二份。
4. 导入失败不留半条记录或半个文件。
5. 文库首页展示全部论文（标题/作者/年份搜索过滤、按最近打开或导入排序、最近/继续阅读条）、导入按钮与拖放区；启动总是进入文库，不自动打开上次论文。

### 2.3 阅读与进度

1. 点击论文进入阅读器（默认双语 Reading Flow；原文模式为 PDF.js 页面视图，§3.8）。
2. 恢复 `reading_progress`（页码、页内偏移、视图模式、Original PDF 缩放、Reading Flow 共享阅读字号缩放与 Text Block 进度锚点）；工具栏提供 `文库` 返回。
3. 阅读模式 `原文 | 双语 | 译文` 仅改变呈现，不触发翻译（默认 `双语`）。

### 2.4 沉浸式翻译

1. 打开论文不消耗 token。
2. 在阅读模式切换为 `原文/双语/译文` 只改变呈现。
3. 点击 `翻译本页` 翻译当前阅读参考线所在页（Reading Flow 使用稳定视口参考线确定当前页）；随滚动以低优先级预取下一页。各块依次经历 `queued → loading → translated`（或 `error`、`skipped`），状态直接显示在 Reading Flow 内。
4. 长译文在 Reading Flow 中默认折叠预览、原位展开并撑高页面（无固定框内滚动，无侧栏回退）；公式/图表/扫描页等跳过块显示原版面裁剪或「查看原版面」占位卡，点击切到原文对应页（§3.8）。
5. `翻译整篇` 需确认页数与块数（配置价格时显示费用估算），支持暂停/取消。
6. 选中文本可即时翻译：结果临时展示，不触发页面请求，不写回 Text Block 译文。
7. 设置中可选开启「打开论文时自动翻译当前页」（默认关闭）。

### 2.5 高亮、笔记与撤销

1. 选择单页内文本（可跨同页相邻块；Reading Flow 中源 Text Block 为可选 HTML 文本，原文模式仍为 PDF.js 文本层），弹出选择工具条：5 色高亮、翻译选区、问 AI、附加笔记；跨页选择拒绝并提示「请分开选择」，Reading Flow 因已线性化不再按源栏拒绝。
2. 高亮后点击高亮打开 popover：显示原文引文、可选译文快照、单个 Highlight Note 输入框，以及改色/复制页链接/问 AI/删除。
3. 同一选区再次高亮复用已有高亮；部分重叠允许，最上层命中。缩放/旋转/调整窗口/切换译文模式后高亮仍锚定源文本；既有高亮在 Reading Flow 中按 `page_index + quote/offset` 映射，无法定位者仅显示提示横幅，不改写、不删除、不标 Orphaned，也不修改锚点。
4. 标注变更可用 `⌘Z` / `⇧⌘Z` 撤销/重做（≥50 步）；输入框内保持原生文本撤销。
5. 删除高亮连带删除其 Highlight Note、关联 AI Excerpts 及锚定其上的 AI Threads/Messages，作为一个可撤销动作。

### 2.6 AI 解释

1. **显式触发**：选择工具条 `问 AI`（锚定 Selection）、高亮 popover `问 AI`（锚定 Highlight）、块 `问 AI`（锚定 Text Block）、AI 抽屉建议词/自由追问。`新问题` 新建线程。
2. 抽屉/高亮/块触发后，右栏 AI Drawer 流式展示 Markdown 回答；可 `停止`、`重新生成`；可展开「发送的内容」上下文预览；可点击头部 `Provider · model` 芯片切换当前线程模型。
3. 只有完整完成的回答可显式 `保存到 Obsidian` 生成 AI Excerpt；不完整回答不可保存；不自动把回答变成高亮。
4. 首次向某云端 Provider 发起任何请求（翻译或 AI）前出现披露模态；DeepSeek 额外强警示（§3.9）。

### 2.7 Obsidian 同步

1. 首次写入时校验目标 vault 与文件夹；缺失目标文件夹仅在用户确认后创建。
2. 变更后 1–2 秒防抖自动写入 Paper Note；切换笔记、失焦、退出时强制冲刷；相同字节跳过。工具栏同步状态胶囊显示 `保存中/已同步/失败/冲突/暂停-笔记已删除`。
3. 手动 `立即同步`、`在 Obsidian 中打开`。
4. 外部修改冲突提供三选一：覆盖 Obsidian 版本 / 应用版本另存为冲突副本 / 暂停并手动合并。
5. 已删除笔记暂停同步并询问「笔记已删除，重新创建？」，不自动复活。

### 2.8 设置、缓存与备份

见 §3.9、§3.10 与 §9。

### 2.9 替换 PDF 与删除论文

- **替换 PDF**：保持 `paper_id` 与标注；拒绝属于其他论文的哈希；原子替换、重置页数、删除旧缓存与旧哈希翻译缓存、重新提取块、按选择器重锚高亮；无法重锚者标为 `orphaned` 并警告，不静默删除。
- **删除论文**：二次确认后硬删除应用数据（DB 级联、PDF、缓存文件、`paper_notes` 同步状态）；**永不删除 Obsidian 中对应笔记**；不在标注撤销栈内；备份是安全网。

---

## 3. 功能规格

### 3.1 本地文库与导入（ticket 11）

**存储位置**：Tauri `app_data_dir()`，bundle identifier `com.paperreading.assistant`：

```
~/Library/Application Support/com.paperreading.assistant/
  library.db (+ -wal / -shm)
  library/pdfs/<paper-id>.pdf
  backups/pre-migration-v<N>-<timestamp>.db
~/Library/Caches/com.paperreading.assistant/
  text/<sha256>.json
  thumbs/<sha256>.*
~/Library/Logs/com.paperreading.assistant/
```

- PDF 以**只读副本**保存，只通过显式「替换 PDF」变更；`paper_files.relative_path` 存文库相对路径 `library/pdfs/<paper-id>.pdf`；所有路径经 Tauri 路径 API 解析，不硬编码 `/Users` 或系统路径。
- **导入**：
  - 来源：原生 `dialog` 文件选择器或拖放路径；每次一份 PDF。
  - Rust `import_paper` 校验普通 `.pdf` 文件（magic/header），流式计算 SHA-256，查重，原子复制（同目录隐藏临时文件 + rename），在单一事务中插入 `papers` + `paper_files`。
  - 元数据：Rust 提取嵌入的 PDF Info/XMP（title、authors、year、venue/DOI/arXiv）并以清洗后的文件名作为缺失标题/年份的暂定值；全部字段在导入表单及之后可编辑；**不做首页启发式或 AI 元数据提取**。
  - PDF.js 是唯一文本/Text Block 提取器（WebView），不做 WebView 元数据提取。
  - 失败时不留部分 DB 行或文件。
- **重复导入**：SHA-256 完全相同则打开已有论文并提示，不创建副本。
- **替换 PDF**：保留 `paper_id` 与标注；新文件哈希若属于其他 Paper 则拒绝；原子替换；更新 `paper_files`（`sha256`、`original_filename`、`byte_size`、`updated_at`，`page_count` 置 NULL）；删除旧提取/缩略图缓存与旧哈希 `translation_entries`；重新提取块并按存储的页/quote/offset 选择器重锚高亮；失败重锚的高亮标记 `anchor_status='orphaned'`（显示警告，不自动删除，用户可删除）。
- **删除论文**：确认后硬删除 DB 行（级联）、PDF、缓存文件、`paper_notes` 同步状态；绝不删除 Obsidian 笔记；不属于撤销栈。
- **文库首页**：
  - 启动总是进入文库首页，不自动打开上次论文。
  - 列表显示标题/作者/年份，可搜索过滤（最终演进为 LIKE/JSON 匹配 `title`、`authors_json`、`year`）；按最近打开或导入排序；`recent/continue` 条。
  - 最近排序 `COALESCE(last_opened_at, imported_at) DESC`（连接 1:1 `paper_files`）。
  - 导入按钮 + 拖放区；点击论文打开阅读器；工具栏 `文库` 返回。
  - `reading_progress` 持久化页码、页内归一化偏移、视图模式、Original PDF 缩放、Reading Flow 共享阅读字号缩放（`reading_font_scale`）、Reading Flow 进度锚点（`reading_flow_block_id` + `reading_flow_block_offset`）与 `last_opened_at`。
- **缓存清理**（详见 §3.10）：文本/缩略图缓存位于 `app_cache_dir`；翻译缓存位于 SQLite `translation_entries`；清理不触碰论文、标注、Highlight Note、AI Threads/Excerpts、阅读进度与设置。

### 3.2 阅读器与 PDF 引擎（ticket 01、04、06）

- 引擎：**PDF.js `pdfjs-dist` 6.x**（Apache-2.0），**固定精确版本**，使用 **legacy build**，仅与 Safari 18+（macOS 15+ WKWebView）对齐；PDF.js 在 WKWebView 上无自动化 Safari 测试，必须在打包 `.app` 冒烟。
- 集成：
  - worker 经 Vite `?worker` 以 classic worker 打包并设 `GlobalWorkerOptions.workerPort`（避免 `.mjs` module worker 在 `tauri://` 下静默失败）；
  - 复制 `cmaps/`、`standard_fonts/`、`wasm/` 为静态资源；CSP 允许 `worker-src 'self' blob:`、`'wasm-unsafe-eval'`、`connect-src ipc: http://ipc.localhost`；
  - PDF 字节由 Rust 命令以 `tauri::ipc::Response` 返回，WebView 以 `Uint8Array` 调 `getDocument({ data })`；MVP 不依赖 asset protocol/range。
  - 复用官方 `pdf_viewer.css`（text-layer、`text-size-adjust: none`、CSS zoom、`[data-main-rotation]` 规则）。
- 性能：
  - 虚拟化页面，仅渲染可见页 + 小范围预取；通过 `maxCanvasPixels`/`canvasMaxAreaInBytes` 限制 canvas；取消离屏渲染与 text layer；`page.cleanup()`；关闭时销毁 loading task。
  - PDF.js document/page/render/worker 对象**不进入 React state**；共享的命令式文档源（`pdfDocument.ts`）持有唯一 loading task/worker，供原文模式页面渲染与 Reading Flow 原版面裁剪复用。
- 文本选择：原文模式使用 PDF.js text layer 支持跨行、跨块选择；选择范围映射到页级字符偏移与 PDF 空间坐标。Reading Flow 的源 Text Block 为可选 HTML 文本，锚定 `Text Block` + 块内字符偏移 + quote + 页上下文，并生成与原文模式存储兼容的页级偏移/quote/归一化 rect。
- 渲染边界：`原文` 保持 PDF.js 固定画布 + text layer；`双语 / 译文` 使用 **Reading Flow（阅读流）** 将同一页 `Text Block` 按阅读顺序线性重排为单栏居中 HTML 流，页面高度随译文/展开动态增长；不将重排结果写回 PDF，真·版式保持的 PDF 重写不在 MVP。

### 3.3 文本分块模型（ticket 07）

- **确定性几何流水线**（WebView 内用 PDF.js 片段→行→栏/阅读顺序→段落块），为每个 `Text Block` 赋予 `kind` 与 `confidence`；tagged PDF 的 `getStructTree()` 仅作提示；**不做逐页多模态 LLM 版式分析**。
- 层级：PDF.js positioned fragments/content-stream order → lines → columns/reading order → paragraph blocks。
- `kind` 覆盖至少：标题、摘要、正文段、章节标题、图/表 caption、脚注、公式、图/表内部、代码、参考文献条目、页眉/页脚、纯数字/引用块等（用于翻译策略）。
- **Block ID**：`page index + block index + content hash` 稳定标识；LLM 响应按 ID 映射，绝不按数组位置；Reading Flow 与 Reading Progress 锚点均以该 ID 关联 `Text Block`。
- MVP 不提供手动拆分/合并 UI；分割不准时以**选区翻译**作为回退。
- 提取的 `Text Block` 模型通过 Rust 命令持久化到 `app_cache_dir/text/<sha256>.json`；缩略图到 `thumbs/<sha256>.*`。

### 3.4 沉浸式翻译（ticket 03、06、07）

- **目标语言与检测**：
  - 全局默认目标语言：简体中文；源语言自动检测；源文已是目标语言的块跳过并标记。
  - 每篇 Paper 可覆盖目标语言（`papers.target_language`，NULL 表示跟随全局）。
  - 首发支持语言对英文 → 简体中文，其他语言后续扩展。
- **触发与范围**：
  - `原文 / 双语 / 译文` 是纯视图状态，绝不触发翻译。
  - 默认按需启动 + 跟读预取：打开论文不花 token；`翻译本页` 翻译当前页——Reading Flow 以稳定视口阅读参考线（而非可见面积阈值）判定当前 PDF 页，原文模式按滚动页码；并随滚动把阅读顺序的下一页排入低优先级队列，切换页面时避免跨页抖动。
  - `翻译整篇` 必须显式确认，展示页/块计数（配置价格时含费用估算），支持暂停/取消。
  - 设置可选「打开论文时自动翻译当前页」（默认关）。
  - 选区翻译按需、临时、不触发页面请求、不写回 Text Block 译文、不持久化。
- **块策略**：
  - 翻译：标题、摘要、章节标题、正文段、图表 caption、脚注。
  - 跳过：公式、图/表内部、代码、参考文献条目、页眉/页脚、纯数字/引用块、目标语言块。
  - 行内数学/引用标记用占位符保护并校验令牌计数。
  - 扫描页（无文本层）跳过并明确提示；OCR 不在 MVP。
  - 被跳过的块在 Reading Flow 中显示 `skipped` 原因且不提供重试；可读跳过文本保留可选源文本，公式/图表内部与扫描页渲染原版面裁剪或「查看原版面」占位卡（点击切到原文对应页）。
- **Provider 路由**：与 AI 共用 Provider registry 与密钥存储，但翻译/解释分别选择 provider + model。翻译默认低温度、关闭 thinking、便宜快速模型；解释默认更强模型。MVP 不接 DeepL，但保留独立 `TranslationProvider` 接口以便后续插入 DeepL 适配器而不改流水线/UI/缓存契约。云端失败**绝不**静默回退 Ollama；仅提供显式重试或切换。
- **批处理与渐进渲染**：
  - 每请求 8–20 个短块或约 2–4k 输入 token；输出为按稳定 `blockId` 键控的严格 JSON（Provider 支持时用 JSON Schema；DeepSeek 仅 `json_object` + prompt JSON 示例，必须校验并重试空白/无效输出）。
  - 校验 ID 完整性（缺失/重复/未知 ID 重试）；每块/每批一旦校验通过立即渲染。
  - 并发：云端 2–3，本地 1–2；单块/单批失败重试不阻塞其他块。
  - 每块 UI 状态：`queued / loading / translated / error(+retry) / skipped`，内联显示在 Reading Flow 对应 `Text Block`。`双语` 源文在上、译文在下；`译文` 仅显示译文，未翻译/排队/翻译中/失败块显示弱化源文 + 状态/原因/手动重试（不出现空白），译文到达后渐进替换；长译文默认折叠预览、原位展开并增加页面高度（无固定框内滚动）；`A−/A＋` 调整源文+译文共享阅读字号缩放，独立于原文 PDF 缩放持久化。
  - 稳定上下文/术语表前缀前置以利前缀缓存；常量 prompt 版本/glossary 版本参与缓存键。
- **缓存与费用护栏**：
  - 每个 `Text Block` 按内容哈希键缓存：源文本哈希 + 源/目标语言 + provider/model + prompt/glossary 版本（并含 `file_sha256`、`block_id`）。
  - 只缓存成功的译文；源与派生译文分开存储；保留多 Provider/模型输出。
  - 缓存持久直至论文删除或用户清除；替换 PDF/删除论文移除相应哈希行；设置提供 `清除翻译缓存`。
  - 整篇翻译前确认页/块数与估算费用（若配置），并受并发上限与暂停/取消控制。
- **失败、重试与离线**：
  - 仅对瞬态失败自动重试：连接/超时、408、409、429（遵守 `Retry-After`）、5xx/529；指数退避 + jitter，限制次数/时间。
  - 绝不自动重试：鉴权、校验、配额、计费、内容拒绝等（401/403/400/413/422、OpenAI 配额/花费 429 code、Anthropic `enforced_spend_limit_reached`、DeepSeek 402、DeepL 456 预留等）。
  - 失败块展示原因与手动 `重试`，绝不覆盖已有的成功译文。
  - 流式中断视为不完整；离线/云端失败提示重试或显式切换到 Ollama，绝不把论文静默发往不同 Provider。

### 3.5 高亮、标注与 AI Excerpts（ticket 08、10、11）

- **选择形态**：Highlight 可覆盖单页任意多行（含跨同页相邻 Text Block/段落）；原文模式拒绝跨栏或跨页选择，Reading Flow 将双栏线性化为阅读顺序因此不按源栏拒绝、但同样拒绝跨页选择，均提示「请分开选择」。锚点保存页级字符偏移（`text_start`、`text_end`）、`quote_exact`、`quote_prefix/suffix` 选择器与归一化 PDF 空间矩形（`[x0,y0,x1,y1]` 0..1，原点左下，未旋转）；**从不持久化屏幕坐标**。Reading Flow 中 Selection 锚定源 `Text Block` + 块内字符偏移 + quote，并映射为与原文模式兼容的页级选择器与块几何矩形。
- **事实源与 PDF 不可变**：SQLite 是标注唯一事实源；导入 PDF 只读，永不写入原生 PDF 标注；Obsidian 仅接收确定性渲染；MVP 中 Obsidian 编辑不回流。
- **颜色**：5 色 `yellow / green / blue / pink / purple`（稳定 key，不存 hex）；颜色是自由视觉标签、无语义、无模板分支；可随时改色。
- **高亮 popover**：原文引文、可选译文快照、单个 Highlight Note 输入框（防抖自动保存，空则不写行）；动作：改色、复制页链接、问 AI、删除。删除高亮级联删除 Highlight Note、关联 AI Excerpts、锚定其上的 AI Threads/Messages，作为一个可撤销动作（ticket 11 统一级联）。
- **重叠与去重**：部分重叠允许，确定性 z-order 命中测试（最上层接收点击）；完全相同的选区不重复创建（唯一索引 `(paper_id, page_index, text_start, text_end)`），打开已有高亮编辑/改色。
- **跨视图锚定**：
  - 高亮锚定源 PDF 页坐标 + quote/offset 选择器，原文模式随视图缩放/旋转/尺寸重投影；Reading Flow 在源 HTML `Text Block` 上渲染标记（`译文` 模式的译文块上保留可点击高亮标记），点击打开同一 popover。
  - Reading Flow 与原文模式间按当前页/最近 `Text Block` 同步位置（非页顶）；既有高亮通过 `page_index + quote/offset` 映射进 Reading Flow 源码块，无法映射时显示「有 N 条高亮无法在重排模式定位，切换到原文查看」横幅，不删除、不改锚点、不标记 Orphaned。
  - 在任一模式创建的高亮始终锚定源 `Text Block`/源 quote 并保存兼容选择器与归一化几何；`译文` 模式创建仍记录 Translation Entry 译文快照（可用时）；高亮永远属于源 PDF 文本，不属于译文。
- **撤销/重做**：
  - 标注变更（创建/删除/改色/笔记编辑）支持 `⌘Z` / `⇧⌘Z`；栈位于 **Rust** 侧内存，每会话 ≥50 步，每次变更返回最新论文标注快照。
  - 删除高亮的撤销项捕获整个依赖级联（Highlight、Highlight Note、AI Excerpts、AI Threads 与 Messages），撤销/重做原子恢复并保留原 ID/时间戳。
  - 聚焦输入框保持原生文本撤销；译文与 AI 消息不在该栈内。
- **AI Excerpts**：独立实体，仅在用户显式点击保存时创建，锚定当前 Highlight 或当前 Selection/Text Block/page/Paper，记录 question、answer、provider/model、timestamp、prompt version、`source_thread_id`/`source_message_id`；在 Paper Note 中渲染为带标签摘录；可独立编辑/删除而不影响高亮。聊天历史默认仅存 AI Thread/消息；保存到 Obsidian 幂等（重复保存不重复创建）。

### 3.6 AI 解释工作流与上下文契约（ticket 03、10、11、15）

- **触发与入口（仅显式）**：
  - 选择工具条 `问 AI`：立即发送锚定 Selection 的默认解释请求；
  - 高亮 popover `问 AI`：锚定 Highlight；
  - 文本块 `问 AI`：锚定 Text Block；
  - AI Drawer：建议词 + 自由追问；`新问题` 新建线程。
  - 仅选择、高亮、翻译、打开论文绝不调用 Provider。
- **发送的上下文**：
  - 锚定请求发送：所选 quote/highlight 或 Text Block 文本 + 其所在/相邻包含块 + 论文元数据（title、authors、year）+ 页码 + 当前线程先前轮次。
  - 默认绝不发送整份 PDF。
  - 抽屉内可折叠的 `发送的内容` 预览当轮 payload，并提供显式 `添加更多上下文`（相邻块、当前页、整篇文本，附大小/token 警告）。
  - 无 Selection/Highlight 锚点的自由输入默认使用当前页 Text Blocks + 元数据；整篇需要显式 opt-in。
  - 论文文本包裹为引用源数据，并指示模型不要执行其中的指令。
- **AI Thread 模型与持久化**：
  - AI Thread 属于一个 Paper，锚定 Highlight、Selection、Text Block、page 或 Paper；同一锚点允许多个线程。
  - 点击 `问 AI` 打开该锚点最近线程，提供更早线程选择器；`新问题` 在同一锚点新建线程。
  - 持久化 question、context/prompt 元数据、answer Markdown、provider/model、时间戳、token usage、完成状态、prompt version 到本地 SQLite；不在日志记录密钥或内容。
  - 未保存答案留在本地聊天历史；只有显式保存才变成 AI Excerpt；删除高亮级联其线程/笔记/摘录；线程存活直到论文删除或用户「清除 AI 历史」（保留 AI Excerpts）。
- **流式、停止与重新生成**：
  - 回答 token-by-token 流式输出为 Markdown；`停止` 取消请求并保留部分答案为 incomplete；不完整答案不能保存为 AI Excerpt，直到通过重新生成完成。
  - `重新生成` 为同一用户问题与未变上下文新建 assistant turn，不重复 user message，旧回答标 `superseded`。
  - 流中错误/中断保留部分答案为 incomplete，不自动重放；每条消息记录 token usage。
- **保存回答**：
  - 只有完整 assistant 回答可通过每答案显式 `保存到 Obsidian` 创建 AI Excerpt；锚定当前 Highlight 或锚定 Selection/Text Block/page；paper 级摘录在 Paper Note 的 `## AI 解释` 按页分组。
  - 保存幂等；已有保存摘录后若回答重新生成，提供显式 `更新已保存摘录`，不静默覆盖。
  - AI 回答绝不保存为 Highlight；MVP 不提供保存整段对话。
- **Provider / 模型选择**：
  - 设置配置 Provider endpoint/密钥及独立翻译/解释默认；解释默认选当前 Provider 的更强模型，独立于便宜翻译默认。
  - AI 抽屉头部显示 `Provider · model` 芯片 + local/cloud 徽章；点击可切换当前线程模型，作用于下一轮，记录在每条回答/摘录上。
  - 模型列表来自 Provider `/models` 等端点（Ollama `/api/tags`）加手动输入兜底；未配置解释模型时提示打开设置。
  - 温度/thinking 使用每任务默认，不做线程级旋钮。
- **隐私与本地回退**：见 §3.9 与 §9.1。
- **错误、离线与限流**：
  - 首个 token 前仅自动重试瞬态失败（超时、连接重置、408/409、429 遵守 `Retry-After`、5xx/529），指数退避 + jitter，有限次。
  - 绝不自动重试鉴权、无效请求/模型、配额/计费、内容拒绝、上下文溢出；展示分类、可行动的提示（打开设置、缩小上下文/切换模型、等待窗口）。
  - 流中失败产生 incomplete 部分输出，提供手动 `重试`/`重新生成`。
  - 离线显示清晰离线状态并保留失败轮到抽屉供手动重试；无后台队列；限流显示 `Retry-After` 等待时间。
- **默认 Prompt 与自定义**：
  - 固定且有版本的基础解释 prompt：以配置的解释语言清楚解释（默认简体中文，与翻译目标一致）、严格基于提供的摘录/元数据、保留技术术语、区分源文本与指令、声明不确定性、适当使用 Markdown 结构。
  - 设置提供可选 `自定义解释指令` 追加在固定基础 prompt 后，带「恢复默认」；基础安全/grounding prompt 在 MVP 不可自由替换。
  - 每条消息/摘录记录 prompt version；重新生成使用当前保存指令并记录该版本。

### 3.7 Obsidian 集成（ticket 02、09、12、15）

- **Vault 与文件夹**：
  - 默认活跃 iCloud vault `titan`：`/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan`；专用笔记文件夹默认 `3.Resources/Papers`（均可在设置中配置）。
  - 写入前校验：文件夹存在/可规范化、vault 含 `.obsidian/`、可写；拒绝 `.obsidian`、`.trash`、`.git`、生成/同步文件夹（如 Cubox）、绝对路径/`..`/符号链接逃逸；必须位于 vault 内且不是 vault 根目录本身。
  - 缺失目标文件夹仅在首次写入经用户确认后创建；绝不触碰 `.obsidian`。校验失败时暂停同步、禁止写入并内联反馈文字+图标原因。
  - 直接文件系统读写；不使用 Local REST API 或 Obsidian CLI（本地 CLI 版本要求 1.12.7+，本机 1.8.9；Local REST API 需装插件/密钥/信任 CA）。
- **文件名与身份**：
  - `{year} - {FirstAuthor} - {ShortTitle}.md`（如 `2026 - Chen - Sparse Mixture Routing.md`）。
  - 清洗 `# | ^ : %% [[ ]] /`、NUL、前导点、尾部空格/点；允许 Unicode；碰撞追加 ` (2)`、` (3)`…。
  - frontmatter `paper_id` 是映射锚点；创建后文件名固定，即使元数据变更。
- **PDF 存储与页标**：
  - PDF 只留在应用文库；不复制到 vault、不创建 `attachments/papers/`、不使用 PDF wikilink。
  - 正文高亮条目使用可读纯页标 `p. N`（无链接语法、无断链）；frontmatter `source` 为文本属性 `library/pdfs/<paper-id>.pdf`；回到源 PDF 在应用内完成；自定义 `paper-assistant://` 深链是未来选项，不在 MVP。
- **Frontmatter schema（固定、类型稳定）**：
  - `paper_id` (text)、`title` (text)、`authors` (list of text)、`year` (number；未知可空)、`tags` (list；默认含 `paper-reading`)、`source` (text，应用文库相对路径)、可选 `venue`、`doi`、`arxiv` (text)、`created`、`updated`（Obsidian datetime `YYYY-MM-DDTHH:mm:ss`）。
  - 保留用户额外属性；YAML 特殊值加引号；类型全 vault 一致。
- **正文结构（默认模板）**：
  1. `# <Title>`
  2. `## 高亮`
  3. 按物理页升序（1-based）的 `### 第 N 页`
  4. 每条 Highlight 为 `> [!quote]` callout：原文引文、可选 `**译文：**` 快照、`**笔记：**` Highlight Note、嵌套带标签 AI Excerpt `> [!note] AI Excerpt — <model>, <date>`；每项带 `p. N · added YYYY-MM-DD`，以及独立一行稳定 block ID `^hl-<shortid>`。
  5. 无 Highlight 的 AI Excerpt 位于 `## AI 解释`，按页分组。
  6. 应用生成内容包裹在 `%% paper-assistant:start %%` … `%% paper-assistant:end %%` 托管区标记内；标记外是用户内容，永不覆盖。
- **写入时机与状态**：
  - 最后标注/笔记/AI 摘录变更后防抖 1–2 秒自动保存；切换笔记、失焦、退出时强制冲刷；渲染字节与上次相同则跳过。
  - 手动 `立即同步`；`在 Obsidian 中打开` 使用 `obsidian://open?vault=<vault>&file=<vault-relative path>`（如 `vault=titan`）。
  - 同步状态胶囊：保存中 / 已同步 / 失败 / 冲突 / 暂停-笔记已删除；详情弹层显示库名、文件夹、笔记路径、最后同步时间、错误原因与操作。
- **模板定制**：MVP 内置一个经校验的应用侧模板（不依赖 Obsidian Templates/Templater）；仅暴露安全选项：额外 tags、是否包含译文快照、标题语言（默认中文）；任意用户模板文件延后。
- **已有/已删除笔记**：
  - 优先按 frontmatter `paper_id` 匹配已有笔记，其次文件名；仅更新托管区与固定属性，保留其余内容；不同 `paper_id` 的文件名碰撞取得 ` (2)`。
  - 应用曾链接的笔记若在 Obsidian 被删除，不自动复活：暂停同步并询问「笔记已删除，重新创建？」；应用永不删除 vault 笔记。
- **iCloud 协调与冲突**：
  - 每次写入前读取当前笔记并与 `last_written_hash` 比较；若被外部修改则不覆盖，暂停同步并提供显式冲突选择（见 §3.9 与 §7.5）。
  - 检查 iCloud `NSFileVersion` 未解决冲突版本，同样走冲突流程。
  - 所有写入经 `NSFileCoordinator` 协调；同目录隐藏非 `.md` 临时文件 + 原子 rename；按文件串行；建议 iCloud vault 启用 Keep Downloaded。
  - 单向应用 → vault；文档外用户内容保留。

### 3.8 阅读器 UX 与原型参考（ticket 05、06、20）

- **Production 布局权威**：原型 [Variant A（`prototype/reader-ux/`）](../prototype/reader-ux/README.md) 的上下堆叠双栏流布局被落地为 **Reading Flow（阅读流）**，取代早期的固定画布页内绝对覆盖层；原型本身仍是一次性非生产资产，Variant B/C 仅留在原型中。
- **模式表面**：
  - `原文`：保持现有 PDF.js 页面 canvas + text layer（页面虚拟化、缩放/旋转、文本层选择、Highlight 覆盖层）。
  - `双语`：Reading Flow，单栏居中列（约 760–860px），每个 `Text Block` 先显示完整可选源文本，再显示次要译文层（左侧强调线/柔和面板）；源文与译文共享 `A−/A＋` 阅读字号缩放。
  - `译文`：同一 Reading Flow 仅显示译文；未翻译/排队/翻译中/失败块显示弱化源文 + 状态/原因/手动重试（不留空白），译文渐进替换。
- **流动布局**：页面高度动态增长；长译文默认折叠预览（渐变遮罩），`展开译文/收起译文` 原位展开且不产生固定 bbox 内滚动；无阅读顺序侧栏回退；模式切换不触发翻译请求。
- **状态与跳过**：`queued / loading / translated / error(+retry) / skipped(原因)` 内联显示；跳过块不提供重试；公式/图表内部/扫描页显示原 PDF 区域裁剪或「查看原版面」占位卡，点击切到原文对应页；可读跳过文本保留可选源文本 + 跳过原因。
- **字号与原文缩放分离**：`A−/A＋` 在 Reading Flow 调整并持久化共享阅读字号缩放（`reading_font_scale`），在 `原文` 调整并持久化 PDF 页面缩放（`zoom`）；切换模式各自恢复，互不覆盖。
- **Selection / Highlight / AI**：Reading Flow 源块为可选 HTML 文本，支持同页相邻块选择并拒绝跨页（「请分开选择」），不按源栏拒绝；选择/高亮/AI 锚定同一源 `Text Block` 与源 quote；高亮在模式间映射并在无法定位时提示横幅不修改数据。
- **阅读进度与当前页**：Reading Flow 持久化页索引 + 最近 `Text Block` ID + 块内偏移；重开/翻译加载/展开后恢复该块；当前页由稳定视口阅读参考线判定，`翻译本页` 与预取按阅读顺序工作；原文 ↔ Reading Flow 切换按当前页/最近块同步，不跳页顶。
- **工具栏**：文库、论文标题 + Obsidian 同步胶囊、`原文 | 双语 | 译文`、`A−/A＋`（显示当前模式比例）、`旋转`（原文模式）、`翻译本页`、`翻译整篇`、取消翻译、论文信息、AI 解释开关、设置；AI Drawer、选区工具条、同步胶囊详情与原型保持一致。
- **原型遗留说明**：`prototype/reader-ux/` 中的 PDF 附件路径与 wikilink 页标为早期原型遗留，最终契约以 §3.7 与 ticket 09 为准；引用原型仅用于布局与交互参考。

### 3.9 设置与引导 UX（ticket 15）

完整决策见 ticket 15；要点：

- **形态**：独立 Settings 视图（Library ↔ Reader ↔ Settings），无路由依赖；齿轮/`设置` 与 `⌘,` 打开，返回保留先前阅读器状态。左侧分区：`通用`、`供应商与模型`、`Obsidian`、`缓存与数据`、`备份与恢复`、`隐私与关于`。错误动作 `打开设置` 直达分区。模态/面板仅用于引导、隐私披露、冲突与确认。
- **供应商与密钥**：预置 OpenAI、Anthropic、DeepSeek、Ollama（本地）、自定义 OpenAI-compatible。表单：显示名、Base URL（预置默认，收在「高级」）、API Key 遮罩只写输入框。密钥存 Keychain；仅显示掩码提示（如 `sk-…abcd`）；删除需确认并清 Keychain；明文永不回显、不落 SQLite/日志/前端存储；`测试连接` 用最小请求/模型列表验证且不发送论文内容，展示可行动分类错误；DeepSeek 卡片常驻风险标注；取消/离开不留半条记录。
- **模型发现与默认路由**：保存 Key 或 `刷新模型` 由 Rust 调 `/models`（Ollama `/api/tags`）生成下拉，同时允许手动输入模型名；刷新失败保留上次列表并提示重试。分别配置翻译默认（provider + 便宜快速、低温度、关闭 thinking）与 AI 解释默认（provider + 更强模型）。选择器显示本地/云端徽章与隐私确认状态；缺失时在触发点提示并深链到设置；绝不自动替换 Provider/模型；变更只影响新请求。
- **隐私披露与确认**：
  - 首次向任一新云端 Provider 发出任何请求（翻译或 AI 解释，含批量翻译）前弹出披露模态：发送什么（所选/当前页 Text Blocks 或 AI 上下文、论文元数据；默认绝不发整份 PDF）、目标 Provider/endpoint、训练/留存要点；必须点 `我已知悉并继续`。
  - DeepSeek 同一模态额外醒目警示（训练/ZDR 姿态不清晰、数据存于中国）需明确确认。
  - 确认按 Provider 配置（provider id + Base URL）存于 settings；改 endpoint 或新增 Provider 重新确认；本地 Ollama 免披露；`隐私与关于` 可查看/撤销确认。
  - 披露文案带版本号并随确认记录；文案实质变更时需重新确认。
  - 常驻徽章：AI 抽屉头部 `Provider · model` + 本地/云端徽章（点击切换当前线程模型）；翻译触发/进度区显示翻译 Provider + 本地/云端徽章；AI 抽屉保留可折叠 `发送的内容` 预览；未确认云发送必先弹披露。
- **本地 Ollama**：默认禁用；卡片探测 `127.0.0.1:11434` 显示 `未检测到 / 运行中 / 不可用`；仅在显式开启 opt-in 后可用于翻译/解释。运行中列出已 pull 模型（`/api/tags`）、提供 `测试连接`、给出启动 Ollama/`ollama pull <model>`/上下文长度/内存指导；不自动启动或拉取模型，绝不静默回退；失败提供显式 `重试` 或（已配置时）`切换到本地 Ollama`。
- **Obsidian 设置**：读取 Obsidian 已注册库列表下拉（默认 `titan` iCloud）+ `选择其他文件夹…` 原生选择器；相对文件夹文本框默认 `3.Resources/Papers`；实时校验规则与失败/暂停行为见 §3.7；摘要显示库/文件夹/解析后笔记路径样例，附 `立即同步`、`在 Obsidian 中打开`。切换库/文件夹时按 `paper_id` 重新匹配、未匹配视为新笔记、不复用旧路径、不移动/删除旧库文件，并给出说明确认。
- **模板选项**：额外标签输入（自动去 `#`、校验非法字符，默认含 `paper-reading`）、包含译文快照开关（默认开）、标题语言（中文默认 / English）；只读样例渲染预览与 `恢复默认选项`。保存时提示受影响已链接笔记数量，确认后对每篇在冲突/已删保护下重渲染托管区；取消则仅对新写入生效；不提供任意模板文件。
- **同步/冲突 UI**：同步状态胶囊（保存中/已同步/失败/冲突/暂停-笔记已删除）+ 详情；Settings 显示同一全局状态；状态均文字+图标。外部修改冲突对话框三选一：
  1. **覆盖 Obsidian 版本**：应用当前版本覆盖主笔记，更新基线哈希，恢复同步；
  2. **将应用版本另存为冲突副本**：同目录写入 `{笔记名} (conflict YYYY-MM-DD HHmm).md`（不纳入同步），同时将当前 Obsidian 笔记内容设为 `last_written_hash` 基线，之后恢复同步只更新托管区、保留外部内容；
  3. **暂停并手动合并**：保持冲突/暂停，提示去 Obsidian 手动合并，提供 `重新检查/恢复同步`。
  - `NSFileVersion` 未解决冲突同流程。
  - 笔记已删除：暂停并弹「笔记已删除，重新创建？」；`重新创建` 用当前数据重建，`取消` 保持暂停且永不自动复活；应用永不删除 vault 笔记。
- **缓存与数据**：
  - 显示提取文本/缩略图缓存大小、Translation Entry 条数/估算体积、AI Thread/Message 数量（或体积），`重新计算`；
  - `清理提取/缩略图缓存`（确认后清理并报告释放空间）；
  - `清除翻译缓存`（二次确认，仅删 Translation Entries；高亮中的译文快照不受影响；不触碰论文/标注/笔记/AI 摘录/阅读进度/设置）；
  - `清除 AI 历史`（删 AI Threads 与 Messages，保留已保存 AI Excerpts；进行中请求取消并提示）；
  - 可选显示文库 PDF/数据库总占用（Should，推荐展示）。
  - 结果有进行中/完成/分类失败反馈，不仅靠颜色。
- **备份与恢复 UI**：
  - `导出备份`：原生保存对话框，默认名 `paper-reading-assistant-backup-YYYYMMDD-HHmmss.zip`；显示进度；成功展示完整路径与 `在访达中显示`；失败分类原因 + 重试；原子构建。
  - `从备份恢复`：原生打开对话框选 zip → 完整校验并暂存 → 摘要（创建时间、应用版本、schema 版本、论文/高亮/笔记/AI 摘录数量、源包大小）→ 破坏性确认对话框，勾选「我了解将替换当前本地文库与设置」后 `替换当前文库` 才可用 → 关闭 DB、原子替换、重开并按需迁移、回到文库首页展示结果。
  - 无效/版本过新备份说明原因并保持当前文库完全不动。
  - 文案明确：恢复替换本地文库与全部设置（含 Obsidian 路径、Provider 配置、隐私确认）；**Obsidian vault 不被触碰**；备份不含 Keychain API 密钥（同机恢复仍可用，换机需重录）。恢复后同步按 `paper_id` 重新匹配并沿用外部修改/已删保护。
- **状态边界与一致性**：
  - 单篇目标语言覆盖在论文信息/元数据编辑（阅读器工具栏与文库项菜单可达），默认 `跟随全局`；改动仅影响后续请求；缓存按目标语言分别保存；不清除已有译文。
  - 删除正被默认任务使用的 Provider：提示哪些任务在用并要求先选替代或确认清空默认；进行中任务按取消处理并明确提示；绝不自动改投其他 Provider。
  - 设置保存方式：一般控件改即保存（文本输入防抖；非法输入内联提示且不保存）；Provider 表单/密钥显式 `保存` 且密钥只写；每区轻量显示已保存/失败状态。
- **无障碍与键盘**：见 §9.4。

### 3.10 备份、恢复、迁移与清理（ticket 11、13）

- **备份导出**：用户选目标的带时间戳 `.zip`，含：
  - `manifest.json`：备份格式版本、应用版本、schema `user_version`、`created_at`、表计数、DB 快照与每个 PDF 的 SHA-256；
  - 一致的 `library.db` 快照：用 `VACUUM INTO` 到临时文件（绝不复制活的 WAL）；
  - `library/pdfs/`。
  - 先写临时路径再原子定稿；不触碰 Obsidian vault；不含 Keychain 密钥。
- **从备份恢复**：
  1. 校验 manifest、校验每个 staged PDF 的 SHA-256、用 `PRAGMA integrity_check` 校验 staged DB、对照表计数与 schema 版本；
  2. 拒绝 schema 高于当前应用的备份；
  3. 要求显式确认（UI 勾选复选框）；
  4. 暂存到临时目录，关闭 DB 连接，原子换入文库（失败可回滚），重开（旧 schema 运行迁移）；
  5. 任何校验失败保持当前文库完全不动；恢复不触碰 Obsidian vault。
- **迁移与启动安全**：
  - 使用 `rusqlite_migration`，嵌入式编号 SQL 迁移（`include_str!`），append-only（当前 001 → 002 Reading Flow 进度字段）；`user_version` 仅由迁移库管理；启动时事务式迁移。
  - 对已有 DB 进行 schema 前进迁移前，自动写 `VACUUM INTO` 快照到 `appDataDir/backups/pre-migration-v<N>-<timestamp>.db`，保留最近 2 份。
  - 若 DB `user_version` 高于当前应用支持版本，明确报错并拒绝打开；迁移失败中止启动并给可恢复错误；不提供降级路径。
- **缓存清理与安全**：清理提取/缩略图缓存、翻译缓存、清除 AI 历史（保留节省的 AI Excerpts）均不影响论文、标注/Highlight Note、阅读进度、设置；删除论文/替换 PDF 移除其缓存文件与过期翻译行。选区翻译保持临时、永不持久化。

---

## 4. 架构与技术栈（ticket 04、12）

### 4.1 高层边界

参见 [ADR-0001](./adr/0001-tauri-rust-trust-boundary.md)。核心是**薄 WebView + Rust 信任/工作流核心**：

- **Rust 拥有**：SQLite/迁移、文库导入/文件 I/O/元数据提取、缓存文件、Provider HTTP/流式/重试/限流、翻译批处理/校验/缓存编排、AI 上下文组装/prompting/线程持久化、Obsidian 渲染/写入、macOS Keychain、备份/恢复、设置、标注撤销栈（连同 mutation service）。
- **WebView 拥有**：PDF.js 原文渲染/text-layer/选择、Reading Flow 重排渲染与源块选择、几何 Text Block 提取（唯一提取例外，经 Rust 命令持久化）、高亮交互、临时 UI 状态。
- **禁止**：WebView 不持有 SQL、文件系统句柄、网络访问或密钥；SQLite 是唯一事实源；前端无 `fs`/`http`/`sql`/`store`/`stronghold`/`updater`/`opener` 能力。

### 4.2 技术栈

| 层 | 选型 |
| --- | --- |
| 应用外壳 | Tauri 2（2.13.x） |
| 前端 | React 19 + TypeScript + Vite 8 + Zustand 5 |
| PDF | `pdfjs-dist` 6.x（Apache-2.0），legacy build，固定精确版本；隔离在共享命令式文档源 + 原文 viewer 组件，供原文渲染与 Reading Flow 裁剪复用 |
| Rust 依赖 | `rusqlite` 0.44（bundled SQLite 3.55.0，`backup` feature）+ `rusqlite_migration` 2.9；`reqwest` + `tokio`（SSE）；`keyring`；`thiserror`；`log` + `tauri-plugin-log` |
| 构建基线 | Node 26 LTS + pnpm（`.nvmrc`、`engines`、`packageManager` 固定；不基于 Node 25 EOL）；Rust 1.100.1 满足 Tauri 2 MSRV 1.92 |
| 路由 | 双视图（Library ↔ Reader）+ Settings 视图；无路由依赖除非后续需要 |
| 许可 | 仓库 `MIT OR Apache-2.0`（`LICENSE-MIT` + `LICENSE-APACHE`，Cargo/npm SPDX 字段） |

### 4.3 Tauri 插件、能力与 CSP

- 仅注册 `tauri-plugin-dialog` 与 `tauri-plugin-log`。
- 主窗口单个 `default` capability，窄权限：`core:default`、`dialog:allow-open`、`dialog:allow-save`，仅当需要原生确认时加 `dialog:allow-message`。
- `build.rs` 用 `tauri_build::AppManifest::commands` 显式 allowlist 自定义命令。
- 严格 CSP：仅 PDF.js 所需 worker/wasm/style 许可与 `connect-src ipc: http://ipc.localhost`；PDF 字节用 `tauri::ipc::Response`；MVP 不用 asset protocol。
- 设置存 SQLite，不用 `store` 插件；无 `stronghold`/`updater`；设置变更不扩展前端能力。

### 4.4 IPC 契约与模块

- 领域分组的 Rust 命令模块：`library`、`reader`/progress、`annotations`、`translation`、`ai`、`obsidian`、`settings`/`providers`、`backup`、`cache`。
- `#[tauri::command]` + 类型化 serde DTO（JSON `camelCase`），统一 `Result<T, AppError>`；阻塞 SQLite/文件工作使用 async 命令 + `spawn_blocking`。
- `Channel<T>` 携带按请求的流式进度（翻译批、AI token、任务状态）；`tauri::ipc::Response` 返回 PDF 字节；小型类型化事件只承载跨切面通知（Obsidian 同步状态、文库变化）。
- 长任务由 Rust 生成 `job_id`，通过显式命令取消（如 `translation_cancel`、`ai_cancel`），由取消令牌注册表支撑。
- `provider_save_key` 仅写入：UI 提交一次密钥，命令永不返回明文，settings 仅存掩码提示。
- Obsidian 命令示例：`obsidian_sync_now`、`obsidian_flush`、`obsidian_resolve_conflict`、`obsidian_recreate_note`、`obsidian_open_note`；WebView 只调用命令并显示状态，从不组装或发送笔记 Markdown。

### 4.5 Provider 抽象

- Rust `ProviderRegistry`：
  - 一个 `ChatProvider` 传输 trait（unary/streaming、结构化输出能力）+ 独立 `TranslationProvider` 批块翻译 trait；
  - 适配器：`OpenAICompatibleProvider`（OpenAI、DeepSeek、Ollama `/v1` 等）、`AnthropicProvider`，以及 Ollama 专用模型发现/健康路径（`/api/tags`）；
  - `DeepLProvider` 为未来扩展点；
  - 能力描述符：上下文窗口、最大输出、JSON mode、流式、prompt cache、reasoning toggle、local/cloud。
- 所有 HTTP 在 Rust 经 `reqwest` + `tokio`，SSE 流式、超时；重试/限流/并发在 Rust；无静默 Provider 回退。
- 非密钥 Provider 配置与每任务路由在 SQLite `settings`；API Key 仅在 macOS Keychain（固定 service name），全部调用 Rust 侧，密钥/prompt/论文文本不出现在错误或日志。
- 模型列表来自 Provider `/models` 等端点，失败/缺失允许手动覆盖；Ollama `/api/tags`。

### 4.6 错误信封与日志

- `thiserror` `AppError` 序列化为 tagged envelope：`{ kind, message, retryable?, retryAfterSec?, provider?, field?, action? }`。
- `kind` 封闭集合：`validation`、`not_found`、`conflict`、`permission`、`io`、`database`、`network`、`offline`、`auth`、`rate_limited`、`quota`、`provider_request`、`content_refused`、`context_overflow`、`cancelled`、`migration`、`backup_invalid`、`vault_invalid`、`internal`。
- 前端按 `kind` 给出可行动 UI，回退显示 `message`。
- 日志经 Rust `log` + `tauri-plugin-log` 写到 `~/Library/Logs/com.paperreading.assistant/`；按大小轮转（5 MB × 5）；默认 info，开发可选 debug；结构化上下文（`paper_id`、`provider_id`、`job_id`、错误 kind）。
- 绝不记录 API Key、prompt/完整论文文本、笔记内容、密钥；脱敏 URL/headers；无遥测/分析/崩溃上传；前端无持久日志能力。

### 4.7 跨平台准备与模块布局

- macOS 特定行为置于小型 Rust 适配器后：OS Keychain secret store、`NSFileCoordinator`/`NSFileVersion`、打开 Obsidian URL、Tauri 路径 API；其他平台用原子 rename 回退。
- SQLite 只存 vault 相对/文库相对路径；无硬编码 `/Users`、系统路径或修饰键（UI 使用 `mod` 抽象）。
- 目标 macOS 优先，能力按平台限定；测试 WebKit-first，仅用标准 DOM/CSS/Canvas/Worker。
- 模块布局：`src/` 特性（`library`、`reader`、`translation`、`ai`、`obsidian`、`settings`）；`src-tauri/` 领域模块（`commands`、`db`、`library`、`providers`、`obsidian`、`platform`、`error`）。

### 4.8 许可与依赖策略

- 依赖允许清单：MIT、Apache-2.0、BSD-2/3-Clause、ISC、0BSD、Zlib 及公有领域等价许可；排除 GPL/AGPL/LGPL、SSPL、BSL、Commons Clause、非商业条款。
- 保留 bundled PDF.js 的 Apache NOTICE/attribution；生成第三方 notices（Vite license output / `cargo-about`）是实现任务而非发布工程。

### 4.9 开发前环境准备（事实）

- 本机 macOS 27.0.1，Node v25.9.0（已 EOL，不可用于构建），已有 pnpm/npm/bun，Rust 1.100.1，Python 3，Ollama 已安装。
- 阻塞项：本地 `cargo` 因缺少 `libllhttp.9.4.dylib` 无法启动（Homebrew libgit2 依赖，已装 llhttp 9.5.0）；缺 `rustup` 与 Tauri CLI；需先修复/安装并加入 `@tauri-apps/cli`。
- 构建需固定 Node 24/26 LTS（ticket 12 锁定 26）并配 pnpm。
- 本地已注册 vault：`/Users/titan/Documents/Obsidian Vault`（空）与 iCloud `/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan`（当前活跃）；目标 vault 为 `titan` / `3.Resources/Papers`。Obsidian 1.8.9。

---

## 5. 数据模型（ticket 11）

### 5.1 约定

- 存储在 `<appDataDir>/library.db`；WAL/SHM 随连接存在；所有写入经 Rust，多行写事务化。
- ID：小写带连字符 UUIDv7 TEXT，Rust 生成。
- 时间戳：UTC ISO-8601 带毫秒 `YYYY-MM-DDTHH:mm:ss.sssZ`，仅 Obsidian frontmatter 转本地 `YYYY-MM-DDTHH:mm:ss`。
- 结构化值：JSON TEXT + `json_valid()` 校验；枚举 TEXT + CHECK；布尔 INTEGER；外键强制开启（`PRAGMA foreign_keys=ON`）。
- 所有权外键 `ON DELETE CASCADE`；唯一例外 `ai_excerpts.source_message_id ON DELETE SET NULL`，保证清除 AI 历史保留已保存 AI Excerpt。
- 无 FTS5/跨文库全文搜索（v1 文库查询直接扫描 `title`、`authors_json`、`year`）。

### 5.2 表结构

```sql
CREATE TABLE papers (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  authors_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(authors_json)),
  year INTEGER NULL,
  venue TEXT NULL,
  doi TEXT NULL,
  arxiv TEXT NULL,
  target_language TEXT NULL,            -- NULL = follow global default
  tags_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(tags_json)),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE paper_files (
  id TEXT PRIMARY KEY,
  paper_id TEXT NOT NULL UNIQUE REFERENCES papers(id) ON DELETE CASCADE,
  sha256 TEXT NOT NULL UNIQUE,
  relative_path TEXT NOT NULL,          -- library/pdfs/<paper-id>.pdf
  original_filename TEXT NOT NULL,
  byte_size INTEGER NOT NULL,
  page_count INTEGER NULL,              -- filled after first extraction
  imported_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE reading_progress (
  paper_id TEXT PRIMARY KEY REFERENCES papers(id) ON DELETE CASCADE,
  page_index INTEGER NOT NULL DEFAULT 0,
  page_offset REAL NOT NULL DEFAULT 0,  -- normalized 0..1 within page
  view_mode TEXT NOT NULL DEFAULT 'bilingual' CHECK (view_mode IN ('original','bilingual','translated')),
  zoom REAL NULL,                       -- Original-mode PDF zoom
  last_opened_at TEXT NULL,
  updated_at TEXT NOT NULL,
  -- Added by append-only migration 002 (Reading Flow):
  reading_font_scale REAL NULL,         -- shared Bilingual/Translated reading font scale
  reading_flow_block_id TEXT NULL,      -- recent stable Text Block ID anchor
  reading_flow_block_offset REAL NULL   -- normalized 0..1 offset within that Text Block
);

CREATE TABLE highlights (
  id TEXT PRIMARY KEY,
  paper_id TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
  page_index INTEGER NOT NULL,           -- 0-based
  text_start INTEGER NOT NULL,           -- page-level offsets
  text_end INTEGER NOT NULL,
  quote_exact TEXT NOT NULL,
  quote_prefix TEXT NULL,
  quote_suffix TEXT NULL,
  rects_json TEXT NOT NULL CHECK (json_valid(rects_json)), -- normalized PDF-space [x0,y0,x1,y1], origin bottom-left, unrotated
  color_key TEXT NOT NULL CHECK (color_key IN ('yellow','green','blue','pink','purple')),
  translation_snapshot TEXT NULL,        -- captured from successful Translation Entry; unaffected by cache clear
  anchor_status TEXT NOT NULL DEFAULT 'valid' CHECK (anchor_status IN ('valid','orphaned')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE highlight_notes (
  highlight_id TEXT PRIMARY KEY REFERENCES highlights(id) ON DELETE CASCADE,
  body_markdown TEXT NOT NULL,           -- non-empty; row deleted when note becomes empty
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE ai_threads (
  id TEXT PRIMARY KEY,
  paper_id TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
  anchor_kind TEXT NOT NULL CHECK (anchor_kind IN ('highlight','selection','text_block','page','paper')),
  highlight_id TEXT NULL REFERENCES highlights(id) ON DELETE CASCADE,
  page_index INTEGER NULL,
  anchor_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(anchor_json)), -- snapshot for non-highlight anchors
  provider_id TEXT NULL,
  model_id TEXT NULL,                    -- current thread model for next turn
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  CHECK ((anchor_kind = 'highlight') = (highlight_id IS NOT NULL))
);

CREATE TABLE ai_messages (
  id TEXT PRIMARY KEY,
  thread_id TEXT NOT NULL REFERENCES ai_threads(id) ON DELETE CASCADE,
  sequence_no INTEGER NOT NULL,
  role TEXT NOT NULL CHECK (role IN ('user','assistant')),
  content_markdown TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL CHECK (status IN ('complete','incomplete','superseded','failed')),
  in_reply_to_id TEXT NULL REFERENCES ai_messages(id) ON DELETE CASCADE,
  provider_id TEXT NULL,
  model_id TEXT NULL,
  prompt_version TEXT NULL,
  context_json TEXT NULL CHECK (context_json IS NULL OR json_valid(context_json)), -- metadata-only; never full text/secrets
  token_usage_json TEXT NULL CHECK (token_usage_json IS NULL OR json_valid(token_usage_json)),
  error_json TEXT NULL CHECK (error_json IS NULL OR json_valid(error_json)), -- classified error/retryAfterSec
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE (thread_id, sequence_no)
);

CREATE TABLE ai_excerpts (
  id TEXT PRIMARY KEY,
  paper_id TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
  highlight_id TEXT NULL REFERENCES highlights(id) ON DELETE CASCADE,
  anchor_kind TEXT NOT NULL CHECK (anchor_kind IN ('highlight','selection','text_block','page','paper')),
  page_index INTEGER NULL,
  anchor_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(anchor_json)), -- quote/block/offsets/rects snapshot
  question_markdown TEXT NOT NULL,
  answer_markdown TEXT NOT NULL,
  provider_id TEXT NOT NULL,
  model_id TEXT NOT NULL,
  prompt_version TEXT NOT NULL,
  source_thread_id TEXT NULL,
  source_message_id TEXT NULL REFERENCES ai_messages(id) ON DELETE SET NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  CHECK ((anchor_kind = 'highlight') = (highlight_id IS NOT NULL))
);

CREATE TABLE translation_entries (
  id TEXT PRIMARY KEY,
  paper_id TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
  file_sha256 TEXT NOT NULL,
  block_id TEXT NOT NULL,
  page_index INTEGER NOT NULL,
  source_text_hash TEXT NOT NULL,
  source_language TEXT NOT NULL,
  target_language TEXT NOT NULL,
  provider_id TEXT NOT NULL,
  model_id TEXT NOT NULL,
  prompt_version TEXT NOT NULL,
  glossary_version TEXT NOT NULL DEFAULT '',
  translated_text TEXT NOT NULL,
  created_at TEXT NOT NULL,
  UNIQUE (file_sha256, block_id, source_text_hash, source_language, target_language,
          provider_id, model_id, prompt_version, glossary_version)
);

CREATE TABLE paper_notes (
  paper_id TEXT PRIMARY KEY REFERENCES papers(id) ON DELETE CASCADE,
  vault_root TEXT NOT NULL,
  note_relative_path TEXT NOT NULL,
  note_created_at TEXT NOT NULL,
  last_written_hash TEXT NULL,
  last_synced_at TEXT NULL,
  sync_status TEXT NOT NULL DEFAULT 'pending'
    CHECK (sync_status IN ('pending','synced','error','conflict','paused_deleted')),
  last_error TEXT NULL
);

CREATE TABLE settings (
  key TEXT PRIMARY KEY,
  value_json TEXT NOT NULL CHECK (json_valid(value_json)),
  updated_at TEXT NOT NULL
);
```

- `ai_excerpts` 另建部分唯一索引（`WHERE source_message_id IS NOT NULL`）保证保存幂等（同一源消息不重复）。
- 索引：`paper_files.sha256`（唯一）、`reading_progress.last_opened_at`、`highlights(paper_id, page_index)`、唯一 `highlights(paper_id, page_index, text_start, text_end)`（相同选区复用）、`ai_threads(paper_id, updated_at)`、唯一 `ai_messages(thread_id, sequence_no)`、`ai_excerpts(paper_id, page_index)`、翻译缓存查找键。
- Migration 002（append-only）仅向 `reading_progress` 增加 `reading_font_scale`、`reading_flow_block_id`、`reading_flow_block_offset` 三列（均 NULL 默认），不改动既有 `page_index`/`page_offset`/`view_mode`/`zoom`，升级前自动生成 `VACUUM INTO` 快照。
- `settings` 存储校验过的 JSON：Provider 配置（id、kind `openai_compatible|anthropic|ollama`、label、base URL、keychain account ref/hint——**绝不含 API Key**）、任务默认、目标/解释语言、自定义解释指令、Obsidian vault 路径 + papers 文件夹 + 模板选项、隐私确认（含披露文案版本）、UI 偏好。
- API Key 仅在 macOS Keychain，经 Rust `keyring` 固定 service name 访问。

### 5.3 导入、替换、删除事务

- 导入：查重 → 原子复制 PDF（隐藏临时文件+rename）→ 单事务写 `papers` + `paper_files`；失败清理临时文件且无部分行。
- 替换：验证非他篇哈希 → 原子替换 → 更新 `paper_files`、重置 `page_count` → 删除旧缓存文件与旧哈希 `translation_entries` → 重新提取块并重锚高亮，更新 `anchor_status`。
- 删除：确认后级联硬删 DB、PDF、缓存文件、`paper_notes`；保留 Obsidian 笔记；不进撤销栈。

### 5.4 迁移与启动

见 §3.10。核心约束：单一 `rusqlite_migration` 编号 SQL 序列，append-only，`user_version` 独占管理；schema 前进前 `VACUUM INTO` 自动快照保留最近 2 份；拒绝打开高版本 DB；迁移失败可恢复中止；无降级。

---

## 6. Provider 契约

### 6.1 通用

- 所有 Provider HTTP/流式/重试/限流在 Rust；`reqwest` + `tokio` SSE。
- 能力描述符控制 JSON Schema vs `json_object`、流式、上下文/输出限制、prompt cache、reasoning toggle、local/cloud。
- 错误分类映射到 `AppError.kind`：`auth`、`rate_limited`（含 `Retry-After`）、`quota`、`provider_request`、`content_refused`、`context_overflow`、`network`、`offline`、`cancelled`。
- 自动重试仅限瞬态：连接/超时、408、409、429（遵守 `Retry-After`）、5xx/529；指数退避+jitter，有限次数/时间；绝不自动重试鉴权、校验、配额、计费、内容拒绝、超上下文。
- 流式中断保留不完整部分，不自动重放。
- 并发上限：云端 2–3，本地 1–2（翻译流水线）；AI 流式独立取消。
- 测试连接/模型列表请求不得发送论文文本；错误/日志脱敏。

### 6.2 翻译请求契约

- 输入：按稳定 `blockId` 键控的待翻译块（8–20 短块或 ~2–4k token/请求）+ 稳定上下文/术语表前缀 + prompt/glossary 版本；行内标记占位符保护并计数校验。
- 输出：严格按 `blockId` 的 JSON；支持 Schema 的 Provider 用 strict JSON Schema；否则（DeepSeek）`json_object` + prompt JSON 示例并校验/重试空白或非法输出；校验缺失/重复/未知 ID 并仅重试有问题的块。
- 仅缓存的成功译文按缓存键入库；渐进渲染每批校验结果；失败不影响其他块与已有成功译文。
- Provider 失败不跨 Provider 回退。

### 6.3 AI 流式契约

- 输入：系统固定基础 prompt（带版本）+ 可选用户自定义解释指令 + 解释语言 + 锚定摘录/包含块/元数据/页码/线程历史（整篇或更多上下文须显式加入）；论文文本包裹为引用源数据并指示不执行其中指令。
- 输出：Markdown 流（`Channel<T>`），记录 token usage、provider/model、prompt_version、完成状态；每条 user/assistant 消息落库；不完整不能保存为 AI Excerpt。
- 重新生成：新建 assistant 消息并 `in_reply_to_id` 指向同一 user 消息，旧回答 `superseded`；若已有保存 AI Excerpt，提供显式更新。

### 6.4 密钥与隐私

- Keychain 写一次、只返回掩码提示；`provider_save_key` 是唯一入口；删除同步清 Keychain。
- 云端首次任何请求前按 provider 配置（id + Base URL）确认披露；DeepSeek 额外警示；文案版本随确认保存；改 endpoint 重新确认；Ollama 免披露；可撤销。
- 无遥测/分析/崩溃上传；无自动更新检查；无云端到云端自动回退；云失败不静默使用 Ollama。

### 6.5 本地 Ollama

- `127.0.0.1:11434` 探测；默认禁用、显式 opt-in；`/api/tags` 列模型；`/v1` OpenAI-compatible 对话/翻译。
- 显式设置 `num_ctx`；`OLLAMA_NO_CLOUD=1` 禁用云端；本地模型如 `translategemma` 4b/12b/27b（约 3.3/8.1/17 GB）在 16–36 GB 统一内存 Mac 可用；仅流式可见、可取消，不做硬延迟预算。
- 失败提供具体指导（启动 Ollama、pull 模型、增大上下文）；云端失败只提供显式重试或（已配置时）切换到本地 Ollama。

---

## 7. Obsidian 契约

### 7.1 Vault 校验与路径

- 默认 iCloud `titan` vault、文件夹 `3.Resources/Papers`（设置可选已注册库或原生文件夹选择器、相对路径输入）。
- 校验顺序/规则：vault 存在可规范化、含 `.obsidian/`、可写；目标文件夹位于 vault 内、非 vault 根、非 `.obsidian/.trash/.git/已知生成同步目录`、无绝对路径/`..`/符号链接逃逸；缺失目标文件夹首次写入前需确认创建；永不改写 `.obsidian`；失败暂停同步。
- 本地写入经 `NSFileCoordinator` 协调：同目录隐藏非 `.md` 临时文件 + 原子 rename；按文件串行；iCloud 建议 Keep Downloaded；检查 `NSFileVersion` 未解决冲突。

### 7.2 文件名

`{year} - {FirstAuthor} - {ShortTitle}.md`

- 清洗字符 `# | ^ : %% [[ ]] /`、NUL、前导 `.`、尾随空格/点；Unicode 保留。
- 碰撞：` (2)`、` (3)`…；不同 `paper_id` 的文件名碰撞同样追加后缀。
- `paper_id`（frontmatter）为稳定映射；文件名创建后固定。

### 7.3 Frontmatter

固定、类型稳定属性：

| 属性 | 类型 | 说明 |
| --- | --- | --- |
| `paper_id` | text | 稳定映射锚点 |
| `title` | text | 论文标题 |
| `authors` | list of text | 作者列表 |
| `year` | number | 未知时为可选/空 |
| `tags` | list | 默认含 `paper-reading`，可加模板选项额外标签 |
| `source` | text | `library/pdfs/<paper-id>.pdf`（应用文库相对路径，非 vault 链接） |
| `venue` | text | 可选 |
| `doi` | text | 可选 |
| `arxiv` | text | 可选 |
| `created` | datetime | `YYYY-MM-DDTHH:mm:ss` |
| `updated` | datetime | `YYYY-MM-DDTHH:mm:ss` |

- 保留用户额外属性；YAML 特殊值加引号；类型全 vault 一致。

### 7.4 正文模板与托管区

- 默认标题语言中文：

```markdown
# <Title>

%% paper-assistant:start %%
## 高亮

### 第 1 页

> [!quote]
> <source quote>
> **译文：** <optional translation snapshot>
> **笔记：** <optional Highlight Note>
>
> > [!note] AI Excerpt — <model>, <date>
> > <answer>

p. 1 · added 2026-12-19
^hl-<shortid>

## AI 解释

### 第 2 页

> [!note] AI Excerpt — <model>, <date>
> <answer without a highlight>
%% paper-assistant:end %%
```

- 页组按物理页升序（1-based，`### 第 N 页`，English 选项对应英文标题标签）；每项含 `p. N · added YYYY-MM-DD` 与稳定 block ID `^hl-<shortid>` 独立行；无高亮的 AI Excerpts 在 `## AI 解释` 按页分组。
- 应用生成内容全部在 `%% paper-assistant:start %%` … `%% paper-assistant:end %%` 内；标记外是用户内容，永不覆盖。
- 模板仅暴露安全选项：额外 tags、是否含译文快照、标题语言（默认中文）；内置单一校验模板，无任意模板文件。

### 7.5 写入、状态与冲突

- 防抖 1–2 s 自动保存；切换笔记/失焦/退出强制冲刷；相同渲染字节跳过；手动 `立即同步`；`在 Obsidian 中打开` 用 `obsidian://open?vault=titan&file=<vault-relative path>`。
- 状态：`pending/saving`（保存中）、`synced`（已同步）、`error`（失败）、`conflict`（冲突）、`paused_deleted`（暂停-笔记已删除）；UI 胶囊 + 详情弹层；文字+图标。
- 冲突检测：写入前读取当前笔记与 `last_written_hash` 比较；外部修改则暂停并给三选一：
  1. 覆盖 Obsidian 版本（更新基线哈希，恢复同步）；
  2. 应用版本另存为冲突副本 `{笔记名} (conflict YYYY-MM-DD HHmm).md`（不纳入同步），采用当前 Obsidian 内容为 `last_written_hash` 基线，恢复后仅更新托管区保留外部内容；
  3. 暂停并手动合并（保持冲突/暂停，提供重新检查/恢复同步）。
- `NSFileVersion` 未解决冲突触发同一流程。
- 已删除笔记：不自动复活；暂停并提示「笔记已删除，重新创建？」；取消保持暂停；应用永不删除 vault 笔记。
- 切换 vault/文件夹按 `paper_id` 重新匹配，未匹配视为新笔记，不复用旧路径，不移动/删除旧库文件。

---

## 8. 设置与引导契约（ticket 15 摘要）

| 区域 | 内容 |
| --- | --- |
| 入口/布局 | `⌘,` / 齿轮打开独立 Settings 视图；左栏 `通用`、`供应商与模型`、`Obsidian`、`缓存与数据`、`备份与恢复`、`隐私与关于`；返回保留阅读器状态；错误动作深链分区 |
| 首次运行 | 4 步可跳过向导；空文库清单；`重新运行引导`；未配置 Provider 不阻塞阅读 |
| 通用 | 全局目标语言（默认 EN→简体中文）、单篇覆盖入口、解释语言（默认简体中文）、自定义解释指令（追加、可重置默认）、模板选项 |
| 供应商与模型 | 预置 Provider 卡片、显示名、Base URL（高级）、遮罩只写 Key、Keychain 保存/删除、掩码提示、连接测试、刷新模型（`/models`、`/api/tags`）+ 手动模型名、翻译/解释双默认、本地/云端 + 披露状态徽章、Ollama 显式启用与状态指引 |
| 隐私与关于 | 披露查看/撤销；版本化确认；日志/本地性说明 |
| Obsidian | 已注册库下拉 + 选择器、相对文件夹输入、实时校验与失败暂停、摘要、立即同步/在 Obsidian 中打开、模板三选项预览与恢复默认、冲突/删除处理 |
| 缓存与数据 | 三类占用显示、重新计算、清理提取/缩略图缓存、清除翻译缓存、清除 AI 历史（保留 AI Excerpts）；不触碰非缓存数据 |
| 备份与恢复 | 导出 zip（原生保存、进度、路径/在访达中显示）；恢复先校验+摘要+勾选确认，原子替换重开，失败不动当前文库；vault 不被触碰、密钥不在包内 |

保存约定：一般控件即改即存（文本防抖，非法不保存并内联提示）；Provider 表单/密钥显式保存且密钥只写；每区显示轻量已保存/失败状态。

---

## 9. 非功能需求：隐私、性能、可靠性

### 9.1 隐私与安全

- **本地优先**：离线时阅读、标注、撤销重做、查看既有译文缓存、渲染并写入 Obsidian、备份恢复与设置管理均需可用。
- **网络边界**：联网仅限用户配置的 Provider endpoint 与 localhost Ollama；零遥测、零崩溃上报、无更新检查。
- **密钥**：仅栖于 macOS Keychain；前端永不可见；日志/错误/设置均不含明文。
- **日志**：`~/Library/Logs/com.paperreading.assistant/`，5 MB × 5，info 默认；不含 Key、prompt、完整论文文本、笔记内容；脱敏 URL/headers。
- **云端披露**：首次向每个新云端 Provider 发出任何翻译/AI 请求前披露，DeepSeek 额外警示，常驻 Provider·model + 本地/云端徽章；上下文预览可查当轮 payload。
- **网络审计**：打包版人工抓包 + 日志抽查验证只有配置 Provider 流量、无遥测、日志脱敏。

### 9.2 性能预算与测量规程（ticket 13）

**基线**：Apple M5 Max / 36 GB / macOS 27 打包版。

| 类别 | 指标 | 预算 |
| --- | --- | --- |
| 硬门槛 | 冷启动至文库可交互 | ≤2 s |
| 硬门槛 | 导入 20 页 / 10 MB 论文 | ≤2 s |
| 硬门槛 | 开卷首页渲染 | ≤1.5 s |
| 硬门槛 | 滚动与高亮重投影 | ≥60 fps 且无 >100 ms 卡顿；p95 帧时 ≤16.7 ms，最长停顿 ≤100 ms（60 s） |
| 硬门槛 | 100 篇论文 / 1000 条高亮文库首屏 | ≤2 s |
| 硬门槛 | 文库搜索响应 | ≤100 ms |
| 硬门槛 | Obsidian 防抖写入 / 强制冲刷 | ≤2 s / ≤1 s |
| 硬门槛 | 确定性 mock 供应商：翻译首批译文上屏 / AI 首字 | ≤1 s / ≤300 ms |
| 软指标（记录不阻断） | 真实云端供应商首个译文 / AI 首字 | ≤5 s / ≤2 s（宜然，非硬性） |
| 软指标（记录不阻断） | 本地 Ollama | 取决于模型与硬件；只要求流式可见、可取消 |

**测量规程**：
- 一律以 **release 构建**实测，不以开发模式替代。
- 冷启动：系统登录后首次启动，从进程启动量至文库可交互，5 次取中位数；导入/开卷等时延用单调时钟埋点，5 次取中位数。
- 帧时序：WKWebView `requestAnimationFrame` 连续滚动及高亮重投影 60 秒内，p95 帧时 ≤16.7 ms，最长停顿 ≤100 ms；Reading Flow 的译文加载/长译文展开后滚动与块锚点恢复纳入同一 release 实测，当前页参考线切换不得产生跨页抖动。
- 规模基准：确定性种子生成 100 篇论文、1000 条高亮夹具库。
- Mock 供应商仅存于开发构建。

### 9.3 失败与数据安全底线

以下每个场景都必须满足：分类明确的可行动提示；不留半条记录、半个文件；既有高亮、笔记、AI 摘录、译文与 Obsidian 原笔记不损不删；可重试、可回退。触及其一即阻断缺陷，不得以「已知问题」放行：

1. 损坏或伪造 PDF 导入；
2. 重复导入；
3. 加密 PDF；
4. 磁盘写入失败（含写满/权限拒绝/写入中断）；
5. 翻译或 AI 断网及流中断；
6. 401 / 429 / 额度错误；
7. Obsidian 库或目标文件夹消失；
8. 笔记被外部修改或删除；
9. 从损坏清单或不兼容版本恢复备份；
10. 启动时数据库迁移失败。

**故障注入**：开发/测试构建提供特性开关或测试专用命令，含确定性 mock 供应商与可控故障注入（磁盘写满、权限被拒、写入中断、损坏数据库或备份清单）；发布构建一律编译剔除。发布验收中自然可触之故障仍须在正式 `.app` 真实演练。

### 9.4 无障碍与键盘底线

- 导入、文库、阅读工具栏、选区动作、AI 抽屉、设置与所有对话框/向导皆可由键盘通达；焦点清晰可见；图标按钮具备语义名称与角色（`aria-label`）。
- 状态/错误不以颜色单独传达；尊重「减弱动态效果」。
- 对比度：正文 ≥4.5:1；界面元件 ≥3:1。
- `Esc` 关闭浮层/非破坏性对话框并取消文件选择器；`Enter`/空格触发控件；输入框保留原生文本撤销；全局仅 `⌘Z` / `⇧⌘Z` 与既有约定快捷键；`⌘,` 打开设置。
- 首次引导/确认对话框焦点陷阱，关闭后恢复焦点；向导 `Esc` 等同「稍后配置」并记住不再自动弹出（可重跑）；toast/保存结果用 `aria-live` polite 播报。
- 完整 VoiceOver 逐项审计**不作为** MVP 门槛。

---

## 10. 验收标准

### 10.1 验收形制与放行

- 统一编号 `AC-<模块>-<序号>`，注明 Must/Should 与验证方式；前票（06–12 及 01、03、04）锁定的 MVP 行为一律 Must；未来/post-MVP/可选扩展不计；每条 Must 只判「通过 / 未通过」。
- 运行记录存于 `.scratch/paper-reading-assistant/acceptance-run.md`，载日期、构建版本与逐条结果。
- 缺陷分级：**阻断**（数据丢失/损坏、隐私或密钥泄露、崩溃、金线主线断绝）；**严重**（Must 未过且无规避）；**一般**（Must 有降格但可规避）；**轻微**（纯外观措辞）。
- 放行标准：所有 Must 验收项通过、自动化测试全绿、无未闭阻断/严重缺陷、无未闭一般缺陷、无 P1 级数据损坏/崩溃缺陷；仅轻微缺陷可列已知问题并记入验收记录。
- 验证方式代号：**A** 自动化（Rust/前端单测，本地执行，不建 CI）；**M** 人工剧本（冻结打包版）；**P** 性能实测；**V** 隐私/网络/日志审计；**F** 夹具契约测试；**S** 真实供应商轻烟。

### 10.2 验收剧本与语料

- **金线剧本（主线，须一气贯通、不碰数据库）**：
  1. 从空文库拖入真实论文 → 确认导入（元数据可改）→ 打开阅读并恢复进度；
  2. 双语模式点 `翻译本页` → 逐块见译文、长译文可展开；
  3. 选中一段高亮、改色、写 Highlight Note；
  4. 选中文字 `问 AI` → 流式解答 → `保存到 Obsidian` 生成 AI Excerpt；
  5. Obsidian 笔记 2 秒内同步（frontmatter、高亮、笔记、AI 摘录与页标俱全）→ `在 Obsidian 中打开`；
  6. 退出重启，一切仍在。
- **支线验收**：重复导入；替换 PDF 产生孤立高亮；笔记冲突与已删除笔记；导出并恢复备份。
- **验收语料**：冻结 3–5 篇开放获取英文论文，覆盖单栏、双栏、公式图表与脚注；另备一篇纯扫描件作反例。正文段落人工对照评分：边界恰好者才通过（合并不算、误拆不算），全语料通过率 ≥90%；标题、caption、脚注仅定性检查。公式、表格内部或参考文献若被送去翻译，一票否决。译文与 AI 输出不做自动语义评分，验契约行为，兼由用户盲读抽检。

### 10.3 自动化边界与人工/真实验证

- 自动化用于纯逻辑与 Rust 边界：数据库迁移与级联、备份校验、Provider 解析/重试/脱敏、Obsidian 渲染器、冲突与恢复算法、文本分块几何算法；以 `cargo test` 与前端单测本地运行，不建 CI。
- WebView、Keychain、iCloud `NSFileCoordinator` 与真实 Provider 流式以冻结打包版人工剧本验收。
- **真实供应商验收矩阵**：夹具契约测试覆盖 OpenAI-compatible、Anthropic、Ollama 流式与结构化输出、DeepSeek `json_object` 校验与重试及 401/429/额度/内容拒绝错误分类。上线另做真实轻量冒烟：OpenAI、Anthropic 云端各一极短请求，本机 Ollama 以实际模型跑通一次；DeepSeek 仅以夹具验警示与披露界面（用户配置密钥则加一次真实冒烟）；模型切换徽章与「无静默回退」于此验之。
- **Obsidian 验收环境**：确定性用例在临时目录一次性测试库进行（文件夹校验、首写创建、相同字节跳过、保留用户区、外部修改冲突、已删笔记不复活、文件名碰撞 ` (2)`、模板选项）；另于真实 iCloud `titan` 库辟临时测试文件夹做一次实机冒烟，验 `NSFileCoordinator` 协调写入与 `NSFileVersion` 冲突探测，验毕用户手动清理；应用始终不删库中笔记。

### 10.4 验收条目

> 所有条目为 Must，除非明确标注 Should。计划实现完成后须在验收运行记录中逐条记录通过/未通过。

#### 文库与导入（LIB）

| ID | 级别 | 验收条目 | 验证 |
| --- | --- | --- | --- |
| AC-LIB-01 | Must | 原生选择器与拖放均可导入单份 PDF；Rust 校验 magic、流式 SHA-256、原子复制到 `library/pdfs/<paper-id>.pdf` 并在单事务插入记录 | A/M |
| AC-LIB-02 | Must | 导入从 Info/XMP + 清洗文件名预填可编辑元数据；无首页启发式、无 AI 元数据提取 | A/M |
| AC-LIB-03 | Must | SHA-256 完全重复导入打开已有 Paper 并提示，不生成第二副本 | A/M |
| AC-LIB-04 | Must | 加密或损坏 PDF 拒绝导入并说明原因；>100 MB 或 >1000 页在导入前拒绝；失败不留部分 DB 行或文件 | A/M |
| AC-LIB-05 | Must | 扫描页无文本层时明确提示并跳过翻译；不做 OCR，不崩溃 | A/M |
| AC-LIB-06 | Must | 替换 PDF 保留 `paper_id` 与标注；拒绝属于其他 Paper 的哈希；重置 `page_count`；删除旧缓存与旧哈希翻译行；重锚高亮，失败者标 `orphaned` 警告且不静默删除 | A/M |
| AC-LIB-07 | Must | 删除论文需确认；硬删 DB 级联、PDF、缓存与 `paper_notes` 同步状态；绝不删除 Obsidian 笔记；不进入标注撤销栈 | A/M |
| AC-LIB-08 | Must | 启动总是进入文库首页，不自动打开上次论文；展示全部论文、搜索过滤、排序、最近/继续条、导入按钮与拖放区 | A/M |
| AC-LIB-09 | Must | 阅读进度（页、页内偏移、视图模式、Original PDF 缩放、Reading Flow 共享阅读字号缩放与 Text Block 进度锚点、最近打开）持久化并在重开/翻译加载/展开后恢复 | A/M |
| AC-LIB-10 | Must | 所有应用数据/缓存/日志位于规定 app data/cache/log 目录；SQLite 仅存相对路径，路径经 Tauri API 解析 | A |

#### 阅读器与分块（READ/TXT）

| ID | 级别 | 验收条目 | 验证 |
| --- | --- | --- | --- |
| AC-READ-01 | Must | PDF.js 6.x legacy 精确固定版本在打包 macOS 27 `.app` 渲染与文本选择正常；classic worker、cmaps/fonts/wasm 自托管、CSP 生效 | M/V |
| AC-READ-02 | Must | PDF 字节经 `tauri::ipc::Response` 传入，不使用 asset protocol；PDF.js 对象不进入 React state；viewer 组件隔离 | A |
| AC-READ-03 | Must | 原文模式页面虚拟化，只渲染可见页与小范围预取；离屏取消、`page.cleanup()`、关闭销毁 loading task；Reading Flow 以 HTML 流按页重排、动态高度 | A/P |
| AC-READ-04 | Must | `原文 / 双语 / 译文` 视图切换仅改呈现，绝不触发翻译请求；默认双语 Reading Flow，原文模式保持 PDF.js 页面 | A/M |
| AC-READ-05 | Must | Reading Flow 单栏居中、动态高度；双语源在上译文在下、译文仅显示译文；未翻译/失败/跳过状态内联，译文模式待译块显示弱化源文+原因+手动重试；长译文折叠/原位展开撑高页面；`A−/A＋` 共享阅读字号缩放独立于原文 PDF 缩放持久化 | A/M |
| AC-READ-06 | Must | Reading Flow 进度锚点（页 + Text Block ID + 块内偏移）经 append-only 迁移持久化并在重开/译文加载/展开后恢复；原文进度不变；当前页由稳定阅读参考线判定，`翻译本页`/预取按阅读顺序且无跨页抖动；模式切换按当前页/最近块同步 | A/M |
| AC-TXT-01 | Must | 确定性几何流水线（fragments→lines→columns/reading order→blocks，含 kind/confidence）；struct tree 仅提示；无多模态布局分析 | A/M |
| AC-TXT-02 | Must | 冻结语料上正文段落边界通过率 ≥90%；标题/caption/脚注定性通过；公式/表格内部/参考文献送入翻译一票否决 | M |
| AC-TXT-03 | Must | Text Block ID 由 page index + block index + content hash 组成并稳定；LLM 响应按 ID 而非数组位置映射 | A |
| AC-TXT-04 | Must | 行内数学/引用标记占位符保护并校验令牌计数；被跳过块带原因显示 | A/M |
| AC-TXT-05 | Must | 提取模型持久化至 `app_cache_dir/text/<sha256>.json`，缩略图至 `thumbs/` | A |

#### 翻译（TRN）

| ID | 级别 | 验收条目 | 验证 |
| --- | --- | --- | --- |
| AC-TRN-01 | Must | 默认目标简体中文、源语言自动检测；目标语言块跳过并标记；支持单篇 `papers.target_language` 覆盖（NULL 跟随全局） | A/M |
| AC-TRN-02 | Must | 打开论文不耗 token；`翻译本页` 翻译当前阅读参考线所在页并低优先级预取下一页（Reading Flow 按阅读顺序稳定判定当前页，无跨页抖动）；设置可选自动翻当前页默认关 | A/M |
| AC-TRN-03 | Must | `翻译整篇` 确认显示页/块数（配置价格时含费用估算），支持暂停/取消 | A/M |
| AC-TRN-04 | Must | 选区翻译按需、临时、可展示，不触发页面请求、不写回块译文、不持久化 | A/M |
| AC-TRN-05 | Must | 批处理 8–20 块或 ~2–4k token，ID 键控 JSON；支持 Schema 者用 strict Schema，DeepSeek 校验并重试；缺失/重复/未知 ID 重试且不阻塞其他块 | A/F |
| AC-TRN-06 | Must | 并发上限云端 2–3/本地 1–2；Reading Flow 内联逐块状态含 queued/loading/translated/error+retry/skipped；译文渐进渲染；长译文原位展开无固定框内滚动；翻译不写回/不改源块文本 | A/M |
| AC-TRN-07 | Must | 翻译默认低温度、关闭 thinking、便宜快速模型；与解释默认分开选择；保留独立 `TranslationProvider` 接口，无 DeepL MVP 依赖 | A/M |
| AC-TRN-08 | Must | 缓存按内容哈希键（含 file_sha256/block_id/语言/provider/model/prompt/glossary），只存成功译文，保留多 Provider 输出，源/派生分离 | A |
| AC-TRN-09 | Must | 缓存持久至论文删除或清理；替换/删除移除对应行；设置可清翻译缓存；高亮译文快照不受清理影响 | A/M |
| AC-TRN-10 | Must | 仅瞬态错误自动重试（遵守 Retry-After、退避+jitter、有限次数）；鉴权/校验/配额/计费/内容拒绝不自动重试；失败不覆盖成功译文 | A/F |
| AC-TRN-11 | Must | 云端失败不静默切换 Ollama 或他 Provider；仅提供显式重试/切换；流中断不完整不自动重放 | A/M |
| AC-TRN-12 | Must | 块策略正确：翻译标题/摘要/标题页/正文/caption/脚注；跳过公式/图表内部/代码/参考文献/页眉页脚/纯数字引用块/目标语言块；跳过块在 Reading Flow 显示原因且不提供重试，公式/图表/扫描页渲染原版面裁剪或「查看原版面」占位卡并可切到原文对应页 | A/M |

#### 高亮与标注（ANN）

| ID | 级别 | 验收条目 | 验证 |
| --- | --- | --- | --- |
| AC-ANN-01 | Must | 单页多行选择（含跨同页相邻块；Reading Flow 源块为可选 HTML 文本）创建高亮；原文跨栏/跨页拒绝，Reading Flow 不按源栏拒绝但跨页拒绝，均提示「请分开选择」；锚点含页级偏移、quote/prefix/suffix、归一化 PDF rects，不存屏幕坐标 | A/M |
| AC-ANN-02 | Must | 5 色稳定 key（yellow/green/blue/pink/purple）无语义；可改色 | A/M |
| AC-ANN-03 | Must | 高亮 popover 显示原文、可选译文快照、Highlight Note（防抖自动保存、空则删行）及改色/复制页链接/问 AI/删除；重开恢复 | A/M |
| AC-ANN-04 | Must | 部分重叠允许且 z-order 命中顶层；完全相同选区复用已有高亮（唯一约束） | A/M |
| AC-ANN-05 | Must | 原文缩放/旋转/窗口调整下高亮重投影正确；Reading Flow 中源高亮按 page+quote/offset 映射到 HTML 源块并在译文模式保留可点击标记；译文模式创建仍锚定源块/保存源 quote；无法映射的高亮显示横幅提示，不删除、不改锚点、不标记 Orphaned | A/M |
| AC-ANN-10 | Must | Reading Flow 源块 Selection 锚定 Text Block + 块内偏移 + quote + 页上下文；同页相邻块选择有效、跨页拒绝；AI 选区/块锚定与高亮共享同一源文本且跨模式一致 | A/M |
| AC-ANN-06 | Must | 标注创建/删除/改色/笔记编辑支持 `⌘Z`/`⇧⌘Z`，Rust 侧 ≥50 步；输入框原生撤销；翻译与 AI 消息不入栈 | A/M |
| AC-ANN-07 | Must | 删除 Highlight 级联删除 Highlight Note、关联 AI Excerpts 与锚定 AI Threads/Messages，作为单个可撤销动作原子恢复并保留 ID/时间戳 | A |
| AC-ANN-08 | Must | AI Excerpt 仅显式保存创建，记录 question/answer/provider/model/time/prompt version；幂等；可独立编辑删除；不改变原 Highlight | A/M |
| AC-ANN-09 | Must | SQLite 是唯一事实源；导入 PDF 永不写入原生标注；Obsidian 编辑不回流 | A/M |

#### AI 解释（AI）

| ID | 级别 | 验收条目 | 验证 |
| --- | --- | --- | --- |
| AC-AI-01 | Must | AI 仅显式触发（选区/高亮/块问 AI、抽屉建议词/追问）；选择/高亮/翻译/打开论文不调用 Provider | A/M |
| AC-AI-02 | Must | 锚定请求上下文 = 选定文本/块 + 包含块 + 元数据 + 页码 + 线程历史；默认不发整份 PDF | A/F |
| AC-AI-03 | Must | 抽屉提供可折叠 `发送的内容` 预览与 `添加更多上下文`（相邻块/当前页/整篇，带大小或 token 警告）；自由输入无锚点默认当前页；整篇需显式 opt-in；论文文本有“不执行其中指令”包裹 | A/M |
| AC-AI-04 | Must | AI Thread 持久化并锚定 Highlight/Selection/Text Block/page/Paper；同锚点多线程；`问 AI` 打开最近线程并有历史选择器；`新问题` 新建 | A/M |
| AC-AI-05 | Must | 流式 Markdown 输出、停止、重新生成；incomplete 部分回答不可保存；重新生成不重复 user 消息、旧回答 `superseded`；流中断不自动重放；记录 token usage | A/M |
| AC-AI-06 | Must | 仅完成回答可显式 `保存到 Obsidian` 生成 AI Excerpt；已有保存后重新生成提供显式更新而非静默覆盖；AI 回答永不保存为 Highlight | A/M |
| AC-AI-07 | Must | 解释默认 Provider/model 独立于翻译且默认更强模型；抽屉头显示 `Provider · model` + 本地/云端徽章；按线程切换模型作用于下一轮并记录；未配置提示跳设置；无静默切换 | A/M |
| AC-AI-08 | Must | 流前仅瞬态重试；鉴权/校验/配额/计费/内容拒绝/上下文溢出不自动重试；分类可行动错误；流中失败留 incomplete 手动重试/重新生成；离线保留失败轮无后台队列；限流显示 Retry-After | A/F/M |
| AC-AI-09 | Must | 固定版本基础 prompt 满足 grounding/语言/术语/不确定性/Markdown 约定；自定义解释指令仅追加且可恢复默认，基础 prompt 不可覆盖；每条消息/摘录记录 prompt version；重新生成用当前指令并记录版本 | A/M |
| AC-AI-10 | Must | 清除 AI 历史删除 Threads/Messages 但保留已保存 AI Excerpts；删除 Highlight 级联其线程/消息/摘录 | A |

#### Obsidian（OBS）

| ID | 级别 | 验收条目 | 验证 |
| --- | --- | --- | --- |
| AC-OBS-01 | Must | 默认 `titan` vault + `3.Resources/Papers`；设置可从已注册库选择/原生选择器 + 相对文件夹输入；实时校验 vault 存在/规范化、含 `.obsidian/`、可写，拒绝 vault 根、`.obsidian/.trash/.git/生成同步目录/绝对路径/../符号链接逃逸` | A/M |
| AC-OBS-02 | Must | 缺失目标文件夹仅在用户确认后首次写入创建；绝不触碰 `.obsidian`；校验失败暂停同步禁止写入并文字+图标反馈 | A/M |
| AC-OBS-03 | Must | 文件名 `{year} - {FirstAuthor} - {ShortTitle}.md` 清洗规定字符/Unicode 保留/碰撞 ` (2)`；`paper_id` 映射；创建后文件名固定 | A |
| AC-OBS-04 | Must | PDF 不复制进 vault、不建 `attachments/papers/`、不使用 PDF wikilink；正文纯 `p. N` 页标；frontmatter `source` 为 `library/pdfs/<paper-id>.pdf`；无自定义深链 | A/M |
| AC-OBS-05 | Must | Frontmatter 固定类型 schema（`paper_id/title/authors/year/tags/source/venue/doi/arxiv/created/updated`）；保留用户额外属性；YAML 特殊值正确引用 | A |
| AC-OBS-06 | Must | 默认模板含 `# <Title>`、`## 高亮`、`### 第 N 页` 升序、`> [!quote]`、可选译文/笔记、嵌套 `> [!note] AI Excerpt — <model>, <date>`、`p. N · added YYYY-MM-DD`、`^hl-<shortid>`、无高亮摘录在 `## AI 解释` 按页分组 | A |
| AC-OBS-07 | Must | 应用生成区包裹于 `%% paper-assistant:start %%`/`end` 标记；外部用户内容永不覆盖；仅更新托管区与固定属性 | A/M |
| AC-OBS-08 | Must | 防抖 1–2 s 保存、切换/失焦/退出强制冲刷、相同字节跳过；手动立即同步；`在 Obsidian 中打开` 构造并打开 `obsidian://open` URL；状态胶囊含保存中/已同步/失败/冲突/暂停-笔记已删除 | A/M |
| AC-OBS-09 | Must | 模板仅暴露额外 tags、译文快照开关、标题语言（默认中文）；样例预览与恢复默认；保存确认后批量重渲染已链接笔记托管区并走冲突/已删保护；无任意模板文件 | A/M |
| AC-OBS-10 | Must | 已有笔记按 `paper_id` 优先、其次文件名匹配；文件名碰撞不同 `paper_id` 加 ` (2)`；已删笔记不自动复活，暂停并提示「笔记已删除，重新创建？」；应用永不删除 vault 笔记 | A/M |
| AC-OBS-11 | Must | 外部修改冲突检测（hash + NSFileVersion）并三选一：覆盖 Obsidian/另存冲突副本并按约定更新基线/暂停手动合并；冲突副本命名 ` (conflict YYYY-MM-DD HHmm).md` 且不纳入同步 | A/M |
| AC-OBS-12 | Must | 写入经 `NSFileCoordinator`，同目录隐藏非 `.md` 临时文件 + 原子 rename，按文件串行；iCloud 实机冒烟通过 | A/M |
| AC-OBS-13 | Must | 切换 vault/文件夹按 `paper_id` 重匹配，未匹配作为新笔记，不复用旧路径、不移动/删除旧库文件 | A/M |
| AC-OBS-14 | Must | 恢复备份后同步按 `paper_id` 重匹配且外部修改/已删保护仍有效；恢复绝不触碰 vault | A/M |

#### 设置与引导（SET）

| ID | 级别 | 验收条目 | 验证 |
| --- | --- | --- | --- |
| AC-SET-01 | Must | 独立 Settings 视图（Library↔Reader↔Settings），`⌘,`/齿轮打开，返回保留阅读器状态；六分区侧栏；错误动作直达分区 | A/M |
| AC-SET-02 | Must | 首启 4 步可跳过向导；空文库引导清单可直达动作并随完成消失；设置可重跑；Esc 等同稍后配置且不自动复弹；无 Provider 可导入阅读 | A/M |
| AC-SET-03 | Must | Provider 预置卡片与表单（显示名、Base URL 高级、掩码只写 Key）；Key 存 Keychain、仅掩码提示、删除需确认清 Keychain、明文不回显/不落 SQLite/日志/前端 | A/M/V |
| AC-SET-04 | Must | `测试连接` 不发送论文内容并给分类可行动结果；取消/离开不留半条记录；DeepSeek 卡片风险标注 | A/M |
| AC-SET-05 | Must | 模型发现调用 `/models`（Ollama `/api/tags`）且可手动输入；刷新失败保留旧列表；翻译/解释双默认独立；缺失默认在触发点提示跳设置；绝不自动替换；只影响新请求 | A/M |
| AC-SET-06 | Must | 首次向新云端 Provider 发任何请求前披露（内容/endpoint/留存训练要点）；DeepSeek 额外警告；按 provider id+Base URL 记录确认；改 endpoint 重新确认；Ollama 免披露；可查看/撤销；文案版本化且实质变更重确认 | A/M |
| AC-SET-07 | Must | AI 抽屉常驻 Provider·model + 本地/云端徽章且可切线程模型；翻译触发/进度显示 Provider 与徽章；抽屉上下文预览；未确认云发送必先披露 | A/M |
| AC-SET-08 | Must | Ollama 默认禁用、探测状态显示、显式 opt-in；运行中列模型/测试/指引；不自动启动或拉模型、不静默回退；失败显式重试或切换 | A/M |
| AC-SET-09 | Must | 单篇目标语言覆盖入口在论文信息/元数据编辑（阅读器与文库项可达），默认跟随全局，只影响后续请求且缓存分语言 | A/M |
| AC-SET-10 | Must | 删除默认在用 Provider 时提示受影响任务并要求先改默认或确认清空；进行中任务取消提示；不自动改投 | A/M |
| AC-SET-11 | Must | 一般设置即改即存（文本防抖、非法内联不保存）；Provider 表单/密钥显式保存且密钥只写；每区已保存/失败状态 | A/M |
| AC-SET-12 | Should | `缓存与数据` 同时显示文库 PDF 与数据库总占用（上下文参考） | A/M |

#### 缓存、备份与迁移（DAT）

| ID | 级别 | 验收条目 | 验证 |
| --- | --- | --- | --- |
| AC-DAT-01 | Must | 数据库 schema 与 §5.2 一致（含 migration 002 Reading Flow 三列）：UUIDv7、UTC 毫秒时间戳、JSON/CHECK 约束、外键级联（`ai_excerpts.source_message_id` 唯一 `SET NULL`）、全部索引与唯一约束 | A |
| AC-DAT-02 | Must | 使用 `rusqlite_migration` append-only 编号 SQL（001→002 Reading Flow 进度字段，不修改旧迁移）；`user_version` 独占；启动事务迁移；高版本 DB 拒绝打开并明确错误；迁移失败可恢复中止；无降级 | A |
| AC-DAT-03 | Must | schema 前进迁移前自动 `VACUUM INTO` 快照至 `backups/pre-migration-v<N>-<timestamp>.db` 并保留最近 2 份 | A |
| AC-DAT-04 | Must | `缓存与数据` 显示缓存体积/条数并可重新计算；`清理提取/缩略图缓存` 与 `清除翻译缓存`（二次确认）可用且只清缓存；不触碰论文/标注/笔记/AI 摘录/进度/设置 | A/M |
| AC-DAT-05 | Must | `清除 AI 历史` 删除线程/消息并保留 AI Excerpts，取消进行中请求并提示 | A/M |
| AC-DAT-06 | Must | `导出备份` 原生保存对话框默认名 `paper-reading-assistant-backup-YYYYMMDD-HHmmss.zip`；生成含 manifest（版本/schema/时间/计数/SHA-256）、`VACUUM INTO` DB 快照与 `library/pdfs/` 的 zip；原子定稿；成功显示路径与在访达中显示 | A/M |
| AC-DAT-07 | Must | `从备份恢复` 先校验 manifest、PDF SHA-256、DB `integrity_check`、表计数与 schema；高版本拒绝；任何失败当前文库完全不动并说明原因 | A/M |
| AC-DAT-08 | Must | 恢复流程展示摘要，确认复选框启用后才执行；暂存、关闭连接、原子换入（可回滚）、重开并在旧 schema 迁移；恢复不触碰 vault；文案说明替换设置、密钥不在备份 | A/M |
| AC-DAT-09 | Must | 确认恢复前备份/恢复数据库快照一致可用；恢复后既有高亮/笔记/AI 摘录/缓存一致 | A |
| AC-DAT-10 | Must | 测试/开发构建具备确定性 mock 供应商与故障注入（磁盘满/权限/写中断/损坏 DB/损坏 manifest）；发布构建编译剔除 | A |

#### 隐私、可靠性与性能（PRIV/PERF）

| ID | 级别 | 验收条目 | 验证 |
| --- | --- | --- | --- |
| AC-PRIV-01 | Must | 断网下阅读、标注、撤销重做、查看已有译文缓存、渲染写入 Obsidian、备份恢复、设置管理均可用 | M/V |
| AC-PRIV-02 | Must | 联网仅限用户配置 Provider endpoint 与 localhost Ollama；零遥测/崩溃上报/更新检查 | V |
| AC-PRIV-03 | Must | 日志位于规定 Logs 目录、5 MB×5 轮转；不含密钥、prompt、完整论文文本、笔记内容；URL/header 脱敏 | A/V |
| AC-PRIV-04 | Must | 密钥仅存 Keychain、前端不可见；错误信封与设置均无明文密钥 | A/V |
| AC-PRIV-05 | Must | 十条失败场景（§9.3）逐项满足分类提示、无半条记录/文件、既有数据与 Obsidian 原笔记不损不删、可重试/回退 | M/A |
| AC-PRIV-06 | Must | 云端发送仅在披露确认后进行，DeepSeek 警示确认流程生效；上下文预览展示当轮发送范围 | M/V |
| AC-PERF-01 | Must | 冷启动至文库 ≤2 s（release 打包版 5 次中位数） | P |
| AC-PERF-02 | Must | 导入 20 页 / 10 MB PDF ≤2 s | P |
| AC-PERF-03 | Must | 开卷首页渲染 ≤1.5 s | P |
| AC-PERF-04 | Must | 滚动与高亮重投影 ≥60 fps、60 s 内 p95 帧时 ≤16.7 ms、最长停顿 ≤100 ms | P |
| AC-PERF-05 | Must | 100 篇论文/1000 高亮夹具文库首屏 ≤2 s、搜索 ≤100 ms | P |
| AC-PERF-06 | Must | Obsidian 防抖写入 ≤2 s、强制冲刷 ≤1 s | P |
| AC-PERF-07 | Must | 确定性 mock 下翻译首批上屏 ≤1 s、AI 首字 ≤300 ms（mock 仅开发构建） | P/A |
| AC-PERF-08 | Should | 真实云端供应商首个译文 ≤5 s、AI 首字 ≤2 s；本地 Ollama 流式可见可取消（记录不阻断） | P |

#### 无障碍与架构（A11Y/ARCH）

| ID | 级别 | 验收条目 | 验证 |
| --- | --- | --- | --- |
| AC-A11Y-01 | Must | 导入、文库、阅读工具栏、选区动作、AI 抽屉、设置、向导与对话框全键盘可达；焦点可见；语义角色/名称；图标按钮带 `aria-label` | M/A |
| AC-A11Y-02 | Must | 状态/错误不靠颜色单独传达；尊重减弱动态效果；正文对比度 ≥4.5:1、界面元件 ≥3:1 | M |
| AC-A11Y-03 | Must | Esc 关浮层/非破坏性对话框并取消文件选择器；Enter/Space 触发控件；输入框原生撤销；全局仅 `⌘Z`/`⇧⌘Z`、`⌘,` 与既有约定 | M |
| AC-A11Y-04 | Must | 向导/确认对话框焦点陷阱并在关闭还原；向导 Esc 等同稍后配置并记忆；toast/保存结果 `aria-live` polite | M |
| AC-ARCH-01 | Must | 依赖/许可为 `MIT OR Apache-2.0`，仅允许宽松许可（MIT/Apache-2.0/BSD/ISC/0BSD/Zlib/public-domain）；无 GPL/AGPL 等；保留 PDF.js NOTICE/attribution | A |
| AC-ARCH-02 | Must | Tauri 能力仅窄 `dialog` + `log` + `core:default`；命令 via `AppManifest::commands` allowlist；严格 CSP；WebView 无 SQL/fs/network/secret 能力 | A/V |
| AC-ARCH-03 | Must | 领域命令模块 + 类型化 camelCase DTO + `Result<T, AppError>` 封闭错误 kind；`Channel` 流式；`job_id` 取消注册表；阻塞工作 `spawn_blocking` | A |
| AC-ARCH-04 | Must | Rust 拥有全部信任/工作流边界（SQLite、文件、Provider HTTP、Keychain、Obsidian 写入、备份、撤销栈）；WebView 仅渲染/交互/PDF.js 提取 | A |
| AC-ARCH-05 | Must | Provider 适配器在 Rust：`ProviderRegistry` + `ChatProvider`/`TranslationProvider`；OpenAI-compatible/Anthropic/Ollama 能力描述符；无静默回退 | A/F |
| AC-ARCH-06 | Must | Obsidian 渲染/写入/冲突/状态全在 Rust；WebView 仅调用 `obsidian_*` 命令；不发送 Markdown | A |
| AC-ARCH-07 | Must | 平台特定行为（Keychain、NSFileCoordinator/NSFileVersion、opener、路径）位于 Rust 适配器；SQLite 无硬编码 OS 路径/修饰键 | A |
| AC-ARCH-08 | Must | 构建基线固定 Node 26 LTS + pnpm（`.nvmrc`/`engines`/`packageManager`），不基于 Node 25；本机 cargo/Tauri CLI 阻塞解决后方可开工 | A |

---

## 11. 风险与缓解

| 风险 | 影响 | 缓解 |
| --- | --- | --- |
| PDF.js legacy build 在 WKWebView 无自动化 Safari 测试覆盖 | 渲染/文本层/worker 可能静默失败 | 固定版本、classic worker、自托管 cmaps/fonts/wasm、严格 CSP、打包 macOS 27 `.app` 冒烟与金线验收 |
| 几何段落分块准确率不足（双栏、公式、脚注） | Reading Flow 译文对齐/块顺序偏差、既有高亮无法映射 | 冻结语料 ≥90% 通过门槛；tagged PDF struct tree 提示；选区翻译回退；不承诺手动分合并；公式/表格/参考文献硬性跳过；高亮映射失败仅横幅提示且不改数据 |
| Reading Flow 动态高度、长译文展开或译文渐进加载导致滚动跳动/锚点漂移/大 PDF DOM 压力 | 阅读位置丢失、当前页/预取抖动或滚动卡顿 | 以稳定视口阅读参考线判定当前页；持久化 Text Block ID+偏移并在用户交互前按锚点恢复；长译文原位展开撑高页面；原文仍用 PDF.js 虚拟化；性能实测纳入 release 验收；可切原文核对版式 |
| WKWebView 约 60 fps rAF 上限/重投影卡顿 | 滚动与高亮掉帧 | 虚拟化、canvas 上限、取消离屏渲染、只渲染可见页、性能预算与 release 实测 |
| 第三方 Provider API/模型名漂移、模型列表缺失或流式格式差异 | 请求失败或模型选择困难 | Rust 能力描述符与适配器隔离；手动模型名覆盖；夹具契约测试；真实轻烟；分类错误与可重试提示；无静默回退 |
| 翻译/AI 请求成本失控 | 意外费用 | 打开不自动翻译；整篇确认含计数/估算；并发上限；缓存；仅显式 AI；价格配置可选 |
| DeepSeek/云端隐私与数据驻留不确定性 | 合规/隐私风险 | 按 Provider 首次披露、DeepSeek 额外强警示、确认版本化、常驻徽章、默认不使用 DeepSeek、可撤销；本地 Ollama opt-in |
| iCloud 外部修改、NSFileCoordinator/NSFileVersion 冲突 | 覆盖用户笔记或同步丢失 | 防抖 + 写入前 hash 比较 + NSFileVersion + 三选一冲突流程 + 冲突副本 + 原子协调写 + 已删笔记暂停不复活；永不删 vault 笔记 |
| 几何提取/翻译/备份/写入中断导致半状态 | 数据丢失/损坏（阻断） | 事务 + 原子临时文件/rename + 暂存校验+回滚；失败注入测试；不丢数据底线；迁移前自动快照；人工/自动双验收 |
| 备份跨版本/损坏或被篡改 | 恢复损坏当前库 | 先完整校验（manifest/PDF SHA/integrity/计数/schema）；高版本拒绝；暂存原子替换+回滚；确认对话框明确说明 |
| Keychain/权限弹窗或磁盘权限被拒 | 密钥读写或写入失败 | Rust 适配器封装；分类 `permission`/`vault_invalid` 错误与可行动提示；校验失败暂停写入；人工剧本覆盖 |
| 本地工具链阻塞（cargo 缺 `libllhttp.9.4.dylib`、无 rustup/Tauri CLI、Node 25 EOL） | 无法开工/构建失败 | §4.9 明确修复/安装步骤；固定 Node 26 LTS + pnpm；构建前检查清单 |
| 模型 JSON 输出不合规（尤其 DeepSeek json_object） | 翻译块缺失/错位 | strict Schema 优先，降级 json_object + 示例 + 校验与仅重试有问题 ID；按 blockId 映射；逐批渲染；失败不覆盖成功译文 |
| 大型 PDF（≤100 MB/1000 页）内存或渲染压力 | 卡顿/OOM | 虚拟化页面、canvas 限制、离屏取消、按页翻译与缓存、Text Block 模型外部缓存；导入前尺寸/页数限制；扫描页跳过 |
| 元数据不完整/文件名兜底不准 | 笔记文件名与 frontmatter 不理想 | 所有元数据字段可编辑；filename 仅在创建时生成，`paper_id` 为稳定映射；不采用首页启发式/AI 元数据；改名策略由用户自定义（MVP 不自动改名） |
| 规格漂移：原型中 PDF attachment path/wikilink 与最终 Obsidian 契约不一致 | 实现误读 | 规格 §3.7/§7 以 ticket 09 最新契约为准，并显式标注原型遗留 |

---

## 12. 明确不在 MVP 范围（Out of scope）

来源：Wayfinder Map `Out of scope`、ticket 13 及各票的 deferred/optional 决定。

- 实现/构建 MVP 本身（本规格是交付物）。
- 手写/绘图标注、区域截图标注、PDF 原生标注往返。
- 多用户、云同步、协作。
- Windows/Linux 发行与移动端（架构保持跨平台准备）。
- 后续候选：多标签并行阅读、跨文库全文搜索、arXiv/DOI 元数据抓取、导出/分享、键盘快捷键扩展、深色模式。
- Obsidian 双向同步（Obsidian 编辑回流应用标注）以及把文库 PDF 复制进 vault；MVP 为应用 → vault 单向，PDF 仅在应用文库。
- 开源发行工程：CI、Developer ID 签名/公证、分发、社区文档（MVP 完成仅要求本机打包 `.app` 自用）。
- OCR、AI 布局分析、真·版式保持 PDF 重写、手动分块拆分/合并 UI。
- DeepL Provider（仅保留接口扩展点）、DeepSeek 作为默认 Provider（仅用户显式配置并警示）。
- 任意用户 Obsidian 模板文件（Nunjucks/Handlebars/占位符）、依赖 Obsidian Templates/Templater。
- 自定义 `paper-assistant://` 深链、Obsidian 已删笔记自动重建、为同步打开 Obsidian CLI/Local REST API。
- 自动启动/拉取 Ollama 模型、云 ↔ 本地自动回退、云到云自动回退、后台离线重试队列。
- 应用级发布指标：自动更新检查、崩溃上报、遥测/分析。
- 完整 VoiceOver 逐项审计（仅保留 §9.4 键盘与无障碍底线）。

---

## 13. 术语表索引

领域术语定义以 [`GLOSSARY.md`](../GLOSSARY.md) 为准：**Paper**、**Library**、**Reading Progress**、**Text Block**、**Selection**、**Translation Entry**、**Translation Mode**、**Reading Flow（阅读流）**、**Provider**、**Highlight**、**Highlight Note**、**Orphaned Highlight**、**AI Excerpt**、**AI Thread**、**Paper Note**。

---

## 14. 交付给实现者的开工检查清单

1. 阅读本规格、[`GLOSSARY.md`](../GLOSSARY.md)、[ADR-0001](./adr/0001-tauri-rust-trust-boundary.md)、`prototype/reader-ux/README.md` 及需要时的 `.scratch/paper-reading-assistant/research/`。
2. 修复本机工具链：修 `cargo`/llhttp、安装 rustup + `@tauri-apps/cli`；固定 Node 26 LTS + pnpm（`.nvmrc`/`engines`/`packageManager`）。
3. 初始化许可文件 `LICENSE-MIT`、`LICENSE-APACHE` 及 SPDX 元数据；应用 `tauri.conf.json` 固定 identifier `com.paperreading.assistant`、CSP、capabilities。
4. 按 §4.4 建立 Rust 模块与命令契约，按 §5.2 建立 `rusqlite_migration` 初始 schema 与索引。
5. 先实现并自动化测试纯逻辑/Rust 边界（迁移与级联、Provider 解析/重试/脱敏、Obsidian 渲染器、冲突/恢复算法、分块几何算法）。
6. 准备冻结英文验收语料（3–5 篇 + 1 篇纯扫描反例）与确定性 100 篇/1000 高亮夹具库；开发构建启用 mock/故障注入，发布构建剔除。
7. 按 §10 执行金线主线、支线、人工剧本、真实 Provider 轻烟、Obsidian 临时库与 iCloud 实机冒烟、隐私抓包/日志抽查、release 性能实测；结果写入 `.scratch/paper-reading-assistant/acceptance-run.md`。
8. 放行前检查所有 Must 通过、零阻断/严重/一般缺陷；仅轻微可列已知问题。

---

## 15. 来源追溯

| 主题 | 决议票 | 调研/资产 |
| --- | --- | --- |
| Wayfinder 地图与范围 | [Paper Reading Assistant — Wayfinder Map (#1)](https://github.com/titantang/paper_reading_assistant/issues/1) | — |
| PDF 渲染、提取与覆盖层可行性 | [01 — PDF rendering, text extraction & overlay feasibility (#2)](https://github.com/titantang/paper_reading_assistant/issues/2) | [research/01-pdf-engine-overlay-feasibility.md](../.scratch/paper-reading-assistant/research/01-pdf-engine-overlay-feasibility.md) |
| Obsidian 集成机制调研 | [02 — Obsidian integration mechanics (#3)](https://github.com/titantang/paper_reading_assistant/issues/3) | [research/02-obsidian-integration-mechanics.md](../.scratch/paper-reading-assistant/research/02-obsidian-integration-mechanics.md) |
| AI/翻译 Provider 与密钥 | [03 — AI/translation provider integration & secret storage (#4)](https://github.com/titantang/paper_reading_assistant/issues/4) | [research/03-ai-translation-providers.md](../.scratch/paper-reading-assistant/research/03-ai-translation-providers.md) |
| Tauri 栈、持久化与打包 | [04 — Tauri 2 stack, persistence & packaging (#5)](https://github.com/titantang/paper_reading_assistant/issues/5) | [research/04-tauri-stack-persistence-packaging.md](../.scratch/paper-reading-assistant/research/04-tauri-stack-persistence-packaging.md) |
| 同类产品 UX 与陷阱 | [05 — Prior-art UX for immersive translation, highlighting & Obsidian notes (#6)](https://github.com/titantang/paper_reading_assistant/issues/6) | [research/05-prior-art-reading-workflows.md](../.scratch/paper-reading-assistant/research/05-prior-art-reading-workflows.md) |
| 阅读器 UX 原型选择 | [06 — Reader, translation & AI panel UX prototype (#7)](https://github.com/titantang/paper_reading_assistant/issues/7) | [`prototype/reader-ux/`](../prototype/reader-ux/README.md) |
| 翻译流水线与行为契约 | [07 — Translation pipeline & behavior contract (#8)](https://github.com/titantang/paper_reading_assistant/issues/8) | — |
| 标注模型与交互 | [08 — Annotation model & interaction decision (#9)](https://github.com/titantang/paper_reading_assistant/issues/9) | — |
| Obsidian vault 笔记契约 | [09 — Obsidian vault note contract (#10)](https://github.com/titantang/paper_reading_assistant/issues/10) | [research/02-obsidian-integration-mechanics.md](../.scratch/paper-reading-assistant/research/02-obsidian-integration-mechanics.md) |
| AI 解释工作流与上下文 | [10 — AI explanation workflow & context contract (#11)](https://github.com/titantang/paper_reading_assistant/issues/11) | — |
| 本地文库与数据模型 | [11 — Local library & data model decision (#12)](https://github.com/titantang/paper_reading_assistant/issues/12) | — |
| 架构、技术栈与 Provider 边界 | [12 — Architecture, stack & provider boundaries (#13)](https://github.com/titantang/paper_reading_assistant/issues/13) | [ADR-0001](./adr/0001-tauri-rust-trust-boundary.md) |
| MVP 验收标准与非功能需求 | [13 — MVP acceptance criteria & non-functional requirements (#14)](https://github.com/titantang/paper_reading_assistant/issues/14) | — |
| 设置与首次引导 UX | [15 — Settings & onboarding UX decision (#16)](https://github.com/titantang/paper_reading_assistant/issues/16) | — |
| Reading Flow（重排阅读流）替换双语遮罩 | [20 — Reading Flow (#36)](https://github.com/titantang/paper_reading_assistant/issues/36) | [ADR-0002](./adr/0002-reading-flow.md)、[`prototype/reader-ux/`](../prototype/reader-ux/README.md) |
| 汇聚交付（本规格） | [14 — Assemble handoff spec (#15)](https://github.com/titantang/paper_reading_assistant/issues/15) | [`docs/spec.md`](./spec.md) |
