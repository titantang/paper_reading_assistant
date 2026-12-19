#!/usr/bin/env node
// Verifies the packaged release `.app` produced by `pnpm tauri build --bundles app`
// (ticket 18 / AC-READ-01, AC-ARCH-02, AC-DAT-10):
//   - Info.plist identity/version matches tauri.conf.json;
//   - executable is a Mach-O binary and has no dev-only mock/fault-injection markers;
//   - strict CSP and every allowlisted command/permission are embedded;
//   - PDF.js legacy worker chunk plus self-hosted cmaps/standard_fonts/wasm assets
//     from dist/ are embedded in the binary (Tauri's asset map contains each path).

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { basename, dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const defaultApp = join(
  root,
  "src-tauri/target/release/bundle/macos/Paper Reading Assistant.app",
);

function fail(message) {
  console.error(`✗ ${message}`);
  process.exitCode = 1;
}

function ok(message) {
  console.log(`✓ ${message}`);
}

function readJson(path) {
  return JSON.parse(readFileSync(path, "utf8"));
}

function walkFiles(dir, out = []) {
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) {
      walkFiles(full, out);
    } else {
      out.push(full);
    }
  }
  return out;
}

function kebab(command) {
  return command.replaceAll("_", "-");
}

const appPath = resolve(process.argv[2] ?? defaultApp);
const distPath = join(root, "dist");

if (!existsSync(appPath) || !statSync(appPath).isDirectory()) {
  console.error(`Release app bundle not found: ${appPath}`);
  console.error("Run `pnpm tauri build --bundles app` first.");
  process.exit(1);
}

const config = readJson(join(root, "src-tauri/tauri.conf.json"));
const pkg = readJson(join(root, "package.json"));
const capability = readJson(join(root, "src-tauri/capabilities/default.json"));
const infoPlistPath = join(appPath, "Contents/Info.plist");
const executableName = infoPlistPath && existsSync(infoPlistPath)
  ? JSON.parse(
      execFileSync("plutil", ["-convert", "json", "-o", "-", infoPlistPath], {
        encoding: "utf8",
      }),
    ).CFBundleExecutable
  : "paper-reading-assistant";
const executablePath = join(appPath, "Contents/MacOS", executableName);

// 1. Bundle identity and structure.
const plist = JSON.parse(
  execFileSync("plutil", ["-convert", "json", "-o", "-", infoPlistPath], {
    encoding: "utf8",
  }),
);
if (plist.CFBundleIdentifier !== config.identifier) {
  fail(
    `Info.plist CFBundleIdentifier ${plist.CFBundleIdentifier} != ${config.identifier}`,
  );
} else {
  ok(`bundle identifier ${plist.CFBundleIdentifier}`);
}
if (plist.CFBundleShortVersionString !== config.version) {
  fail(
    `Info.plist version ${plist.CFBundleShortVersionString} != ${config.version}`,
  );
} else {
  ok(`bundle version ${plist.CFBundleShortVersionString}`);
}
if (!existsSync(executablePath)) {
  console.error(`Executable not found: ${executablePath}`);
  process.exit(1);
}
const fileType = execFileSync("file", [executablePath], { encoding: "utf8" });
if (!/Mach-O/.test(fileType)) {
  fail(`executable is not Mach-O: ${fileType.trim()}`);
} else {
  ok(`Mach-O executable ${basename(executablePath)}`);
}

// 2. Dev-only mock and fault injection are compiled out of the release binary
// and absent from the whole bundle.
const binary = readFileSync(executablePath);
const binaryText = binary.toString("latin1");
const forbiddenMarkers = [
  "PRPA_FAULT_INJECTION_DEV_ONLY_MARKER",
  "PRPA_MOCK_PROVIDER_DEV_ONLY_MARKER",
  "injected fault:",
  "Deterministic Mock",
];
let markerFailures = 0;
for (const marker of forbiddenMarkers) {
  if (binaryText.includes(marker)) {
    fail(`release binary contains dev-only marker/copy: ${marker}`);
    markerFailures += 1;
  }
}
for (const file of walkFiles(appPath)) {
  if (file === executablePath) continue;
  const bytes = readFileSync(file).toString("latin1");
  for (const marker of forbiddenMarkers) {
    if (bytes.includes(marker)) {
      fail(`${relative(appPath, file)} contains dev-only marker: ${marker}`);
      markerFailures += 1;
    }
  }
}
if (markerFailures === 0) {
  ok("dev mock/fault-injection markers absent from release bundle");
}

