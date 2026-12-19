#!/usr/bin/env node
// Verifies dependency licenses against the project's permissive-license policy.
// - Direct dependencies must use the strict allowlist.
// - Transitive dependencies may additionally use documented weak-copyleft /
//   permissive exceptions required by Tauri 2 and Vite 8.
// - Copyleft licenses such as GPL/AGPL/LGPL/SSPL/BSL are rejected unless an
//   SPDX OR expression offers an allowed alternative.

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");

const STRICT_ALLOWED = new Set(
  [
    "MIT",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "0BSD",
    "Zlib",
    "Unlicense",
    "CC0-1.0",
    "MIT-0",
    "Unicode-3.0",
  ].map((id) => id.toLowerCase()),
);
const ALLOWED_EXCEPTIONS = new Set(["llvm-exception"]);
const TRANSITIVE_EXCEPTIONS = new Map([
  [
    "mpl-2.0",
    "MPL-2.0 (file-level copyleft; transitive dependency of Tauri's tauri-utils->dom_query and Vite's lightningcss)",
  ],
  [
    "blueoak-1.0.0",
    "BlueOak-1.0.0 (permissive; transitive dependency of jsdom's lru-cache)",
  ],
  [
    "cdla-permissive-2.0",
    "CDLA-Permissive-2.0 (permissive data license; transitive dependency of rustls-platform-verifier's bundled root certificates)",
  ],
]);

function tokenize(expression) {
  const tokens = [];
  const re = /\s*(\(|\)|\/|\+|[A-Za-z0-9.:-]+)/gy;
  let match;
  let index = 0;
  while (index < expression.length) {
    re.lastIndex = index;
    match = re.exec(expression);
    if (!match) {
      throw new Error(`cannot tokenize license expression: ${expression}`);
    }
    tokens.push(match[1]);
    index = re.lastIndex;
  }
  return tokens;
}

function parseExpression(expression) {
  // Slash is a legacy alias for OR in SPDX-like Cargo/npm metadata.
  const tokens = tokenize(expression).map((token) => {
    const upper = token.toUpperCase();
    if (upper === "OR" || upper === "AND" || upper === "WITH" || token === "/") {
      return token === "/" ? "OR" : upper;
    }
    return token;
  });
  let position = 0;

  function peek() {
    return tokens[position];
  }
  function consume() {
    return tokens[position++];
  }
  function parseOr() {
    let node = parseAnd();
    while (peek() === "OR") {
      consume();
      node = { type: "or", left: node, right: parseAnd() };
    }
    return node;
  }
  function parseAnd() {
    let node = parsePrimary();
    while (peek() === "AND") {
      consume();
      node = { type: "and", left: node, right: parsePrimary() };
    }
    return node;
  }
  function parsePrimary() {
    const token = consume();
    if (!token) {
      throw new Error(`unexpected end of license expression: ${expression}`);
    }
    if (token === "(") {
      const node = parseOr();
      if (consume() !== ")") {
        throw new Error(`missing ')' in license expression: ${expression}`);
      }
      return node;
    }
    let id = token.toLowerCase().replace(/\+$/, "");
    if (peek() === "WITH") {
      consume();
      const exception = consume();
      if (!exception) {
        throw new Error(`missing exception in license expression: ${expression}`);
      }
      return { type: "with", id, exception: exception.toLowerCase() };
    }
    return { type: "license", id };
  }

  const tree = parseOr();
  if (position !== tokens.length) {
    throw new Error(`trailing tokens in license expression: ${expression}`);
  }
  return tree;
}

function isAllowedNode(node, allowedSet) {
  switch (node.type) {
    case "license":
      return allowedSet.has(node.id);
    case "with":
      return allowedSet.has(node.id) && ALLOWED_EXCEPTIONS.has(node.exception);
    case "or":
      return isAllowedNode(node.left, allowedSet) || isAllowedNode(node.right, allowedSet);
    case "and":
      return isAllowedNode(node.left, allowedSet) && isAllowedNode(node.right, allowedSet);
    default:
      return false;
  }
}

function evaluate(expression, { transitive }) {
  if (!expression || typeof expression !== "string") {
    return false;
  }
  let allowedSet = new Set(STRICT_ALLOWED);
  if (transitive) {
    allowedSet = new Set([...allowedSet, ...TRANSITIVE_EXCEPTIONS.keys()]);
  }
  try {
    return isAllowedNode(parseExpression(expression), allowedSet);
  } catch {
    return false;
  }
}

function cargoBinary() {
  if (process.env.CARGO) return process.env.CARGO;
  const rustupCargo = resolve(homedir(), ".cargo/bin/cargo");
  if (existsSync(rustupCargo)) return rustupCargo;
  return "cargo";
}

function checkRust() {
  const manifest = resolve(root, "src-tauri/Cargo.toml");
  const metadata = JSON.parse(
    execFileSync(
      cargoBinary(),
      ["metadata", "--format-version", "1", "--locked", "--manifest-path", manifest],
      { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], maxBuffer: 64 * 1024 * 1024 },
    ),
  );
  const packagesById = new Map(metadata.packages.map((pkg) => [pkg.id, pkg]));
  const rootPackage = metadata.packages.find((pkg) => pkg.id === metadata.resolve.root);
  const directIds = new Set();
  for (const node of metadata.resolve.nodes) {
    if (node.id === metadata.resolve.root) {
      for (const dep of node.deps ?? []) directIds.add(dep.pkg);
      for (const dep of node.dependencies ?? []) directIds.add(dep);
    }
  }
  // `dependencies` includes target-specific and transitive? `deps` is direct edges.
  const failures = [];
  for (const pkg of metadata.packages) {
    const isDirect = directIds.has(pkg.id) || pkg.id === rootPackage?.id;
    if (!pkg.license) {
      if (pkg.id !== rootPackage?.id) {
        failures.push(`${pkg.name}@${pkg.version}: missing SPDX license metadata`);
      }
      continue;
    }
    if (!evaluate(pkg.license, { transitive: !isDirect })) {
      failures.push(
        `${pkg.name}@${pkg.version}: ${pkg.license} (${isDirect ? "direct" : "transitive"})`,
      );
    }
  }
  return { count: metadata.packages.length - 1, failures };
}

function checkNpm() {
  const pkgJson = JSON.parse(readFileSync(resolve(root, "package.json"), "utf8"));
  const directNames = new Set([
    ...Object.keys(pkgJson.dependencies ?? {}),
    ...Object.keys(pkgJson.devDependencies ?? {}),
  ]);
  const output = execFileSync("pnpm", ["licenses", "list", "--json"], {
    cwd: root,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
    maxBuffer: 64 * 1024 * 1024,
  });
  const groups = JSON.parse(output);
  const failures = [];
  let count = 0;
  const seen = new Set();
  for (const [groupLicense, entries] of Object.entries(groups)) {
    for (const entry of entries) {
      for (const version of entry.versions ?? ["?"]) {
        const key = `${entry.name}@${version}`;
        if (seen.has(key)) continue;
        seen.add(key);
        count += 1;
        const isDirect = directNames.has(entry.name);
        const license = entry.license || groupLicense;
        if (!evaluate(license, { transitive: !isDirect })) {
          failures.push(`${key}: ${license} (${isDirect ? "direct" : "transitive"})`);
        }
      }
    }
  }
  return { count, failures };
}

const rust = checkRust();
const npm = checkNpm();
const failures = [...rust.failures, ...npm.failures];

if (failures.length > 0) {
  console.error("License policy check failed:");
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}

console.log(
  `License policy check passed: ${rust.count} Rust packages and ${npm.count} npm packages.`,
);
