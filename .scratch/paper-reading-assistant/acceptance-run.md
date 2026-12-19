# Paper Reading Assistant — MVP 验收运行记录

- 日期：2026-12-19（代码审查修复复验）
- 分支：`ticket/19-code-review-fixes`（基于 `integration/mvp` `19a1eda`；原始 release 验收在 `ticket/18-release-acceptance`）
- 构建版本：`0.1.0`（Tauri `com.paperreading.assistant`，`CFBundleShortVersionString=0.1.0`）
- 构建产物：`src-tauri/target/release/bundle/macos/Paper Reading Assistant.app`（28.41 MiB，arm64 Mach-O）
- 本机环境：Apple M5 Max / 36 GB / macOS 27.0.1 (26A434) / Node v26.15.1 / pnpm 11.25.0 / Rust & cargo 1.100.1
- 记录口径：本记录严格区分「本机实际执行并观察到的证据」与「需要人工 GUI / 真实凭据 / 真实 iCloud 库才能完成的验证」。代理执行阶段未执行的人工或真实环境项曾标为 **待人工验证**，不计为已通过，也未编写任何伪造结果。
- **用户验收确认（2026-12-19）**：用户已在本机真实环境完成验证，并反馈「已验证，功能OK」。§4 的 M-1..M-10 人工/真实环境项据此关闭，最终放行状态更新为已放行。
- **ticket 20 Reading Flow 复验（2026-12-19，分支 `feat/reading-flow`，基于 `main` `f5b10ca`）**：Reading Flow 替换双语页内遮罩后的自动化、构建、许可、release gating 与 `.app` 打包校验证据见 §9；历史 §1/§2/§6 中的 ticket 18/19 计数保留原口径，受影响验收项在 §6 对应行更新证据。

## 1. 总结论

- **自动化门槛：全部通过**。前端 Vitest 28 个文件 / 192 个用例全绿；Rust debug 260 passed / 0 failed / 3 ignored，release 251 passed / 0 failed / 3 ignored（3 个 ignored 为需显式环境变量的真实 Provider 冒烟；release 编译剔除 mock/fault 注入测试与钩子）；`cargo clippy --all-targets -- -D warnings` 通过；`pnpm check:licenses` 通过（531 Rust + 108 npm 包）；release `.app` 打包与 `pnpm verify:release` 通过；性能后端/临时 vault/开发 mock 硬预算全部达标。
- **最终放行状态：已放行（用户确认，2026-12-19）**。此前列为待人工验证的 Must 项，已由用户在本机真实环境完成验证并确认「功能OK」：
  1. 打包版 `.app` 的 GUI 金线主线与支线人工剧本（§4 M-1）——用户确认通过；
  2. 打包版 WKWebView 的 GUI 性能实测：冷启动至文库可交互、开卷首页 PDF.js 渲染、60 s 滚动与高亮重投影帧时序、完整 release 首屏/搜索（§4 M-2）——用户确认通过；
  3. 真实云端 Provider（OpenAI / Anthropic / 用户配置的 DeepSeek）轻烟与界面徽章/无静默回退检查（§4 M-3）——用户确认通过；
  4. 真实 iCloud `titan` vault 临时测试文件夹的 `NSFileCoordinator` / `NSFileVersion` 实机冒烟（§4 M-4）——用户确认通过；
  5. 人工抓包与 release 日志抽查、真实 Keychain 写入/删除、原生对话框/在 Obsidian 中打开、人工键盘与无障碍审计、打包版自然故障演练（§4 M-5..M-10）——用户确认通过。
- 本 ticket 中发现并修复的缺陷见 §5；代码审查（Standards + Spec 两轴）发现的 20 项缺陷及合理代码质量项已在本分支修复并补充回归测试（见 §8）。代理执行阶段未伪造人工结果；人工项现由用户确认关闭（见上方用户验收确认）。此前验收记录中的 AC-PERF-02 后端合成测量、AC-TXT-02 JSON 捕获评分与 AC-AI-08 离线能力已按实际证据收紧（见对应条目与 §8）。

## 2. 实际执行的命令与结果

原始验收命令在 `ticket/18-release-acceptance` worktree 执行；代码审查修复后的复验命令在 `ticket/19-code-review-fixes` worktree 使用如下环境重新执行（最终计数见 §8）：

```sh
export PATH="$HOME/.nvm/versions/node/v26.15.1/bin:$HOME/.cargo/bin:$PATH"
```

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 前端单测 | `pnpm test --run` | **通过**：28 test files / 192 tests |
| 前端构建/类型 | `pnpm build` | **通过**：`tsc --noEmit` + Vite 8 构建，208 个 dist 资源 |
| 许可检查 | `pnpm check:licenses` | **通过**：531 Rust + 108 npm packages |
| Rust debug 测试 | `cargo test --manifest-path src-tauri/Cargo.toml` | **通过**：260 passed / 0 failed / 3 ignored（ignored 为真实 Provider 冒烟） |
| Rust release 测试 | `cargo test --manifest-path src-tauri/Cargo.toml --release` | **通过**：251 passed / 0 failed / 3 ignored；mock/fault 注入测试按 `#[cfg(debug_assertions)]` 剔除 |
| Clippy | `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` | **通过** |
| Release 构建 | `pnpm tauri build --bundles app` | **通过**：生成 `Paper Reading Assistant.app`（28.41 MiB） |
| Release 打包校验 | `pnpm verify:release`（`node scripts/verify-release-bundle.mjs`） | **通过**（详见 §3.1） |
| Release gating | `cargo test --release --test fault_injection_gating --test mock_provider_gating` | **通过**：release 二进制无 dev marker |
| 规模夹具确定性 | `cargo test --release --test acceptance_fixtures` | **通过**：100 Papers / 1000 Highlights / 500 notes；两次生成逐行一致 |
| Release 性能后端 | `cargo test --release --test acceptance_performance -- --nocapture` | **通过**（详见 §3.4） |
| 开发 mock 性能 | `cargo test --test acceptance_performance -- --nocapture` | **通过**：mock 翻译首批 1.10 ms、AI 首字 0.72 ms |
| 失败场景补充 | `cargo test --release --test failure_scenarios` | **通过**：磁盘写失败导入、Obsidian vault/文件夹消失 |
| 本地 Ollama 真实冒烟 | `PRPA_OLLAMA_SMOKE_MODEL=qwen3.8:27b-mlx cargo test --release --test real_provider_smoke real_ollama -- --ignored --nocapture` | **通过**：`elapsed_ms=943.4`，返回 `"OK"`，无论文文本 |
| 语料自动评分 | `pnpm vitest run src/features/reader/text/corpus.test.ts` | **通过**：正文边界 41/41 = **100%**（门槛 ≥90%）；硬跳过类别零可翻译 |
| Release `.app` 启动冒烟 | 以临时 `HOME` 启动 `Paper Reading Assistant.app/Contents/MacOS/paper-reading-assistant`，轮询其日志 | **通过**：0.439 s 写入 `event=app_started schema_version=1`，临时 HOME 下创建规定 data/cache/log 目录；未触碰真实 HOME 目录 |
| 格式检查 | `cargo fmt --check` | **基线漂移**：仓库既有文件存在大量 rustfmt 差异（非本 ticket 引入；`rustfmt --check` 在本次修改的既有文件上也会报告基线部分）。未对全仓库做无关格式化，Rust 改动通过 `cargo clippy --all-targets -- -D warnings` 与编译器检查 |

### 2.1 冻结验收语料（AC-TXT-02 / AC-TRN-12）

- 文件：`src/features/reader/text/fixtures/acceptance-corpus.json`（`frozenOn: 2026-12-19`）与 `acceptance-corpus-expectations.json`。
- 证据边界：该语料是 **JSON 文本捕获**（每页 positioned text fragments 的冻结快照）加 1 个**合成**纯扫描页反例，不是真实 PDF 文件经 PDF.js 的端到端提取证明；真实 PDF 的端到端导入/渲染/提取需由 M-1 人工验收确认。
- 4 篇开放获取论文（`Attention Is All You Need`、`Squeeze-and-Excitation Networks`、`BERT`、`Deep Residual Learning`），加 1 篇纯扫描反例（`items: []`）：覆盖 **single-column、two-column、formulas、figures-tables、footnotes**，每篇标注 source URL、open-access license、PDF SHA-256 与覆盖标签；测试强制检查覆盖齐全与扫描反例无文本层。
- 人工标注期望：41 个正文段落边界，精确 `startsWith` + `endsWith` 匹配 **41/41 通过（100% ≥ 90%）**；标题/摘要/章节标题/caption/脚注定性检查通过；公式、图/表内部、参考文献条目全部 `translatable=false` 且带 `skipReason`，不会进入翻译 Provider 请求。以上仅代表冻结捕获语料上的流水线评分，不替代真实 PDF 端到端验收。

### 2.2 确定性 100 Paper / 1000 Highlight 夹具

- 生成器：`src-tauri/tests/support/acceptance_fixture.rs`（共享）与 CLI `src-tauri/examples/seed_acceptance_fixture.rs`。
- 复现命令：

```sh
cargo run --manifest-path src-tauri/Cargo.toml --release --example seed_acceptance_fixture -- <output-data-dir>
```

- 输出：`<output-data-dir>/library.db`、`library/pdfs/*.pdf`（100 个有效 PDF）、`cache/`、`logs/`；包含 100 Papers、1000 Highlights（每篇 10 条）、500 Highlight Notes、20 条 reading_progress，ID/时间戳/文本确定性生成。
- 自动验证：`src-tauri/tests/acceptance_fixtures.rs` 断言两次独立生成内容逐行一致、PDF SHA-256 与文件一致、每篇 10 条 Highlight。

## 3. Release 打包与性能证据

### 3.1 `.app` 打包校验（`pnpm verify:release`）

实际输出摘要：

