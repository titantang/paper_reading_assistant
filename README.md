# Paper Reading Assistant

> A local-first paper reading assistant for macOS — import a PDF, read it with immersive translation, highlight and annotate, ask AI for explanations, and write notes into your Obsidian vault.

本机运行、面向 macOS 的论文阅读助手：导入 PDF 后开始阅读，在原文上做沉浸式翻译、高亮标注、AI 解释，并将高亮与笔记写入你的 Obsidian vault。所有数据保存在本机，AI Provider 可自行配置，不绑定单一厂商。

## 当前状态

以下 tickets 已实现（历史 tickets 已合并到 `main`；ticket 20 在 `feat/reading-flow` 分支提交待合并）：

- **ticket 01（#17）Walking Skeleton**：Tauri 2 + React 19/TypeScript/Vite 8 + Zustand 5 应用骨架、Rust 信任边界/命令模块、统一 `AppError` 信封、脱敏结构化日志、初始 SQLite schema 与 append-only 事务迁移（含迁移前 `VACUUM INTO` 快照）、开发/测试故障注入钩子。
- **ticket 02（#18）导入与文库**：选择或拖放 PDF、校验与 SHA-256 去重、复制到应用管理的本地文库、元数据预填与编辑；文库首页支持搜索、排序与「继续阅读」。
- **ticket 03（#19）阅读器与阅读进度**：PDF.js 阅读器（自托管 worker/cmaps/fonts/wasm）、`原文 / 双语 / 译文` 三种呈现模式、缩放与翻页、文本选区跟踪；`原文` 为 PDF.js 固定画布 + text layer，`双语 / 译文` 为 Reading Flow（ticket 20）；保存并恢复页码、页内偏移、视图模式、Original PDF 缩放、Reading Flow 共享阅读字号缩放与 Text Block 进度锚点。
- **ticket 04（#20）Text Block 几何提取与缓存**：WebView 内确定性几何流水线（positioned fragments → lines → 栏检测/阅读顺序 → 段落级 `Text Block`），为块赋予 `kind`、`confidence` 与由 `page index + block index + content hash` 组成的稳定 ID；标签化 PDF 的 `getStructTree()` 仅作为提示；覆盖标题/摘要/正文/章节标题/图表 caption/脚注/公式/图表内部/代码/参考文献/页眉页脚/纯数字引用等类别，并区分可翻译与硬跳过策略；识别无文本层的扫描页并明确提示跳过翻译；提取模型与 PNG 缩略图通过 Rust 命令原子写入应用缓存目录（`text/<sha256>.json`、`thumbs/<sha256>.png`）。附带冻结英文验收语料（4 篇开放获取论文页面 + 扫描页反例）与评分测试，正文段落边界通过率 ≥90%。渲染按 `blockId` 而非数组位置映射模型结果。
- **ticket 05（#21）Provider、Keychain 与隐私**：Provider 注册表与 OpenAI 兼容 / Anthropic / 本地 Ollama 适配器、模型发现与连接测试、任务默认 Provider 与模型设置；API key 仅存 macOS Keychain；云端 Provider 披露确认/撤销与 DeepSeek 风险提示；设置页的「供应商与模型」「隐私与关于」分区。
- **ticket 06（#22）通用设置与语言**：全局目标语言、AI 解释语言与自定义解释指令；单篇论文目标语言覆盖；按内容/语言/Provider/模型/提示版本隔离的译文缓存（更改语言不影响已有缓存）。
- **ticket 07（#23）按页沉浸式翻译流水线**：阅读器内 `翻译本页` 按需翻译当前页（Reading Flow 以稳定视口阅读参考线判定当前页，原文按滚动页码），滚动时低优先级预取阅读顺序下一页；`原文 / 双语 / 译文` 仍只改变呈现，打开论文与切换视图不触发翻译；通用设置提供默认关闭的「打开论文时自动翻译当前页」可选开关。Rust 侧确定性块策略（翻译标题/摘要/章节标题/正文/caption/脚注；公式、图表内部、代码、参考文献、页眉页脚、纯数字/引用块与目标语言块硬跳过且绝不进入 Provider 请求；扫描页明示跳过）、行内数学/引用占位符保护与令牌计数校验、8–20 短块或约 2–4k token 批处理、按稳定 `blockId` 的严格 JSON 校验（OpenAI/Anthropic strict JSON Schema，DeepSeek `json_object` + JSON 示例）与仅对受影响块的有限校验重试、云端 2 / 本地 1 并发上限、仅瞬态失败自动退避重试（遵守 `Retry-After`）、取消、披露门禁与不静默回退；成功译文按完整内容哈希键（`file_sha256`、`block_id`、源文本哈希、源/目标语言、provider/model、prompt/glossary 版本）写入 `translation_entries`，保留多 Provider/模型变体。阅读器 Reading Flow 内联逐块显示 `queued / loading / translated / error(+重试) / skipped(原因)`；长译文默认折叠预览、原位展开并撑高页面（无固定框内滚动、无侧栏回退）；被跳过的公式/图表/扫描页显示原版面裁剪或「查看原版面」占位卡，点击切到原文对应页；翻译触发/进度区常驻显示 Provider、模型与本地/云端徽章，首次云端请求前经过披露确认模态。开发/测试构建提供确定性 mock Provider 验证首批译文上屏。
- **ticket 08（#24）整篇翻译、选区翻译与自动翻译控制**：`翻译整篇` 在发出任何请求前弹出显式确认对话框，展示页数、Text Block 总数/可翻译/已缓存/待翻译/跳过计数（可选地在通用设置中配置 USD / 百万 token 输入与输出价格后展示费用估算），确认后才开始。整篇翻译在单一可暂停/取消任务下按页执行；暂停或取消会中断在途请求但保留已完成的 Translation Entry，再次开始（暂停后点 `继续翻译` 或重新确认 `翻译整篇`）复用缓存续跑且不重复请求已成功块。阅读器选区工具条接入 `翻译选区`，按需调用翻译路由并临时展示结果，不触发页面翻译请求、不写回 Text Block 译文、不读写 Translation Entries；选区翻译同样经过云端披露门禁并支持显式 `重试`。云端失败后仅提供显式 `重试` 或（已保存并启用本地 Ollama 且已知模型时）显式 `切换到本地 Ollama`；切换仅更新翻译默认，不改解释默认，任何失败都不自动切换 Provider 或自动重放。通用设置继续提供默认关闭的「打开论文时自动翻译当前页」，只影响打开 Paper 时的当前页行为。

