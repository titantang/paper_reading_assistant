import { useEffect, useRef, useState } from "react";
import type { Backend } from "../../lib/backend";
import { SUPPORTED_LANGUAGES, languageLabel } from "../../lib/languages";
import { useSettingsStore } from "./settingsStore";

export const GENERAL_TEXT_DEBOUNCE_MS = 450;
export const MAX_CUSTOM_INSTRUCTIONS_CHARS = 4000;

export function validateCustomInstructions(value: string): string | null {
  if (Array.from(value).length > MAX_CUSTOM_INSTRUCTIONS_CHARS) {
    return `自定义解释指令不能超过 ${MAX_CUSTOM_INSTRUCTIONS_CHARS} 个字符`;
  }
  if (/[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F]/.test(value)) {
    return "自定义解释指令包含不支持的控制字符";
  }
  return null;
}

export const MAX_PRICE_PER_MILLION = 100000;

export function parsePriceInput(value: string): {
  value: number | null;
  error: string | null;
} {
  const trimmed = value.trim();
  if (trimmed === "") {
    return { value: null, error: null };
  }
  const parsed = Number(trimmed);
  if (
    !Number.isFinite(parsed) ||
    parsed < 0 ||
    parsed > MAX_PRICE_PER_MILLION
  ) {
    return {
      value: null,
      error: `价格必须是 0 到 ${MAX_PRICE_PER_MILLION} 之间的有限数值（USD / 百万 token）`,
    };
  }
  return { value: parsed, error: null };
}

function languageOptions(current: string) {
  if (SUPPORTED_LANGUAGES.some((option) => option.code === current)) {
    return SUPPORTED_LANGUAGES;
  }
  return [...SUPPORTED_LANGUAGES, { code: current, label: current }];
}