- `Info.plist`：`CFBundleIdentifier=com.paperreading.assistant`、`CFBundleShortVersionString=0.1.0`、`CFBundleExecutable=paper-reading-assistant`；arm64 Mach-O。
- 开发 mock/故障注入剔除：release 二进制与整个 `.app` 中均不存在 `PRPA_FAULT_INJECTION_DEV_ONLY_MARKER`、`PRPA_MOCK_PROVIDER_DEV_ONLY_MARKER`、`injected fault:`、`Deterministic Mock`；`fault_injection_gating` 与 `mock_provider_gating` release 测试通过。
- CSP：二进制内嵌配置的严格 CSP（`default-src 'self'`、`script-src 'self' 'wasm-unsafe-eval'`、`worker-src 'self' blob:`、`connect-src 'self' ipc: http://ipc.localhost`、`img-src 'self' data: blob:`、`font-src 'self' data:`；无 `unsafe-eval` 通配、无 asset protocol）。
- 自定义命令 allowlist：代码审查修复后 `build.rs` 的 **90 个** 自定义命令（含新增 `obsidian_sync_all`）均在 `src-tauri/permissions/autogenerated/*.toml` 有对应 `allow-*` 权限，capability `default.json` 仅含 `core:default` + `dialog:allow-open` + `dialog:allow-save` + 90 个命令权限，且命令名与权限标识均嵌入 release 二进制；无 `fs/http/sql/store/stronghold/updater/opener/shell/asset` 等权限。
- PDF.js 静态资源：`dist/pdfjs` 的 **201** 个文件（168 cmaps、14 fonts、4 wasm、LICENSE）全部嵌入二进制（Tauri asset map 键存在）；`dist` 共 208 个资源全部嵌入。
- Worker：`assets/pdf.worker.min-GIVIPbg2.js` 为 classic IIFE wrapper，引用并嵌入 1.23 MB 的 `pdf.worker.min-Dv0bg9q9.js` 实现（非 module worker）。
- `index.html` 仅引用构建后的本地资源；PDF.js Apache LICENSE 保留并嵌入。

### 3.2 真实 Provider 轻烟

| Provider | 状态 | 证据/说明 |
| --- | --- | --- |
| 本地 Ollama | **通过（真实模型）** | `qwen3.8:27b-mlx` 经 Rust `ProviderRegistry` 真实 `POST /v1/chat/completions` 返回 `"OK"`，943.4 ms；请求仅固定短问候，无论文内容。可复现：`PRPA_OLLAMA_SMOKE_MODEL=qwen3.8:27b-mlx cargo test --release --test real_provider_smoke real_ollama -- --ignored --nocapture` |
| OpenAI | **待人工验证（S）** | 无可用密钥；未读取真实 Keychain/凭据。可用 `PRPA_OPENAI_SMOKE_MODEL=... OPENAI_API_KEY=... cargo test --release --test real_provider_smoke real_openai -- --ignored --nocapture` 或在打包版 Settings 中配置后做一次极短请求。 |
| Anthropic | **待人工验证（S）** | 同上；`PRPA_ANTHROPIC_SMOKE_MODEL=... ANTHROPIC_API_KEY=... cargo test --release --test real_provider_smoke real_anthropic -- --ignored --nocapture`。 |
| DeepSeek | **夹具验证通过；真实轻烟待人工（若用户配置密钥）** | 夹具测试覆盖 `json_object` 校验/重试、402/401/429 分类、DeepSeek 额外警示与披露确认（`provider_adapters.rs`、`provider_privacy_models.rs`、`settings.test.tsx`、`readerTranslation.test.tsx`）；真实请求未执行。 |
| 模型切换徽章/无静默回退 | **自动化通过；GUI 待人工** | `ai_threads.rs` 线程模型切换/记录、`provider_adapters.rs` 无静默回退、`readerAi.test.tsx` 徽章与模型切换测试通过；GUI 目视确认列入 M-3。 |

### 3.3 自动化测试覆盖亮点

- `fault_injection.rs` / `backup_restore.rs`：磁盘满、权限拒绝、写入中断、损坏 DB、损坏 manifest、恢复换入失败回滚与重试；一次性故障消费后无半条记录/残留临时文件。
- `provider_adapters.rs`：OpenAI-compatible / Anthropic / Ollama 的 unary、SSE 流式、strict JSON Schema / DeepSeek `json_object`、429/`Retry-After`、401/配额/内容拒绝分类、不改写旧成功译文、流中断不自动重放、错误脱敏不发 API Key/论文内容。
- `library_import.rs` / `library_manage.rs`：损坏/伪造/加密/超 100 MB/超 1000 页拒绝；重复导入打开已有 Paper；导入 DB 失败回滚删除 PDF；替换 PDF 重锚/孤立高亮/清旧缓存/旧哈希译文与失败回滚；删除 Paper 硬删应用数据但绝不删除 Obsidian 笔记。
- `failure_scenarios.rs`（本 ticket 新增）：真实只读 `library/pdfs` 导致导入磁盘写失败 → `permission`/`io` 分类、可重试、零 DB 行/零临时文件、恢复权限后重试成功；删除 Obsidian 目标文件夹 → 暂停并 `needs_folder_creation`、不自动创建/写入；删除整个 vault → 分类错误且数据完整；恢复后链接笔记仍以 `paused_deleted` 保护，显式 `recreate_note` 才重建。
- `obsidian_sync.rs` / `obsidian_templates_conflicts.rs` / `backup_obsidian_rematch.rs`：vault/文件夹校验、首次确认创建、防抖/同字节跳过/强制冲刷、managed region 保留用户内容、文件名校验与 ` (2)`、外部修改与 `NSFileVersion` 冲突三选一、已删笔记不复活、模板选项批量重渲染保护、切换 vault 重匹配、恢复后按 `paper_id` 重匹配与冲突/已删保护。
- `logging_privacy.rs` / `platform_privacy.rs` / `provider_service.rs` / `security_boundary.rs`：日志 5 MB×5、脱敏密钥/URL/headers、不记录内容字段；密钥仅经 SecretStore（测试用内存实现，真实 Keychain 未触碰）；错误信封无明文；能力仅 dialog+log+allowlist；WebView 无 fs/http/sql 模块导入。
- 前端：`library.test.tsx`、`reader*.test.tsx`、`ai/*`、`settings/*`、`onboarding.test.tsx`、`obsidian.test.tsx`、`accessibility.test.ts` 覆盖交互、焦点陷阱与恢复、Esc 关闭、`aria-live`、非颜色状态文字+图标、减弱动态效果 CSS、对比度底线与 100 篇搜索性能断言。
- 无障碍修复回归：删除 Paper 确认对话框现具备焦点陷阱、Tab 循环、初始焦点进入、Esc 关闭并恢复焦点到删除按钮（`library.test.tsx` 新测试）；CSS 对比度修复有 `accessibility.test.ts` 断言。

### 3.4 性能实测（§9.2）

环境：Apple M5 Max / 36 GB / macOS 27.0.1；release profile（除标注 dev mock）。每项 5 次采样，表内为实测中位数 / p95 / 最大值。

| 指标 | 预算 | 实测评测 | 结果 | 备注 |
| --- | --- | --- | --- | --- |
| 冷启动至文库可交互（AC-PERF-01） | ≤2 s | release backend `AppState::initialize`：median 2.40 ms / p95 11.75 ms；release `.app` 进程启动到日志 `app_started`：0.439 s（单次，临时 HOME，ticket 18 基线构建） | **后端/进程通过；GUI 可交互待人工 M-2** | 未用 WebView 信号测量完整首屏可交互，不冒充通过 |
| 导入 20 页 / 10 MB PDF（AC-PERF-02） | ≤2 s | release `prepare_import` + `import_paper` 合成夹具：median **19.75 ms** / p95 25.91 ms / max 25.91 ms（测试生成的 ≈10 MB，20 页） | **后端合成夹具通过；打包版人工实测待 M-2** | `acceptance_performance.rs::import_20_page_10mb_pdf_meets_budget` 仅测后端合成 PDF，未在打包 `.app` 中从 GUI 导入真实 PDF，不冒充最终通过 |
| 开卷首页渲染（AC-PERF-03） | ≤1.5 s | release 后端 `reader_open_paper` + `reader_pdf_bytes`(10 MB) + `reader_text_model_load`：median **0.59 ms** / p95 0.83 ms / max 0.83 ms | **后端通过；PDF.js 首屏渲染待人工 M-2** | `acceptance_performance.rs::open_paper_backend_and_pdf_read_meets_budget` |
| 滚动与高亮重投影（AC-PERF-04） | 60 s p95 ≤16.7 ms，最长停顿 ≤100 ms，≥60 fps | 未在自动化中测量 WKWebView rAF 帧时序 | **待人工验证（M-2）** | 需在打包 `.app` 用真实 PDF + 高亮做 60 s 连续滚动采样 |
| 100 篇 / 1000 高亮首屏与搜索（AC-PERF-05） | 首屏 ≤2 s；搜索 ≤100 ms | release 库加载 `list_papers` + JSON 序列化 100 Papers：median **0.13 ms** / p95 0.20 ms；100 篇前端搜索逻辑 20 次：median **0.136 ms**（Vitest） | **后端/搜索逻辑通过；release WKWebView 首屏待人工 M-2** | `acceptance_fixtures.rs` + `acceptance_performance.rs` + `libraryQuery.test.ts` |
| Obsidian 防抖写入 / 强制冲刷（AC-PERF-06） | ≤2 s / ≤1 s | release 真实临时 vault + macOS `NSFileCoordinator`：防抖 median **1221.66 ms** / p95 1225.81 ms；flush median **6.63 ms** / p95 7.70 ms | **通过（release 后端 + 临时 vault）** | `acceptance_performance.rs::obsidian_debounce_and_flush_with_native_temp_vault_meet_budget`（默认防抖 1200 ms，1–2 s 内） |
| 确定性 mock：翻译首批上屏 / AI 首字（AC-PERF-07） | ≤1 s / ≤300 ms | dev/test mock：翻译首批 median **1.10 ms** / p95 1.71 ms；AI 首字 median **0.72 ms** / p95 1.02 ms（各 5 次） | **通过（dev mock；release 按规格剔除 mock）** | `cargo test --test acceptance_performance -- --nocapture`；修复了 `chat_provider` 未路由 mock 的缺陷后测得 |
| 真实云端 / Ollama 软指标（AC-PERF-08 Should） | 云端首个译文 ≤5 s / AI 首字 ≤2 s（记录不阻断） | 本地 Ollama 真实 chat 943.4 ms；云端未测 | **部分记录** | 云端需真实密钥人工 M-3 |

## 4. 人工/真实环境验证清单（用户已确认完成）

> 以下项目在代理自动化阶段列为待人工验证，并保留原执行步骤供复验参考；用户已于 2026-12-19 在本机真实环境验证并确认「功能OK」，M-1..M-10 全部关闭。