- **ticket 09（#25）Highlight、Highlight Note、锚定与撤销/重做**：单页内任意多行（含跨相邻 Text Block）文本可创建 Highlight；跨栏/跨页 Selection 在 WebView 选区映射阶段被拒绝并提示「请分开选择」。选区工具条提供 5 色高亮、`翻译选区` 与 `附加笔记`；颜色只持久化稳定 key（`yellow/green/blue/pink/purple`，无语义、无 hex），可随时改色。锚点保存页级 0-based `text_start`/`text_end`、`quote_exact`、`quote_prefix/suffix` 与归一化 PDF 空间 rects（0..1、原点左下、未旋转，绝不保存屏幕坐标）；原文模式缩放、窗口调整、旋转（阅读器提供会话内旋转）时从归一化锚点重投影；Reading Flow 源块为可选 HTML 文本，支持同页相邻块选择并拒绝跨页（「请分开选择」），不按源栏拒绝；既有 Highlight 按 `page_index + quote/offset` 映射到源 HTML 块（`译文` 模式保留可点击标记），无法映射时显示横幅提示且不删除、不改锚点、不标 Orphaned；在译文模式创建也锚定源 Text Block 并保存源 quote，译文块已翻译时记录 Translation Entry 的译文快照。点击高亮或叠加区域最上层高亮打开 popover：显示原文引文、可选译文快照、单个 Highlight Note 文本域（防抖自动保存，空内容删除 `highlight_notes` 行），动作含改色、复制页引用（纯文本 `论文标题 — p. N`，不使用自定义 URL scheme）与删除；完全相同的选区复用已有 Highlight（唯一索引），部分重叠按确定 z-order 顶层命中。Rust 侧 `annotations` 模块是唯一 mutation service：SQLite 为唯一事实源、PDF 只读不写入原生标注；删除 Highlight 在单事务中级联删除 Highlight Note、关联 AI Excerpts 与锚定 AI Threads/Messages，撤销/重做以行快照原子恢复并保留原 ID/时间戳（撤销创建时同样捕获/恢复完整 AI 依赖闭包）。撤销栈位于 Rust 进程内存（按 Paper 每会话保留最近 100 步，≥50 步），覆盖创建/删除/改色/笔记编辑；前端 `⌘Z`/`⇧⌘Z` 触发 Rust undo/redo，聚焦输入框时保留原生文本撤销，译文与 AI 消息不入栈。IPC 命令：`annotations_snapshot`、`highlight_create`、`highlight_update_color`、`highlight_set_note`、`highlight_delete`、`annotations_undo`、`annotations_redo`。
- **ticket 10（#26）AI Thread：显式提问、上下文与流式回答**：仅在用户显式执行 Selection 工具条 / Highlight popover / Reading Flow Text Block/ AI 抽屉 `问 AI` 或追问时创建请求；打开 Paper、选字、高亮、切换视图与翻译绝不调用 AI Provider。Rust `ai` 模块按锚点（Highlight、Selection、Text Block、page、Paper）组装上下文：所选 quote/Highlight/Text Block、其所在/相邻包含块（来自缓存的 Text Block 模型）、论文元数据（标题、作者、年份）、页码与当前线程先前轮次，并将论文文本包裹在 `<source_text>` 引用数据块中并明确要求模型不得执行其中指令；默认绝不发送整份 PDF。AI Thread 与消息持久化在 `ai_threads`/`ai_messages`：同一锚点允许多个线程，`问 AI` 打开最近线程并提供更早线程选择器，`新问题` 在同一锚点新建线程；消息记录 question、answer Markdown、provider/model、prompt version（固定基础 prompt + 追加的自定义解释指令）、时间戳、token usage、完成状态与分类错误；`context_json` 仅保存锚点/包含块 ID/计数/元数据等 request metadata，绝不保存论文文本或密钥。流式回答经 `Channel<AiEvent>` 以 Markdown 逐步显示；`停止` 取消请求并保留不完整部分为 `incomplete`，不自动重放；Provider 返回非正常 finish reason（如 `length`/`max_tokens`）也标记 `incomplete` 且不可保存为 Excerpt；`重新生成` 新建 assistant turn 并复用同一 user 消息（`in_reply_to_id` 指向该 user 消息，不重复提问），旧回答标 `superseded`，使用当前保存的自定义指令与线程模型；每条 assistant 消息记录 token usage。仅首 token 前瞬态失败由 Provider 适配层有限重试，鉴权/无效请求/配额/计费/内容拒绝/上下文溢出绝不自动重试（HTTP 400/402/403 的配额/计费错误优先于 provider_request/auth 分类），`offline`（DNS/网络不可达）与 `network` 区分，离线或流中断保留失败轮并显示分类可行动提示与 `Retry-After` 等待时间，仅提供手动重试且无后台队列；无静默 Provider 回退。AI Drawer 头部常驻 `Provider · model` 芯片 + 本地/云端徽章，点击可切换当前线程模型（仅作用于下一轮并记录在该回答上，不改默认路由）；未配置解释模型时提示打开设置；首次向未确认云端 Provider 发送前必须完成隐私披露；抽屉提供可折叠的 `发送的内容` 当轮 payload 预览。IPC 命令：`ai_route_info`、`ai_anchor_threads`、`ai_thread_detail`、`ai_create_thread`、`ai_ask`、`ai_regenerate`、`ai_cancel`、`ai_set_thread_model`。
- **ticket 11（#27）AI 对话延展与 AI Excerpt**：AI Drawer 提供建议词（如「用三句话解释方法」「论文局限性」「解释当前内容」）与自由追问；无 Selection/Highlight 锚点的自由输入默认以当前页 Text Blocks + 论文元数据为上下文，`添加更多上下文` 支持显式选择 `相邻块`、`当前页`、`整篇文本`，整篇文本始终需要每轮显式 opt-in；`发送的内容` 预览在发送前通过只读 Rust 命令按当前草稿/线程/选项组装当轮实际 payload，并显示所选上下文的字符数/token 估算与整篇文本警示。上下文选项随 `context_json` 仅记录布尔元数据；`重新生成` 复用原问题的上下文选项（不重复 user 消息、旧回答标 `superseded`）。每个完整（`complete`）assistant 回答提供显式 `保存到 Obsidian` 按钮创建 AI Excerpt；`incomplete`/失败/`superseded` 回答不可保存。AI Excerpt 记录 question、answer、provider/model、时间戳、prompt version、`source_thread_id`/`source_message_id` 与锚点快照（当前 Highlight 或 Selection/Text Block/page/Paper；Paper 级无 Highlight 摘录保存 page 信息，供后续 Paper Note 在 `## AI 解释` 按页分组渲染），保存按源消息幂等且绝不修改原 Highlight 或把 AI 回答变成 Highlight。回答重新生成后不静默覆盖已保存摘录；新回答只显示显式 `更新已保存摘录`，后端亦拒绝为同一问题轮次重复创建摘录。AI Excerpt 可在抽屉内独立编辑（问题/回答）与删除，不影响 Highlight 或线程；删除 Highlight 的级联/撤销快照仍原子涵盖其 AI Excerpts，删除 AI 历史时 `source_message_id` 使用 `ON DELETE SET NULL` 保留已保存摘录。IPC 命令：`ai_preview_context`、`ai_excerpts_list`、`ai_excerpt_save`、`ai_excerpt_update`、`ai_excerpt_edit`、`ai_excerpt_delete`。
- **ticket 12（#28）Paper Note 安全同步主路径**：设置页「Obsidian」分区默认预填活跃 iCloud `titan` vault（由 `$HOME` 解析，不硬编码 `/Users`）与 `3.Resources/Papers`，支持已注册库下拉、原生文件夹选择器与相对文件夹输入；Rust 实时校验 vault 存在/可规范化、含 `.obsidian/`、可写，拒绝 vault 根、`.obsidian`/`.trash`/`.git`/生成同步目录、绝对路径、`..` 与符号链接逃逸，非法路径不保存；缺失目标文件夹仅在首次写入经用户确认后创建，校验失败暂停同步并禁止写入，Settings 与阅读器同步详情均以文字 + 图标说明原因。Rust 确定性渲染 Paper Note：`{year} - {FirstAuthor} - {ShortTitle}.md` 文件名（清洗 `# | ^ : %% [[ ]] /`、NUL、前导点、尾随空格/点，保留 Unicode，碰撞追加 ` (2)`/` (3)`，创建后文件名固定）、固定类型 YAML frontmatter（`paper_id/title/authors/year/tags/source/created/updated` 与可选 `venue/doi/arxiv`，YAML 特殊值引用，保留用户额外属性）、`source` 为 `library/pdfs/<paper-id>.pdf`、默认中文模板（`# <Title>`、`## 高亮`、按物理页升序 `### 第 N 页`、`> [!quote]` 引文/可选 `**译文：**`/`**笔记：**`/嵌套 `> [!note] AI Excerpt — <model>, <date>`、独立 `p. N · added YYYY-MM-DD` 与 `^hl-<shortid>`、无 Highlight 摘录在 `## AI 解释` 按页分组，正文纯页标且无 PDF wikilink/附件复制）。应用生成区位于 `%% paper-assistant:start %%`…`%% paper-assistant:end %%` 托管区，更新只改托管区与固定属性、标记外用户内容永不覆盖。同步按 frontmatter `paper_id` 优先、其次文件名匹配已有笔记；不同 `paper_id` 文件名碰撞取得 ` (2)`；笔记被外部修改（hash 或 `NSFileVersion` 未解决冲突）或删除时暂停为 `conflict`/`paused_deleted`，绝不静默覆盖、自动复活或删除 vault 笔记，并提供显式「重新创建」入口。变更后 1.2 秒防抖自动同步（Rust 调度并合并）、切换/失焦/退出强制冲刷、渲染字节与上次相同跳过；提供「立即同步」「在 Obsidian 中打开」（`obsidian://open?vault=<vault>&file=<vault-relative path>`）；阅读器工具栏同步状态胶囊显示保存中/已同步/失败/冲突/暂停-笔记已删除（文字 + 图标），详情展示库名、文件夹、笔记路径、最后同步时间、错误原因与操作。写入经 macOS `NSFileCoordinator` 协调（可移植平台回退），同目录隐藏非 `.md` 临时文件 + 原子 rename，按文件串行。IPC 命令：`obsidian_settings_get`、`obsidian_validate_settings`、`obsidian_settings_update`、`obsidian_pick_vault`、`obsidian_sync_status`、`obsidian_notify_change`、`obsidian_flush`、`obsidian_sync_now`、`obsidian_sync_all`、`obsidian_recreate_note`、`obsidian_open_note`。frontmatter 解析支持 BOM/CRLF 与任意非 ASCII/带空格/引号用户属性并原样保留；恢复后的 `paper_id` 重匹配/已删保护持久化到 SQLite，重启或切换 vault 后仍保持保护；Settings 与阅读器展示全局同步状态（文字+图标）、数量与错误，并提供 `立即同步` 与 `在 Obsidian 中打开`。
- **ticket 13（#29）Obsidian 冲突处理、模板选项与 vault 切换**：外部修改（hash 不匹配）与 `NSFileVersion` 未解决冲突统一暂停为 `conflict`，阅读器同步详情提供显式三选一：`覆盖 Obsidian 版本`（应用当前版本覆盖主笔记托管区与固定属性、保留标记外用户内容，更新基线哈希并清除冲突版本、恢复同步）、`将应用版本另存为冲突副本`（同目录写入 `{笔记名} (conflict YYYY-MM-DD HHmm).md`，该副本不纳入 `paper_id` 匹配/同步，同时将当前 Obsidian 内容设为 `last_written_hash` 基线，之后恢复同步只更新托管区并保留外部内容）、`暂停并手动合并`（保持冲突暂停，提供 `重新检查` 与 `恢复同步`；重新检查重读文件/冲突版本且不写入，恢复同步采用当前 Obsidian 内容为基线并清理未解决版本）。笔记被删除时继续暂停并提示「笔记已删除，重新创建？」，`重新创建` 按当前数据重建、`取消` 保持暂停，绝不自动复活或删除 vault 笔记。模板仅暴露安全选项：额外 tags（自动去 `#`、校验非法的空格/符号/纯数字/首尾斜杠等、默认含 `paper-reading`）、包含译文快照开关（默认开）、标题语言（中文默认 / English）；Settings 提供 Rust 渲染的只读样例预览与 `恢复默认选项`，无任意用户模板文件；保存时提示受影响已链接笔记数量，确认后逐篇在冲突/已删保护下重渲染托管区并报告重渲染/跳过/失败计数，取消则仅对新写入生效。切换 Vault 或目标文件夹时先在 Settings 弹说明确认（按 `paper_id` 在新位置重新匹配、未匹配视为新 Paper Note、不复用旧路径、不移动/删除旧文件）；切换后未同步前状态显示新位置待同步，旧库文件保持不变。IPC 命令：`obsidian_template_preview`、`obsidian_template_options_update`、`obsidian_conflict_resolve`、`obsidian_conflict_recheck`、`obsidian_conflict_resume`。
- **ticket 14（#30）首次运行向导与空 Library 引导**：首次启动展示可全部跳过的 4 步向导——欢迎与本地数据/隐私说明、配置一个 Provider（云端只写 API Key 或本地 Ollama，可稍后配置）、语言与解释偏好（默认 EN→简体中文、解释语言简体中文、自定义指令可空）、Obsidian 目标（默认预填 `titan` / `3.Resources/Papers`，可当场验证保存或稍后配置）。向导 `Esc` 与「稍后配置」等价并持久化记住不再自动弹出，Settings 常驻「重新运行引导」。未配置 Provider 不阻塞导入与阅读；首次触发翻译或问 AI 时阅读器就地提示并深链到 Settings「供应商与模型」分区。空 Library 才显示四项引导清单（导入第一篇 Paper、配置翻译、配置 AI 解释、连接 Obsidian），每项点击直达对应动作并按完成状态展示，全部完成后消失；Obsidian 项仅在用户显式保存 vault/文件夹配置且校验通过后视为完成。向导与确认对话框具备焦点陷阱、Esc 关闭并在关闭后恢复焦点；保存/操作结果用 `aria-live="polite"` 播报，控件键盘可达且具备语义名称。持久化命令：`settings_get_onboarding`、`settings_update_onboarding`。
- **ticket 15（#31）替换 PDF 与删除 Paper**：文库项提供 `替换 PDF` 与 `删除` 操作。替换采用两阶段流程：Rust 校验新 PDF（magic/损坏/加密/大小/页数）、拒绝属于其他 Paper 的哈希并按需校验 `expectedSha256`，将候选文件原子暂存到应用目录；前端 PDF.js 作为唯一 Text Block 提取器从暂存字节重新提取新模型（并尽力生成缩略图）；Rust 随后原子替换 `library/pdfs/<paper-id>.pdf`，更新 `paper_files`（`sha256`、`original_filename`、`byte_size`、`updated_at`，`page_count` 置 NULL）、删除旧哈希的全部 Translation Entry 与旧提取/缩略图缓存、写入新哈希文本块缓存，并按存储的页/quote/prefix/suffix/offset 选择器重锚 Highlight（偏移与 rects 按新模型更新）。无法匹配的高亮不会删除，而是标记 `anchor_status='orphaned'`（Orphaned Highlight），在原文高亮覆盖层/Reading Flow 高亮标记、popover 与顶部提示中显示警告，用户可手动删除；替换会取消该 Paper 的相关进行中任务。任何校验、写入、提取或数据库失败都回滚/清理暂存文件，保持原 PDF、标注、缓存、Translation Entry 与数据库状态不受损。删除需二次确认（说明 Obsidian 笔记不会删除且不进撤销栈），随后硬删应用数据：DB 行级联（含 `paper_notes`）、文库 PDF、提取/缩略图缓存，取消该 Paper 的相关进行中任务并在结果中提示；**绝不删除或修改 Obsidian 中对应的 Paper Note**，也不进入标注撤销栈。IPC 命令：`library_stage_pdf_replacement`、`library_staged_pdf_bytes`、`library_commit_pdf_replacement`、`library_cancel_pdf_replacement`、`library_delete_paper`。
- **ticket 16（#32）缓存与数据清理**：Settings「缓存与数据」分区显示提取文本/缩略图缓存体积与文件数、Translation Entry 条数与估算体积、AI Thread/Message 数量与估算体积，并可选显示文库 PDF 与数据库总占用，支持 `重新计算`。`清理提取/缩略图缓存` 经确认后只删除应用缓存目录 `text/`、`thumbs/` 内文件并报告释放空间；`清除翻译缓存` 需二次确认（勾选确认后可用），只删除 `translation_entries`，Highlight 的译文快照不受影响；`清除 AI 历史` 经确认后取消进行中 AI 请求（不影响翻译任务）、删除 AI Threads/Messages，保留已保存 AI Excerpts（`source_message_id` 置 NULL）并在结果中提示取消数量。所有清理均不触碰 Paper、Highlight、Highlight Note、AI Excerpt、阅读进度与设置，结果提供进行中/完成/分类失败（含错误类型）文字反馈。IPC 命令：`cache_usage`、`cache_clear_extraction`、`cache_clear_translation`、`cache_clear_ai_history`。
- **ticket 17（#33）备份与恢复**：Settings「备份与恢复」分区支持 `导出备份`（原生保存对话框默认名 `paper-reading-assistant-backup-YYYYMMDD-HHmmss.zip`、进度反馈、成功展示完整路径与 `在访达中显示`、失败分类原因与重试）与 `从备份恢复`（原生打开对话框选择 zip → 完整校验并暂存 → 摘要与破坏性确认复选 `我了解将替换当前本地文库与设置` 后才启用 `替换当前文库` → 原子替换并重开，最终回到 Library 首页展示结果）。备份 zip 包含 `manifest.json`（格式版本、应用版本、schema `user_version`、创建时间、全部表计数、数据库快照与每个 PDF 的 SHA-256/大小）、用 `VACUUM INTO` 生成的一致 `library.db` 快照与 `library/pdfs/`；不复制活动 WAL、不触碰 Obsidian vault、不读取或写入 Keychain 密钥；先写同目录隐藏临时文件并 fsync 后原子 rename 定稿。恢复先暂存到应用私有临时目录，完整校验 manifest、每个 PDF SHA-256、数据库 `PRAGMA integrity_check`/外键检查、表计数与 schema 版本（拒绝高于当前应用的 schema）；任何失败都清理暂存并保持当前文库完全不动。确认后关闭 DB 连接、暂存原 DB/PDF 作为回滚副本、原子换入新库与 PDF、重新打开并按需迁移；换入或重开失败自动回滚并重新打开原库。恢复会替换本地文库与全部设置（含 Obsidian 路径、Provider 配置、隐私确认），不触碰 vault；恢复前交叉校验数据库 `paper_files.sha256` 与 manifest/PDF SHA-256，恢复使用数据库 generation 屏障阻止 cancelled/in-flight 翻译或 AI 任务向恢复后的库写入过期行，前端在返回 Library 前重新加载 general/onboarding/providers/Obsidian 状态；恢复后同步按 `paper_id` 重新匹配并沿用持久化的外部修改/已删保护（`conflict`/`paused_deleted` 不会被自动覆盖或重建）；备份不含 Keychain API 密钥（同机恢复仍可用，换机需重录）。导入复制后重新校验目标 PDF SHA-256 再提交数据库。开发/测试构建提供磁盘满、权限拒绝、写入中断、损坏备份清单/数据库与替换失败回滚注入，发布构建编译剔除。IPC 命令：`backup_pick_export_path`、`backup_export`、`backup_reveal_in_finder`、`backup_pick_restore_zip`、`backup_prepare_restore`、`backup_apply_restore`、`backup_cancel_restore`。
- **ticket 18（#34）Release 打包、验收与性能收口**：生成并校验本机 release `.app`（`src-tauri/target/release/bundle/macos/Paper Reading Assistant.app`）；`pnpm verify:release` 检查 Info.plist 身份/版本、arm64 Mach-O、release 中 mock/fault 注入剔除、严格 CSP、90 个自定义命令许可 allowlist、PDF.js legacy classic IIFE worker 与 201 个自托管 cmaps/fonts/wasm/LICENSE 资源全部嵌入。冻结英文验收语料（4 篇开放获取论文 + 1 篇纯扫描反例，覆盖单栏/双栏/公式/图表/脚注；正文边界自动评分 41/41 = 100%，公式/表格/参考文献硬跳过；该语料为 JSON 文本捕获与合成扫描反例，不是真实 PDF 端到端证明）与确定性 100 Paper / 1000 Highlight 夹具生成器（`examples/seed_acceptance_fixture.rs` 与 `acceptance_fixtures.rs`）。新增 release 后端/Obsidian 临时 vault 性能测试（20 页 10 MB 合成 PDF 导入、开卷后端、100 篇文库加载、防抖/冲刷）、开发 mock 翻译首批/AI 首字性能测试、真实 Provider ignored 冒烟测试（本地 Ollama 真实模型已跑通）与失败场景补充测试（导入磁盘写失败、Obsidian vault/文件夹消失）。修复删除 Paper 确认对话框焦点陷阱、dev mock AI chat 路由、release 测试 mock gating 与交互控件对比度问题。逐条 Must 验收证据与原人工项清单记录在 [`.scratch/paper-reading-assistant/acceptance-run.md`](./.scratch/paper-reading-assistant/acceptance-run.md)；**用户已于 2026-12-19 在本机真实环境验证并确认功能 OK，MVP 已放行**（AC-PERF-02 后端合成夹具测量与 AC-TXT-02 JSON 捕获评分的口径说明保留在验收记录中）。
- **ticket 19（代码审查修复）**：修复 Standards + Spec 两轴审查发现的问题并补充回归测试：Provider 测试连接只在提交的 Base URL/kind/preset 与已保存配置一致时才复用 Keychain 密钥；撤销创建 Highlight 时捕获完整 AI 依赖闭包并在 redo 原样恢复；非正常 finish reason（`length`/`max_tokens` 等）标记为 `incomplete` 且不可保存为 AI Excerpt；翻译响应额外未知 blockId 视为校验失败并在按页/选区路径处理；Obsidian frontmatter 支持 BOM/CRLF、非 ASCII/带空格/引号键等任意用户属性并保留；恢复后的 Obsidian paper_id 重匹配/已删保护持久化到 SQLite，重启或切换 vault 后仍进入 `paused_deleted` 不自动复活；导入复制后重新校验目标 PDF SHA-256，备份恢复交叉校验数据库 `paper_files.sha256` 与 manifest/PDF；备份恢复引入数据库 generation 屏障，cancelled/in-flight 翻译或 AI 任务不能向恢复后的库写入过期行；恢复后前端重新加载 general/onboarding/providers/Obsidian 设置；文库元数据编辑/替换 PDF 触发 Obsidian 防抖同步，阅读器卸载时等待最后笔记保存并通知/冲刷；Provider 400/402/403 的配额/计费错误先于 provider_request/auth 分类；实现 `offline` 错误 kind（DNS/网络不可达与 network 区分）及 AI 抽屉离线状态/保留失败轮手动重试（无后台队列）；Ollama 请求体显式发送 `num_ctx=8192` 并拒绝带 `:cloud`/`-cloud` 标记的模型名，界面明确 `OLLAMA_NO_CLOUD=1` 为服务端环境变量且无法由应用读取/强制；Obsidian 设置页显示全局同步状态并提供 `立即同步`（新增 `obsidian_sync_all` 命令）与 `在 Obsidian 中打开`；首次成功提取后回填 `paper_files.page_count`；空文库才显示引导清单且 Obsidian 项仅在用户显式保存配置后视为完成；翻译并发调度支持可见页优先并可抢占本地低优先级预取；`复制页链接` 改为可用的纯文本页引用（`论文标题 — p. N`），不使用自定义 URL scheme；release 构建将 `PRPA_LOG_LEVEL` 的 debug/trace 钳制为 info；备份命令路径增加绝对路径/.zip/无 `..`/文件类型约束并说明未实现 Rust 能力令牌的边界；缩略图 IPC 改用 base64 字符串；统一共享 `validate_paper_id`、去重 endpoint/摘录 callout、移除冗余 `PreparedConfig`/`ModelInfo`/占位分区，并修正验收记录中离线、性能与语料证据口径。