export function GeneralSection({ backend }: { backend: Backend }) {
  const general = useSettingsStore((state) => state.general);
  const status = useSettingsStore((state) => state.generalStatus);
  const error = useSettingsStore((state) => state.generalError);
  const feedback = useSettingsStore((state) => state.generalFeedback);
  const loadGeneral = useSettingsStore((state) => state.loadGeneral);
  const updateGeneral = useSettingsStore((state) => state.updateGeneral);

  const [customText, setCustomText] = useState(
    general?.customInstructions ?? "",
  );
  const [localError, setLocalError] = useState<string | null>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pendingRef = useRef(false);
  const lastServerTextRef = useRef(general?.customInstructions ?? "");
  const [inputPriceText, setInputPriceText] = useState(
    general?.translationInputPricePerMillion == null
      ? ""
      : String(general.translationInputPricePerMillion),
  );
  const [outputPriceText, setOutputPriceText] = useState(
    general?.translationOutputPricePerMillion == null
      ? ""
      : String(general.translationOutputPricePerMillion),
  );
  const [inputPriceError, setInputPriceError] = useState<string | null>(null);
  const [outputPriceError, setOutputPriceError] = useState<string | null>(null);
  const inputPriceTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null,
  );
  const outputPriceTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null,
  );
  const inputPricePendingRef = useRef(false);
  const outputPricePendingRef = useRef(false);
  const lastServerInputPriceRef = useRef(
    general?.translationInputPricePerMillion ?? null,
  );
  const lastServerOutputPriceRef = useRef(
    general?.translationOutputPricePerMillion ?? null,
  );

  useEffect(() => {
    void loadGeneral(backend);
  }, [backend, loadGeneral]);

  useEffect(() => {
    const serverText = general?.customInstructions ?? "";
    if (serverText === lastServerTextRef.current) return;
    lastServerTextRef.current = serverText;
    if (!pendingRef.current && timerRef.current === null) {
      setCustomText(serverText);
      if (serverText === "") setLocalError(null);
    }
  }, [general?.customInstructions]);

  useEffect(() => {
    const serverPrice = general?.translationInputPricePerMillion ?? null;
    if (serverPrice === lastServerInputPriceRef.current) return;
    lastServerInputPriceRef.current = serverPrice;
    if (!inputPricePendingRef.current && inputPriceTimerRef.current === null) {
      setInputPriceText(serverPrice === null ? "" : String(serverPrice));
      if (serverPrice === null) setInputPriceError(null);
    }
  }, [general?.translationInputPricePerMillion]);

  useEffect(() => {
    const serverPrice = general?.translationOutputPricePerMillion ?? null;
    if (serverPrice === lastServerOutputPriceRef.current) return;
    lastServerOutputPriceRef.current = serverPrice;
    if (!outputPricePendingRef.current && outputPriceTimerRef.current === null) {
      setOutputPriceText(serverPrice === null ? "" : String(serverPrice));
      if (serverPrice === null) setOutputPriceError(null);
    }
  }, [general?.translationOutputPricePerMillion]);

  useEffect(
    () => () => {
      if (timerRef.current !== null) {
        clearTimeout(timerRef.current);
        timerRef.current = null;
      }
      if (inputPriceTimerRef.current !== null) {
        clearTimeout(inputPriceTimerRef.current);
        inputPriceTimerRef.current = null;
      }
      if (outputPriceTimerRef.current !== null) {
        clearTimeout(outputPriceTimerRef.current);
        outputPriceTimerRef.current = null;
      }
    },
    [],
  );

  const handlePriceChange = (
    field: "input" | "output",
    raw: string,
  ) => {
    const parsed = parsePriceInput(raw);
    if (field === "input") {
      setInputPriceText(raw);
      if (inputPriceTimerRef.current !== null) {
        clearTimeout(inputPriceTimerRef.current);
        inputPriceTimerRef.current = null;
      }
      if (parsed.error) {
        setInputPriceError(parsed.error);
        return;
      }
      setInputPriceError(null);
      inputPriceTimerRef.current = setTimeout(() => {
        inputPriceTimerRef.current = null;
        inputPricePendingRef.current = true;
        void updateGeneral(backend, {
          translationInputPricePerMillion: parsed.value,
        }).finally(() => {
          inputPricePendingRef.current = false;
        });
      }, GENERAL_TEXT_DEBOUNCE_MS);
    } else {
      setOutputPriceText(raw);
      if (outputPriceTimerRef.current !== null) {
        clearTimeout(outputPriceTimerRef.current);
        outputPriceTimerRef.current = null;
      }
      if (parsed.error) {
        setOutputPriceError(parsed.error);
        return;
      }
      setOutputPriceError(null);
      outputPriceTimerRef.current = setTimeout(() => {
        outputPriceTimerRef.current = null;
        outputPricePendingRef.current = true;
        void updateGeneral(backend, {
          translationOutputPricePerMillion: parsed.value,
        }).finally(() => {
          outputPricePendingRef.current = false;
        });
      }, GENERAL_TEXT_DEBOUNCE_MS);
    }
  };

  const commitCustom = (value: string) => {
    pendingRef.current = true;
    void updateGeneral(backend, { customInstructions: value }).finally(() => {
      pendingRef.current = false;
    });
  };

  const handleCustomChange = (value: string) => {
    setCustomText(value);
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    const validation = validateCustomInstructions(value);
    if (validation) {
      setLocalError(validation);
      return;
    }
    setLocalError(null);
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      commitCustom(value);
    }, GENERAL_TEXT_DEBOUNCE_MS);
  };

  const handleResetCustom = () => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    setCustomText("");
    setLocalError(null);
    commitCustom("");
  };

  const backendFieldError =
    feedback.saveState === "error" &&
    feedback.saveError?.field === "customInstructions"
      ? feedback.saveError.message
      : null;
  const fieldError = localError ?? backendFieldError;

  return (
    <div className="general-section">
      <section aria-labelledby="general-heading">
        <h2 id="general-heading">通用</h2>
        <p className="section-intro">
          设置翻译目标语言、AI 解释语言与自定义解释指令。一般控件即改即存，修改语言只影响后续请求，不会清除已有译文。
        </p>

        {status === "idle" || status === "loading" ? (
          <p role="status">正在加载通用设置…</p>
        ) : null}

        {status === "error" && error ? (
          <div className="library-error" role="alert">
            <p>无法加载通用设置：{error.message}</p>
            <p className="error-kind">
              错误类型：<span>{error.kind}</span>
            </p>
            <button type="button" onClick={() => void loadGeneral(backend)}>
              重试
            </button>
          </div>
        ) : null}

        {general ? (
          <div className="general-form">
            <div className="form-field">
              <label htmlFor="general-target-language">全局目标语言</label>
              <select
                id="general-target-language"
                value={general.targetLanguage}
                onChange={(event) =>
                  void updateGeneral(backend, {
                    targetLanguage: event.target.value,
                  })
                }
              >
                {languageOptions(general.targetLanguage).map((option) => (
                  <option key={option.code} value={option.code}>
                    {option.label}
                  </option>
                ))}
              </select>
              <p className="field-hint">
                源语言：自动检测（默认英文 → 简体中文）。单篇 Paper
                可在论文信息/元数据编辑中覆盖目标语言，默认跟随全局。
              </p>
            </div>

            <div className="form-field">
              <label htmlFor="general-explanation-language">解释语言</label>
              <select
                id="general-explanation-language"
                value={general.explanationLanguage}
                onChange={(event) =>
                  void updateGeneral(backend, {
                    explanationLanguage: event.target.value,
                  })
                }
              >
                {languageOptions(general.explanationLanguage).map((option) => (
                  <option key={option.code} value={option.code}>
                    {option.label}
                  </option>
                ))}
              </select>
              <p className="field-hint">
                AI 解释默认使用简体中文（{languageLabel("zh-CN")}），与翻译目标语言独立配置。
              </p>
            </div>

            <div className="form-field">
              <label className="checkbox-row" htmlFor="general-auto-translate">
                <input
                  id="general-auto-translate"
                  type="checkbox"
                  checked={general.autoTranslateCurrentPage}
                  onChange={(event) =>
                    void updateGeneral(backend, {
                      autoTranslateCurrentPage: event.target.checked,
                    })
                  }
                />
                打开论文时自动翻译当前页
              </label>
              <p className="field-hint">
                默认关闭。开启后仅在打开 Paper
                时显式触发当前可见页翻译；切换原文/双语/译文仍只改变呈现。
              </p>
            </div>

            <div className="form-field">
              <label htmlFor="general-input-price">
                翻译输入价格（USD / 百万 token，可选）
              </label>
              <input
                id="general-input-price"
                type="text"
                inputMode="decimal"
                value={inputPriceText}
                onChange={(event) =>
                  handlePriceChange("input", event.target.value)
                }
                aria-invalid={inputPriceError ? true : undefined}
              />
              {inputPriceError ? (
                <p className="inline-error" role="alert">
                  {inputPriceError}
                </p>
              ) : null}
            </div>

            <div className="form-field">
              <label htmlFor="general-output-price">
                翻译输出价格（USD / 百万 token，可选）
              </label>
              <input
                id="general-output-price"
                type="text"
                inputMode="decimal"
                value={outputPriceText}
                onChange={(event) =>
                  handlePriceChange("output", event.target.value)
                }
                aria-invalid={outputPriceError ? true : undefined}
              />
              {outputPriceError ? (
                <p className="inline-error" role="alert">
                  {outputPriceError}
                </p>
              ) : null}
              <p className="field-hint">
                可选：同时填写输入与输出价格后，`翻译整篇` 确认对话框会显示费用估算；留空不显示。
              </p>
            </div>

            <div className="form-field">
              <label htmlFor="general-custom-instructions">
                自定义解释指令
              </label>
              <textarea
                id="general-custom-instructions"
                value={customText}
                rows={6}
                onChange={(event) => handleCustomChange(event.target.value)}
                aria-describedby="general-custom-hint"
                aria-invalid={fieldError ? true : undefined}
              />
              <p id="general-custom-hint" className="field-hint">
                可选：自定义指令会追加在固定基础 prompt
                之后（基础安全与 grounding 规则不可覆盖）；留空即恢复默认。当前基础
                prompt 版本：<code>{general.basePromptVersion}</code>
              </p>
              <div className="provider-actions">
                <button type="button" onClick={handleResetCustom}>
                  恢复默认
                </button>
              </div>
              {localError ? (
                <p className="inline-error" role="alert">
                  {localError}
                </p>
              ) : null}
            </div>
          </div>
        ) : null}

        <div className="card-feedback" aria-live="polite">
          {feedback.saveState === "saving" ? <p>正在保存…</p> : null}
          {feedback.saveState === "saved" ? (
            <p className="success-text" role="status">
              {feedback.saveMessage ?? "已保存"}
            </p>
          ) : null}
          {feedback.saveState === "error" && feedback.saveError ? (
            <p className="inline-error" role="alert">
              保存失败：{feedback.saveError.message}
              <span className="error-kind-inline">
                （{feedback.saveError.kind}）
              </span>
            </p>
          ) : null}
        </div>
      </section>
    </div>
  );
}