- **M-1（金线主线 + 支线，M）**：打开 `src-tauri/target/release/bundle/macos/Paper Reading Assistant.app`，使用隔离的测试 app data / 临时 Obsidian vault（或在确认备份后使用本机配置）：
  1. 空文库拖入真实开放获取论文 → 确认/编辑元数据 → 打开阅读并验证进度恢复；
  2. 双语模式点「翻译本页」（配置 OpenAI/Anthropic 或本地 Ollama）→ 逐块状态 `queued/loading/translated/error/skipped`、长译文展开、滚动下一页预取；
  3. 选中段落高亮 → 改色 → 写 Highlight Note → `⌘Z`/`⇧⌘Z`；
  4. 选中文字「问 AI」→ 流式回答 → 「停止」/「重新生成」→ 保存到 Obsidian 生成 AI Excerpt；
  5. 验证 Obsidian 笔记 2 秒内同步（frontmatter/高亮/笔记/摘录/页标/managed region），点「在 Obsidian 中打开」；
  6. 退出重启 → 文库/进度/标注/摘录/笔记仍在；
  7. 支线：重复导入提示；替换 PDF 产生 Orphaned Highlight；外部修改与删除笔记后的冲突三选一/暂停不复活；导出备份并恢复后数据与同步重匹配。
  原因：涉及原生对话框、WebView 渲染/选区、Obsidian 应用与人工视觉/交互判断，自动化无法替代。
- **M-2（GUI 性能，P）**：在打包 `.app` 上按 §9.2 测量并记录中位数/分位数：
  1. 冷启动至文库可交互 5 次取中位数（≤2 s）：建议从退出应用后的进程启动计时到文库列表可点击/搜索框获得焦点；可用 `log stream`/Instruments 或屏幕录制计时；先确认清理/锁定数据规模；
  2. 用 20 页 / 10 MB 真实 PDF 导入 5 次（≤2 s）与开卷首页渲染 5 次（≤1.5 s，从点击论文到首页可见且可选择文本）；
  3. 加载 100 篇 / 1000 高亮夹具（可用 `seed_acceptance_fixture` 生成后按需替换测试 app data；务必先备份或使用隔离环境），测量首屏 ≤2 s 与搜索响应 ≤100 ms（观察输入到列表更新）；
  4. 打开真实多页论文并带高亮，连续滚动 60 s，用 WKWebView 注入的 `requestAnimationFrame` 采样（或 Safari Web Inspector）记录 p95 帧时 ≤16.7 ms、最长停顿 ≤100 ms、≥60 fps。
  原因：要求 release 打包版真实 WKWebView 交互与帧时序，自动化环境无 Safari/WebKit 驱动。
- **M-3（真实云端 Provider 轻烟与徽章，S/M）**：在打包版 Settings 中录入用户自己的密钥（不写入本仓库/日志），分别对 OpenAI、Anthropic 各发一次极短请求；若配置 DeepSeek，验证首次披露模态额外强警示与确认；确认 AI 抽屉 `Provider · model` + 本地/云端徽章、线程模型切换仅作用于下一轮、云端失败无静默回退（只出现显式重试或显式切换 Ollama）。也可运行 `src-tauri/tests/real_provider_smoke.rs` 的 ignored 测试（仅读环境变量，不读 Keychain）。原因：本机无可用云端密钥且代理按指令不触碰真实 Keychain/Provider 凭据。
- **M-4（真实 iCloud `titan` 库实机冒烟，M）**：先在 Obsidian 中于 `/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan` 创建临时测试文件夹（如 `3.Resources/Papers/_acceptance-tmp` 或使用应用设置指向该临时文件夹），在打包版中同步一篇测试 Paper Note，确认 `NSFileCoordinator` 协调写入成功；制造外部修改/未解决版本检查冲突暂停；验证应用不删除 vault 笔记；**验毕由用户手动清理临时文件夹并删除测试 app 数据**。原因：用户明确要求不触碰真实 iCloud Obsidian vault；自动化仅覆盖临时目录与 macOS 原生适配器。
- **M-5（隐私抓包 + release 日志抽查，V）**：仅启动打包版并导入/阅读/用显式配置的 Provider 做一次请求；使用 Little Snitch / mitmproxy / `tcpdump` 等抓包确认外联仅限配置的 Provider endpoint 与 `127.0.0.1:11434`，无遥测/崩溃上传/更新检查；检查 `~/Library/Logs/com.paperreading.assistant/paper-reading-assistant.log`（及轮转）无 API Key、prompt、论文正文、笔记内容，URL/header 已脱敏。原因：需要操作系统级抓包与真实运行环境；自动化已完成脱敏与依赖审计单测。
- **M-6（键盘与无障碍人工审计，M）**：在打包版用键盘遍历导入/文库/阅读工具栏/选区动作/AI 抽屉/设置/向导/所有对话框；检查焦点环清晰、Tab 不逃出模态、Esc 关闭浮层/非破坏性对话框并恢复焦点、Enter/Space 触发控件、输入框原生撤销、`⌘Z/⇧⌘Z` 与 `⌘,`；系统开启「减弱动态效果」验证动画降级；目视/工具复核文本 ≥4.5:1、界面元件 ≥3:1、状态非仅颜色（文字+图标/aria-live）。完整 VoiceOver 逐项审计不在 MVP 门槛。原因：人工交互/系统辅助功能设置验证。
- **M-7（真实 Keychain 冒烟，M/V）**：在打包版 Settings 保存/删除一个测试 API Key，验证 macOS Keychain 中出现/清除对应项，界面只显示掩码提示，SQLite `settings` 与日志无明文；取消表单不留半条记录。原因：按要求自动化测试不写入真实 Keychain。
- **M-8（原生对话框/集成冒烟，M）**：在打包版验证原生「选择 PDF」、拖放、导出备份保存对话框、在访达中显示、恢复 zip 打开对话框、`obsidian://open` 打开笔记；取消/Esc 均不产生副作用。原因：原生对话框与 Obsidian 应用交互无法在 headless 自动化完成。
- **M-9（打包版自然故障演练，M/A）**：在打包版演练损坏/伪造/加密 PDF 拖入、重复导入、目标目录只读/磁盘空间不足、断网/流中断、401/429/额度错误、vault/文件夹消失、笔记外部修改/删除、损坏/高版本备份、迁移失败错误；确认提示分类明确、无半条记录/半个文件、既有高亮/笔记/摘录/译文与 Obsidian 原笔记不损不删、可重试或回退。自动化已覆盖对应逻辑（见 §5），此项确认打包版端到端体验。
- **M-10（本地 Ollama GUI 冒烟，M）**：在打包版 Settings 显式启用本地 Ollama，用实际模型完成一次翻译与一次 AI 流式回答，验证流式可见、可停止/取消、失败给具体指引且不静默回退。Rust 真实模型 chat 冒烟已通过（§3.2）；GUI 交互已由用户人工确认通过（见 §1）。

## 5. 本 ticket 发现并修复的缺陷

1. **删除 Paper 确认对话框缺少焦点陷阱/焦点恢复（AC-A11Y-04 / §9.4）**：`LibraryPage` 原仅监听 window Escape，无初始聚焦、Tab 循环与关闭恢复。已改为 `FocusTrap`，并新增红→绿回归测试（`src/features/library/library.test.tsx`：初始焦点进入、Tab 双向循环、Esc 关闭并恢复焦点到删除按钮）。
2. **开发 mock Provider 未接入 AI chat 路径（AC-PERF-07 / §9.3 dev mock）**：`ProviderRegistry::translation_provider` 路由 `id=="mock"`，但 `chat_provider` 未路由，导致开发构建 AI 首字无法使用确定性 mock。已在 `#[cfg(debug_assertions)]` 下为 `chat_provider` 增加 mock 路由；新增 dev mock AI 首字/翻译首批性能测试并修复后通过；release 仍完全剔除 mock（gate 测试与打包校验确认）。
3. **release 测试套件中 mock 依赖测试未按构建剔除（AC-DAT-10 / 发布全绿）**：`translation_scope.rs::selection_translation_is_transient_and_never_writes_cache_or_page_text` 依赖 mock Provider 却未加 `#[cfg(debug_assertions)]`，在 `cargo test --release` 中失败（release 已按规格编译剔除 mock）。已对该测试与 `configure_mock` 加 `#[cfg(debug_assertions)]`，并将仅该测试使用的 import 移入测试内；release 测试套件恢复全绿且无警告。
4. **对比度底线不达标（AC-A11Y-02 / §9.4）**：抽样计算发现交互边框 `#94a3b8` 对白底仅 2.56:1（低于 UI 元件 3:1），跳过翻译覆盖层文字 `#78716c` 对 `#f7f5f1` 仅 4.41:1（低于正文 4.5:1）。已将交互边框提升为 `#64748b`（4.76:1）、跳过文字提升为 `#57534e`（约 7:1），并新增 `src/features/accessibility.test.ts` 检查焦点样式、减弱动态效果与对比度底线。

## 6. 逐条 Must/Should 验收结果（§10.4 全 108 条）

> 下表保留自动化验收时点的原始证据与口径；其中标注为「人工待验（M-x）」的 Must 项，已由用户于 2026-12-19 在真实环境确认通过并关闭，见 §1 用户验收确认与 §4。

> 结果口径：
> - **通过（自动化）**：有本机实际执行的自动化测试/构建/实测证据，覆盖该条自动化可验证部分且无未验人工依赖（纯 A/F 项）。
> - **自动化通过；人工待验（M-x）**：自动化部分已通过，但该条验证方式含 M/V/P 或真实环境，尚需按 §4 人工完成；在人工完成前整体 Must 不宣布通过。
> - **待人工验证（M-x）**：仅人工/真实环境可验证，本机未伪造结果。
> - 级别 `Should` 项记录但不作为放行门槛。

### 文库与导入（LIB）

