import { useEffect } from "react";
import { useLibraryStore } from "./features/library/libraryStore";
import { tauriBackend, type Backend } from "./lib/backend";
import "./app.css";

interface AppProps {
  backend?: Backend;
}

export function App({ backend = tauriBackend }: AppProps) {
  const status = useLibraryStore((state) => state.status);
  const papers = useLibraryStore((state) => state.papers);
  const error = useLibraryStore((state) => state.error);
  const load = useLibraryStore((state) => state.load);

  useEffect(() => {
    void load(backend);
  }, [backend, load]);

  return (
    <div className="app-shell">
      <header className="app-header">
        <div>
          <p className="eyebrow">Paper Reading Assistant</p>
          <h1>文库</h1>
        </div>
        <span className="paper-count" aria-live="polite">
          {papers.length} 篇论文
        </span>
      </header>

      <main className="library-view">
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
            <button type="button" onClick={() => void load(backend)}>
              重试
            </button>
          </section>
        ) : null}

        {status === "ready" && papers.length === 0 ? (
          <section className="empty-library">
            <h2>文库还是空的</h2>
            <p>
              导入第一篇论文后，就可以在这里阅读、翻译、标注并写入 Obsidian。
            </p>
            <ul className="onboarding-checklist">
              <li>导入第一篇论文</li>
              <li>配置翻译</li>
              <li>配置 AI 解释</li>
              <li>连接 Obsidian</li>
            </ul>
          </section>
        ) : null}

        {status === "ready" && papers.length > 0 ? (
          <ul className="paper-list">
            {papers.map((paper) => (
              <li key={paper.id} className="paper-item">
                <h2>{paper.title}</h2>
                <p className="paper-meta">
                  {[paper.authors[0] ?? "未知作者", paper.year ?? "年份未知"].join(
                    " · ",
                  )}
                </p>
              </li>
            ))}
          </ul>
        ) : null}
      </main>
    </div>
  );
}
