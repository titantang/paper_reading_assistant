import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import { useLibraryStore } from "../library/libraryStore";
import {
  makeBackend,
  makeGeneralSettings,
} from "../../test/backendFixtures";
import { useNavigationStore } from "./navigationStore";
import { useSettingsStore } from "./settingsStore";

function resetStores() {
  useLibraryStore.getState().reset();
  useNavigationStore.getState().reset();
  useSettingsStore.getState().reset();
}

async function openGeneralSection(backend = makeBackend()) {
  const user = userEvent.setup();
  render(<App backend={backend} />);
  await user.click(await screen.findByRole("button", { name: "设置" }));
  await user.click(await screen.findByRole("button", { name: "通用" }));
  await screen.findByRole("heading", { name: "通用", level: 2 });
  return user;
}

describe("General settings", () => {
  beforeEach(resetStores);

  it("shows defaults (English → Simplified Chinese, Simplified Chinese explanation, empty instructions) and saves select changes immediately", async () => {
    const settingsUpdateGeneral = vi.fn(
      async (input: Record<string, string>) => ({
        ...makeGeneralSettings(),
        ...input,
      }),
    );
    const backend = makeBackend({ settingsUpdateGeneral });
    const user = await openGeneralSection(backend);

    const target = await screen.findByLabelText("全局目标语言");
    expect(target).toHaveValue("zh-CN");
    expect(screen.getByLabelText("解释语言")).toHaveValue("zh-CN");
    expect(screen.getByLabelText("自定义解释指令")).toHaveValue("");
    expect(screen.getByText(/源语言.*自动检测/)).toBeInTheDocument();
    expect(screen.getByText(/固定基础 prompt/)).toBeInTheDocument();

    await user.selectOptions(target, "en");
    await waitFor(() =>
      expect(settingsUpdateGeneral).toHaveBeenCalledWith({
        targetLanguage: "en",
      }),
    );
    expect(await screen.findByText("已保存")).toBeInTheDocument();

    await user.selectOptions(screen.getByLabelText("解释语言"), "ja");
    await waitFor(() =>
      expect(settingsUpdateGeneral).toHaveBeenLastCalledWith({
        explanationLanguage: "ja",
      }),
    );
  });

  it("debounces custom instruction text, validates inline without saving, and resets to default", async () => {
    const settingsUpdateGeneral = vi.fn(
      async (input: Record<string, string>) => ({
        ...makeGeneralSettings(),
        ...input,
      }),
    );
    const backend = makeBackend({ settingsUpdateGeneral });
    await openGeneralSection(backend);

    const textarea = await screen.findByLabelText("自定义解释指令");
    fireEvent.change(textarea, {
      target: { value: "Use concise bullet points." },
    });
    expect(settingsUpdateGeneral).not.toHaveBeenCalled();

    await waitFor(
      () =>
        expect(settingsUpdateGeneral).toHaveBeenCalledWith({
          customInstructions: "Use concise bullet points.",
        }),
      { timeout: 1500 },
    );
    expect(await screen.findByText("已保存")).toBeInTheDocument();

    // Invalid text (over the 4000-character limit) is rejected inline and not saved.
    const callsBeforeInvalid = settingsUpdateGeneral.mock.calls.length;
    fireEvent.change(textarea, {
      target: { value: "字".repeat(4001) },
    });
    expect(
      await screen.findByRole("alert", {}),
    ).toHaveTextContent(/不能超过 4000/);
    await new Promise((resolve) => setTimeout(resolve, 650));
    expect(settingsUpdateGeneral).toHaveBeenCalledTimes(callsBeforeInvalid);

    // Reset clears the custom instructions and saves immediately.
    await userEvent.setup().click(screen.getByRole("button", { name: "恢复默认" }));
    await waitFor(() =>
      expect(settingsUpdateGeneral).toHaveBeenLastCalledWith({
        customInstructions: "",
      }),
    );
    expect(textarea).toHaveValue("");
  });

  it("keeps auto-translate off by default and saves the explicit opt-in immediately", async () => {
    const settingsUpdateGeneral = vi.fn(
      async (input: Record<string, unknown>) => ({
        ...makeGeneralSettings(),
        ...input,
      }),
    );
    const backend = makeBackend({ settingsUpdateGeneral });
    const user = await openGeneralSection(backend);

    const checkbox = await screen.findByLabelText("打开论文时自动翻译当前页");
    expect(checkbox).not.toBeChecked();
    await user.click(checkbox);
    await waitFor(() =>
      expect(settingsUpdateGeneral).toHaveBeenCalledWith({
        autoTranslateCurrentPage: true,
      }),
    );
    expect(checkbox).toBeChecked();
    expect(await screen.findByText("已保存")).toBeInTheDocument();
  });

  it("saves optional translation prices used for whole-paper cost estimates and rejects invalid values inline", async () => {
    const settingsUpdateGeneral = vi.fn(
      async (input: Record<string, unknown>) => ({
        ...makeGeneralSettings(),
        ...input,
      }),
    );
    const backend = makeBackend({ settingsUpdateGeneral });
    const user = await openGeneralSection(backend);

    const inputPrice = await screen.findByLabelText(
      "翻译输入价格（USD / 百万 token，可选）",
    );
    const outputPrice = screen.getByLabelText(
      "翻译输出价格（USD / 百万 token，可选）",
    );
    expect(inputPrice).toHaveValue("");
    expect(outputPrice).toHaveValue("");

    fireEvent.change(inputPrice, { target: { value: "2" } });
    await waitFor(
      () =>
        expect(settingsUpdateGeneral).toHaveBeenCalledWith({
          translationInputPricePerMillion: 2,
        }),
      { timeout: 1500 },
    );

    fireEvent.change(outputPrice, { target: { value: "8.5" } });
    await waitFor(
      () =>
        expect(settingsUpdateGeneral).toHaveBeenCalledWith({
          translationOutputPricePerMillion: 8.5,
        }),
      { timeout: 1500 },
    );

    const callsBeforeInvalid = settingsUpdateGeneral.mock.calls.length;
    fireEvent.change(inputPrice, { target: { value: "-1" } });
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /0 到 100000/,
    );
    await new Promise((resolve) => setTimeout(resolve, 650));
    expect(settingsUpdateGeneral).toHaveBeenCalledTimes(callsBeforeInvalid);

    // Clearing a price sends null so the estimate is omitted again.
    fireEvent.change(inputPrice, { target: { value: "" } });
    await waitFor(
      () =>
        expect(settingsUpdateGeneral).toHaveBeenCalledWith({
          translationInputPricePerMillion: null,
        }),
      { timeout: 1500 },
    );
    expect(user).toBeDefined();
  });

  it("shows a lightweight failure status when a general setting cannot be saved", async () => {
    const settingsUpdateGeneral = vi
      .fn()
      .mockRejectedValue({ kind: "database", message: "保存设置失败" });
    const backend = makeBackend({ settingsUpdateGeneral });
    const user = await openGeneralSection(backend);

    await user.selectOptions(await screen.findByLabelText("全局目标语言"), "en");
    expect(await screen.findByText(/保存失败/)).toHaveTextContent(
      "保存设置失败",
    );
  });
});