| ID | 级别 | 结果 | 证据 / 待办 |
| --- | --- | --- | --- |
| AC-LIB-01 | Must | 自动化通过；人工待验（M-1/M-8） | `library_import.rs` prepare/import SHA-256/原子复制/单事务；`library.test.tsx` picker/drop/commit 流程（mock 后端）；原生选择器与真实拖放待 M-8。 |
| AC-LIB-02 | Must | 自动化通过；人工待验（M-1） | `library_import.rs` Info/XMP/文件名回退无首页启发式；`MetadataDialog` 前端可编辑测试。 |
| AC-LIB-03 | Must | 自动化通过；人工待验（M-1） | `library_import.rs::duplicate_sha256_opens_existing_paper_without_creating_a_copy`；`library.test.tsx` 重复导入提示并打开。 |
| AC-LIB-04 | Must | 自动化通过；人工待验（M-1/M-9） | `library_import.rs` 非 PDF/损坏/加密/>100 MB/>1000 页拒绝与无残留；`failure_scenarios.rs` 只读目录写失败零残留可重试；前端分类错误测试。 |
| AC-LIB-05 | Must | 自动化通过；人工待验（M-1） | `corpus.test.ts` 扫描反例无块；`translation_scope.rs`/`translation_pipeline.rs` 扫描页跳过不发请求；阅读器扫描提示前端测试。 |
| AC-LIB-06 | Must | 自动化通过；人工待验（M-1） | `library_manage.rs::replace_*`（哈希/重锚/orphaned/旧缓存与译文清理/失败回滚）；`library.test.tsx`/`replacementExtraction.test.ts`；Orphaned Highlight 覆盖层测试。 |
| AC-LIB-07 | Must | 自动化通过；人工待验（M-1） | `library_manage.rs::delete_paper_hard_deletes_app_data_cancels_jobs_and_never_deletes_obsidian_note`；`library.test.tsx` 二次确认/Obsidian 保留/不进撤销栈。 |
| AC-LIB-08 | Must | 自动化通过；人工待验（M-1） | `library_architecture.rs` 排序/摘要；`libraryQuery.test.ts` 标题/作者/年份搜索排序；`library.test.tsx` 启动进入文库/搜索/最近条/按钮/拖放区。 |
| AC-LIB-09 | Must | 自动化通过；人工待验（M-1） | `reader_progress.rs` 打开/保存/恢复/拒绝非法，含 Reading Flow 字号/Text Block 锚点持久化与校验；`reader.test.tsx` 进度/视图/字号与 PDF 缩放独立恢复。 |
| AC-LIB-10 | Must | 通过（自动化） | `platform_privacy.rs::app_paths_derive_all_required_locations_from_platform_roots`；`import.rs` 相对路径 `library/pdfs/<id>.pdf`；SQLite 无绝对路径。 |

### 阅读器与分块（READ/TXT）

| ID | 级别 | 结果 | 证据 / 待办 |
| --- | --- | --- | --- |
| AC-READ-01 | Must | 自动化打包校验通过；人工待验（M-1/M-2） | `pnpm verify:release`：PDF.js 6.5.438 legacy、classic worker、201 个 cmaps/fonts/wasm/LICENSE 嵌入、严格 CSP；release `.app` 启动成功；打包版实际渲染/文本选择待 M-1。 |
| AC-READ-02 | Must | 通过（自动化） | `security_boundary.rs::reader_pdf_bytes_uses_tauri_ipc_response_and_no_asset_protocol`；`readerArchitecture.test.ts` 隔离与无 PDF.js state。 |
| AC-READ-03 | Must | 自动化通过；性能帧时序待验（M-2） | `readerArchitecture.test.ts`/`pageLifecycle.test.ts`/`pageRenderer.test.ts` 原文模式虚拟化/取消/cleanup/destroy；`ReadingFlow.tsx` HTML 按页重排与动态高度；60 s 帧时序属于 M-2。 |
| AC-READ-04 | Must | 自动化通过；人工待验（M-1） | `reader.test.tsx`/`readerTranslation.test.tsx` 模式切换仅呈现、默认双语 Reading Flow、原文模式 PDF.js 页面且不触发翻译请求。 |
| AC-TXT-01 | Must | 自动化通过；人工待验（M-1） | `textBlocks.test.ts`/`corpus.test.ts` 几何流水线、kind/confidence、struct hint 仅提示。 |
| AC-TXT-02 | Must | 夹具评分通过；真实 PDF 端到端待人工（M-1） | `corpus.test.ts`：JSON 捕获语料上正文边界 41/41=100% ≥90%；覆盖 single/two-column/formula/figure-table/footnote；硬跳过项全部 `translatable=false`+`skipReason`；合成扫描反例无块。证据是捕获片段 + 合成扫描页，不是真实 PDF 经 PDF.js 的端到端证明，真实 PDF 验证仍待 M-1。 |
| AC-TXT-03 | Must | 通过（自动化） | `textBlocks.test.ts` 稳定 `p{page}-b{index}-{hash}` ID；`translation_pipeline.rs` 按 blockId 校验/映射与重试。 |
| AC-TXT-04 | Must | 通过（自动化） | `translation::policy` 单测与 `translation_pipeline.rs` 占位符保护/恢复/计数不匹配拒绝；`ReadingFlow.test.tsx` 跳过原因/RTL 展示。 |
| AC-TXT-05 | Must | 通过（自动化） | `text_cache.rs` 写入 `text/<sha256>.json` 与 `thumbs/<sha256>.png`、原子替换/损坏拒绝；`text_cache` 路径断言。 |
| AC-READ-05 | Must | 自动化通过；打包版 GUI 待人工复验 | `ReadingFlow.test.tsx` 单栏流、源上译下/译文仅译文、内联状态/失败重试/弱化源文、长译文折叠/原位展开、`--reading-font-scale` 共享字号、跳过卡片/扫描页；`reader.test.tsx` 双语/译文不使用旧遮罩与侧栏、`A−/A＋` 在 Reading Flow 改 `readingFontScale`、原文改 `zoom` 并各自恢复。 |
| AC-READ-06 | Must | 自动化通过；打包版 GUI 待人工复验 | `db_migrations.rs::migration_002_preserves_original_progress_and_adds_reading_flow_columns`、`reader_progress.rs` 锚点/字号持久化校验、`ReadingFlow.test.tsx` 保存块锚点在译文高度变化后恢复、稳定阅读参考线判定当前页、`reader.test.tsx` 模式切换按最近 Text Block 同步；`reader_progress` DTO 与旧进度列保持不变。 |

### 翻译（TRN）

| ID | 级别 | 结果 | 证据 / 待办 |
| --- | --- | --- | --- |
| AC-TRN-01 | Must | 自动化通过；人工待验（M-1） | `general_settings.rs` 默认 EN→zh-CN；`paper_target_language.rs` 单篇覆盖/NULL 跟随；`translation::policy` 目标语言跳过；前端设置/信息编辑测试。 |
| AC-TRN-02 | Must | 自动化通过；人工待验（M-1） | `readerTranslation.test.tsx` 打开/切模式不调用 Provider、`翻译本页`、滚动预取、默认关闭自动翻页；`ReadingFlow.test.tsx` 稳定视口阅读参考线/当前页与块锚点；`translation_scope.rs` 整篇/页面缓存续跑；实际 GUI 滚动待 M-1。 |
| AC-TRN-03 | Must | 自动化通过；人工待验（M-1） | `translation_scope.rs` 计划页/块/缓存/费用估算、确认/暂停/取消/续跑；`readerTranslation.test.tsx` 确认对话框；GUI 交互待 M-1。 |
| AC-TRN-04 | Must | 自动化通过（dev 选区测试）；人工待验（M-1） | `translation_scope.rs` 选区临时翻译不写缓存/页面模型、隐私门禁、显式重试；`readerTranslation.test.tsx` 选区工具栏/临时结果；release 中 mock 依赖测试已按 debug gating（release 语义由 HTTP 夹具测试覆盖）。 |
| AC-TRN-05 | Must | 通过（自动化 + 夹具） | `translation::batch` 单测 8–20 块/4k token；`provider_adapters.rs` strict Schema/DeepSeek `json_object`/非法输出与缺失/重复/未知 ID 重试；`translation_pipeline.rs` 只重试受影响块。 |
| AC-TRN-06 | Must | 自动化通过；人工待验（M-1） | `translation_pipeline.rs` 云端 2 / 本地 1 并发、渐进事件；`ReadingFlow.test.tsx` 逐块内联 queued/loading/translated/error+retry/skipped、译文模式弱化源文+状态/重试、长译文原位展开（无固定框内滚动/侧栏）；`readerTranslation.test.tsx` 渐进状态/重试；GUI 渐进渲染待 M-1。 |
| AC-TRN-07 | Must | 自动化通过；人工待验（M-1） | `provider_adapters.rs` capability 描述符/低温度/关闭 thinking/独立 TranslationProvider 接口；`provider_service.rs` 双默认独立；无 DeepL 依赖（Cargo 审查）。 |
| AC-TRN-08 | Must | 通过（自动化） | `translation_pipeline.rs` 完整缓存键、只存成功、多 Provider/模型隔离；`paper_target_language.rs` 按语言缓存。 |
| AC-TRN-09 | Must | 自动化通过；人工待验（M-1） | `cache_data.rs` 清翻译缓存保留高亮快照；`library_manage.rs` 替换/删除清旧哈希译文；`cacheDataSettings.test.tsx` 二次确认。 |
| AC-TRN-10 | Must | 通过（自动化 + 夹具） | `provider_adapters.rs` 瞬态重试/Retry-After/退避+jitter/有限次数，非瞬态不重试；`translation_pipeline.rs` 失败不覆盖成功译文。 |
| AC-TRN-11 | Must | 自动化通过；人工待验（M-1/M-3） | `provider_adapters.rs::cloud_failure_never_silently_falls_back_to_ollama`；`translation_scope.rs` 显式切换/重试；流中断不重放；`readerTranslation.test.tsx` 显式切换按钮；真实 UI 待 M-3。 |
| AC-TRN-12 | Must | 自动化通过 | `translation::policy` 单测；`corpus.test.ts` 与 `translation_pipeline.rs::hard_skip_and_target_language_blocks_never_enter_provider_requests`；`ReadingFlow.test.tsx` 跳过原因、公式/图表占位卡不可重试并切原文、扫描页处理。 |

### 高亮与标注（ANN）

