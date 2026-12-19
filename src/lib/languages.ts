export interface LanguageOption {
  code: string;
  label: string;
}

export const DEFAULT_TARGET_LANGUAGE = "zh-CN";
export const DEFAULT_EXPLANATION_LANGUAGE = "zh-CN";

/** Curated language choices shown in General settings and Paper overrides. */
export const SUPPORTED_LANGUAGES: LanguageOption[] = [
  { code: "zh-CN", label: "简体中文" },
  { code: "en", label: "English" },
  { code: "zh-TW", label: "繁體中文" },
  { code: "ja", label: "日本語" },
  { code: "ko", label: "한국어" },
  { code: "fr", label: "Français" },
  { code: "de", label: "Deutsch" },
  { code: "es", label: "Español" },
];

export function languageLabel(code: string): string {
  return SUPPORTED_LANGUAGES.find((option) => option.code === code)?.label ?? code;
}
