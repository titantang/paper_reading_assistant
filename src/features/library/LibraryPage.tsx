import { useMemo, useState, type DragEvent } from "react";
import type { Backend } from "../../lib/backend";
import { parseSettingsAction } from "../../lib/errors";
import { useNavigationStore } from "../settings/navigationStore";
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
  const load = useLibraryStore((state) => state.load);
  const pickAndPrepare = useLibraryStore((state) => state.pickAndPrepare);
  const openPaper = useLibraryStore((state) => state.openPaper);
  const beginEditMetadata = useLibraryStore((state) => state.beginEditMetadata);
  const openSettings = useNavigationStore((state) => state.openSettings);
  const errorSettingsSection = error ? parseSettingsAction(error.action) : null;

  const [search, setSearch] = useState("");
  const [sortMode, setSortMode] = useState<SortMode>("recent");
  const [dragOver, setDragOver] = useState(false);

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

      {status === "ready" && papers.length === 0 ? (
        <section className="empty-library">
          <h2>文库还是空的</h2>
          <p>
            导入第一篇论文后，就可以在这里阅读、翻译、标注并写入 Obsidian。
          </p>
          <ul className="onboarding-checklist">
            <li>
              <button
                type="button"
                className="text-button"
                onClick={() => void pickAndPrepare(backend)}
                disabled={busy}
              >
                导入第一篇论文
              </button>
            </li>
            <li>配置翻译</li>
            <li>配置 AI 解释</li>
            <li>连接 Obsidian</li>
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
                <button
                  type="button"
                  className="secondary-button"
                  aria-label={`编辑《${paper.title}》的元数据`}
                  onClick={() => beginEditMetadata(paper)}
                >
                  编辑元数据
                </button>
              </li>
            ))}
          </ul>
          {filteredSorted.length === 0 ? (
            <p className="no-results">没有匹配的论文</p>
          ) : null}
        </>
      ) : null}
    </main>
  );
}