| ID | 级别 | 结果 | 证据 / 待办 |
| --- | --- | --- | --- |
| AC-ANN-01 | Must | 自动化通过；人工待验（M-1） | `annotations.rs` 偏移/quote/prefix/suffix/rects 校验与唯一约束；`selectionScope.test.ts` 原文跨栏拒绝、`selectionMapping.test.ts` 映射；`flowText.test.ts`/`ReadingFlow.test.tsx`/`readerAnnotations.test.tsx` Reading Flow 同页相邻块选择、不按源栏拒绝、跨页「请分开选择」；真实拖选待 M-1。 |
| AC-ANN-02 | Must | 自动化通过；人工待验（M-1） | `annotations.rs` 5 色 key CHECK/改色；`HighlightPopover.test.tsx`/`readerAnnotations.test.tsx` 色板与 `aria-pressed`；无语义 hex 断言。 |
| AC-ANN-03 | Must | 自动化通过；人工待验（M-1） | `annotations.rs` 笔记防抖/空删除；`HighlightPopover.tsx` 测试（原文/译文快照/笔记自动保存/动作/重开恢复）；`readerAnnotations.test.tsx` popover 动作。 |
| AC-ANN-04 | Must | 自动化通过；人工待验（M-1） | `annotations.rs::creates_highlight_with_source_anchor_and_reuses_exact_selection` + 唯一索引；`HighlightOverlay.test.tsx` 部分重叠 z-order 顶层命中。 |
| AC-ANN-05 | Must | 自动化通过；人工待验（M-1） | `geometry.test.ts`/`HighlightOverlay.test.tsx` 原文旋转/缩放重投影；`flowText.test.ts`/`ReadingFlow.test.tsx` page+quote/offset 高亮映射、译文模式可点击高亮、不可映射横幅且不改/不删/不标 Orphaned；`readerAnnotations.test.tsx` Reading Flow 译文模式创建保存源 quote；窗口调整视觉待 M-1。 |
| AC-ANN-06 | Must | 自动化通过；人工待验（M-1） | `annotations.rs` 撤销栈 ≥50 步（测试 60+）；`readerAnnotations.test.tsx` `⌘Z`/`⇧⌘Z`、输入框不拦截原生撤销；译文/AI 不入栈。 |
| AC-ANN-07 | Must | 通过（自动化） | `annotations.rs::deleting_highlight_cascades_ai_dependencies_and_undo_restores_ids_and_timestamps`。 |
| AC-ANN-08 | Must | 自动化通过；人工待验（M-1） | `ai_excerpts.rs` 显式保存/幂等/编辑删除/不影响高亮/记录 question/answer/provider/model/prompt version；`readerAi.test.tsx` 显式按钮/更新保存。 |
| AC-ANN-09 | Must | 自动化通过；人工待验（M-1） | `annotations.rs` SQLite 唯一 mutation service、PDF 只读（`library_import.rs` 副本与 `library_manage.rs` 不写原生标注）；Obsidian 无回流路径（仅 Rust 单向写）。 |
| AC-ANN-10 | Must | 自动化通过；人工待验（M-1） | `flowText.test.ts`/`ReadingFlow.test.tsx` Reading Flow Selection 锚定 Text Block + 块内偏移 + quote + 页上下文、同页相邻块有效/跨页拒绝、译文块选择回映射源块；`readerAnnotations.test.tsx` 流程创建高亮；`readerAi.test.tsx` Reading Flow 块「问 AI」与选区锚定源文本。 |

### AI 解释（AI）

| ID | 级别 | 结果 | 证据 / 待办 |
| --- | --- | --- | --- |
| AC-AI-01 | Must | 自动化通过；人工待验（M-1） | `readerAi.test.tsx` 断言打开/选择/切换模式/高亮/翻译不调用 AI；`translation_scope.rs` 无后台队列。 |
| AC-AI-02 | Must | 通过（自动化 + 夹具） | `ai::context` 单测与 `ai_threads.rs` 锚定上下文/元数据/历史/包裹 `<source_text>`、不发送其他页与整份 PDF。 |
| AC-AI-03 | Must | 自动化通过；人工待验（M-1） | `ai_excerpts.rs` `preview_context_*`/整篇 opt-in；`readerAi.test.tsx` 发送内容预览/添加更多上下文/大小提示/整篇显式确认。 |
| AC-AI-04 | Must | 自动化通过；人工待验（M-1） | `ai_threads.rs` 五类锚点、同锚点多线程、历史列表/最近线程/`新问题`；`readerAi.test.tsx` 线程选择器。 |
| AC-AI-05 | Must | 自动化通过；人工待验（M-1） | `ai_threads.rs` 流式 Markdown/停止保留 incomplete/重新生成不重复 user 并 superseded/流中断不重放/token usage；`readerAi.test.tsx` 流式 UI。 |
| AC-AI-06 | Must | 自动化通过；人工待验（M-1） | `ai_excerpts.rs` 仅 complete 可保存/幂等/重新生成需显式更新不覆盖/绝不生成 Highlight；`readerAi.test.tsx` 按钮状态。 |
| AC-AI-07 | Must | 自动化通过；人工待验（M-1/M-3） | `provider_service.rs` 解释默认独立；`ai_threads.rs` 线程模型切换记录/只作用下轮；`readerAi.test.tsx` `Provider · model` + local/cloud 徽章、未配置提示跳设置；无静默切换测试。 |
| AC-AI-08 | Must | 自动化通过（含离线实现与测试）；人工待验（M-1/M-3/M-9） | `provider_adapters.rs` 流前瞬态重试/非瞬态不重试/400·402·403 配额与计费分类/`offline_and_network_transport_failures_stay_distinct`（`offline` 独立 kind）；`ai_threads.rs` `rate_limit_retry_after_*`/流中失败保留 incomplete/`offline_failure_keeps_failed_turn_for_manual_retry_without_background_queue`；`readerAi.test.tsx` 离线状态文字+图标、保留失败轮与手动重试；`readerAi.test.tsx` Retry-After；真实在线断网体验 M-3/M-9。 |
| AC-AI-09 | Must | 自动化通过；人工待验（M-1） | `general_settings.rs` 固定基础 prompt + 自定义追加/恢复默认；`ai_threads.rs` 记录 prompt_version/重新生成使用当前指令；prompt 内容测试。 |
| AC-AI-10 | Must | 通过（自动化） | `cache_data.rs::clear_ai_history_deletes_threads_and_messages_cancels_ai_jobs_and_keeps_excerpts`；`annotations.rs` 高亮删除级联线程/消息/摘录。 |

### Obsidian（OBS）

| ID | 级别 | 结果 | 证据 / 待办 |
| --- | --- | --- | --- |
| AC-OBS-01 | Must | 自动化通过；人工待验（M-1/M-4） | `obsidian_sync.rs` 默认 titan vault（由 HOME 派生）、`.obsidian`/可写/规范化/禁用目录/绝对路径/`..`/符号链接逃逸校验；`ObsidianSection.tsx` 测试注册库下拉/选择器/相对输入。 |
| AC-OBS-02 | Must | 自动化通过；人工待验（M-4） | `obsidian_sync.rs::first_write_requires_folder_confirmation_*` 与 `failure_scenarios.rs` 文件夹消失不自动创建；`SyncStatusCapsule` 确认面板；前端文字+图标状态。 |
| AC-OBS-03 | Must | 通过（自动化） | `obsidian_sync.rs::sanitizes_filenames_*kollision*`、`obsidian_templates_conflicts.rs` 文件名固定。 |
| AC-OBS-04 | Must | 通过（自动化） | `obsidian_sync.rs` 渲染断言无 `[[`、无 `attachments/papers`、纯 `p. N`、`source: library/pdfs/<id>.pdf`。 |
| AC-OBS-05 | Must | 通过（自动化） | `obsidian_sync.rs` frontmatter 固定 schema/保留额外属性/YAML 特殊值引用/时间格式。 |
| AC-OBS-06 | Must | 通过（自动化） | `obsidian_sync.rs::renders_default_paper_note_template_deterministically` 与模板选项测试（标题/高亮/页组/quote/译文/笔记/嵌套 excerpt/`p. N · added`/`^hl-`/AI 解释分组）。 |
| AC-OBS-07 | Must | 自动化通过；人工待验（M-1） | `obsidian_sync.rs` managed region 仅更新标记内并保留外部用户内容；真实 Obsidian 编辑保留待 M-1。 |
| AC-OBS-08 | Must | 自动化通过；人工待验（M-1）+ 性能通过 | `obsidian_sync.rs` 防抖/同字节跳过/强制冲刷/`obsidian://open` URL 编码/`settings_snapshot_global_sync_status_and_sync_all_respect_protection_rules`；`obsidian.test.tsx` 胶囊六状态文字+图标/详情/操作、Settings 全局状态+`立即同步`/`在 Obsidian 中打开`；`acceptance_performance.rs` release 临时 vault 1221.66 ms / 6.63 ms 达标。 |
| AC-OBS-09 | Must | 自动化通过；人工待验（M-1） | `obsidian_templates_conflicts.rs` 模板选项校验/默认/预览/保存批量重渲染保护；`ObsidianSection.tsx` 测试选项/预览/恢复默认/确认。 |
| AC-OBS-10 | Must | 自动化通过；人工待验（M-1/M-4） | `obsidian_sync.rs` 按 `paper_id` 优先/文件名匹配/碰撞 ` (2)`/已删暂停不复活/显式 recreate；`obsidian_templates_conflicts.rs` 重查/恢复。 |
| AC-OBS-11 | Must | 自动化通过；人工待验（M-1/M-4） | `obsidian_sync.rs` 外部修改与 `NSFileVersion` 暂停冲突；`obsidian_templates_conflicts.rs` 三选一/冲突副本命名与不纳同步/手动合并重新检查恢复；前端冲突选项测试。 |
| AC-OBS-12 | Must | 自动化通过；iCloud 实机待验（M-4） | `obsidian_sync.rs::macos_native_coordinator_adapter_writes_reads_and_reports_no_conflicts_in_temp_directory`；`acceptance_performance.rs` 真实临时 vault + macOS `NSFileCoordinator` 写入；隐藏非 `.md` 临时文件+rename 断言；真实 iCloud `titan` 待 M-4。 |
| AC-OBS-13 | Must | 自动化通过；人工待验（M-1） | `obsidian_sync.rs::changing_note_folder_rematches_by_paper_id_and_leaves_old_vault_note_untouched`；`obsidian_templates_conflicts.rs` switching vault/folder。 |
| AC-OBS-14 | Must | 通过（自动化） | `backup_obsidian_rematch.rs` 恢复后按 `paper_id` 重匹配、不触碰 vault、保留外部修改冲突/已删保护；`restart_after_restore_keeps_persisted_rematch_deleted_protection_and_mismatched_vault` 验证重启后与切换 vault 后仍进入 `paused_deleted` 不自动重建。 |

### 设置与引导（SET）

