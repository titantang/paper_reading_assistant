import { useEffect, useMemo, useState, type DragEvent } from "react";
import type { Backend } from "../../lib/backend";
import { parseSettingsAction } from "../../lib/errors";
import { useObsidianStore } from "../obsidian/obsidianStore";
import { useNavigationStore } from "../settings/navigationStore";
import { useSettingsStore } from "../settings/settingsStore";
import { useLibraryStore } from "./libraryStore";
import type { PaperSummary } from "./types";

type SortMode = "recent" | "imported";

function activityTimestamp(paper: PaperSummary): number {
  const raw = paper.lastOpenedAt ?? paper.importedAt;
  const parsed = Date.parse(raw);
  return Number.isNaN(parsed) ? 0 : parsed;
}

function importedTimestamp(paper: PaperSummary): number {
  const parsed = Date.parse(paper.importedAt);
  return Number.isNaN(parsed) ? 0 : parsed;
}

function sortPapers(papers: PaperSummary[], mode: SortMode): PaperSummary[] {
  return [...papers].sort((left, right) => {
    const diff =
      mode === "recent"
        ? activityTimestamp(right) - activityTimestamp(left)
        : importedTimestamp(right) - importedTimestamp(left);
    if (diff !== 0) {
      return diff;
    }
    return right.id.localeCompare(left.id);
  });
}

function matchesQuery(paper: PaperSummary, query: string): boolean {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return true;
  }
  const haystack = [
    paper.title,
    ...paper.authors,
    paper.year === null ? "" : String(paper.year),
  ]
    .join(" ")
    .toLowerCase();
  return haystack.includes(needle);
}

function paperMeta(paper: PaperSummary): string {
  return [
    paper.authors.length > 0 ? paper.authors.join(", ") : "未知作者",
    paper.year ?? "年份未知",
  ].join(" · ");
}

