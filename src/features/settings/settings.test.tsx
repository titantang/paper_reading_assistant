import {
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import { useLibraryStore } from "../library/libraryStore";
import {
  makeBackend,
  makeProvider,
  makeSnapshot,
} from "../../test/backendFixtures";
import { useNavigationStore } from "./navigationStore";
import { PrivacyDisclosureModal } from "./PrivacyDisclosureModal";
import { SettingsView } from "./SettingsView";
import { useSettingsStore } from "./settingsStore";

function resetStores() {
  useLibraryStore.getState().reset();
  useNavigationStore.getState().reset();
  useSettingsStore.getState().reset();
}

async function renderProviders(backend = makeBackend()) {
  render(<SettingsView backend={backend} />);
  await screen.findByRole("heading", { name: "供应商与模型", level: 2 });
  return backend;
}

describe("Settings view shell and navigation", () => {
  beforeEach(resetStores);

  it("has six sections, opens with gear and ⌘, and preserves Library state on return", async () => {
    const user = userEvent.setup();
    const listLibrary = vi.fn().mockResolvedValue({
      papers: [
        {
          id: "p1",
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
    const providersSnapshot = vi.fn().mockResolvedValue(makeSnapshot());
    const backend = makeBackend({ listLibrary, providersSnapshot });
    render(<App backend={backend} />);
    expect(
      (await screen.findAllByText("Attention Is All You Need")).length,
    ).toBeGreaterThan(0);
    expect(listLibrary).toHaveBeenCalledTimes(1);

    await user.click(screen.getByRole("button", { name: "设置" }));
    expect(await screen.findByRole("heading", { name: "设置", level: 1 })).toBeInTheDocument();
    for (const label of [
      "通用",
      "供应商与模型",
      "Obsidian",
      "缓存与数据",
      "备份与恢复",
      "隐私与关于",
    ]) {
      expect(screen.getByRole("button", { name: label })).toBeInTheDocument();
    }
    expect(
      await screen.findByRole("heading", { name: "供应商与模型", level: 2 }),
    ).toBeInTheDocument();

    // Switching to a placeholder section shows it without losing shell nav.
    await user.click(screen.getByRole("button", { name: "通用" }));
    expect(
      screen.getByRole("heading", { name: "通用", level: 2 }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "通用" })).toHaveAttribute(
      "aria-current",
      "page",
    );

    await user.click(screen.getByRole("button", { name: "返回" }));
    expect(
      (await screen.findAllByText("Attention Is All You Need")).length,
    ).toBeGreaterThan(0);
    expect(listLibrary).toHaveBeenCalledTimes(1);

    // ⌘, reopens Settings.
    await user.keyboard("{Meta>},{/Meta}");
    expect(await screen.findByRole("heading", { name: "设置", level: 1 })).toBeInTheDocument();
  });

  it("opens Settings directly on the section named by an error action", async () => {
    const user = userEvent.setup();
    const backend = makeBackend({
      listLibrary: vi
        .fn()
        .mockRejectedValue({
          kind: "validation",
          message: "尚未配置翻译默认；请在设置中选择 Provider 与模型",
          action: "open_settings:providers",
        }),
    });
    render(<App backend={backend} />);
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("尚未配置翻译默认");
    await user.click(screen.getByRole("button", { name: "打开设置" }));
    expect(await screen.findByRole("heading", { name: "设置", level: 1 })).toBeInTheDocument();
    expect(
      await screen.findByRole("heading", { name: "供应商与模型", level: 2 }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "供应商与模型" })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });

  it("keeps reader state across a Settings visit", () => {
    const nav = useNavigationStore.getState();
    nav.openReader("paper-1");
    useNavigationStore.getState().updateReaderState({
      pageIndex: 4,
      viewMode: "translated",
      zoom: 1.5,
    });
    nav.openSettings("privacy");
    expect(useNavigationStore.getState().view).toBe("settings");
    expect(useNavigationStore.getState().settingsSection).toBe("privacy");
    useNavigationStore.getState().closeSettings();
    const after = useNavigationStore.getState();
    expect(after.view).toBe("reader");
    expect(after.readerState).toEqual({
      paperId: "paper-1",
      pageIndex: 4,
      viewMode: "translated",
      zoom: 1.5,
    });
  });
});

describe("Providers & models settings", () => {
  beforeEach(resetStores);

  it("renders preset cards, DeepSeek risk label, and disabled-by-default Ollama status/guidance", async () => {
    const probe = vi.fn().mockResolvedValue({ status: "not_detected", models: [] });
    await renderProviders(makeBackend({ providerProbeOllama: probe }));

    expect(screen.getByTestId("provider-card-openai")).toBeInTheDocument();
    expect(screen.getByTestId("provider-card-anthropic")).toBeInTheDocument();
    expect(screen.getByTestId("provider-card-deepseek")).toBeInTheDocument();
    expect(screen.getByTestId("provider-card-ollama")).toBeInTheDocument();
    expect(
      within(screen.getByTestId("provider-card-deepseek")).getByText(
        /高风险警示：DeepSeek/,
      ),
    ).toBeInTheDocument();

    const ollama = screen.getByTestId("provider-card-ollama");
    expect(within(ollama).getByLabelText(/启用本地 Ollama/)).not.toBeChecked();
    expect(await within(ollama).findByText(/未检测到/)).toBeInTheDocument();
    expect(within(ollama).getByText(/ollama serve/)).toBeInTheDocument();
    expect(within(ollama).getByText(/ollama pull translategemma:12b/)).toBeInTheDocument();
    expect(within(ollama).getByText(/num_ctx=8192/)).toBeInTheDocument();
    expect(
      within(ollama).getAllByText(/OLLAMA_NO_CLOUD=1/).length,
    ).toBeGreaterThan(0);
    expect(within(ollama).getByText(/应用无法读取或强制设置/)).toBeInTheDocument();
    expect(within(ollama).getByText(/拒绝带云端标记的模型名/)).toBeInTheDocument();
    expect(probe).toHaveBeenCalled();
  });

  it("saves a write-only key to Keychain via IPC, shows only masked hint, and auto-refreshes models", async () => {
    const user = userEvent.setup();
    const saved = makeProvider({
      saved: true,
      hasKey: true,
      keyHint: "…abcd",
      label: "My OpenAI",
      baseUrl: "https://api.example.com/v1",
      canDelete: true,
    });
    const refreshed = makeProvider({
      ...saved,
      models: ["gpt-6-luna", "gpt-6.3-astra"],
    });
    const providerSaveKey = vi.fn().mockResolvedValue(saved);
    const providerRefreshModels = vi.fn().mockResolvedValue(refreshed);
    const backend = makeBackend({
      providerSaveKey,
      providerRefreshModels,
    });
    await renderProviders(backend);

    const card = screen.getByTestId("provider-card-openai");
    await user.click(within(card).getByRole("button", { name: "高级" }));
    const labelInput = within(card).getByLabelText("OpenAI 显示名");
    await user.clear(labelInput);
    await user.type(labelInput, "My OpenAI");
    const baseInput = within(card).getByLabelText("OpenAI Base URL");
    await user.clear(baseInput);
    await user.type(baseInput, "https://api.example.com/v1 ");
    const keyInput = within(card).getByLabelText("OpenAI API Key");
    expect(keyInput).toHaveAttribute("type", "password");
    const secret = "sk-proj-secret-value-abcd";
    await user.type(keyInput, secret);

    await user.click(within(card).getByRole("button", { name: "保存" }));
    await waitFor(() => expect(providerSaveKey).toHaveBeenCalledTimes(1));
    expect(providerSaveKey).toHaveBeenCalledWith({
      config: {
        id: "openai",
        preset: "openai",
        kind: "openai_compatible",
        label: "My OpenAI",
        baseUrl: "https://api.example.com/v1",
        enabled: undefined,
      },
      apiKey: secret,
    });
    await waitFor(() =>
      expect(providerRefreshModels).toHaveBeenCalledWith("openai"),
    );
    expect(await screen.findByText("…abcd")).toBeInTheDocument();
    expect(await screen.findByText(/gpt-6.3-astra/)).toBeInTheDocument();

    // Plaintext is gone from the DOM and never written to frontend storage.
    expect(document.body.innerHTML).not.toContain(secret);
    expect(JSON.stringify(window.localStorage)).not.toContain(secret);
    expect(JSON.stringify(window.sessionStorage)).not.toContain(secret);
  });

  it("cancel/leave discards drafts without creating partial records", async () => {
    const user = userEvent.setup();
    const providerSaveKey = vi.fn();
    const providerSaveConfig = vi.fn();
    await renderProviders(makeBackend({ providerSaveKey, providerSaveConfig }));

    let card = screen.getByTestId("provider-card-openai");
    await user.click(within(card).getByRole("button", { name: "高级" }));
    await user.type(within(card).getByLabelText("OpenAI 显示名"), "Dirty");
    await user.type(within(card).getByLabelText("OpenAI API Key"), "sk-dirty");
    await user.click(within(card).getByRole("button", { name: "取消" }));
    expect(within(card).getByLabelText("OpenAI 显示名")).toHaveValue("OpenAI");
    expect(within(card).getByLabelText("OpenAI API Key")).toHaveValue("");
    expect(providerSaveKey).not.toHaveBeenCalled();
    expect(providerSaveConfig).not.toHaveBeenCalled();

    // Leave the section with an unsaved draft; nothing is persisted.
    await user.type(within(card).getByLabelText("OpenAI API Key"), "sk-leave");
    await user.click(screen.getByRole("button", { name: "通用" }));
    await user.click(screen.getByRole("button", { name: "供应商与模型" }));
    card = await screen.findByTestId("provider-card-openai");
    expect(within(card).getByLabelText("OpenAI API Key")).toHaveValue("");
    expect(providerSaveKey).not.toHaveBeenCalled();
  });

  it("delete key requires confirmation and deletion of a default-used Provider warns and clears defaults", async () => {
    const user = userEvent.setup();
    const snapshot = makeSnapshot({
      providers: makeSnapshot().providers.map((provider) =>
        provider.id === "openai"
          ? makeProvider({
              ...provider,
              saved: true,
              hasKey: true,
              keyHint: "…1234",
              canDelete: true,
            })
          : provider,
      ),
      taskDefaults: {
        translation: { providerId: "openai", model: "gpt-6-luna" },
        explanation: null,
      },
    });
    const providerDeleteKey = vi.fn().mockResolvedValue(
      makeProvider({ saved: true, hasKey: false, keyHint: null, canDelete: true }),
    );
    const providerDelete = vi.fn().mockResolvedValue({
      providerId: "openai",
      clearedDefaults: ["translation"],
      cancelledJobs: ["job-1"],
      message: "已删除 Provider 与 Keychain 密钥，并取消了 1 个进行中任务",
    });
    const providersSnapshot = vi
      .fn()
      .mockResolvedValueOnce(snapshot)
      .mockResolvedValue(makeSnapshot());
    const backend = makeBackend({
      providersSnapshot,
      providerDeleteKey,
      providerDelete,
    });
    await renderProviders(backend);

    let card = screen.getByTestId("provider-card-openai");
    await user.click(within(card).getByRole("button", { name: "删除密钥" }));
    let keyDialog = within(card).getByRole("alertdialog", {
      name: /确认删除 OpenAI 密钥/,
    });
    await user.click(within(keyDialog).getByRole("button", { name: "取消" }));
    expect(providerDeleteKey).not.toHaveBeenCalled();

    await user.click(within(card).getByRole("button", { name: "删除密钥" }));
    keyDialog = within(card).getByRole("alertdialog", {
      name: /确认删除 OpenAI 密钥/,
    });
    await user.click(
      within(keyDialog).getByRole("button", { name: "确认删除密钥" }),
    );
    await waitFor(() =>
      expect(providerDeleteKey).toHaveBeenCalledWith("openai"),
    );
    expect(
      await within(card).findByText("已从 Keychain 删除密钥"),
    ).toBeInTheDocument();
    expect(within(card).queryByText("…1234")).not.toBeInTheDocument();

    card = screen.getByTestId("provider-card-openai");
    await user.click(within(card).getByRole("button", { name: "删除 Provider" }));
    const dialog = within(card).getByRole("alertdialog", {
      name: /确认删除 OpenAI Provider/,
    });
    expect(dialog).toHaveTextContent("翻译默认");
    expect(dialog).toHaveTextContent("不会自动改投其他 Provider");
    await user.click(
      within(dialog).getByRole("button", { name: "确认清空默认并删除" }),
    );
    await waitFor(() =>
      expect(providerDelete).toHaveBeenCalledWith({
        providerId: "openai",
        clearDefaults: true,
      }),
    );
    expect(
      await screen.findByText(/取消了 1 个进行中任务/),
    ).toBeInTheDocument();
    // Delete did not substitute a replacement Provider/model.
    expect(
      useSettingsStore.getState().snapshot?.taskDefaults.translation,
    ).toBeNull();
  });

  it("surfaces classified connection-test results without sending paper content", async () => {
    const user = userEvent.setup();
    const providerTestConnection = vi
      .fn()
      .mockResolvedValueOnce({
        ok: true,
        models: ["gpt-6-luna"],
        message: "连接成功，发现 1 个模型",
      })
      .mockRejectedValueOnce({
        kind: "auth",
        message: "Provider openai 认证失败（请检查 API Key 或权限）",
        action: "open_settings:providers",
      });
    await renderProviders(makeBackend({ providerTestConnection }));
    const card = screen.getByTestId("provider-card-openai");
    await user.type(within(card).getByLabelText("OpenAI API Key"), "sk-test-12345678");
    await user.click(within(card).getByRole("button", { name: "测试连接" }));
    expect(await within(card).findByText("连接成功，发现 1 个模型")).toBeInTheDocument();
    expect(providerTestConnection).toHaveBeenCalledWith({
      providerId: "openai",
      preset: "openai",
      kind: "openai_compatible",
      baseUrl: "https://api.openai.com/v1",
      apiKey: "sk-test-12345678",
    });

    await user.click(within(card).getByRole("button", { name: "测试连接" }));
    const error = await within(card).findByText(/测试连接失败/);
    expect(error).toHaveTextContent("认证失败");
    expect(within(card).getByText(/auth/)).toBeInTheDocument();
  });

  it("refresh failure keeps previous models and offers retry; successful retry updates list", async () => {
    const user = userEvent.setup();
    const initial = makeProvider({
      saved: true,
      hasKey: true,
      keyHint: "…9999",
      models: ["old-model"],
      canDelete: true,
    });
    const providerRefreshModels = vi
      .fn()
      .mockRejectedValueOnce({ kind: "network", message: "无法连接 Provider" })
      .mockResolvedValueOnce({ ...initial, models: ["new-model"] });
    await renderProviders(
      makeBackend({
        providersSnapshot: vi.fn().mockResolvedValue(
          makeSnapshot({
            providers: makeSnapshot().providers.map((provider) =>
              provider.id === "openai" ? initial : provider,
            ),
          }),
        ),
        providerRefreshModels,
      }),
    );
    const card = screen.getByTestId("provider-card-openai");
    expect(within(card).getByText("old-model")).toBeInTheDocument();
    await user.click(within(card).getByRole("button", { name: "刷新模型" }));
    expect(await within(card).findByText(/刷新模型失败：无法连接 Provider/)).toBeInTheDocument();
    expect(within(card).getByText("old-model")).toBeInTheDocument();
    await user.click(within(card).getByRole("button", { name: "重试" }));
    await waitFor(() => expect(providerRefreshModels).toHaveBeenCalledTimes(2));
    expect(await within(card).findByText("new-model")).toBeInTheDocument();
  });

  it("configures translation and explanation defaults independently with manual model entry", async () => {
    const user = userEvent.setup();
    const settingsSetTaskDefault = vi
      .fn()
      .mockImplementation(async (input: { task: string; default: unknown }) => ({
        translation:
          input.task === "translation"
            ? input.default
            : useSettingsStore.getState().snapshot?.taskDefaults.translation ?? null,
        explanation:
          input.task === "explanation"
            ? input.default
            : useSettingsStore.getState().snapshot?.taskDefaults.explanation ?? null,
      }));
    await renderProviders(makeBackend({ settingsSetTaskDefault }));

    const translation = screen.getByRole("region", { name: "翻译默认设置" });
    await user.selectOptions(
      within(translation).getByLabelText("翻译默认 Provider"),
      "openai",
    );
    // No automatic model substitution after switching Provider.
    expect(within(translation).getByLabelText("翻译默认 模型")).toHaveValue("");
    await user.type(within(translation).getByLabelText("翻译默认 模型"), "gpt-6-luna");
    await user.click(within(translation).getByRole("button", { name: "保存翻译默认" }));
    await waitFor(() =>
      expect(settingsSetTaskDefault).toHaveBeenCalledWith({
        task: "translation",
        default: { providerId: "openai", model: "gpt-6-luna" },
      }),
    );
    expect(
      useSettingsStore.getState().snapshot?.taskDefaults.translation,
    ).toEqual({ providerId: "openai", model: "gpt-6-luna" });
    expect(
      useSettingsStore.getState().snapshot?.taskDefaults.explanation,
    ).toBeNull();

    const explanation = screen.getByRole("region", { name: "AI 解释默认设置" });
    await user.selectOptions(
      within(explanation).getByLabelText("AI 解释默认 Provider"),
      "anthropic",
    );
    await user.type(
      within(explanation).getByLabelText("AI 解释默认 模型"),
      "claude-sonnet-5-5",
    );
    await user.click(
      within(explanation).getByRole("button", { name: "保存AI 解释默认" }),
    );
    await waitFor(() =>
      expect(settingsSetTaskDefault).toHaveBeenLastCalledWith({
        task: "explanation",
        default: { providerId: "anthropic", model: "claude-sonnet-5-5" },
      }),
    );
    expect(useSettingsStore.getState().snapshot?.taskDefaults.explanation).toEqual({
      providerId: "anthropic",
      model: "claude-sonnet-5-5",
    });
    expect(useSettingsStore.getState().snapshot?.taskDefaults.translation).toEqual({
      providerId: "openai",
      model: "gpt-6-luna",
    });
  });

  it("Ollama opt-in must be explicitly saved and enables local Ollama for defaults", async () => {
    const user = userEvent.setup();
    const enabledOllama = makeProvider({
      id: "ollama",
      preset: "ollama",
      kind: "ollama",
      label: "Ollama（本地）",
      baseUrl: "http://127.0.0.1:11434",
      saved: true,
      enabled: true,
      local: true,
      cloud: false,
      canDelete: true,
    });
    const providerSaveConfig = vi.fn().mockResolvedValue(enabledOllama);
    const providersSnapshot = vi.fn().mockResolvedValueOnce(makeSnapshot());
    providerSaveConfig.mockImplementation(async () => {
      providersSnapshot.mockResolvedValue(
        makeSnapshot({
          providers: makeSnapshot().providers.map((provider) =>
            provider.id === "ollama" ? enabledOllama : provider,
          ),
        }),
      );
      return enabledOllama;
    });
    await renderProviders(
      makeBackend({ providerSaveConfig, providersSnapshot }),
    );
    const card = screen.getByTestId("provider-card-ollama");
    // Disabled Ollama cannot be chosen as a default.
    const translation = screen.getByRole("region", { name: "翻译默认设置" });
    expect(
      within(translation).getByRole("option", { name: /Ollama（本地）.*需先在卡片启用/ }),
    ).toBeDisabled();

    await user.click(within(card).getByLabelText(/启用本地 Ollama/));
    await user.click(within(card).getByRole("button", { name: "保存" }));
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
  });
});

describe("Privacy & about section", () => {
  beforeEach(resetStores);

  it("shows disclosure copy, DeepSeek warning, requires explicit confirm, then allows revoke", async () => {
    const user = userEvent.setup();
    const providerAck = vi.fn().mockResolvedValue(
      makeSnapshot({
        providers: makeSnapshot().providers.map((provider) =>
          provider.id === "deepseek"
            ? makeProvider({
                ...provider,
                privacy: {
                  ...provider.privacy,
                  acknowledged: true,
                  acknowledgedVersion: "2026-12-19.1",
                },
              })
            : provider,
        ),
        privacyAcknowledgements: [
          {
            providerId: "deepseek",
            baseUrl: "https://api.deepseek.com/v1",
            disclosureVersion: "2026-12-19.1",
            acknowledgedAt: "2026-12-19T05:00:00.000Z",
          },
        ],
      }),
    );
    const providerRevoke = vi.fn().mockResolvedValue(makeSnapshot());
    const backend = makeBackend({
      settingsAcknowledgeDisclosure: providerAck,
      settingsRevokeDisclosure: providerRevoke,
    });
    await renderProviders(backend);
    await user.click(screen.getByRole("button", { name: "隐私与关于" }));

    expect(
      await screen.findByRole("heading", { name: "隐私与关于", level: 2 }),
    ).toBeInTheDocument();
    expect(screen.getByText(/云端披露文案版本/)).toBeInTheDocument();
    expect(screen.getByText(/2026-12-19.1/)).toBeInTheDocument();
    expect(screen.getByText(/~/)).toBeInTheDocument();
    expect(screen.getByText(/零遥测/)).toBeInTheDocument();
    expect(screen.getAllByText(/DeepSeek 高风险警示/).length).toBeGreaterThan(0);
    expect(screen.getByText(/本地 Ollama 免披露/)).toBeInTheDocument();

    const deepseekRow = screen
      .getAllByRole("listitem")
      .find((item) => item.textContent?.includes("DeepSeek"));
    expect(deepseekRow).toBeDefined();
    await user.click(
      within(deepseekRow as HTMLElement).getByRole("button", {
        name: "查看并确认披露",
      }),
    );
    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveTextContent("https://api.deepseek.com/v1");
    expect(dialog).toHaveTextContent("默认绝不发送整份 PDF");
    expect(dialog).toHaveTextContent(/数据存储于中国/);
    expect(dialog).toHaveTextContent("2026-12-19.1");
    const confirm = within(dialog).getByRole("button", {
      name: "我已知悉并继续",
    });
    expect(confirm).toBeDisabled();
    await user.click(
      within(dialog).getByLabelText(/我已阅读并理解 DeepSeek/),
    );
    expect(confirm).toBeEnabled();
    await user.click(confirm);
    await waitFor(() =>
      expect(providerAck).toHaveBeenCalledWith("deepseek"),
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(await screen.findByText(/已确认（版本 2026-12-19.1）/)).toBeInTheDocument();

    const revokeButtons = screen.getAllByRole("button", { name: "撤销确认" });
    await user.click(revokeButtons[revokeButtons.length - 1]);
    await waitFor(() =>
      expect(providerRevoke).toHaveBeenCalledWith(
        expect.any(String),
        expect.stringContaining("https://"),
      ),
    );
    expect(
      await screen.findByText(/尚无可查看的云端披露确认记录/),
    ).toBeInTheDocument();
  });

  it("disclosure modal closes on Esc and restores focus", async () => {
    const user = userEvent.setup();
    const provider = makeSnapshot().providers[0];
    const opener = document.createElement("button");
    opener.textContent = "open";
    document.body.appendChild(opener);
    opener.focus();
    const onCancel = vi.fn();
    const { unmount } = render(
      <PrivacyDisclosureModal
        provider={provider}
        acknowledge
        onCancel={onCancel}
      />,
    );
    await user.keyboard("{Escape}");
    expect(onCancel).toHaveBeenCalledOnce();
    unmount();
    expect(opener).toHaveFocus();
    opener.remove();
  });
});