- **ticket 20（#36）Reading Flow：以重排上下结构替换双语遮罩**：`双语 / 译文` 不再渲染绝对定位 bbox 遮罩与阅读顺序侧栏回退；改为单栏居中、动态高度的 **Reading Flow（阅读流）**，按阅读顺序由 `Text Block` 构建。`双语` 每块完整可选源文本在上、译文在下；`译文` 仅显示译文，未翻译/排队/翻译中/失败块显示弱化源文 + 状态/原因/手动重试并在译文到达后渐进替换；长译文默认折叠渐变预览、原位展开撑高页面；`skipped` 不提供重试，公式/图表内部/扫描页显示原 PDF 区域裁剪或「查看原版面」占位卡并点击切到原文对应页。共享阅读字号缩放 `A−/A＋` 应用于源文+译文并独立于 `原文` PDF 缩放持久化与恢复。Reading Flow 源块支持 HTML Selection（同页相邻块有效、跨页提示「请分开选择」、不按源列拒绝），Selection/Highlight/AI 仍锚定源 `Text Block` + 块内偏移 + quote 并生成与原文模式兼容的页级偏移/quote/归一化 rect；既有高亮按 `page_index + quote/offset` 映射，无法定位者仅显示横幅提示，不删除/不改锚点/不标 Orphaned；模式切换按当前页/最近块同步位置。新增 append-only SQLite migration `002_reading_flow_progress.sql` 持久化 `reading_font_scale`、`reading_flow_block_id`、`reading_flow_block_offset`（保留原文进度列），重开/译文加载/展开后恢复该块。Reading Flow 以稳定视口阅读参考线判定当前页，`翻译本页`/低优先级预取按阅读顺序工作且无跨页抖动；共享命令式 PDF 文档源同时服务原文渲染与 Reading Flow 裁剪；翻译流水线/缓存/Provider/隐私门禁、整篇/选区翻译、AI Drawer、Obsidian 与备份恢复保持工作。文档同步：`GLOSSARY.md` 新增 **Reading Flow（阅读流）**、新增 [ADR-0002](./docs/adr/0002-reading-flow.md)、更新 `docs/spec.md` 与验收记录。

