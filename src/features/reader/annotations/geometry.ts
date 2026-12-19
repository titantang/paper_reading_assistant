import type { NormalizedRect } from "../types";

export interface CssRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

export type PageRotation = 0 | 90 | 180 | 270;

function normalizeRotation(rotation: number): PageRotation {
  const value = ((Math.round(rotation / 90) * 90) % 360 + 360) % 360;
  return (value === 90 || value === 180 || value === 270 ? value : 0) as PageRotation;
}

/**
 * Project a normalized PDF-space rect (`[x0, y0, x1, y1]`, 0..1, origin
 * bottom-left, unrotated) into CSS pixels for the current rendered page size
 * and display rotation. Zoom, window resize, and rotation are pure functions
 * of this input; screen coordinates are never persisted.
 */
export function projectNormalizedRect(
  rect: NormalizedRect,
  pageWidth: number,
  pageHeight: number,
  rotation: number = 0,
): CssRect {
  const [x0, y0, x1, y1] = rect;
  const normalized = normalizeRotation(rotation);
  switch (normalized) {
    case 90:
      return {
        left: y0 * pageWidth,
        top: x0 * pageHeight,
        width: Math.max(0, (y1 - y0) * pageWidth),
        height: Math.max(0, (x1 - x0) * pageHeight),
      };
    case 180:
      return {
        left: (1 - x1) * pageWidth,
        top: y0 * pageHeight,
        width: Math.max(0, (x1 - x0) * pageWidth),
        height: Math.max(0, (y1 - y0) * pageHeight),
      };
    case 270:
      return {
        left: (1 - y1) * pageWidth,
        top: (1 - x1) * pageHeight,
        width: Math.max(0, (y1 - y0) * pageWidth),
        height: Math.max(0, (x1 - x0) * pageHeight),
      };
    case 0:
    default:
      return {
        left: x0 * pageWidth,
        top: (1 - y1) * pageHeight,
        width: Math.max(0, (x1 - x0) * pageWidth),
        height: Math.max(0, (y1 - y0) * pageHeight),
      };
  }
}