// 3. Strict CSP and explicit custom command allowlist in the release binary.
const csp = config.app?.security?.csp ?? "";
for (const expected of [
  "default-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "worker-src 'self' blob:",
  "connect-src 'self' ipc: http://ipc.localhost",
]) {
  if (!csp.includes(expected)) {
    fail(`tauri.conf.json CSP missing: ${expected}`);
  }
}
if (!binaryText.includes(csp)) {
  fail("release binary does not embed the configured CSP");
} else {
  ok("strict CSP embedded in release binary");
}
if (csp.includes("unsafe-eval") && !csp.includes("'wasm-unsafe-eval'")) {
  fail("CSP must not enable general unsafe-eval");
}
for (const forbiddenCsp of ["asset:", "asset.localhost", "*"]) {
  if (csp.includes(forbiddenCsp)) {
    fail(`CSP must not contain ${forbiddenCsp}`);
  }
}

const buildRs = readFileSync(join(root, "src-tauri/build.rs"), "utf8");
const commandsBlock =
  buildRs.match(/AppManifest::new\(\)\.commands\(&\[([\s\S]*?)\]\)/)?.[1] ?? "";
if (!commandsBlock) {
  fail("could not locate AppManifest::commands allowlist in build.rs");
}
const allowlistedCommands = [
  ...new Set(
    [...commandsBlock.matchAll(/"([a-z][a-z0-9_]*)"/g)].map((match) => match[1]),
  ),
];
const declaredPermissions = new Set(capability.permissions);
const forbiddenPermissions = [
  "fs:",
  "http:",
  "sql:",
  "store:",
  "stronghold:",
  "updater:",
  "opener:",
  "shell:",
  "process:",
  "asset:",
];
let commandFailures = 0;
for (const permission of declaredPermissions) {
  if (permission === "*" || forbiddenPermissions.some((bad) => permission.includes(bad))) {
    fail(`capability grants forbidden permission: ${permission}`);
    commandFailures += 1;
  }
}
for (const command of allowlistedCommands) {
  const allowPermission = `allow-${kebab(command)}`;
  const permissionFile = join(
    root,
    "src-tauri/permissions/autogenerated",
    `${command}.toml`,
  );
  if (!existsSync(permissionFile)) {
    fail(`missing generated permission for ${command}: ${permissionFile}`);
    commandFailures += 1;
    continue;
  }
  const permissionToml = readFileSync(permissionFile, "utf8");
  if (!permissionToml.includes(`identifier = "${allowPermission}"`)) {
    fail(`permission file for ${command} lacks ${allowPermission}`);
    commandFailures += 1;
  }
  if (!declaredPermissions.has(allowPermission)) {
    fail(`capability does not include ${allowPermission}`);
    commandFailures += 1;
  }
  if (!binaryText.includes(`"${command}"`.slice(1, -1)) && !binaryText.includes(command)) {
    fail(`release binary does not embed custom command name: ${command}`);
    commandFailures += 1;
  }
  if (!binaryText.includes(allowPermission)) {
    fail(`release binary does not embed permission: ${allowPermission}`);
    commandFailures += 1;
  }
}
if (commandFailures === 0) {
  ok(
    `${allowlistedCommands.length} allowlisted commands present with matching generated permissions`,
  );
}
if (declaredPermissions.size !== allowlistedCommands.length + 3) {
  // core:default + dialog:allow-open + dialog:allow-save + one allow-* per command.
  fail(
    `capability has ${declaredPermissions.size} permissions, expected ${allowlistedCommands.length + 3}`,
  );
} else {
  ok("capability surface is core + dialog open/save + explicit commands");
}

