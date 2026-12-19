import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const root = resolve(__dirname, "..");

describe("build baseline", () => {
  it("pins Node 26 LTS and pnpm in project metadata", () => {
    const nvmrc = readFileSync(resolve(root, ".nvmrc"), "utf8").trim();
    expect(nvmrc).toMatch(/^26\.\d+\.\d+$/);

    const pkg = JSON.parse(readFileSync(resolve(root, "package.json"), "utf8")) as {
      packageManager: string;
      engines: { node: string; pnpm: string };
      license: string;
    };
    expect(pkg.packageManager).toMatch(/^pnpm@\d+\.\d+\.\d+$/);
    expect(pkg.engines.node).toContain("26");
    expect(pkg.engines.node).not.toContain("25");
    expect(pkg.engines.pnpm).toMatch(/\d+/);
    expect(pkg.license).toBe("MIT OR Apache-2.0");
  });

  it("ships dual license files and matching Rust SPDX metadata", () => {
    expect(readFileSync(resolve(root, "LICENSE-MIT"), "utf8")).toContain("MIT License");
    expect(readFileSync(resolve(root, "LICENSE-APACHE"), "utf8")).toContain(
      "Apache License",
    );
    const cargo = readFileSync(resolve(root, "src-tauri/Cargo.toml"), "utf8");
    expect(cargo).toContain('license = "MIT OR Apache-2.0"');
    const toolchain = readFileSync(resolve(root, "rust-toolchain.toml"), "utf8");
    expect(toolchain).toContain('channel = "1.100.1"');
  });
});