**尚未实现**：

- 暂无（MVP 规划功能与 ticket 20 Reading Flow 均已实现；ticket 18 自动化验收与打包、ticket 19 代码审查修复、ticket 20 Reading Flow 已完成；MVP 用户验收与 ticket 20 自动化/Release 验证证据详见验收记录）。

规划与决策记录在 GitHub Issues：

- **Wayfinder Map**: https://github.com/titantang/paper_reading_assistant/issues/1
- 规划决策 tickets（wayfinder 01–15）已解决；实现 tickets（01–18）、代码审查修复（19）与 Reading Flow（20）已完成
- 规格交付物：[`docs/spec.md`](./docs/spec.md)
- 验收运行记录：[`.scratch/paper-reading-assistant/acceptance-run.md`](./.scratch/paper-reading-assistant/acceptance-run.md)

## 开发指南

构建基线固定为 **Node 26 LTS + pnpm**（见 `.nvmrc`、`package.json` 的 `engines` 与 `packageManager`）以及 **Rust 1.100.1**（见 `rust-toolchain.toml`），需要 macOS 与 Xcode Command Line Tools。请使用 rustup 安装的 cargo（确保 `$HOME/.cargo/bin` 在 PATH 中优先于 Homebrew 的 cargo），并确保 PATH 中 Node 26 优先（如 `nvm use`）。Tauri CLI 已作为 devDependency 提供，通过 `pnpm tauri` 调用，无需全局安装。