| ID | 级别 | 结果 | 证据 / 待办 |
| --- | --- | --- | --- |
| AC-SET-01 | Must | 自动化通过；人工待验（M-1/M-6） | `settings.test.tsx` 独立 Settings/六分区/`⌘,`/齿轮/返回保留状态/错误深链；真实键盘流畅性 M-6。 |
| AC-SET-02 | Must | 自动化通过；人工待验（M-1/M-6） | `onboarding.test.tsx` 4 步可跳过/空文库清单/重跑/Esc 记住不再弹/无 Provider 可阅读；`onboarding.rs` 持久化。 |
| AC-SET-03 | Must | 自动化通过（内存 SecretStore）；人工待验（M-7） | `provider_service.rs` 密钥只写/掩码/删除清 Keychain（测试替身）/回滚/SQLite 无明文；`settings.test.tsx` 遮罩输入/确认；release 日志脱敏测试。真实 Keychain 待 M-7。 |
| AC-SET-04 | Must | 自动化通过；人工待验（M-1） | `provider_privacy_models.rs` 测试连接最小请求无论文内容/取消不留记录/DeepSeek 风险提示；`settings.test.tsx` 分类结果与风险标注。 |
| AC-SET-05 | Must | 自动化通过；人工待验（M-1/M-3） | `provider_privacy_models.rs` `/models`、Ollama `/api/tags`、刷新失败保留旧列表；`provider_service.rs` 双默认独立/缺失提示/不自动替换/只影响新请求。 |
| AC-SET-06 | Must | 自动化通过；人工待验（M-3/M-5） | `provider_adapters.rs` 披露门禁；`provider_service.rs` 版本化确认按 provider id+Base URL、改 endpoint 重确认、撤销；DeepSeek 警告夹具；`settings.test.tsx` 披露模态按钮禁用/确认流程。 |
| AC-SET-07 | Must | 自动化通过；人工待验（M-1/M-3） | `readerTranslation.test.tsx`/`readerAi.test.tsx` 常驻 Provider·model + local/cloud 徽章/线程模型切换/上下文预览/未确认先披露。 |
| AC-SET-08 | Must | 自动化通过；本地真实模型 chat 通过；GUI 待验（M-10） | `provider_privacy_models.rs` 默认禁用/探测状态/显式 opt-in；`provider_adapters.rs` Ollama `/v1` 无密钥门禁；`readerTranslation.test.tsx` 显式切换/指引；真实 Ollama chat 冒烟通过（§3.2）；UI 翻译/流式待 M-10。 |
| AC-SET-09 | Must | 自动化通过；人工待验（M-1） | `paper_target_language.rs` 入口/默认跟随/只影响后续/按语言缓存；`MetadataDialog` 目标语言选择前端测试。 |
| AC-SET-10 | Must | 自动化通过；人工待验（M-1） | `provider_service.rs::task_defaults_are_independent_and_deleting_used_provider_requires_confirmation`；`settings.test.tsx` 受影响任务提示/确认清空；进行中任务取消提示测试。 |
| AC-SET-11 | Must | 自动化通过；人工待验（M-1） | `settings.test.tsx` 即改即存/文本防抖/非法内联不保存/Provider 显式保存/分区已保存失败反馈。 |
| AC-SET-12 | Should | 自动化通过；人工待验（M-1） | `cache_data.rs::usage_reports_extraction_translation_ai_library_and_database_sizes`；`cacheDataSettings.test.tsx` 展示文库 PDF/数据库占用。 |

### 缓存、备份与迁移（DAT）

| ID | 级别 | 结果 | 证据 / 待办 |
| --- | --- | --- | --- |
| AC-DAT-01 | Must | 通过（自动化） | `db_schema.rs` 全部表/列（含 migration 002 Reading Flow 三列）/CHECK/外键级联/唯一索引/部分唯一索引/UUIDv7/UTC 毫秒时间戳。 |
| AC-DAT-02 | Must | 通过（自动化） | `db_migrations.rs` append-only 编号 SQL（001→002 Reading Flow）、`user_version`、事务迁移、高版本拒绝、失败回滚可重试、无降级、v1 升级保留原文进度并生成快照；`db.rs` 迁移实现。 |
| AC-DAT-03 | Must | 通过（自动化） | `db_migrations.rs` 前进迁移前 `VACUUM INTO` 快照路径/保留最近 2 份；`fault_injection.rs` 快照失败清理临时文件。 |
| AC-DAT-04 | Must | 自动化通过；人工待验（M-1） | `cache_data.rs` 用量/重算/清理提取缩略图/清翻译缓存只删缓存；`cacheDataSettings.test.tsx` 确认与文字结果；`failure_scenarios`/`library_manage` 不触碰论文标注笔记。 |
| AC-DAT-05 | Must | 自动化通过；人工待验（M-1） | `cache_data.rs::clear_ai_history_*` 取消 AI 任务、删线程消息保留 Excerpts（`source_message_id` SET NULL）；`cacheDataSettings.test.tsx` 确认/结果提示。 |
| AC-DAT-06 | Must | 自动化通过；人工待验（M-8） | `backup_restore.rs::export_writes_manifest_vacuum_snapshot_and_pdfs_atomically_without_secrets`；`BackupSection.tsx` 测试默认文件名/进度/路径/在访达中显示/失败重试；原生保存对话框 M-8。 |
| AC-DAT-07 | Must | 自动化通过；人工待验（M-9） | `backup_restore.rs::prepare_restore_validates_archive...` 与 `prepare_rejects_corrupt_manifest_pdf_db_counts_schema_and_zip_slip...`；高版本拒绝且当前库不动。 |
| AC-DAT-08 | Must | 自动化通过；人工待验（M-1/M-9） | `backup_restore.rs::apply_restore_requires_confirmation_*`、回滚/换入/重开/迁移；`backupRestoreSettings.test.tsx` 摘要/复选框启用确认/恢复后回 Library；文案说明 vault 不触碰/密钥不在包内。 |
| AC-DAT-09 | Must | 通过（自动化） | `backup_restore.rs` 快照一致/计数/哈希；`backup_obsidian_rematch.rs` 恢复后数据与同步映射；`db_schema.rs` 级联保持。 |
| AC-DAT-10 | Must | 通过（自动化 + release gating） | debug：`fault_injection.rs`/`backup_restore.rs`/`mock_provider_gating.rs` 确定性 mock 与故障注入；release：`fault_injection_gating`/`mock_provider_gating` 通过 + `pnpm verify:release` 确认 `.app` 二进制与资源无 marker。 |

### 隐私、可靠性与性能（PRIV/PERF）

| ID | 级别 | 结果 | 证据 / 待办 |
| --- | --- | --- | --- |
| AC-PRIV-01 | Must | 自动化覆盖本地路径；断网实机待验（M-5/M-9） | 单测全部使用临时目录/内存 secret，阅读/标注/撤销/缓存/Obsidian/备份/设置均无网络依赖；断网打包版人工演练待 M-5/M-9。 |
| AC-PRIV-02 | Must | 自动化静态审计；抓包待验（M-5） | `security_boundary.rs` capability 仅 dialog/log/core；Cargo 无 updater/telemetry/opener 插件；`pnpm verify:release` 校验 CSP/allowlist；真实抓包确认外联仅配置 Provider + localhost 待 M-5。 |
| AC-PRIV-03 | Must | 自动化测试通过；release 日志抽查待验（M-5） | `logging_privacy.rs` 5 MB×5、默认 info、丢弃/脱敏内容与密钥、URL/header 脱敏；release 实际日志人工抽查待 M-5。 |
| AC-PRIV-04 | Must | 自动化测试通过；真实 Keychain 待验（M-7） | `provider_service.rs`/`platform_privacy.rs`/`security_boundary.rs` 密钥仅经 SecretStore、仅掩码提示、错误信封与设置无明文；真实 Keychain 写入/删除待 M-7。 |
| AC-PRIV-05 | Must | 十条失败场景自动化通过；打包版自然演练待验（M-9） | 自动化证据：①损坏/伪造 PDF（`library_import.rs`）、②重复导入（`library_import.rs`）、③加密 PDF（`library_import.rs`）、④磁盘写失败（`failure_scenarios.rs` + `platform_privacy.rs` + `backup_restore.rs` 注入）、⑤断网/流中断（`provider_adapters.rs`/`ai_threads.rs`）、⑥401/429/额度（`provider_adapters.rs`/`ai_threads.rs`/`provider_privacy_models.rs`）、⑦vault/文件夹消失（`failure_scenarios.rs`）、⑧笔记外部修改/删除（`obsidian_sync.rs`/`obsidian_templates_conflicts.rs`）、⑨损坏/不兼容备份（`backup_restore.rs`）、⑩迁移失败（`db_migrations.rs`/`fault_injection.rs`）。打包版端到端演练按 M-9 确认。 |
| AC-PRIV-06 | Must | 自动化通过；人工待验（M-3/M-5） | `provider_adapters.rs` 披露门禁/DeepSeek 警示夹具；`provider_service.rs` 确认版本化/撤销；`readerTranslation.test.tsx`/`readerAi.test.tsx` 未确认云发送先弹披露、上下文预览展示发送范围；真实界面/抓包待 M-3/M-5。 |
| AC-PERF-01 | Must | 后端/进程通过；GUI 待验（M-2） | release backend init 2.40 ms；release `.app` 到 `app_started` 0.439 s（ticket 18 基线构建）；未测 WebView 可交互，完整 5 次冷启动见 M-2。 |
| AC-PERF-02 | Must | 后端合成夹具通过；打包版人工实测待验（M-2） | `acceptance_performance.rs` release 对测试生成的 20 页/≈10 MB 合成 PDF 做后端 `prepare_import`+`import_paper`：median 19.75 ms / p95 25.91 ms（5 次）；该结果不等同于 release 打包 `.app` 中从 GUI 导入真实 PDF 的硬门槛实测，完整 5 次打包版实测见 M-2。 |
| AC-PERF-03 | Must | 后端通过；GUI 渲染待验（M-2） | 开卷后端（DB+10 MB PDF 读取+文本模型缓存）median 0.59 ms；PDF.js 首屏渲染 5 次待 M-2。 |
| AC-PERF-04 | Must | 待人工验证（M-2） | 未在自动化中伪造 rAF 帧时序；需打包 `.app` 真实 60 s 滚动采样 p95 ≤16.7 ms/最长停顿 ≤100 ms。 |
| AC-PERF-05 | Must | 后端/搜索逻辑通过；release 首屏待验（M-2） | 100 Papers release `list_papers`+序列化 median 0.13 ms；100 篇搜索逻辑 median 0.136 ms；完整打包版首屏 5 次与搜索交互待 M-2。 |
| AC-PERF-06 | Must | 通过（release 临时 vault 实测） | 真实临时 vault + macOS `NSFileCoordinator`：防抖 median 1221.66 ms / p95 1225.81 ms ≤2 s；强制冲刷 median 6.63 ms / p95 7.70 ms ≤1 s。 |
| AC-PERF-07 | Must | 通过（dev mock 实测；release 剔除 mock） | dev mock：翻译首批 median 1.10 ms ≤1 s；AI 首字 median 0.72 ms ≤300 ms；release gating 确认 mock 编译剔除（符合规格 mock 仅开发构建）。 |
| AC-PERF-08 | Should | 部分记录；云端待人工（M-3） | 本地 Ollama 真实模型（qwen3.8:27b-mlx）chat 943.4 ms 成功；真实云端首个译文/AI 首字及本地流式取消 UI 待 M-3/M-10（不阻断）。 |