export function LibraryPage({ backend }: { backend: Backend }) {
  const status = useLibraryStore((state) => state.status);
  const papers = useLibraryStore((state) => state.papers);
  const error = useLibraryStore((state) => state.error);
  const importPhase = useLibraryStore((state) => state.importPhase);
  const draft = useLibraryStore((state) => state.draft);
  const importError = useLibraryStore((state) => state.importError);
  const editingPaper = useLibraryStore((state) => state.editingPaper);
  const paperAction = useLibraryStore((state) => state.paperAction);
  const paperActionError = useLibraryStore((state) => state.paperActionError);
  const load = useLibraryStore((state) => state.load);
  const pickAndPrepare = useLibraryStore((state) => state.pickAndPrepare);
  const openPaper = useLibraryStore((state) => state.openPaper);
  const beginEditMetadata = useLibraryStore((state) => state.beginEditMetadata);
  const replacePdf = useLibraryStore((state) => state.replacePdf);
  const deletePaper = useLibraryStore((state) => state.deletePaper);
  const clearPaperActionError = useLibraryStore(
    (state) => state.clearPaperActionError,
  );
  const openSettings = useNavigationStore((state) => state.openSettings);
  const errorSettingsSection = error ? parseSettingsAction(error.action) : null;
  const providerSnapshot = useSettingsStore((state) => state.snapshot);
  const loadProviders = useSettingsStore((state) => state.load);
  const obsidianSettings = useObsidianStore((state) => state.settings);
  const obsidianValidation = useObsidianStore((state) => state.validation);
  const loadObsidianSettings = useObsidianStore((state) => state.loadSettings);

  useEffect(() => {
    void loadProviders(backend);
    void loadObsidianSettings(backend);
  }, [backend, loadProviders, loadObsidianSettings]);

  const [search, setSearch] = useState("");
  const [sortMode, setSortMode] = useState<SortMode>("recent");
  const [dragOver, setDragOver] = useState(false);
  const [deletingPaper, setDeletingPaper] = useState<PaperSummary | null>(
    null,
  );

  useEffect(() => {
    if (!deletingPaper) {
      return;
    }
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !paperAction) {
        setDeletingPaper(null);
        clearPaperActionError();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [deletingPaper, paperAction, clearPaperActionError]);

  const filteredSorted = useMemo(
    () =>
      sortPapers(
        papers.filter((paper) => matchesQuery(paper, search)),
        sortMode,
      ),
    [papers, search, sortMode],
  );

  const recentStrip = useMemo(
    () => sortPapers(papers, "recent").slice(0, 3),
    [papers],
  );
  const hasContinue = papers.some((paper) => paper.lastOpenedAt !== null);
  const stripLabel = hasContinue ? "继续阅读" : "最近导入";

  const busy =
    importPhase === "picking" ||
    importPhase === "preparing" ||
    importPhase === "committing";

  const handleDragOver = (event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    setDragOver(true);
  };
  const handleDragLeave = () => setDragOver(false);
  const handleDrop = (event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    setDragOver(false);
  };

  const showImportError =
    importError !== null && draft === null && editingPaper === null;
  const replacingPaperId =
    paperAction?.kind === "replace" ? paperAction.paperId : null;
  const deletingPaperId =
    paperAction?.kind === "delete" ? paperAction.paperId : null;
  const showPaperActionError =
    paperActionError !== null && deletingPaper === null;

  const handleConfirmDelete = async () => {
    if (!deletingPaper) {
      return;
    }
    const deleted = await deletePaper(deletingPaper.id, backend);
    if (deleted) {
      setDeletingPaper(null);
    }
  };

  const checklistItems = [
    {
      id: "import",
      label: "导入第一篇论文",
      done: papers.length > 0,
      action: () => void pickAndPrepare(backend),
      disabled: busy,
    },
    {
      id: "translation",
      label: "配置翻译",
      done: Boolean(providerSnapshot?.taskDefaults.translation),
      action: () => openSettings("providers"),
      disabled: false,
    },
    {
      id: "explanation",
      label: "配置 AI 解释",
      done: Boolean(providerSnapshot?.taskDefaults.explanation),
      action: () => openSettings("providers"),
      disabled: false,
    },
    {
      id: "obsidian",
      label: "连接 Obsidian",
      done: Boolean(
        obsidianValidation?.ok ?? obsidianSettings?.validation.ok,
      ),
      action: () => openSettings("obsidian"),
      disabled: false,
    },
  ];
  const allChecklistDone = checklistItems.every((item) => item.done);

  return (
    <main className="library-view">
      <div className="library-toolbar">
        <div className="library-actions">
          <button
            type="button"
            className="primary-button"
            onClick={() => void pickAndPrepare(backend)}
            disabled={busy}
          >
            {busy ? "正在导入…" : "导入 PDF"}
          </button>
        </div>
        <div
          role="region"
          aria-label="PDF 拖放区"
          className={`drop-zone${dragOver ? " drag-over" : ""}`}
          onDragOver={handleDragOver}
          onDragLeave={handleDragLeave}
          onDrop={handleDrop}
        >
          拖放 PDF 到这里，或点击「导入 PDF」
        </div>
      </div>

      {status === "idle" || status === "loading" ? (
        <p role="status" className="library-loading">
          正在打开文库…
        </p>
      ) : null}

      {status === "error" && error ? (
        <section className="library-error" role="alert">
          <h2>无法打开文库</h2>
          <p>{error.message}</p>
          <p className="error-kind">
            错误类型：<span>{error.kind}</span>
          </p>
          <div className="provider-actions">
            <button type="button" onClick={() => void load(backend)}>
              重试
            </button>
            {errorSettingsSection ? (
              <button
                type="button"
                onClick={() => openSettings(errorSettingsSection)}
              >
                打开设置
              </button>
            ) : null}
          </div>
        </section>
      ) : null}

      {showImportError && importError ? (
        <section className="import-error" role="alert">
          <p>{importError.message}</p>
          <p className="error-kind">
            错误类型：<span>{importError.kind}</span>
          </p>
        </section>
      ) : null}

      {showPaperActionError && paperActionError ? (
        <section className="import-error" role="alert">
          <p>{paperActionError.message}</p>
          <p className="error-kind">
            错误类型：<span>{paperActionError.kind}</span>
          </p>
        </section>
      ) : null}

      {status === "ready" && papers.length === 0 ? (
        <section className="empty-library">
          <h2>文库还是空的</h2>
          <p>
            导入第一篇论文后，就可以在这里阅读、翻译、标注并写入 Obsidian。
          </p>
        </section>
      ) : null}

      {status === "ready" && !allChecklistDone ? (
        <section
          className="onboarding-checklist-section"
          aria-label="开始使用引导清单"
        >
          <h2>开始使用</h2>
          <ul className="onboarding-checklist">
            {checklistItems.map((item) => (
              <li key={item.id}>
                <button
                  type="button"
                  className="checklist-button"
                  aria-label={item.label}
                  data-complete={item.done ? "true" : "false"}
                  onClick={item.action}
                  disabled={item.disabled}
                >
                  <span aria-hidden="true">{item.done ? "✓" : "○"}</span>{" "}
                  {item.label}
                </button>
                <span
                  className={
                    item.done
                      ? "checklist-status checklist-status-done"
                      : "checklist-status"
                  }
                >
                  {item.done ? "已完成" : "待完成"}
                </span>
              </li>
            ))}
          </ul>
        </section>
      ) : null}

      {status === "ready" && papers.length > 0 ? (
        <>
          <div className="library-controls">
            <div className="form-field">
              <label htmlFor="library-search">搜索论文</label>
              <input
                id="library-search"
                type="search"
                value={search}
                onChange={(event) => setSearch(event.target.value)}
                placeholder="搜索标题、作者或年份"
              />
            </div>
            <div className="form-field">
              <label htmlFor="library-sort">排序</label>
              <select
                id="library-sort"
                value={sortMode}
                onChange={(event) => setSortMode(event.target.value as SortMode)}
              >
                <option value="recent">最近打开</option>
                <option value="imported">最近导入</option>
              </select>
            </div>
          </div>

          <section className="recent-strip" aria-label="最近与继续阅读">
            <h2>{hasContinue ? "继续阅读" : "最近导入"}</h2>
            <div className="recent-strip-items">
              {recentStrip.map((paper) => (
                <button
                  key={paper.id}
                  type="button"
                  className="recent-item"
                  aria-label={`${stripLabel}《${paper.title}》`}
                  onClick={() => openPaper(paper)}
                >
                  <span>{paper.title}</span>
                </button>
              ))}
            </div>
          </section>

          <ul className="paper-list" aria-label="论文列表">
            {filteredSorted.map((paper) => (
              <li key={paper.id} className="paper-item">
                <button
                  type="button"
                  className="paper-open"
                  aria-label={`打开《${paper.title}》`}
                  onClick={() => openPaper(paper)}
                >
                  <span className="paper-title">{paper.title}</span>
                  <span className="paper-meta">{paperMeta(paper)}</span>
                </button>
                <div className="paper-item-actions">
                  <button
                    type="button"
                    className="secondary-button"
                    aria-label={`编辑《${paper.title}》的元数据`}
                    onClick={() => beginEditMetadata(paper)}
                  >
                    编辑元数据
                  </button>
                  <button
                    type="button"
                    className="secondary-button"
                    aria-label={`替换《${paper.title}》的 PDF`}
                    disabled={paperAction !== null}
                    onClick={() => void replacePdf(paper, backend)}
                  >
                    {replacingPaperId === paper.id ? "正在替换…" : "替换 PDF"}
                  </button>
                  <button
                    type="button"
                    className="danger-button"
                    aria-label={`删除《${paper.title}》`}
                    disabled={paperAction !== null}
                    onClick={() => {
                      clearPaperActionError();
                      setDeletingPaper(paper);
                    }}
                  >
                    删除
                  </button>
                </div>
              </li>
            ))}
          </ul>
          {filteredSorted.length === 0 ? (
            <p className="no-results">没有匹配的论文</p>
          ) : null}
        </>
      ) : null}

      {deletingPaper ? (
        <div className="dialog-backdrop">
          <div
            className="metadata-dialog confirm-delete-dialog"
            role="dialog"
            aria-modal="true"
            aria-labelledby="delete-paper-dialog-title"
          >
            <h2 id="delete-paper-dialog-title">删除论文？</h2>
            <p>
              将永久删除「{deletingPaper.title}
              」的本地应用数据：数据库记录（含标注、Highlight Note、AI
              Threads/Excerpts、Translation
              Entry、阅读进度）、文库 PDF、提取/缩略图缓存，以及 Paper Note
              同步状态。
            </p>
            <p>
              <strong>Obsidian 中的 Paper Note 不会被删除。</strong>
              此操作不会进入标注撤销栈，且删除后无法撤销；备份是安全网。
            </p>
            {paperActionError ? (
              <p className="form-error" role="alert">
                {paperActionError.message}（{paperActionError.kind}）
              </p>
            ) : null}
            <div className="dialog-actions">
              <button
                type="button"
                onClick={() => {
                  setDeletingPaper(null);
                  clearPaperActionError();
                }}
                disabled={paperAction !== null}
              >
                取消
              </button>
              <button
                type="button"
                className="danger-button"
                onClick={() => void handleConfirmDelete()}
                disabled={paperAction !== null}
              >
                {deletingPaperId === deletingPaper.id ? "删除中…" : "确认删除"}
              </button>
            </div>
          </div>
        </div>
      ) : null}
    </main>
  );
}