```bash
nvm use            # 读取 .nvmrc（Node 26.15.1）
pnpm install
pnpm tauri dev     # 开发启动；日志写入 ~/Library/Logs/com.paperreading.assistant/
pnpm tauri build --debug --no-bundle
pnpm tauri build --bundles app   # release 打包 .app
pnpm verify:release              # 校验 release .app 资源/CSP/命令 allowlist/剔除 dev hook

pnpm test          # 前端 Vitest
pnpm test:watch    # 前端 Vitest watch 模式
pnpm build         # tsc + Vite build
pnpm check:licenses

cd src-tauri
cargo test
cargo test --release                                                   # release 测试（mock/fault 注入剔除）
cargo clippy --all-targets -- -D warnings
cargo test --release --test fault_injection_gating --test mock_provider_gating
cargo test --release --test acceptance_performance -- --nocapture      # release 后端/Obsidian 性能
cargo test --test acceptance_performance -- --nocapture                # 开发 mock 翻译首批/AI 首字
cargo test --release --test acceptance_fixtures                       # 100 Paper/1000 Highlight 夹具
cargo test --release --test failure_scenarios                         # 磁盘写失败/vault 消失
cargo run --release --example seed_acceptance_fixture -- <data-dir>    # 生成确定性夹具库
```

真实 Provider 轻烟为 ignored 测试，仅在显式提供环境变量时读取（不读 Keychain/不发送论文内容）：