// 4. Built frontend and self-hosted PDF.js assets are embedded in the binary.
if (!existsSync(distPath)) {
  fail("dist/ not found; run `pnpm build` before verification");
} else {
  const distFiles = walkFiles(distPath).map((file) =>
    relative(distPath, file).split("\\").join("/"),
  );
  const missingFromBinary = distFiles.filter(
    (file) => !binaryText.includes(`/${file}`) && !binaryText.includes(file),
  );
  if (missingFromBinary.length > 0) {
    fail(
      `release binary is missing ${missingFromBinary.length} frontend asset(s): ${missingFromBinary
        .slice(0, 5)
        .join(", ")}`,
    );
  } else {
    ok(`${distFiles.length} built frontend/static assets embedded in release binary`);
  }

  const pdfjsRoot = join(distPath, "pdfjs");
  const pdfjsFiles = existsSync(pdfjsRoot)
    ? walkFiles(pdfjsRoot).map((file) =>
        relative(pdfjsRoot, file).split("\\").join("/"),
      )
    : [];
  const countBy = (pattern) => pdfjsFiles.filter((file) => pattern.test(file)).length;
  const cmaps = countBy(/^cmaps\/.+\.bcmap$/);
  const fonts = countBy(/^standard_fonts\/.+\.(pfb|ttf|otf)$/);
  const wasm = countBy(/^wasm\/.+\.wasm$/);
  if (cmaps < 100 || fonts < 10 || wasm < 2) {
    fail(
      `self-hosted PDF.js assets incomplete (cmaps=${cmaps}, fonts=${fonts}, wasm=${wasm})`,
    );
  } else {
    ok(`PDF.js assets present: ${cmaps} cmaps, ${fonts} fonts, ${wasm} wasm`);
  }
  if (!existsSync(join(pdfjsRoot, "LICENSE"))) {
    fail("PDF.js Apache LICENSE missing from dist/pdfjs");
  } else if (!binaryText.includes("/pdfjs/LICENSE")) {
    fail("PDF.js LICENSE not embedded in release binary");
  } else {
    ok("PDF.js LICENSE/attribution embedded");
  }
  if (pdfjsFiles.some((file) => !binaryText.includes(`/pdfjs/${file}`))) {
    fail("one or more self-hosted PDF.js assets are absent from the release binary");
  } else {
    ok(`all ${pdfjsFiles.length} PDF.js static asset paths embedded`);
  }

  const workerChunks = distFiles.filter((file) =>
    /^assets\/pdf\.worker\.min-.+\.js$/.test(file),
  );
  const wrapper = workerChunks.find((file) => {
    const content = readFileSync(join(distPath, file), "utf8");
    return content.includes("new Worker(") && content.includes("pdf.worker.min-");
  });
  const bigWorker = workerChunks.find(
    (file) => statSync(join(distPath, file)).size > 500_000,
  );
  if (!wrapper || !bigWorker) {
    fail(
      `classic PDF.js worker wrapper/implementation missing (chunks=${workerChunks.join(", ")})`,
    );
  } else {
    const wrapperContent = readFileSync(join(distPath, wrapper), "utf8");
    if (/\bimport\s|export\s*\{/.test(wrapperContent.replace(/export\{[^}]*as default\};?/, ""))) {
      fail("worker wrapper appears to use module-worker syntax");
    }
    if (!wrapperContent.includes(bigWorker.split("/").pop())) {
      fail("worker wrapper does not reference the bundled worker implementation");
    }
    if (!binaryText.includes(`/${bigWorker}`)) {
      fail("PDF.js worker implementation is not embedded in release binary");
    }
    ok(`classic IIFE PDF.js worker embedded (${wrapper} -> ${basename(bigWorker)})`);
  }

  const indexHtml = readFileSync(join(distPath, "index.html"), "utf8");
  for (const match of indexHtml.matchAll(/(?:src|href)="\/([^"]+)"/g)) {
    if (!existsSync(join(distPath, match[1]))) {
      fail(`index.html references missing asset: ${match[1]}`);
    }
  }
  ok("index.html references built local assets");
}

if (process.exitCode) {
  console.error("Release bundle verification FAILED");
} else {
  console.log(
    `Release bundle verified: ${appPath} (version ${pkg.version}, identifier ${config.identifier})`,
  );
}
