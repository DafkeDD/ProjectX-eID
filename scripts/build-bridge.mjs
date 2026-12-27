#!/usr/bin/env node
/**
 * Bouwt het eID-programma (dafke-eid) uit de Rust-code in bridge/, met de websites van ProjectX
 * ingebakken (installer/eid-installer.json).
 *
 *   npm run build:bridge [-- --out <map>]   → <map>/dafke-eid-<os>-<arch>[.exe] (standaard build/installer)
 *
 * Vereist: Rust (https://rustup.rs) en op Linux het pakket libpcsclite-dev.
 */
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import { readInstallerConfig } from "./build-installer.mjs";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

/** Wat in het programma gebakken wordt. Nooit een token: dat is niet geheim in een download. */
export function embeddedSettings(config) {
  const embedded = { origins: config.origins };
  if (config.authOrigins.length) embedded.authOrigins = config.authOrigins;
  if (!config.testpage) embedded.testpage = false;
  return embedded;
}

/** Naam van het programma voor dit platform. */
export function exeFileName(platform = process.platform, arch = process.arch) {
  const os = platform === "win32" ? "windows" : platform === "darwin" ? "macos" : platform;
  return `dafke-eid-${os}-${arch}${platform === "win32" ? ".exe" : ""}`;
}

export async function buildBridge({ outDir = join(ROOT, "build", "installer") } = {}) {
  const config = readInstallerConfig(JSON.parse(readFileSync(join(ROOT, "installer", "eid-installer.json"), "utf8")));
  const version = JSON.parse(readFileSync(join(ROOT, "packages", "eid", "package.json"), "utf8")).version;
  // Vanuit bridge/, zodat cargo ook bridge/.cargo/config.toml leest.
  const cwd = join(ROOT, "bridge");
  console.log(`▸ Programma bouwen: dafke-eid ${version}`);
  execFileSync("cargo", ["build", "--release", "--locked"], {
    cwd,
    stdio: "inherit",
    env: { ...process.env, DAFKE_EID_EMBEDDED: JSON.stringify(embeddedSettings(config)) },
  });
  const exe = join(outDir, exeFileName());
  mkdirSync(outDir, { recursive: true });
  copyFileSync(join(cwd, "target", "release", process.platform === "win32" ? "dafke-eid.exe" : "dafke-eid"), exe);

  const reported = execFileSync(exe, ["--version"], { encoding: "utf8" }).trim();
  if (reported !== version) throw new Error(`Programma meldt versie "${reported}", verwacht "${version}"`);
  const hash = createHash("sha256").update(readFileSync(exe)).digest("hex");
  console.log(`✓ ${exe} (${(statSync(exe).size / 1024 / 1024).toFixed(1)} MB), ingebakken: ${config.origins.join(", ")}`);
  return { exe, version, sha256: hash };
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const { values } = parseArgs({ options: { out: { type: "string" } } });
  buildBridge(values.out ? { outDir: resolve(values.out) } : {}).catch((error) => {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  });
}
