import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const root = resolve(__dirname, "..");

function relativeLuminance(hex: string): number {
  const value = hex.replace("#", "");
  const channels = [0, 2, 4].map((offset) => {
    const channel = parseInt(value.slice(offset, offset + 2), 16) / 255;
    return channel <= 0.03928
      ? channel / 12.92
      : ((channel + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2];
}

function contrast(foreground: string, background: string): number {
  const a = relativeLuminance(foreground);
  const b = relativeLuminance(background);
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

describe("accessibility baseline CSS", () => {
  const css = readFileSync(resolve(root, "app.css"), "utf8");

  it("defines visible keyboard focus styles and honors reduced motion", () => {
    expect(css).toMatch(/button:focus-visible[\s\S]*outline:\s*3px solid #2563eb/);
    expect(css).toContain("@media (prefers-reduced-motion: reduce)");
    expect(css).toContain("transition-duration: 0.01ms !important");
    expect(css).toContain("animation-duration: 0.01ms !important");
  });

  it("keeps primary text, muted hints, and interactive borders above contrast floors", () => {
    const cases: Array<[string, string, string, number]> = [
      ["body text", "#0f172a", "#f8fafc", 4.5],
      ["primary button text", "#ffffff", "#2563eb", 4.5],
      ["muted hint on card", "#64748b", "#ffffff", 4.5],
      ["skipped overlay text", "#57534e", "#f7f5f1", 4.5],
      ["interactive border", "#64748b", "#ffffff", 3],
      ["focus outline", "#2563eb", "#ffffff", 3],
    ];
    for (const [label, foreground, background, floor] of cases) {
      expect(
        contrast(foreground, background),
        `${label} contrast`,
      ).toBeGreaterThanOrEqual(floor);
    }
    expect(css).not.toContain("#94a3b8");
    expect(css).not.toContain("#78716c");
  });
});