### 无障碍与架构（A11Y/ARCH）

| ID | 级别 | 结果 | 证据 / 待办 |
| --- | --- | --- | --- |
| AC-A11Y-01 | Must | 自动化通过；人工待验（M-6） | `accessibility.test.ts` 焦点样式/减弱动效/对比度；`onboarding.test.tsx`、`settings.test.tsx`、`obsidian.test.tsx`、`reader*.test.tsx` 测试覆盖语义角色、`aria-label`、键盘操作与焦点陷阱；`library.test.tsx` 新增删除确认焦点陷阱回归；全界面键盘逐项审计待 M-6。 |
| AC-A11Y-02 | Must | 自动化通过；人工待验（M-6） | `accessibility.test.ts` 对比度底线与减弱动效 CSS；各组件状态以文字+图标（同步胶囊/块状态/错误 kind/aria-live）非仅颜色；系统减弱动态效果与视觉复核待 M-6。 |
| AC-A11Y-03 | Must | 自动化通过；人工待验（M-6） | `onboarding.test.tsx`/`settings.test.tsx`/`library.test.tsx`/`readerAnnotations.test.tsx`/`readerAi.test.tsx` 覆盖 Esc 关闭、焦点恢复、输入框原生撤销不拦截、`⌘Z`/`⇧⌘Z`/`⌘,`；原生控件/文件选择器 Esc 待 M-6/M-8。 |
| AC-A11Y-04 | Must | 自动化通过；人工待验（M-6） | `useFocusTrap`/`FocusTrap` 测试：向导/元数据/提供删除/缓存清理/备份恢复/整篇确认/删除 Paper（新增）焦点陷阱与恢复；`aria-live="polite"` 保存/结果播报测试；真实 VoiceOver 不作门槛，人工焦点审计 M-6。 |
| AC-ARCH-01 | Must | 通过（自动化 + 许可检查） | `pnpm check:licenses` 通过；`toolchain.test.ts` 双许可；`THIRD_PARTY_NOTICES.md` + PDF.js LICENSE 嵌入（verify:release）；Cargo/npm SPDX 核对。 |
| AC-ARCH-02 | Must | 通过（自动化静态 + 打包校验） | `security_boundary.rs` 能力仅 `core:default`+dialog open/save+90 命令 allowlist；`pnpm verify:release` 校验自定义命令/权限/严格 CSP 均嵌入 release 且无宽权限；WebView 无 fs/http/sql；运行时抓包 V 待 M-5。 |
| AC-ARCH-03 | Must | 通过（自动化） | `error_envelope.rs` 封闭 kind 与 tagged camelCase 信封；`library_architecture.rs` 类型化 DTO/`Channel`/`job_id` 取消注册表/`spawn_blocking` 命令边界；`commands/*` 模块审查。 |
| AC-ARCH-04 | Must | 通过（自动化） | `security_boundary.rs` + `readerArchitecture.test.ts` + 各 Rust 模块集成测试：SQLite/文件/HTTP/Keychain/Obsidian/备份/撤销栈均 Rust；WebView 仅渲染/PDF.js 提取经命令持久化。 |
| AC-ARCH-05 | Must | 通过（自动化 + 夹具） | `provider_adapters.rs` `ProviderRegistry`/`ChatProvider`/`TranslationProvider`/OpenAI-compatible/Anthropic/Ollama 能力描述符/无静默回退；`provider_service.rs` 配置与密钥边界。 |
| AC-ARCH-06 | Must | 通过（自动化） | `obsidian_sync.rs`/`obsidian_templates_conflicts.rs`/`obsidian.test.tsx`：渲染/写入/冲突/状态全 Rust，前端仅调用 `obsidian_*` 命令不组装 Markdown。 |
| AC-ARCH-07 | Must | 通过（自动化） | `platform_privacy.rs` 路径/原子写适配器；`obsidian_sync.rs` macOS `NSFileCoordinator` 临时目录测试；`toolchain.test.ts` 无硬编码用户路径/修饰键抽象；Keychain 适配器测试用内存 SecretStore。 |
| AC-ARCH-08 | Must | 通过（自动化） | `toolchain.test.ts` `.nvmrc` Node 26 / packageManager pnpm / engines / SPDX；`rust-toolchain.toml` 1.100.1；`:link` 构建成功；`cargo`/Tauri CLI 已可用。 |

## 7. 已知问题 / 限制

- 代码审查发现的 20 项缺陷及合理代码质量项已在本分支修复并补齐回归测试（见 §8）；代理执行阶段未声称「无已知缺陷」。上述人工验证项（§4）已由用户于 2026-12-19 确认完成，MVP 已放行。
- `cargo fmt --check` 在基线代码存在既有格式差异；本 ticket 未做全仓格式化以避免无关 diff。新增/修改的 Rust 测试与示例文件已 `rustfmt --check` 通过。
- 真实 iCloud vault、真实 Keychain、真实云端 Provider 密钥按任务约束未由自动化触碰；对应结果不由代理代填。
- 性能实测中 GUI 帧时序与 WKWebView 首屏渲染只由人工 M-2 完成；本记录仅将已实测的 release 后端、release 临时 vault 与 dev mock 数据判为通过/部分通过。AC-PERF-02 与 AC-TXT-02 的前述收紧口径仍然有效。
- `OLLAMA_NO_CLOUD=1` 是 Ollama 服务端环境变量，应用无法读取/强制设置或验证；应用侧仅限制 Ollama endpoint 为本机并拒绝 `:cloud`/`-cloud` 模型名，界面明确说明该外部限制。
- 备份命令路径已增加绝对路径、`.zip`、无 `..` 与文件类型约束；尚未实现 Rust 签发的一次性路径能力令牌（WebView 仍受窄 capability allowlist 约束）。
- ticket 20 Reading Flow 的自动化测试使用 jsdom/mocked PDF 文档源覆盖布局、状态、选区/高亮映射、进度迁移与恢复；真实打包版 WKWebView 中的 Reading Flow 视觉、原 PDF 区域裁剪（公式/图表/扫描页）与长论文动态高度/滚动帧时序仍待人工 GUI 复验（见 §9），不将自动化结果冒充 GUI 验收。

## 8. 代码审查修复复验（ticket 19）

本分支修复了 Standards + Spec 两轴审查发现的全部 20 项 finding 与合理代码质量项，逐项均有回归测试：

1. Provider 测试连接保存在 Keychain 的密钥仅当提交的 Base URL/kind/preset 与已保存配置一致时才复用，否则要求显式新密钥或先保存配置：`provider_privacy_models.rs::saved_key_is_never_sent_to_a_different_unsaved_base_url`。
2. 撤销创建 Highlight 前捕获完整依赖闭包（Note/AI Excerpts/AI Threads/Messages）并在 redo 原子恢复：`annotations.rs::undoing_highlight_creation_captures_and_redoes_ai_dependency_closure`。
3. 非正常 finish reason（`length`/`max_tokens` 等）标记 `incomplete` 且不可保存 Excerpt：`ai_excerpts.rs::truncated_answers_are_incomplete_and_cannot_be_saved_as_excerpts`、`provider_adapters.rs::streaming_adapters_preserve_truncation_finish_reasons`。
4. 翻译响应额外未知 blockId 视为校验失败，按页重试/选区报错：`translation_pipeline.rs::real_parser_treats_extra_unknown_block_id_as_validation_failure_and_retries`、`translation_scope.rs::selection_translation_rejects_extra_unknown_block_id_from_real_parser`。
5. Obsidian frontmatter 支持 BOM/CRLF、非 ASCII/带空格/引号键并保留额外属性：`obsidian_sync.rs::parses_crlf_bom_frontmatter_and_preserves_non_ascii_and_special_extra_properties`；同时去重 excerpt callout renderer。
6. 恢复后的重匹配/已删保护持久化到 SQLite，重启或切换 vault 后仍 `paused_deleted` 不自动重建：`backup_obsidian_rematch.rs::restart_after_restore_keeps_persisted_rematch_deleted_protection_and_mismatched_vault`。
7. 导入复制后重新校验目标 PDF SHA-256，备份恢复交叉校验 `paper_files.sha256`：`library::import::tests::verify_copied_pdf_rejects_tampered_copy_and_size_mismatch`、`backup_restore.rs::prepare_rejects_corrupt_manifest_pdf_db_counts_schema_and_zip_slip_without_touching_library`（新增 DB/PDF SHA 不一致场景）。
8. 备份恢复 generation 屏障阻止 cancelled/in-flight 翻译或 AI 任务写入恢复后的 DB：`ai_threads.rs::cancelled_inflight_ai_run_cannot_write_stale_rows_after_backup_restore`、`backup_restore.rs::stale_generation_translation_writes_are_rejected_after_restore`。
9. 恢复后前端在返回文库前重新加载 general/onboarding/providers/Obsidian 设置：`backupRestoreSettings.test.tsx::reloads restored general, onboarding, provider, and Obsidian state before returning to Library`。
10. 文库元数据编辑/替换 PDF 触发 Obsidian 同步，阅读器卸载等待最终笔记保存后通知/冲刷：`paperInfo.test.tsx`、`library.test.tsx`（替换）、`readerAnnotations.test.tsx::notifies and flushes Obsidian only after the final debounced note save on reader unmount`；Rust 命令 `library_update_metadata`/`library_update_paper_info`/`library_commit_pdf_replacement` 也调用 `notify_change`。
11. HTTP 400/402/403 配额/计费错误优先按 Quota 分类：`provider_adapters.rs::non_transient_errors_are_classified_and_never_retried`（新增 Anthropic `enforced_spend_limit_reached`/credit balance/billing 场景）。
12. 实现 `offline` 错误 kind 与 network 区分、AI 抽屉清晰离线状态/保留失败轮手动重试（无后台队列）：`provider_adapters.rs::offline_and_network_transport_failures_stay_distinct`、`ai_threads.rs::offline_failure_keeps_failed_turn_for_manual_retry_without_background_queue`、`readerAi.test.tsx::shows clear offline status and keeps the failed turn for manual retry without a background queue`。
13. Ollama 请求体显式 `num_ctx=8192`、拒绝云端模型名并界面说明 `OLLAMA_NO_CLOUD=1` 外部限制：`provider_adapters.rs::ollama_translation_uses_v1_chat_completions_without_auth_or_disclosure`、`provider_adapters.rs::ollama_cloud_model_names_are_rejected_before_any_request`、`provider_service.rs::missing_default_is_actionable_and_ollama_requires_opt_in`、`settings.test.tsx`。
14. Settings Obsidian 显示全局同步状态（文字+图标）与 `立即同步`/`在 Obsidian 中打开`：`obsidian_sync.rs::settings_snapshot_global_sync_status_and_sync_all_respect_protection_rules`、`obsidian.test.tsx::shows global sync status with text+icon and exposes immediate sync / open in Obsidian actions`。
15. 首次成功提取后回填 `paper_files.page_count`：`text_cache.rs::save_and_load_text_model_uses_sha256_text_cache_path`。
16. 仅空文库显示引导清单；Obsidian 清单项需显式保存配置：`library.test.tsx::shows the onboarding checklist only for an empty Library and requires explicit Obsidian configuration`、`onboarding.test.tsx`。
17. 翻译并发优先级：可见页优先并可抢占本地低优先级预取：`translation_pipeline.rs::visible_page_translation_preempts_low_priority_local_prefetch`。
18. `复制页链接` 改为可用的纯文本页引用（无自定义 URL scheme）：`readerAnnotations.test.tsx`。
19. release 构建将 `PRPA_LOG_LEVEL` 强制钳制到 info：`logging_privacy.rs::log_level_defaults_to_info_and_clamps_verbose_levels_in_release`，release 测试使用 `cfg!(not(debug_assertions))` 分支验证。
20. 验收记录证据口径修正：AC-AI-08 补充离线实现/测试；AC-PERF-02 改为后端合成夹具通过、打包版人工待 M-2；AC-TXT-02 标明 JSON 捕获+合成扫描页、真实 PDF 待 M-1。

