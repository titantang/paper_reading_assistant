# Paper Reading Assistant

> A local-first paper reading assistant for macOS — import a PDF, read it with immersive translation, highlight and annotate, ask AI for explanations, and write notes into your Obsidian vault.

本机运行、面向 macOS 的论文阅读助手：导入 PDF 后开始阅读，在原文上做沉浸式翻译、高亮标注、AI 解释，并将高亮与笔记写入你的 Obsidian vault。所有数据保存在本机，AI Provider 可自行配置，不绑定单一厂商。

## 当前状态

**MVP 规划阶段，尚未开始实现。**

项目通过 wayfinder 地图推进产品与技术决策，所有决策记录在 GitHub Issues：

- **Wayfinder Map**: https://github.com/titantang/paper_reading_assistant/issues/1
- 已迁移 15 张 tickets：01–12 已解决，13–15 待解决
- 当前 frontier：**#14 — 13 — MVP acceptance criteria & non-functional requirements**、**#16 — 15 — Settings & onboarding UX decision**
- 目的地产物：一份可直接交给实现者/agent 开工的产品 + 技术规格；实现本身不在地图范围内

## MVP 目标功能

- **导入与阅读**：从本机导入论文 PDF，复制进应用管理的本地文库；文库首页、最近阅读/继续阅读、阅读进度保存。
- **沉浸式翻译**：以 PDF 原文版面中的 `Text Block` 为单位，在 `原文 / 双语 / 译文` 三种视图间切换；按需翻译当前页并跟随阅读，支持长译文展开与回退、公式/图表/参考文献等跳过与提示、按块缓存和整篇翻译费用确认。
- **高亮与标注**：单页内跨行文本高亮（5 色、无固定语义），每条高亮可附一条 `Highlight Note`；缩放/旋转及译文视图下仍锚定源 PDF 文本；支持标注撤销/重做。
- **AI 解释**：显式触发（选区、高亮、文本块、页面或 AI 抽屉追问），流式回答、停止/重新生成；显式保存为 `AI Excerpt`，不自动灌入笔记。
- **Obsidian 集成**：将每篇论文写成一个 `Paper Note`（frontmatter + 元数据 + 高亮/笔记/AI 摘录），使用原生 Obsidian callout 与 managed region 保护手写内容；iCloud 协调写入与冲突检测。MVP 为应用 → vault 单向写入，PDF 保留在应用文库中。
- **本地优先与隐私**：SQLite 存元数据/标注/译文缓存/AI 会话；API key 只存在 macOS Keychain；Provider 支持 OpenAI 兼容 API、Anthropic 与本地 Ollama；支持手动备份/恢复。

## 拟定技术方向

以下方向来自已解决的研究与决策 tickets，最终架构由 ticket 12 锁定（见 [`docs/adr/0001-tauri-rust-trust-boundary.md`](./docs/adr/0001-tauri-rust-trust-boundary.md)）：

| 方面 | 方向 |
| --- | --- |
| 应用外壳 | Tauri 2 + Rust 后端 + React 19 + TypeScript + Vite（macOS 优先，保持跨平台可能） |
| PDF 引擎 | PDF.js（`pdfjs-dist` 6.x，legacy build + 自托管 worker/cmaps/fonts/wasm） |
| 本地存储 | Rust 侧 `rusqlite`（迁移） + `app_data_dir()` 下的 `library.db` 与 `library/pdfs/` |
| AI / 翻译 | Rust 侧统一 Provider registry，OpenAI 兼容 + Anthropic 适配器，本地 Ollama 显式启用；密钥用 macOS Keychain |
| Obsidian | Rust 后端直接读写 vault 文件；`NSFileCoordinator` 协调原子写、hash / `NSFileVersion` 冲突检测 |
| 许可证姿态 | 双许可 `MIT OR Apache-2.0`；依赖白名单仅限 MIT/Apache-2.0/BSD/ISC/0BSD/Zlib/public-domain，排除 GPL/AGPL 等 |

## 阅读器 UI 原型

`prototype/reader-ux/` 是 ticket 06 的**一次性 UI 原型**（非生产代码），用于对比三个阅读器版式。最终选型为 **A — Overlay Desk · 页内覆盖**：顶部工具栏、页内双语块、右侧 AI 抽屉、选区工具栏与同步状态。

```bash
python3 -m http.server 4173 --directory prototype/reader-ux
# 打开 http://localhost:4173/?variant=A
```

底部浮动切换条（或 `←` / `→` 键）可在 `A / B / C` 三个变体间切换。所有状态都在内存中，刷新即重置。

## 项目文档

- [`docs/spec.md`](./docs/spec.md)：MVP 产品与技术规格（handoff-ready 交付物）
- [`GLOSSARY.md`](./GLOSSARY.md)：项目领域术语（Paper、Text Block、Highlight、AI Excerpt、Paper Note 等）
- [`docs/adr/`](./docs/adr)：架构决策记录（[ADR-0001](./docs/adr/0001-tauri-rust-trust-boundary.md)：Tauri 2 thin webview + Rust 信任边界）
- [`docs/agents/`](./docs/agents)：agent 工作流配置（GitHub issue tracker、triage labels、single-context domain docs）
- [`.scratch/paper-reading-assistant/research/`](./.scratch/paper-reading-assistant/research)：01–05 号 tickets 的调研报告（PDF 引擎、Obsidian 集成、AI Provider、Tauri 栈、同类产品工作流）
- [GitHub Issues](https://github.com/titantang/paper_reading_assistant/issues)：wayfinder map 与全部决策 tickets

## 开发前准备

目前仓库还没有应用代码与构建脚本。开始实现前需完成：

- 使用 **Node.js 24 或 26 LTS**（当前环境中的 Node 25 已 EOL，不适合作为构建基线）
- 安装/修复 Rust 工具链（当前本机 `cargo` 因 `libllhttp.9.4.dylib` 缺失无法启动，`rustup` 与 Tauri CLI 尚未安装）
- 准备用于 Obsidian 集成的 vault（当前活跃 vault 为 iCloud 的 `titan`，目标文件夹 `3.Resources/Papers`）
- 按需求配置 AI Provider（云端 API key 或本地 Ollama 模型）

## 范围说明

当前地图只产出规格，不做实现。以下内容明确不在 MVP 范围内：

- 手写/绘图标注、截图区域标注、PDF 原生标注互通
- 多用户、云同步、协作
- Windows/Linux 发行、移动端
- 多标签并行阅读、跨文库全文搜索、arXiv/DOI 元数据抓取、导出分享、快捷键、深色模式等后续功能
- 双向 Obsidian 同步、将文库 PDF 复制进 vault
- 开源发行工程（CI、签名/公证、分发、社区文档）
