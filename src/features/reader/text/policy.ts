import type { TextBlockKind } from "./types";

export interface TranslationPolicy {
  translatable: boolean;
  skipReason: string | null;
}

/** Kinds that are always sent to translation (target-language skip is separate). */
export const TRANSLATABLE_KINDS = [
  "title",
  "abstract",
  "body",
  "section_heading",
  "caption",
  "footnote",
] as const satisfies readonly TextBlockKind[];

/** Hard-skip kinds: never sent to a Provider (AC-TRN-12 / ticket 04). */
export const HARD_SKIP_KINDS = [
  "formula",
  "figure_table_internal",
  "code",
  "reference_entry",
  "header",
  "footer",
  "numeric_citation",
] as const satisfies readonly TextBlockKind[];

const SKIP_REASONS: Record<(typeof HARD_SKIP_KINDS)[number], string> = {
  formula: "公式不翻译",
  figure_table_internal: "图/表内部内容不翻译",
  code: "代码不翻译",
  reference_entry: "参考文献条目不翻译",
  header: "页眉不翻译",
  footer: "页脚不翻译",
  numeric_citation: "纯数字或引用标记不翻译",
};

/**
 * Deterministic per-kind translation policy. Translation pipeline code must
 * consult this rather than hard-coding its own kind lists.
 */
export function translationPolicyForKind(kind: TextBlockKind): TranslationPolicy {
  if (kind in SKIP_REASONS) {
    return {
      translatable: false,
      skipReason: SKIP_REASONS[kind as (typeof HARD_SKIP_KINDS)[number]],
    };
  }
  return { translatable: true, skipReason: null };
}

export function isHardSkipKind(kind: TextBlockKind): boolean {
  return !translationPolicyForKind(kind).translatable;
}