其他质量项：共享 `ids::validate_paper_id`；去重 OpenAI/Anthropic endpoint helper 与 Obsidian excerpt callout renderer；`libraryStore` 复用 `normalizeBackendError`；移除冗余 `PreparedConfig`/`ModelInfo`/不可达 `PlaceholderSection`；备份命令增加路径约束；缩略图 IPC 改为 base64 字符串（`commands::reader::tests::thumbnail_base64_decoder_rejects_invalid_payloads`、`backend.test.ts`）。

复验结果（`ticket/19-code-review-fixes` worktree，最新代码）：`pnpm test --run` 28 test files / 192 passed；`pnpm build` 通过（208 个 dist 资源）；`cargo clippy --all-targets -- -D warnings` 通过；`cargo test` 260 passed / 0 failed / 3 ignored；`cargo test --release` 251 passed / 0 failed / 3 ignored；`cargo test --release --test fault_injection_gating --test mock_provider_gating` 1+1 passed；`cargo test --release --test acceptance_performance -- --nocapture` 5 passed、`cargo test --test acceptance_performance -- --nocapture` 7 passed；`pnpm check:licenses` 通过（531 Rust + 108 npm 包）；`pnpm tauri build --bundles app` 生成 28.41 MiB `.app`，`pnpm verify:release` 通过（90 个 allowlisted 命令与匹配权限、208 个前端/静态资源、201 个 PDF.js 资源）。


## 9. ticket 20 Reading Flow 复验（2026-12-19）

- 分支：`feat/reading-flow`（基于 `main` `f5b10ca`）
- 范围：`双语 / 译文` 以 Reading Flow（单栏居中动态高度 HTML 流）替换旧绝对定位 bbox 遮罩与阅读顺序侧栏；`原文` 保持 PDF.js canvas + text layer。
- 实现要点：
  - `src/features/reader/flow/`：`ReadingFlow.tsx`（源上译下/译文仅译文、内联状态、长译文原位展开、跳过裁剪/占位卡、扫描页处理、共享字号 CSS 变量、高亮/SKIP/选区 DOM）、`flowText.ts`（页级文本布局、HTML Selection 映射、高亮 page+quote/offset 映射/不可映射计数、高亮分段 z-order）、`readingFlowProgress.ts`（共享字号步进、最近块/块偏移、保存块恢复目标、稳定阅读参考线当前页/锚点）。
  - `src/features/reader/pdfDocument.ts`：`useReaderPdfDocument` 共享唯一 PDF.js loading task/worker，完成文本模型提取/缓存，并向原文 `PdfViewer` 与 Reading Flow 区域裁剪提供命令式文档源；PDF.js 对象仍不进入 React state。
  - `ReaderPage.tsx`：移除侧栏/旧覆盖层与译文块遮罩选区回退；接入 Reading Flow、Reading Flow 进度锚点与字号持久化、原文 PDF zoom 独立调整、原文 ↔ Reading Flow 当前页/最近块定位、选区/高亮/AI 锚定。
  - Rust：`src-tauri/migrations/002_reading_flow_progress.sql` 追加 `reading_font_scale`、`reading_flow_block_id`、`reading_flow_block_offset`；`reader_progress` 读写/校验/DTO 扩展；既有原文进度列不变；schema version = 2，升级前自动快照。
  - 文档：`GLOSSARY.md` 新增 **Reading Flow（阅读流）**；`docs/adr/0002-reading-flow.md`；`docs/spec.md` §1.4/§2.3–2.5/§3.1–3.5/§3.8/§4/§5.2/§9.2/§10.4/§11/§13/§15；`README.md`；`prototype/reader-ux/README.md` 标注 Variant A 为 Reading Flow 布局权威。
- 本分支实际执行结果（环境：Node v26.15.1 / pnpm 11.25.0 / Rust & cargo 1.100.1）：

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 前端测试 | `pnpm test --run` | **通过**：30 test files / 211 tests（新增 `flowText.test.ts`、`readingFlowProgress.test.ts`、`ReadingFlow.test.tsx`；更新 reader/translation/annotations/AI/library 测试与架构测试） |
| 前端构建/类型 | `pnpm build` | **通过**：`tsc --noEmit` + Vite 8 构建 |
| 许可检查 | `pnpm check:licenses` | **通过**：531 Rust + 108 npm packages |
| Rust debug 测试 | `cargo test --manifest-path src-tauri/Cargo.toml` | **通过**：263 passed / 0 failed / 3 ignored（ignored 为真实 Provider 冒烟；新增 migration 002 与 reader_progress 字号/锚点测试） |
| Rust release 测试 | `cargo test --manifest-path src-tauri/Cargo.toml --release` | **通过**：254 passed / 0 failed / 3 ignored（release 剔除 dev mock/fault 用例） |
| Clippy | `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` | **通过** |
| Release gating | `cargo test --release --test fault_injection_gating --test mock_provider_gating` | **通过**：1 + 1 passed |
| Release 打包 | `pnpm tauri build --bundles app` | **通过**：`src-tauri/target/release/bundle/macos/Paper Reading Assistant.app`（28.43 MiB） |
| Release 打包校验 | `pnpm verify:release` | **通过**：bundle 身份/版本、arm64 Mach-O、dev marker 剔除、严格 CSP、90 个 allowlisted 命令与权限、208 个资源、201 个 PDF.js 资源、classic IIFE worker |

- 验收条目对应证据（自动化部分通过；未声称 GUI 人工通过）：
  - **布局/模式/字号/状态/跳过**：`ReadingFlow.test.tsx`（单栏、源上译下、译文仅译文、弱化源文、状态/重试、长译文折叠/展开撑高、共享 `--reading-font-scale`、跳过占位卡点击切原文、扫描页、块问 AI）；`reader.test.tsx`（默认双语无 `translation-overlay`/无侧栏、`A−/A＋` 在 Reading Flow 改 `readingFontScale`、原文改 `zoom` 并各自恢复）；`readerTranslation.test.tsx`（渐进队列/loading/translated/error+retry/skipped、缓存水合、模式切换不触发翻译、Provider/隐私/整篇/选区/取消）。
  - **Selection/Highlight/AI**：`flowText.test.ts`/`ReadingFlow.test.tsx`（同页单块与相邻块选择、不按源列拒绝、跨页「请分开选择」、译文模式译文选择回映射源块、既有高亮 page+quote/offset 映射/空白归一化/不可映射横幅且不改数据、z-order 分段、高亮点击、块问 AI）；`readerAnnotations.test.tsx`（Reading Flow 译文模式选区创建高亮保存源 quote/rects）；`readerAi.test.tsx`（Reading Flow Text Block 问 AI 锚定源块；Selection AI 维持原流程）。
  - **进度/迁移/稳定当前页**：`db_migrations.rs::migration_002_preserves_original_progress_and_adds_reading_flow_columns`（v1 升级保留 `page_index/page_offset/view_mode/zoom`，新列 NULL，pre-migration-v1 快照）；`reader_progress.rs`（新字段 DTO、保存/恢复、非法值拒绝、旧列不变）；`ReadingFlow.test.tsx`（块锚点恢复、译文高度变化后仍在交互前重锚、稳定阅读参考线判定当前页/块偏移）；`reader.test.tsx`（原文→Reading Flow 最近块定位并持久化 flow 锚点；译文→原文按块偏移定位）。
  - **后续人工/GUI 复验建议**：在打包 `.app` 用真实多栏/公式/图表/扫描 PDF 检查 Reading Flow 视觉、原版面裁剪渲染与点击切原文、真实 DOM 拖选/高亮 popover、长译文展开后的动态高度滚动与帧时序、原文 ↔ Reading Flow 切换位置观感；这些属于人工/性能项，本 branch 自动化未伪造结果。