```bash
cd src-tauri
PRPA_OLLAMA_SMOKE_MODEL=<ollama-model> cargo test --release --test real_provider_smoke real_ollama -- --ignored --nocapture
PRPA_OPENAI_SMOKE_MODEL=<model> OPENAI_API_KEY=... cargo test --release --test real_provider_smoke real_openai -- --ignored --nocapture
PRPA_ANTHROPIC_SMOKE_MODEL=<model> ANTHROPIC_API_KEY=... cargo test --release --test real_provider_smoke real_anthropic -- --ignored --nocapture
```

完整验收步骤、自动证据、原人工/真实环境验证清单与用户验收确认见 [`.scratch/paper-reading-assistant/acceptance-run.md`](./.scratch/paper-reading-assistant/acceptance-run.md)：用户已于 2026-12-19 在本机真实环境验证并确认「功能OK」，MVP 已放行。

运行时数据位于 `~/Library/Application Support/com.paperreading.assistant/`（`library.db` 与 `library/pdfs/`）；提取的 Text Block 模型与缩略图缓存位于 `~/Library/Caches/com.paperreading.assistant/`（`text/<sha256>.json`、`thumbs/<sha256>.png`）；结构化日志位于 `~/Library/Logs/com.paperreading.assistant/`（5 MB × 5 轮转，默认 info；release 构建会将 `PRPA_LOG_LEVEL` 的 debug/trace 钳制为 info，不记录密钥、prompt、完整论文文本或笔记内容）。API key 只存在 macOS Keychain。备份导出/恢复/在访达中显示命令仅接受原生对话框路径语义的绝对 `.zip` 路径（拒绝相对路径、`..`、错误扩展名与类型不符）；尚未实现 Rust 签发的一次性路径能力令牌，WebView 仍受窄 capability allowlist 与这些路径约束保护。

Text Block 提取实现位于 `src/features/reader/text/`：PDF.js 适配器把 positioned text items 归一化为页面坐标，几何流水线按行、栏与阅读顺序合并段落并分类；`pdfjsAdapter.ts` 提供可选标签树提示，`policy.ts` 统一可翻译/硬跳过策略，`extraction.ts` 负责缓存复用与通过 Rust `reader_text_model_load` / `reader_text_model_save` / `reader_thumbnail_save` 命令持久化。冻结语料与人工标注期望位于 `src/features/reader/text/fixtures/acceptance-corpus*.json`，由 `corpus.test.ts` 自动评分。

按页与整篇翻译实现位于 Rust `src-tauri/src/translation/`（`policy.rs` 块策略/语言检测/占位符、`batch.rs` 批处理规划、`pipeline.rs` 预检/并发/校验重试/缓存/逐页与整篇流水线/本地 Ollama 显式切换、`selection.rs` 选区临时翻译）与前端 `src/features/reader/translation/`（`state.ts` 逐块状态）及 `src/features/reader/flow/`（`ReadingFlow.tsx` 重排阅读流、`flowText.ts` 选区/高亮映射、`readingFlowProgress.ts` 字号/锚点/阅读参考线）；`ReaderPage` 负责触发、整篇确认/暂停/取消/续跑、滚动预取队列、选区工具条与临时结果、披露门禁、Provider 徽章、云端失败动作与模式切换定位；`pdfDocument.ts` 共享命令式 PDF.js 文档源（原文渲染与 Reading Flow 裁剪）。IPC 命令为 `translation_route`、`translation_cached_page`（只读缓存、不发起网络请求）、`translation_translate_page`（`Channel<TranslationEvent>` 渐进事件）、`translation_cancel`、`translation_pause`、`translation_whole_paper_plan`（只读页/块计数与可选费用估算）、`translation_translate_whole_paper`（`Channel<WholePaperEvent>`）、`translation_translate_selection`（不读写缓存）与 `translation_switch_to_local_ollama`（显式切换翻译默认）；翻译缓存查找/写入复用 `translation_entries` 与 `translation::lookup_translation` / `store_translation`。调度使用优先级门控，可见页请求优先并可抢占本地低优先级预取；整篇/按页响应中的额外未知 blockId 视为校验失败。Ollama 请求体显式发送 `num_ctx=8192`，注册表/Provider/任务默认均拒绝 `:cloud`/`-cloud` 模型名；`OLLAMA_NO_CLOUD=1` 为 Ollama 服务端环境变量，应用无法读取或强制设置。通用设置新增可选的 `translationInputPricePerMillion` / `translationOutputPricePerMillion`，仅用于整篇翻译确认中的费用估算。

Highlight/Highlight Note 实现位于 Rust `src-tauri/src/annotations.rs`（mutation service、校验、级联删除行快照与 undo/redo，命令封装在 `src-tauri/src/commands/annotations.rs`）与前端 `src/features/reader/annotations/`（`HighlightOverlay.tsx` 归一化 rect 投影与 z-order 命中、`HighlightPopover.tsx` 防抖笔记 autosave、`geometry.ts` 支持旋转重投影、`selectionScope.ts` 跨栏检测、`types.ts` DTO）；`PdfViewer` 保留原文模式选区拒绝与 Highlight 覆盖层，Reading Flow 提供源块 HTML Selection 与高亮映射（`ReadingFlow.tsx`/`flowText.ts`），`ReaderPage` 负责 Selection 工具条、popover、`⌘Z`/`⇧⌘Z` 全局快捷键（输入框内不拦截）、模式间位置同步与标注快照状态；`types.ts` 与 Rust `reader_progress` 扩展 Reading Flow 字号与块锚点字段；`selectionMapping.ts` 在 0-based 页偏移之外计算 `quotePrefix`/`quoteSuffix`。Rust 集成测试见 `src-tauri/tests/annotations.rs`，前端测试见 `src/features/reader/readerAnnotations.test.tsx`、`annotations/*.test.*`。

