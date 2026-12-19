import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type { Backend } from "../../lib/backend";
import { makeBackend } from "../../test/backendFixtures";
import { useLibraryStore } from "./libraryStore";

function backendWith(listLibrary: Backend["listLibrary"]): Backend {
  return makeBackend({ listLibrary });
}

describe("Library startup", () => {
  beforeEach(() => {
    useLibraryStore.getState().reset();
  });

  it("always enters an empty Library loaded from the Rust backend", async () => {
    const listLibrary = vi.fn().mockResolvedValue({ papers: [] });
    render(<App backend={backendWith(listLibrary)} />);

    expect(
      await screen.findByRole("heading", { name: "文库", level: 1 }),
    ).toBeInTheDocument();
    await waitFor(() => expect(listLibrary).toHaveBeenCalledOnce());
    expect(await screen.findByText("文库还是空的")).toBeInTheDocument();
    expect(screen.getByText("0 篇论文")).toBeInTheDocument();

    // Empty-library onboarding checklist is present.
    expect(screen.getByText("导入第一篇论文")).toBeInTheDocument();
    expect(screen.getByText("配置翻译")).toBeInTheDocument();
    expect(screen.getByText("配置 AI 解释")).toBeInTheDocument();
    expect(screen.getByText("连接 Obsidian")).toBeInTheDocument();
  });

  it("renders Paper summaries returned over IPC", async () => {
    const listLibrary = vi.fn().mockResolvedValue({
      papers: [
        {
          id: "0193b1a0-0000-7000-8000-000000000001",
          title: "Attention Is All You Need",
          authors: ["Vaswani"],
          year: 2017,
          venue: null,
          doi: null,
          arxiv: null,
          targetLanguage: null,
          tags: [],
          createdAt: "2026-12-19T00:00:00.000Z",
          updatedAt: "2026-12-19T00:00:00.000Z",
          importedAt: "2026-12-19T00:00:00.000Z",
          pageCount: 15,
          lastOpenedAt: null,
        },
      ],
    });
    render(<App backend={backendWith(listLibrary)} />);

    expect(await screen.findByText("Attention Is All You Need")).toBeInTheDocument();
    expect(screen.getByText("Vaswani · 2017")).toBeInTheDocument();
    expect(screen.getByText("1 篇论文")).toBeInTheDocument();
    expect(screen.queryByText("文库还是空的")).not.toBeInTheDocument();
  });

  it("surfaces a backend failure with an actionable message", async () => {
    const listLibrary = vi
      .fn()
      .mockRejectedValue({ kind: "migration", message: "数据库迁移失败，改动已回滚" });
    render(<App backend={backendWith(listLibrary)} />);

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("数据库迁移失败，改动已回滚");
    expect(screen.getByText("migration")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "重试" })).toBeInTheDocument();
  });
});
