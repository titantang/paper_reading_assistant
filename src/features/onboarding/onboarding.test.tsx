import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import {
  makeBackend,
  makeObsidianSettingsSnapshot,
  makeOnboardingState,
  makePaper,
  makeProvider,
  makeSnapshot,
} from "../../test/backendFixtures";
import { useLibraryStore } from "../library/libraryStore";
import { useObsidianStore } from "../obsidian/obsidianStore";
import { useNavigationStore } from "../settings/navigationStore";
import { useSettingsStore } from "../settings/settingsStore";
import { useOnboardingStore } from "./onboardingStore";

function resetStores() {
  useLibraryStore.getState().reset();
  useNavigationStore.getState().reset();
  useSettingsStore.getState().reset();
  useObsidianStore.getState().reset();
  useOnboardingStore.getState().reset();
}

function pendingOnboardingBackend(
  overrides: Parameters<typeof makeBackend>[0] = {},
) {
  let state = makeOnboardingState({ wizardCompleted: false });
  const settingsGetOnboarding = vi.fn(async () => state);
  const settingsUpdateOnboarding = vi.fn(
    async (input: { wizardCompleted?: boolean }) => {
      state = makeOnboardingState({
        wizardCompleted: input.wizardCompleted ?? state.wizardCompleted,
      });
      return state;
    },
  );
  const backend = makeBackend({
    settingsGetOnboarding,
    settingsUpdateOnboarding,
    ...overrides,
  });
  return { backend, settingsGetOnboarding, settingsUpdateOnboarding, getState: () => state };
}

async function advanceToStep(user: ReturnType<typeof userEvent.setup>, title: string) {
  await user.click(screen.getByRole("button", { name: "下一步" }));
  expect(
    await screen.findByRole("heading", { name: title, level: 2 }),
  ).toBeInTheDocument();
}