首次运行向导与空 Library 引导实现位于 `src/features/onboarding/`（`OnboardingWizard.tsx` 4 步向导与 `onboardingStore.ts` 持久化状态）和 `src/lib/useFocusTrap.ts` + `src/lib/FocusTrap.tsx`（向导与确认对话框焦点陷阱/焦点恢复）；Rust 侧状态位于 `src-tauri/src/settings/onboarding.rs`（`settings` 表 `onboarding` 键，命令 `settings_get_onboarding` / `settings_update_onboarding`）。空 Library 引导清单仅在文库为空时在 `LibraryPage.tsx` 显示，基于 Paper 数量、Provider 任务默认与 Obsidian 显式保存且校验通过的配置计算完成项并深链至对应 Settings 分区。Rust 集成测试见 `src-tauri/tests/onboarding.rs`，前端测试见 `src/features/onboarding/onboarding.test.tsx`。

AI 解释实现位于 Rust `src-tauri/src/ai/`（`context.rs` 锚点解析/上下文与 payload 组装/预览/上下文选项、`service.rs` 线程与消息持久化、流式执行/取消/重新生成/线程模型切换/发送前上下文预览、`excerpts.rs` AI Excerpt 保存/显式更新/独立编辑删除/按页列表，命令封装在 `src-tauri/src/commands/ai.rs`）与前端 `src/features/reader/ai/`（`AiDrawer.tsx` 抽屉/线程选择/模型切换/停止/重新生成/错误分类/建议词/`添加更多上下文`/`发送的内容` 预览/每答案保存与摘录编辑删除、`AiMarkdown.tsx` 安全 Markdown 渲染、`types.ts` DTO）；`ReaderPage` 接入 Selection 工具条 `问 AI`、Highlight popover `问 AI`、Reading Flow Text Block `问 AI`、AI 抽屉追问与云端披露门禁；`backend.ts` 通过 `Channel<AiEvent>` 接收 `started`/`delta`/`finished` 事件。Rust 集成测试见 `src-tauri/tests/ai_threads.rs` 与 `src-tauri/tests/ai_excerpts.rs`，前端测试见 `src/features/reader/readerAi.test.tsx`。

Obsidian 集成实现位于 Rust `src-tauri/src/obsidian/`（`validation.rs` vault/文件夹校验与路径规范化、`filename.rs` 文件名清洗/碰撞后缀/冲突副本命名与排除匹配、`render.rs` 确定性 Paper Note/frontmatter/managed-region 渲染、YAML 引用、模板选项与只读样例预览、`settings.rs` 默认值/注册库发现/模板选项校验与设置持久化、`sync.rs` 同步服务/防抖调度/冲突三选一与重新检查恢复/已删保护/模板批量重渲染/vault 与文件夹重匹配/状态持久化，命令封装在 `src-tauri/src/commands/obsidian.rs`）与 `src-tauri/src/platform/obsidian.rs` + `src-tauri/native/obsidian_macos.m`（macOS `NSFileCoordinator`/`NSFileVersion` 冲突检查与解决/`NSWorkspace`，其他平台回退原子 rename）；前端位于 `src/features/obsidian/`（`ObsidianSection.tsx` 设置表单、实时校验、全局同步状态与 `立即同步`/`在 Obsidian 中打开`、切换位置确认与模板选项/样例预览/恢复默认、`SyncStatusCapsule.tsx` 状态胶囊/详情/缺失文件夹确认/显式重建/冲突三选一与手动合并操作、`obsidianStore.ts` 状态，`ReaderPage` 在标注/笔记/AI Excerpt 变更后通知 Rust 并在失焦/切换/离开时冲刷，卸载时等待最后一次防抖笔记保存后再通知并冲刷；文库元数据编辑/替换 PDF 同样触发同步）。Rust 集成测试见 `src-tauri/tests/obsidian_sync.rs`、`src-tauri/tests/obsidian_templates_conflicts.rs`，前端测试见 `src/features/obsidian/obsidian.test.tsx`。

缓存与数据清理实现位于 Rust `src-tauri/src/cache_data.rs`（用量统计与作用域受限的清理函数）和 `src-tauri/src/commands/cache.rs`（命令封装），`JobRegistry` 通过 `JobKind` 区分 AI 与翻译任务以便清除 AI 历史时只取消进行中的 AI 请求；前端 `src/features/settings/CacheDataSection.tsx` 与 `settingsStore.ts` 负责占用展示、确认/二次确认面板、重新计算和文字反馈。Rust 集成测试见 `src-tauri/tests/cache_data.rs`，前端测试见 `src/features/settings/cacheDataSettings.test.tsx`。

Release 打包与验收实现/记录位于 `scripts/verify-release-bundle.mjs`（`pnpm verify:release`）、`src-tauri/tests/acceptance_fixtures.rs`、`src-tauri/tests/acceptance_performance.rs`、`src-tauri/tests/failure_scenarios.rs`、`src-tauri/tests/real_provider_smoke.rs`、`src-tauri/examples/seed_acceptance_fixture.rs`、`src-tauri/tests/support/acceptance_fixture.rs` 与 [`.scratch/paper-reading-assistant/acceptance-run.md`](./.scratch/paper-reading-assistant/acceptance-run.md)。

备份与恢复实现位于 Rust `src-tauri/src/backup.rs`（`VACUUM INTO` 快照导出与 zip 原子定稿、manifest/PDF/DB/计数/schema 校验、私有目录暂存、关闭连接后的原子换入与回滚重开）和 `src-tauri/src/commands/backup.rs`（原生保存/打开对话框、进度 Channel、在访达中显示、恢复确认与暂存清理命令）；`Database::replace_storage` 在持有连接锁时关闭旧连接、执行换入并在失败时回滚重开；`ObsidianService::with_restore_guard` 串行化并暂停同步，恢复后 `rematch_after_restore` 让下次同步按 frontmatter `paper_id` 重新匹配并保留外部修改/已删保护；`AnnotationHistory::clear` 清除跨恢复的撤销栈。前端 `src/features/settings/BackupSection.tsx` 负责导出进度/路径/重试、恢复摘要、破坏性确认复选框与恢复成功后的导航回 Library 及结果提示。Rust 集成测试见 `src-tauri/tests/backup_restore.rs`（导出/校验/原子恢复/回滚/故障注入）与 `src-tauri/tests/backup_obsidian_rematch.rs`（AC-OBS-14），前端测试见 `src/features/settings/backupRestoreSettings.test.tsx`。备份 zip 读写使用 `zip` 2.6.1（MIT，deflate/flate2）。

