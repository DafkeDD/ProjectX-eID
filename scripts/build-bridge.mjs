#!/usr/bin/env node
/**
 * Bouwt het eID-programma (dafke-eid) uit de Rust-code in bridge/, met de websites van ProjectX
 * ingebakken. Staat naast scripts/build-exe.mjs (Node) tot het Rust-programma het overneemt.
 *
 *   npm run build:bridge [-- --out <map>]   → <map>/dafke-eid-rust-<os>-<arch>[.exe] (standaard build/installer)
 *
 * Vereist: Rust (https://rustup.rs) en op Linux het pakket libpcsclite-dev.
 */
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import { embeddedSettings, exeFileName } from "./build-exe.mjs";
import { readInstallerConfig } from "./build-installer.mjs";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

/** Andere naam dan het Node-programma, zodat ze naast elkaar in build/installer kunnen staan. */
export function bridgeFileName(platform = process.platform, arch = process.arch) {
  return exeFileName(platform, arch).replace("dafke-eid-", "dafke-eid-rust-");
}

export async function buildBridge({ outDir = join(ROOT, "build", "installer") } = {}) {
  const config = readInstallerConfig(JSON.parse(readFileSync(join(ROOT, "installer", "eid-installer.json"), "utf8")));
  const version = JSON.parse(readFileSync(join(ROOT, "packages", "eid", "package.json"), "utf8")).version;
  // Vanuit bridge/, zodat cargo ook bridge/.cargo/config.toml leest.
  const cwd = join(ROOT, "bridge");
  console.log(`▸ Rust-programma bouwen: dafke-eid ${version}`);
  execFileSync("cargo", ["build", "--release", "--locked"], {
    cwd,
    stdio: "inherit",
    env: { ...process.env, DAFKE_EID_EMBEDDED: JSON.stringify(embeddedSettings(config)) },
  });
  const exe = join(outDir, bridgeFileName());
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