describe("First-run onboarding wizard", () => {
  beforeEach(resetStores);

  it("shows all four steps with required defaults, validates Obsidian, and completes into Library", async () => {
    const user = userEvent.setup();
    const obsidianValidateSettings = vi.fn(async () =>
      makeObsidianSettingsSnapshot().validation,
    );
    const obsidianSettingsUpdate = vi.fn(async (input: {
      vaultRoot: string;
      noteFolder: string;
    }) =>
      makeObsidianSettingsSnapshot({
        vaultRoot: input.vaultRoot,
        vaultName: input.vaultRoot.split("/").filter(Boolean).pop() ?? "Obsidian",
        noteFolder: input.noteFolder,
      }),
    );
    const { backend, settingsUpdateOnboarding } = pendingOnboardingBackend({
      obsidianValidateSettings,
      obsidianSettingsUpdate,
    });
    render(<App backend={backend} />);

    const dialog = await screen.findByRole("dialog", {
      name: "欢迎使用 Paper Reading Assistant",
    });
    expect(dialog).toHaveAttribute("aria-modal", "true");
    expect(dialog).toHaveTextContent(/本地/);
    expect(dialog).toHaveTextContent(/隐私/);
    expect(dialog).toHaveTextContent(/Keychain/);
    expect(dialog).toHaveTextContent(/步骤 1 \/ 4/);

    await advanceToStep(user, "配置一个 Provider");
    expect(screen.getByText(/可稍后配置/)).toBeInTheDocument();
    expect(screen.getByLabelText("Provider")).toBeInTheDocument();

    await advanceToStep(user, "语言与解释偏好");
    expect(screen.getByLabelText("全局目标语言")).toHaveValue("zh-CN");
    expect(screen.getByLabelText("解释语言")).toHaveValue("zh-CN");
    expect(screen.getByLabelText("自定义解释指令")).toHaveValue("");

    await advanceToStep(user, "Obsidian 目标");
    const vault = await screen.findByLabelText("Obsidian 库");
    await waitFor(() =>
      expect((vault as HTMLSelectElement).selectedOptions[0].textContent).toContain(
        "titan",
      ),
    );
    expect(screen.getByLabelText("相对笔记文件夹")).toHaveValue(
      "3.Resources/Papers",
    );

    await user.click(screen.getByRole("button", { name: "验证并保存" }));
    await waitFor(() =>
      expect(obsidianValidateSettings).toHaveBeenCalledWith({
        vaultRoot:
          "/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan",
        noteFolder: "3.Resources/Papers",
      }),
    );
    await waitFor(() =>
      expect(obsidianSettingsUpdate).toHaveBeenCalledWith({
        vaultRoot:
          "/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan",
        noteFolder: "3.Resources/Papers",
      }),
    );
    expect(
      await screen.findByText(/Vault 与目标文件夹有效/),
    ).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "完成" }));
    await waitFor(() =>
      expect(settingsUpdateOnboarding).toHaveBeenCalledWith({
        wizardCompleted: true,
      }),
    );
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", {
          name: "Obsidian 目标",
        }),
      ).not.toBeInTheDocument(),
    );
    // No Provider credential was required to enter the Library.
    expect(
      await screen.findByRole("heading", { name: "文库", level: 1 }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "导入第一篇论文" }),
    ).toBeInTheDocument();
  });

  it("can skip every step without requiring a cloud key, and Esc equals later-config and is remembered", async () => {
    const user = userEvent.setup();
    const providerSaveKey = vi.fn();
    const first = pendingOnboardingBackend({ providerSaveKey });
    const { unmount } = render(<App backend={first.backend} />);
    await screen.findByRole("dialog", {
      name: "欢迎使用 Paper Reading Assistant",
    });

    await user.keyboard("{Escape}");
    await waitFor(() =>
      expect(first.settingsUpdateOnboarding).toHaveBeenCalledWith({
        wizardCompleted: true,
      }),
    );
    expect(providerSaveKey).not.toHaveBeenCalled();
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(
      await screen.findByRole("heading", { name: "文库", level: 1 }),
    ).toBeInTheDocument();
    unmount();

    // Relaunch with the persisted completion state: wizard does not pop up again.
    resetStores();
    const second = pendingOnboardingBackend({
      settingsGetOnboarding: vi.fn(async () => first.getState()),
    });
    render(<App backend={second.backend} />);
    expect(
      await screen.findByRole("heading", { name: "文库", level: 1 }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("saves a write-only provider key in the wizard and never echoes it", async () => {
    const user = userEvent.setup();
    const savedProvider = makeProvider({
      saved: true,
      hasKey: true,
      keyHint: "…1234",
      canDelete: true,
      models: ["gpt-6-luna"],
    });
    const providerSaveKey = vi.fn(async () => savedProvider);
    const providerRefreshModels = vi.fn(async () => savedProvider);
    const { backend } = pendingOnboardingBackend({
      providerSaveKey,
      providerRefreshModels,
    });
    render(<App backend={backend} />);
    await screen.findByRole("dialog", {
      name: "欢迎使用 Paper Reading Assistant",
    });
    await advanceToStep(user, "配置一个 Provider");

    const keyInput = screen.getByLabelText("API Key（只写）");
    expect(keyInput).toHaveAttribute("type", "password");
    await user.type(keyInput, "sk-wizard-secret-1234");
    await user.click(screen.getByRole("button", { name: "保存 Provider" }));

    await waitFor(() =>
      expect(providerSaveKey).toHaveBeenCalledWith({
        config: {
          id: "openai",
          preset: "openai",
          kind: "openai_compatible",
          label: "OpenAI",
          baseUrl: "https://api.openai.com/v1",
          enabled: undefined,
        },
        apiKey: "sk-wizard-secret-1234",
      }),
    );
    expect(await screen.findByText(/已保存 Provider/)).toBeInTheDocument();
    expect(screen.getByText(/…1234/)).toBeInTheDocument();
    expect(document.body.innerHTML).not.toContain("sk-wizard-secret-1234");
  });

  it("configures local Ollama explicitly without requiring an API key", async () => {
    const user = userEvent.setup();
    const providerSaveConfig = vi.fn(async (input: {
      id?: string | null;
      preset?: string | null;
      kind: string;
      label: string;
      baseUrl: string;
      enabled?: boolean | null;
    }) =>
      makeProvider({
        id: input.id ?? "custom",
        preset: (input.preset ?? null) as "ollama" | null,
        kind: "ollama",
        label: input.label,
        baseUrl: input.baseUrl,
        saved: true,
        enabled: Boolean(input.enabled),
        local: true,
        cloud: false,
      }),
    );
    const providerSaveKey = vi.fn();
    const providerRefreshModels = vi.fn(async (id: string) =>
      makeProvider({
        id,
        kind: "ollama",
        saved: true,
        enabled: true,
        local: true,
        cloud: false,
        models: ["translategemma:12b"],
      }),
    );
    const { backend } = pendingOnboardingBackend({
      providerSaveConfig,
      providerSaveKey,
      providerRefreshModels,
    });
    render(<App backend={backend} />);
    await screen.findByRole("dialog", {
      name: "欢迎使用 Paper Reading Assistant",
    });
    await advanceToStep(user, "配置一个 Provider");

    await user.selectOptions(screen.getByLabelText("Provider"), "ollama");
    await user.click(screen.getByLabelText(/启用本地 Ollama/));
    await user.click(screen.getByRole("button", { name: "保存 Provider" }));
    await waitFor(() =>
      expect(providerSaveConfig).toHaveBeenCalledWith({
        id: "ollama",
        preset: "ollama",
        kind: "ollama",
        label: "Ollama（本地）",
        baseUrl: "http://127.0.0.1:11434",
        enabled: true,
      }),
    );
    expect(providerSaveKey).not.toHaveBeenCalled();
    expect(await screen.findByText(/已保存 Provider/)).toBeInTheDocument();
  });

  it("saves language preferences and custom instructions from the wizard", async () => {
    const user = userEvent.setup();
    const settingsUpdateGeneral = vi.fn(
      async (input: Record<string, unknown>) => ({
        targetLanguage: "zh-CN",
        explanationLanguage: "zh-CN",
        customInstructions: "",
        autoTranslateCurrentPage: false,
        translationInputPricePerMillion: null,
        translationOutputPricePerMillion: null,
        basePromptVersion: "explanation-v1",
        ...input,
      }),
    );
    const { backend } = pendingOnboardingBackend({ settingsUpdateGeneral });
    render(<App backend={backend} />);
    await screen.findByRole("dialog", {
      name: "欢迎使用 Paper Reading Assistant",
    });
    await advanceToStep(user, "配置一个 Provider");
    await advanceToStep(user, "语言与解释偏好");

    await user.selectOptions(screen.getByLabelText("全局目标语言"), "en");
    await waitFor(() =>
      expect(settingsUpdateGeneral).toHaveBeenCalledWith({
        targetLanguage: "en",
      }),
    );
    await user.selectOptions(screen.getByLabelText("解释语言"), "ja");
    await waitFor(() =>
      expect(settingsUpdateGeneral).toHaveBeenCalledWith({
        explanationLanguage: "ja",
      }),
    );
    await user.type(
      screen.getByLabelText("自定义解释指令"),
      "Use concise bullets.",
    );
    await user.click(screen.getByRole("button", { name: "下一步" }));
    await waitFor(() =>
      expect(settingsUpdateGeneral).toHaveBeenCalledWith({
        customInstructions: "Use concise bullets.",
      }),
    );
  });

  it("reruns the wizard from Settings and restores focus on close", async () => {
    const user = userEvent.setup();
    const backend = makeBackend();
    render(<App backend={backend} />);
    await screen.findByRole("heading", { name: "文库", level: 1 });
    await user.click(screen.getByRole("button", { name: "设置" }));
    const rerun = await screen.findByRole("button", {
      name: "重新运行引导",
    });
    rerun.focus();
    await user.click(rerun);
    const dialog = await screen.findByRole("dialog", {
      name: "欢迎使用 Paper Reading Assistant",
    });
    expect(dialog.contains(document.activeElement)).toBe(true);

    // Focus trap cycles within the wizard.
    await user.keyboard("{Shift>}{Tab}{/Shift}");
    expect(dialog.contains(document.activeElement)).toBe(true);

    await user.keyboard("{Escape}");
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(screen.getByRole("button", { name: "重新运行引导" })).toHaveFocus();
  });
});

describe("Empty Library onboarding checklist", () => {
  beforeEach(resetStores);

  it("offers direct actions for all four checklist items", async () => {
    const user = userEvent.setup();
    const pickPdf = vi.fn().mockResolvedValue(null);
    const backend = makeBackend({ pickPdf });
    render(<App backend={backend} />);
    await screen.findByRole("heading", { name: "文库", level: 1 });

    const checklist = await screen.findByRole("region", {
      name: "开始使用引导清单",
    });
    const items = within(checklist).getAllByRole("listitem");
    expect(items).toHaveLength(4);
    expect(within(checklist).getByRole("button", { name: "导入第一篇论文" })).toBeInTheDocument();
    expect(within(checklist).getByRole("button", { name: "配置翻译" })).toBeInTheDocument();
    expect(within(checklist).getByRole("button", { name: "配置 AI 解释" })).toBeInTheDocument();
    expect(within(checklist).getByRole("button", { name: "连接 Obsidian" })).toBeInTheDocument();

    await user.click(
      within(checklist).getByRole("button", { name: "导入第一篇论文" }),
    );
    await waitFor(() => expect(pickPdf).toHaveBeenCalledOnce());

    await user.click(
      within(checklist).getByRole("button", { name: "配置翻译" }),
    );
    expect(await screen.findByRole("heading", { name: "设置", level: 1 })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "供应商与模型" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    await user.click(screen.getByRole("button", { name: "返回" }));

    await user.click(
      await screen.findByRole("button", { name: "连接 Obsidian" }),
    );
    expect(await screen.findByRole("heading", { name: "设置", level: 1 })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Obsidian" })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });

  it("marks items complete and disappears once all four are done", async () => {
    const user = userEvent.setup();
    const checklistBackend = makeBackend({
      providersSnapshot: vi.fn(async () =>
        makeSnapshot({
          taskDefaults: {
            translation: { providerId: "openai", model: "gpt-6-luna" },
            explanation: { providerId: "openai", model: "gpt-6-luna" },
          },
        }),
      ),
      obsidianSettingsGet: vi.fn(async () =>
        makeObsidianSettingsSnapshot({ configured: true }),
      ),
    });
    const { unmount } = render(<App backend={checklistBackend} />);
    await screen.findByRole("heading", { name: "文库", level: 1 });
    const checklist = await screen.findByRole("region", {
      name: "开始使用引导清单",
    });
    expect(
      within(checklist).getByRole("button", { name: "配置翻译" }),
    ).toHaveAttribute("data-complete", "true");
    expect(
      within(checklist).getByRole("button", { name: "配置 AI 解释" }),
    ).toHaveAttribute("data-complete", "true");
    expect(
      within(checklist).getByRole("button", { name: "导入第一篇论文" }),
    ).toHaveAttribute("data-complete", "false");
    await waitFor(() =>
      expect(
        within(checklist).getByRole("button", { name: "连接 Obsidian" }),
      ).toHaveAttribute("data-complete", "true"),
    );

    // Once the first Paper is imported, all four items are complete and the
    // checklist disappears.
    const pickPdf = vi.fn().mockResolvedValue("/tmp/first.pdf");
    const prepareImport = vi.fn().mockResolvedValue({
      kind: "draft",
      draft: {
        sourcePath: "/tmp/first.pdf",
        sha256: "sha-first",
        byteSize: 1024,
        pageCount: 1,
        metadata: {
          title: "First Paper",
          authors: ["Ada"],
          year: 2026,
          venue: null,
          doi: null,
          arxiv: null,
        },
      },
    });
    const importPaper = vi.fn().mockResolvedValue({
      kind: "imported",
      paper: makePaper({ id: "p-first", title: "First Paper" }),
    });
    unmount();
    const importBackend = makeBackend({
      pickPdf,
      prepareImport,
      importPaper,
      providersSnapshot: checklistBackend.providersSnapshot,
      obsidianSettingsGet: checklistBackend.obsidianSettingsGet,
    });
    resetStores();
    render(<App backend={importBackend} />);
    await screen.findByRole("heading", { name: "文库", level: 1 });
    const list = await screen.findByRole("region", {
      name: "开始使用引导清单",
    });
    await user.click(
      within(list).getByRole("button", { name: "导入第一篇论文" }),
    );
    const dialog = await screen.findByRole("dialog", {
      name: "导入论文元数据",
    });
    await user.click(
      within(dialog).getByRole("button", { name: "保存并导入" }),
    );
    await waitFor(() =>
      expect(
        screen.queryByRole("region", { name: "开始使用引导清单" }),
      ).not.toBeInTheDocument(),
    );
    expect((await screen.findAllByText("First Paper")).length).toBeGreaterThan(0);
  });
});

describe("Confirmation dialog accessibility", () => {
  beforeEach(resetStores);

  it("traps focus and restores it when the metadata dialog closes", async () => {
    const user = userEvent.setup();
    const pickPdf = vi.fn().mockResolvedValue("/tmp/source.pdf");
    const prepareImport = vi.fn().mockResolvedValue({
      kind: "draft",
      draft: {
        sourcePath: "/tmp/source.pdf",
        sha256: "sha",
        byteSize: 10,
        pageCount: 1,
        metadata: {
          title: "Title",
          authors: [],
          year: null,
          venue: null,
          doi: null,
          arxiv: null,
        },
      },
    });
    render(<App backend={makeBackend({ pickPdf, prepareImport })} />);
    await screen.findByRole("heading", { name: "文库", level: 1 });
    const importButton = screen.getByRole("button", { name: "导入 PDF" });
    await user.click(importButton);
    const dialog = await screen.findByRole("dialog", {
      name: "导入论文元数据",
    });
    const titleInput = within(dialog).getByLabelText("标题");
    expect(titleInput).toHaveFocus();
    await user.keyboard("{Shift>}{Tab}{/Shift}");
    expect(dialog.contains(document.activeElement)).toBe(true);
    await user.keyboard("{Escape}");
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "导入论文元数据" }),
      ).not.toBeInTheDocument(),
    );
    expect(importButton).toHaveFocus();
  });
});