替换 PDF 与删除 Paper 实现位于 Rust `src-tauri/src/library/manage.rs`（暂存/读取/取消/提交替换、按页/quote/offset 选择器重锚与 `orphaned` 标记、旧缓存与 Translation Entry 清理及失败回滚、硬删除与任务取消、Obsidian 同步状态遗忘；命令封装在 `src-tauri/src/commands/library.rs`），`JobRegistry` 扩展为把翻译/AI 任务关联到 Paper 以支持按 Paper 取消。前端 `src/features/library/replacementExtraction.ts` 在 WebView 内用 PDF.js 提取新 PDF 的 Text Block 模型，`libraryStore.ts`/`LibraryPage.tsx` 负责替换流程、二次确认删除对话框与结果提示；`HighlightOverlay.tsx`、`HighlightPopover.tsx`、`ReaderPage.tsx` 对 Orphaned Highlight 显示警告并保留手动删除。Rust 集成测试见 `src-tauri/tests/library_manage.rs`，前端测试见 `src/features/library/library.test.tsx`、`src/features/library/replacementExtraction.test.ts` 与 `src/features/reader/annotations/HighlightOverlay.test.tsx`。

## MVP 目标功能

当前状态见上文；以下为 MVP 已交付的目标功能范围。

- **导入与阅读**：从本机导入论文 PDF，复制进应用管理的本地文库；文库首页、最近阅读/继续阅读、阅读进度保存。
- **沉浸式翻译**：以 PDF 原文版面中的 `Text Block` 为单位，在 `原文 / 双语 / 译文` 三种视图间切换（`双语 / 译文` 为 Reading Flow 重排阅读流，`原文` 保持 PDF.js 页面）；按需翻译当前页并跟随阅读，支持长译文原位展开、共享阅读字号缩放、公式/图表/扫描页原版面裁剪或占位卡、按块缓存和整篇翻译费用确认。
- **高亮与标注**：单页内跨行文本高亮（5 色、无固定语义），每条高亮可附一条 `Highlight Note`；缩放/旋转及译文视图下仍锚定源 PDF 文本；支持标注撤销/重做。
- **AI 解释**：显式触发（选区、高亮、文本块、页面或 AI 抽屉追问），流式回答、停止/重新生成；显式保存为 `AI Excerpt`，不自动灌入笔记。
- **Obsidian 集成**：将每篇论文写成一个 `Paper Note`（frontmatter + 元数据 + 高亮/笔记/AI 摘录），使用原生 Obsidian callout 与 managed region 保护手写内容；iCloud 协调写入与冲突检测。MVP 为应用 → vault 单向写入，PDF 保留在应用文库中。
- **本地优先与隐私**：SQLite 存元数据/标注/译文缓存/AI 会话；API key 只存在 macOS Keychain；Provider 支持 OpenAI 兼容 API、Anthropic 与本地 Ollama；支持手动备份/恢复。

## 技术栈与架构

核心架构已由 ticket 01/12 落地（见 [`docs/adr/0001-tauri-rust-trust-boundary.md`](./docs/adr/0001-tauri-rust-trust-boundary.md)），后续功能沿用同一方向：

| 方面 | 方向 | 当前状态 |
| --- | --- | --- |
| 应用外壳 | Tauri 2 + Rust 后端 + React 19 + TypeScript + Vite 8 + Zustand 5（macOS 优先，保持跨平台可能） | 已实现 |
| PDF 引擎 | PDF.js（`pdfjs-dist` 6.x，legacy build + 自托管 worker/cmaps/fonts/wasm） | 原文阅读器、Text Block 提取/缓存、Reading Flow 重排/裁剪与 Highlight 源锚定已实现 |
| 本地存储 | Rust 侧 `rusqlite`（迁移） + `app_data_dir()` 下的 `library.db` 与 `library/pdfs/` | 已实现 |
| AI / 翻译 | Rust 侧统一 Provider registry，OpenAI 兼容 + Anthropic 适配器，本地 Ollama 显式启用；密钥用 macOS Keychain | Provider、译文缓存、按页与整篇沉浸式翻译（确认/暂停/取消/缓存续跑/费用估算）、选区临时翻译、显式本地 Ollama 切换、AI Thread 显式提问/锚定上下文/流式 Markdown/停止与重新生成/错误分类/线程模型切换、AI 抽屉建议词与显式扩展上下文/发送前预览、AI Excerpt 保存/显式更新/独立编辑删除已实现 |
| Obsidian | Rust 后端直接读写 vault 文件；`NSFileCoordinator` 协调原子写、hash / `NSFileVersion` 冲突检测与解决 | Paper Note 渲染/校验/防抖同步/托管区/状态胶囊/打开 URI/冲突三选一/模板选项与批量重渲染/vault 与文件夹切换重匹配已实现 |
| 许可证姿态 | 双许可 `MIT OR Apache-2.0`；依赖白名单仅限 MIT/Apache-2.0/BSD/ISC/0BSD/Zlib/public-domain，排除 GPL/AGPL 等 | 已通过 `pnpm check:licenses` |

## 阅读器 UI 原型

`prototype/reader-ux/` 是 ticket 06 的**一次性 UI 原型**（非生产代码），用于对比三个阅读器版式。最终布局权威为 **Variant A** 的上下堆叠双语流；生产实现已按 ticket 20 落地为 **Reading Flow（阅读流）**（单栏居中、动态高度、共享阅读字号、跳过块原版面裁剪/占位卡），取代早期绝对定位页内遮罩；右侧 AI 抽屉、选区工具栏与同步状态沿用。

```bash
python3 -m http.server 4173 --directory prototype/reader-ux
# 打开 http://localhost:4173/?variant=A
```

底部浮动切换条（或 `←` / `→` 键）可在 `A / B / C` 三个变体间切换。所有状态都在内存中，刷新即重置。

## 项目文档

- [`docs/spec.md`](./docs/spec.md)：MVP 产品与技术规格（handoff-ready 交付物）
- [`GLOSSARY.md`](./GLOSSARY.md)：项目领域术语（Paper、Text Block、Highlight、AI Excerpt、Paper Note 等）
- [`docs/adr/`](./docs/adr)：架构决策记录（[ADR-0001](./docs/adr/0001-tauri-rust-trust-boundary.md)：Tauri 2 thin webview + Rust 信任边界；[ADR-0002](./docs/adr/0002-reading-flow.md)：Reading Flow 取代双语页内遮罩）
- [`docs/agents/`](./docs/agents)：agent 工作流配置（GitHub issue tracker、triage labels、single-context domain docs）
- [`.scratch/paper-reading-assistant/research/`](./.scratch/paper-reading-assistant/research)：01–05 号 tickets 的调研报告（PDF 引擎、Obsidian 集成、AI Provider、Tauri 栈、同类产品工作流）
- [GitHub Issues](https://github.com/titantang/paper_reading_assistant/issues)：wayfinder map 与全部决策 tickets

## 范围说明

以下内容明确不在 MVP 范围内：

- 手写/绘图标注、截图区域标注、PDF 原生标注互通
- Windows/Linux 发行、移动端
- 多标签并行阅读、跨文库全文搜索、arXiv/DOI 元数据抓取、导出分享、快捷键、深色模式等后续功能
- 双向 Obsidian 同步、将文库 PDF 复制进 vault
- 开源发行工程（CI、签名/公证、分发、社区文档）
