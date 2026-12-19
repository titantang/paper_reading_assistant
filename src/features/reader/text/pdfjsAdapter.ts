import type { NormalizedRect, PositionedFragment } from "./types";

/** Minimal structural shape of PDF.js `getTextContent()` output. */
export interface PdfJsTextItem {
  str: string;
  dir?: string;
  width: number;
  height: number;
  transform: number[];
  fontName?: string;
  hasEOL?: boolean;
}

export interface PdfJsMarkedContentItem {
  type: string;
  id?: string;
  tag?: string;
}

export type PdfJsTextContentItem = PdfJsTextItem | PdfJsMarkedContentItem;

export interface PdfJsStyle {
  fontFamily?: string;
  ascent?: number;
  descent?: number;
  vertical?: boolean;
}

export interface PdfJsTextContent {
  items: PdfJsTextContentItem[];
  styles?: Record<string, PdfJsStyle>;
  lang?: string | null;
}

export interface PdfJsStructContent {
  type?: string;
  id?: string;
}

export interface PdfJsStructNode {
  role?: string;
  id?: string;
  children?: Array<PdfJsStructNode | PdfJsStructContent>;
}

function isMarkedContent(
  item: PdfJsTextContentItem,
): item is PdfJsMarkedContentItem {
  return typeof (item as PdfJsMarkedContentItem).type === "string";
}

function isStructNode(
  node: PdfJsStructNode | PdfJsStructContent,
): node is PdfJsStructNode {
  return Array.isArray((node as PdfJsStructNode).children) || typeof (node as PdfJsStructNode).role === "string";
}

/**
 * Map tagged-PDF content ids to their enclosing structure role. The resulting
 * roles are only hints for the geometry classifier; a missing/absent structure
 * tree never changes determinism.
 */
export function buildStructRoleMap(
  structTree: PdfJsStructNode | null | undefined,
): Record<string, string> {
  const map: Record<string, string> = {};
  if (!structTree) {
    return map;
  }
  const visit = (node: PdfJsStructNode | PdfJsStructContent, inheritedRole: string | null) => {
    if (isStructNode(node)) {
      const role = node.role ?? inheritedRole;
      if (node.id && role) {
        map[node.id] = role;
      }
      for (const child of node.children ?? []) {
        visit(child, role);
      }
      return;
    }
    if (node.id && inheritedRole) {
      map[node.id] = inheritedRole;
    }
  };
  visit(structTree, structTree.role ?? null);
  return map;
}

const BOLD_NAME_RE = /bold|black|heavy|semibold|demi/i;
const ITALIC_NAME_RE = /italic|oblique/i;
const MONO_NAME_RE = /mono|courier|consolas|menlo/i;

function clamp01(value: number): number {
  return Math.min(1, Math.max(0, value));
}

/** Convert PDF.js positioned text items into normalized page fragments. */
export function fragmentsFromPdfTextContent(
  content: PdfJsTextContent,
  viewBox: number[],
  structTree?: PdfJsStructNode | null,
): PositionedFragment[] {
  const vx0 = Number.isFinite(viewBox?.[0]) ? viewBox[0] : 0;
  const vy0 = Number.isFinite(viewBox?.[1]) ? viewBox[1] : 0;
  const vx1 = Number.isFinite(viewBox?.[2]) ? viewBox[2] : vx0 + 612;
  const vy1 = Number.isFinite(viewBox?.[3]) ? viewBox[3] : vy0 + 792;
  const pageWidth = Math.max(vx1 - vx0, 0.001);
  const pageHeight = Math.max(vy1 - vy0, 0.001);
  const roleMap = buildStructRoleMap(structTree);
  const roleStack: Array<string | null> = [];
  const fragments: PositionedFragment[] = [];
  const styles = content.styles ?? {};

  content.items.forEach((item, itemIndex) => {
    if (isMarkedContent(item)) {
      if (item.type === "endMarkedContent") {
        roleStack.pop();
        return;
      }
      if (item.type.startsWith("beginMarkedContent")) {
        const role =
          (item.id ? roleMap[item.id] : undefined) ??
          (item.tag && roleMap[item.tag]) ??
          null;
        roleStack.push(role);
      }
      return;
    }

    if (typeof item.str !== "string" || item.str.trim().length === 0) {
      return;
    }
    const transform = item.transform;
    if (!Array.isArray(transform) || transform.length < 6) {
      return;
    }
    const [a, b, c, d, e, f] = transform.map(Number);
    if (
      ![a, b, c, d, e, f].every((value) => Number.isFinite(value))
    ) {
      return;
    }
    const advanceLength = Math.hypot(a, b) || 1;
    const directionX = a / advanceLength;
    const directionY = b / advanceLength;
    const upLength = Math.hypot(c, d) || 1;
    const upX = c / upLength;
    const upY = d / upLength;
    const emHeight =
      Number.isFinite(item.height) && item.height > 0
        ? item.height
        : Math.max(upLength, 0.001);
    const advanceWidth =
      Number.isFinite(item.width) && item.width >= 0 ? item.width : 0;
    const ascent = 0.78 * emHeight;
    const descent = 0.22 * emHeight;

    const corners: Array<[number, number]> = [];
    for (const along of [0, advanceWidth]) {
      for (const up of [-descent, ascent]) {
        corners.push([
          e + directionX * along + upX * up,
          f + directionY * along + upY * up,
        ]);
      }
    }
    const xs = corners.map(([x]) => x);
    const ys = corners.map(([, y]) => y);
    const bbox: NormalizedRect = [
      clamp01((Math.min(...xs) - vx0) / pageWidth),
      clamp01((Math.min(...ys) - vy0) / pageHeight),
      clamp01((Math.max(...xs) - vx0) / pageWidth),
      clamp01((Math.max(...ys) - vy0) / pageHeight),
    ];
    if (bbox[2] <= bbox[0] && bbox[3] <= bbox[1]) {
      return;
    }

    const style = item.fontName ? styles[item.fontName] : undefined;
    const fontFamily = style?.fontFamily ?? "";
    const name = `${item.fontName ?? ""} ${fontFamily}`;
    let structHint: string | null = null;
    for (let index = roleStack.length - 1; index >= 0; index -= 1) {
      if (roleStack[index]) {
        structHint = roleStack[index];
        break;
      }
    }

    fragments.push({
      text: item.str,
      bbox,
      fontSize: Math.max(emHeight / pageHeight, 0.0001),
      bold: BOLD_NAME_RE.test(name),
      italic: ITALIC_NAME_RE.test(name),
      monospace: fontFamily === "monospace" || MONO_NAME_RE.test(name),
      fontFamily: fontFamily || undefined,
      itemIndex,
      hasEOL: Boolean(item.hasEOL),
      rotation: Math.atan2(b, a),
      structHint,
    });
  });

  return fragments;
}
